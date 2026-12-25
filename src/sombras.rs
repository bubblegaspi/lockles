//! La sombra de lo que va suelto sobre el fondo: la silueta de todo ello, difuminada en la tarjeta. Son dos
//! juntas: una fina que recorta el borde y otra amplia que separa el texto de un fondo recargado.
//! Alrededor de lo oscuro, en vez de sombra sale luz.

use egui::epaint::{ClippedShape, Primitive};
use egui::{Context, PaintCallback, PaintCallbackInfo, Pos2, Rect, Shape, TextureId};
use egui_glow::glow::{self, HasContext};
use egui_glow::{CallbackFn, Painter};
use std::sync::{Arc, Mutex};

/// En puntos de una pantalla de 1080 de alto: difuminado y cuánto baja cada una.
const FINA: (f32, f32) = (1.7, 1.2);
const AMPLIA: (f32, f32) = (15.0, 3.0);

const VERTICES_SILUETA: &str = "
uniform vec4 caja;
uniform vec2 atlas;
uniform sampler2D letras;
layout(location = 0) in vec2 sitio;
layout(location = 1) in vec2 uv;
layout(location = 2) in vec2 cuanto;
out vec2 v_uv;
out vec2 v_cuanto;
void main() {
    vec2 p = (sitio - caja.xy) / caja.zw;
    gl_Position = vec4(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0);
    // Si las letras no cabían y su textura creció después de colocar estas, siguen en el mismo texel.
    v_uv = uv * atlas / vec2(textureSize(letras, 0));
    v_cuanto = cuanto;
}";
const PIXELES_SILUETA: &str = "
uniform sampler2D letras;
uniform bool con_letras;
in vec2 v_uv;
in vec2 v_cuanto;
out vec4 color;
void main() {
    vec2 c = v_cuanto * (con_letras ? texture(letras, v_uv).a : 1.0);
    color = vec4(c, 0.0, c.x + c.y);
}";
const VERTICES_TODO: &str = "
out vec2 v_uv;
void main() {
    v_uv = vec2(gl_VertexID == 1 ? 2.0 : 0.0, gl_VertexID == 2 ? 2.0 : 0.0);
    gl_Position = vec4(v_uv * 2.0 - 1.0, 0.0, 1.0);
}";
const PIXELES_GAUSS: &str = "
uniform sampler2D origen;
uniform vec2 hacia;
uniform float sigma;
in vec2 v_uv;
out vec4 color;
void main() {
    int radio = int(ceil(sigma * 3.0));
    vec2 suma = vec2(0.0);
    float pesos = 0.0;
    for (int i = -radio; i <= radio; i++) {
        float peso = exp(-0.5 * float(i * i) / (sigma * sigma));
        suma += peso * texture(origen, v_uv + float(i) * hacia).rg;
        pesos += peso;
    }
    color = vec4(suma / pesos, 0.0, 1.0);
}";
const PIXELES_FINAL: &str = "
uniform sampler2D fina;
uniform sampler2D amplia;
uniform vec2 baja;
in vec2 v_uv;
out vec4 color;
void main() {
    vec2 f = texture(fina, v_uv + vec2(0.0, baja.x)).rg;
    vec2 a = texture(amplia, v_uv + vec2(0.0, baja.y)).rg;
    // Las letras pequeñas tapan poco: la curva les da casi tanta sombra como a las grandes.
    a = 1.0 - exp(-3.4 * a);
    vec2 s = 1.0 - (1.0 - vec2(0.60, 0.42) * f) * (1.0 - vec2(0.46, 0.40) * a);
    // Un degradado tan suave saldría en franjas con 8 bits; un poco de ruido las deshace.
    float ruido = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715)))) - 0.5;
    s = max(s + step(0.002, s) * ruido / 255.0, 0.0);
    color = vec4(vec3(s.y * (1.0 - s.x)), 1.0 - (1.0 - s.x) * (1.0 - s.y));
}";

/// Lo que se ve de un monitor. La memoria de la tarjeta se pide la primera vez que se pinta.
#[derive(Clone, Default)]
pub struct Sombras(Arc<Mutex<Memoria>>);

#[derive(Default)]
struct Memoria {
    gpu: Option<Gpu>,
    fallo: bool,
}

struct Gpu {
    silueta: glow::Program,
    gauss: glow::Program,
    acabado: glow::Program,
    vao: glow::VertexArray,
    vacio: glow::VertexArray,
    vertices: glow::Buffer,
    indices: glow::Buffer,
    fbo: glow::Framebuffer,
    medida: (i32, i32),
    /// La silueta entera, dos a la mitad y dos a la octava parte.
    texturas: Vec<glow::Texture>,
}

/// La silueta, lista para la tarjeta.
struct Silueta {
    vertices: Vec<f32>,
    indices: Vec<u32>,
    /// Cuántos índices seguidos usan las letras, y cuántos son formas llenas.
    tramos: Vec<(bool, usize)>,
    atlas: [usize; 2],
    k: f32,
}

impl Sombras {
    /// La sombra de `formas`, para ponerla debajo de ellas.
    pub fn de(&self, ctx: &Context, formas: Vec<ClippedShape>, caja: Rect, k: f32, fuerza: f32) -> Shape {
        let atlas = ctx.fonts(|f| f.font_image_resolution());
        let mut s = Silueta { vertices: Vec::new(), indices: Vec::new(), tramos: Vec::new(), atlas, k };
        for p in ctx.tessellate(formas, ctx.pixels_per_point()) {
            let Primitive::Mesh(malla) = p.primitive else { continue };
            let inicio = (s.vertices.len() / 6) as u32;
            for v in &malla.vertices {
                let [r, g, b, a] = v.color.to_array().map(|x| x as f32 / 255.0);
                // Los colores vienen ya multiplicados por su opacidad.
                let claridad = (0.299 * r + 0.587 * g + 0.114 * b) / a.max(0.001);
                let clara = ((claridad - 0.22) / 0.16).clamp(0.0, 1.0);
                s.vertices.extend([v.pos.x, v.pos.y, v.uv.x, v.uv.y, a * clara * fuerza, a * (1.0 - clara) * fuerza]);
            }
            s.indices.extend(malla.indices.iter().map(|i| i + inicio));
            s.tramos.push((malla.texture_id == TextureId::default(), malla.indices.len()));
        }
        if s.indices.is_empty() {
            return Shape::Noop;
        }
        let memoria = self.0.clone();
        let pintar = move |info: PaintCallbackInfo, pintor: &Painter| {
            let mut m = memoria.lock().unwrap_or_else(|e| e.into_inner());
            if m.fallo {
                return;
            }
            // SAFETY: egui llama con su contexto activo.
            if let Err(e) = unsafe { m.pintar(pintor, &info, &s) } {
                eprintln!("lockles: {}: {e}", crate::idioma::t("sin sombras", "no shadows"));
                m.fallo = true;
            }
        };
        Shape::Callback(PaintCallback { rect: caja, callback: Arc::new(CallbackFn::new(pintar)) })
    }

    /// # Safety
    /// El contexto con el que se pintó tiene que estar activo.
    pub unsafe fn soltar(&self, gl: &glow::Context) {
        let Some(g) = self.0.lock().unwrap_or_else(|e| e.into_inner()).gpu.take() else { return };
        unsafe {
            [g.silueta, g.gauss, g.acabado].into_iter().for_each(|p| gl.delete_program(p));
            [g.vao, g.vacio].into_iter().for_each(|v| gl.delete_vertex_array(v));
            [g.vertices, g.indices].into_iter().for_each(|b| gl.delete_buffer(b));
            gl.delete_framebuffer(g.fbo);
            g.texturas.into_iter().for_each(|t| gl.delete_texture(t));
        }
    }
}

impl Memoria {
    /// # Safety
    /// Contexto activo.
    unsafe fn pintar(&mut self, pintor: &Painter, info: &PaintCallbackInfo, s: &Silueta) -> Result<(), String> {
        let gl = pintor.gl();
        let px = info.viewport_in_pixels();
        let medida = (px.width_px.max(1), px.height_px.max(1));
        let letras = pintor.texture(TextureId::default()).ok_or("texture?")?;
        unsafe {
            let destino = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
            if self.gpu.is_none() {
                self.gpu = Some(Gpu::nueva(gl)?);
            }
            let g = self.gpu.as_mut().ok_or("memory?")?;
            gl.active_texture(glow::TEXTURE0);
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(g.fbo));
            let hecho = g.difuminar(gl, letras, info.viewport, medida, s);
            // egui repone lo demás, pero no en qué se estaba pintando.
            gl.bind_framebuffer(glow::FRAMEBUFFER, destino);
            gl.enable(glow::SCISSOR_TEST);
            gl.enable(glow::BLEND);
            hecho?;

            gl.viewport(px.left_px, px.from_bottom_px, px.width_px, px.height_px);
            gl.use_program(Some(g.acabado));
            let u = |n: &str| gl.get_uniform_location(g.acabado, n);
            gl.uniform_1_i32(u("fina").as_ref(), 0);
            gl.uniform_1_i32(u("amplia").as_ref(), 1);
            let alto = info.viewport.height();
            gl.uniform_2_f32(u("baja").as_ref(), FINA.1 * s.k / alto, AMPLIA.1 * s.k / alto);
            gl.bind_texture(glow::TEXTURE_2D, Some(g.texturas[1]));
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(g.texturas[3]));
            gl.bind_vertex_array(Some(g.vacio));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_vertex_array(None);
        }
        Ok(())
    }
}

impl Gpu {
    /// # Safety
    /// Contexto activo, igual que en el resto de este tipo.
    unsafe fn nueva(gl: &glow::Context) -> Result<Self, String> {
        unsafe {
            let (vao, vertices, indices) = (gl.create_vertex_array()?, gl.create_buffer()?, gl.create_buffer()?);
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vertices));
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(indices));
            for i in 0..3 {
                gl.enable_vertex_attrib_array(i);
                gl.vertex_attrib_pointer_f32(i, 2, glow::FLOAT, false, 24, i as i32 * 8);
            }
            gl.bind_vertex_array(None);
            Ok(Self {
                silueta: programa(gl, VERTICES_SILUETA, PIXELES_SILUETA)?,
                gauss: programa(gl, VERTICES_TODO, PIXELES_GAUSS)?,
                acabado: programa(gl, VERTICES_TODO, PIXELES_FINAL)?,
                vao,
                vacio: gl.create_vertex_array()?,
                vertices,
                indices,
                fbo: gl.create_framebuffer()?,
                medida: (0, 0),
                texturas: Vec::new(),
            })
        }
    }

    /// Deja la sombra fina en la textura 1 y la amplia en la 3.
    unsafe fn difuminar(&mut self, gl: &glow::Context, letras: glow::Texture, caja: Rect, medida: (i32, i32), s: &Silueta) -> Result<(), String> {
        let parte = |n: i32| ((medida.0 + n - 1) / n, (medida.1 + n - 1) / n);
        let medidas = [medida, parte(2), parte(2), parte(8), parte(8)];
        unsafe {
            if self.medida != medida {
                self.texturas.drain(..).for_each(|t| gl.delete_texture(t));
                for (ancho, alto) in medidas {
                    let t = gl.create_texture()?;
                    gl.bind_texture(glow::TEXTURE_2D, Some(t));
                    crate::gl::sin_repetir(gl);
                    let pixeles = glow::PixelUnpackData::Slice(None);
                    gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGB10_A2 as i32, ancho, alto, 0, glow::RGBA, glow::UNSIGNED_INT_2_10_10_10_REV, pixeles);
                    self.texturas.push(t);
                }
                self.medida = medida;
            }
            let hacia = |n: usize| -> Result<(), String> {
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(self.texturas[n]), 0);
                gl.viewport(0, 0, medidas[n].0, medidas[n].1);
                match gl.check_framebuffer_status(glow::FRAMEBUFFER) {
                    glow::FRAMEBUFFER_COMPLETE => Ok(()),
                    e => Err(format!("la tarjeta no puede pintar en esta textura ({e:#x})")),
                }
            };

            // ---- silueta
            hacia(0)?;
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            gl.use_program(Some(self.silueta));
            let u = |n: &str| gl.get_uniform_location(self.silueta, n);
            let Pos2 { x, y } = caja.min;
            gl.uniform_4_f32(u("caja").as_ref(), x, y, caja.width(), caja.height());
            gl.uniform_2_f32(u("atlas").as_ref(), s.atlas[0] as f32, s.atlas[1] as f32);
            gl.uniform_1_i32(u("letras").as_ref(), 0);
            gl.bind_texture(glow::TEXTURE_2D, Some(letras));
            gl.bind_vertex_array(Some(self.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vertices));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&s.vertices), glow::STREAM_DRAW);
            gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, bytes(&s.indices), glow::STREAM_DRAW);
            let mut desde = 0;
            for &(con_letras, n) in &s.tramos {
                gl.uniform_1_i32(u("con_letras").as_ref(), con_letras as i32);
                gl.draw_elements(glow::TRIANGLES, n as i32, glow::UNSIGNED_INT, desde * 4);
                desde += n as i32;
            }

            // ---- difuminado: la amplia parte de la fina, que ya no tiene detalles que se pierdan al reducir
            gl.disable(glow::BLEND);
            gl.bind_vertex_array(Some(self.vacio));
            gl.use_program(Some(self.gauss));
            let u = |n: &str| gl.get_uniform_location(self.gauss, n);
            gl.uniform_1_i32(u("origen").as_ref(), 0);
            let por_punto = medida.1 as f32 / caja.height() * s.k;
            for (de, a, reducido, sigma, ancho, alto) in
                [(0, 2, 2, FINA.0, 1.0, 0.0), (2, 1, 2, FINA.0, 0.0, 1.0), (1, 4, 8, AMPLIA.0, 1.0, 0.0), (4, 3, 8, AMPLIA.0, 0.0, 1.0)]
            {
                hacia(a)?;
                gl.uniform_2_f32(u("hacia").as_ref(), ancho / medidas[a].0 as f32, alto / medidas[a].1 as f32);
                gl.uniform_1_f32(u("sigma").as_ref(), (sigma * por_punto / reducido as f32).clamp(0.3, 20.0));
                gl.bind_texture(glow::TEXTURE_2D, Some(self.texturas[de]));
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
            }
        }
        Ok(())
    }
}

/// Números sueltos, vistos como los quiere OpenGL.
fn bytes<T: Copy>(v: &[T]) -> &[u8] {
    // SAFETY: solo se usa con f32 y u32, que no tienen relleno.
    unsafe { std::slice::from_raw_parts(v.as_ptr().cast(), size_of_val(v)) }
}

/// # Safety
/// Contexto activo.
unsafe fn programa(gl: &glow::Context, vertices: &str, pixeles: &str) -> Result<glow::Program, String> {
    // La ventana de opciones puede venir con OpenGL de escritorio.
    let version = if gl.version().is_embedded { "#version 300 es\nprecision highp float;\nprecision highp int;\n" } else { "#version 330\n" };
    unsafe {
        let programa = gl.create_program()?;
        for (tipo, codigo) in [(glow::VERTEX_SHADER, vertices), (glow::FRAGMENT_SHADER, pixeles)] {
            let s = gl.create_shader(tipo)?;
            gl.shader_source(s, &format!("{version}{codigo}"));
            gl.compile_shader(s);
            if !gl.get_shader_compile_status(s) {
                return Err(gl.get_shader_info_log(s));
            }
            gl.attach_shader(programa, s);
            gl.delete_shader(s);
        }
        gl.link_program(programa);
        if gl.get_program_link_status(programa) { Ok(programa) } else { Err(gl.get_program_info_log(programa)) }
    }
}
