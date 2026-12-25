//! Fondos animados. `papples` decodifica el vídeo en otro proceso y entrega cada cuadro en memoria de la
//! tarjeta; aquí solo se le da el mismo acabado que a la imagen fija (ver `fondo::acabar`).
//!
//! Nada de esto hace falta para bloquear ni para abrir: si papples no está, falla o se cuelga, no llegan
//! cuadros y se sigue viendo la imagen.

use crate::desenfoque;
use crate::fondo::{self, Ajuste};
use crate::gl::{Gl, Importar};
use crate::opciones::Desenfocar;
use egui_glow::glow::{self, HasContext};
use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};
use std::io::{ErrorKind, IoSliceMut, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use crate::idioma::t;
use std::sync::Arc;

const TEXTURAS: usize = 3;
const CABECERA: usize = 48;
/// La imagen fija de un vídeo es su cuadro del segundo 1: se empieza por ahí para que no se note el paso.
pub const DESDE: f32 = 1.0;

/// Un vídeo que decodifica papples. Lo comparten los monitores con la misma medida.
pub struct Proyector {
    pub id: u64,
    pub ruta: PathBuf,
    pub medida: (u32, u32),
    proceso: Child,
    enchufe: UnixStream,
    texturas: Vec<glow::Texture>,
    delante: Option<u8>,
    pausado: bool,
}

impl Proyector {
    /// Hay que llamarlo desde el hilo principal: papples muere con el hilo que lo lanza.
    pub fn nuevo(id: u64, ruta: &Path, medida: (u32, u32)) -> Result<Self, String> {
        let papples = buscar_papples().ok_or(t("papples no está instalado", "papples is not installed"))?;
        let (enchufe, suyo) = UnixStream::pair().map_err(|e| e.to_string())?;
        enchufe.set_nonblocking(true).map_err(|e| e.to_string())?;
        let mut orden = Command::new(papples);
        orden.arg("--frames").arg(ruta).args([medida.0.to_string(), medida.1.to_string(), DESDE.to_string()]);
        orden.stdin(Stdio::from(OwnedFd::from(suyo))).stdout(Stdio::null());
        // SAFETY: las dos llamadas se pueden hacer entre fork y exec. Que no herede nada más, sobre todo el
        // cerrojo de `unico`: si sobreviviera a esta pantalla, impediría volver a bloquear.
        unsafe {
            orden.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
                libc::close_range(3, libc::c_uint::MAX, libc::CLOSE_RANGE_CLOEXEC as i32);
                Ok(())
            });
        }
        let proceso = orden.spawn().map_err(|e| format!("papples: {e}"))?;
        Ok(Self { id, ruta: ruta.to_owned(), medida, proceso, enchufe, texturas: Vec::new(), delante: None, pausado: false })
    }

    pub fn escucha(&self) -> std::io::Result<UnixStream> {
        self.enchufe.try_clone()
    }

    /// Lee lo que haya llegado. Devuelve la textura del último cuadro si hay uno nuevo; un error es el final.
    pub fn recibir(&mut self, gl: &Gl, lienzo: &glow::Context) -> Result<Option<glow::Texture>, String> {
        if self.texturas.is_empty() && !self.recibir_texturas(gl, lienzo)? {
            return Ok(None);
        }
        let mut nuevo = None;
        let mut datos = [0u8; 64];
        loop {
            match self.enchufe.read(&mut datos) {
                Ok(0) => return Err(t("papples terminó", "papples ended").into()),
                Ok(n) => {
                    for &i in &datos[..n] {
                        if i as usize >= TEXTURAS {
                            return Err(t("papples mandó algo que no se entiende", "papples sent something unexpected").into());
                        }
                        // La que estaba delante se devuelve: su cuadro ya se dibujó.
                        if let Some(vieja) = self.delante.replace(i) {
                            self.mandar(vieja)?;
                        }
                        nuevo = Some(self.texturas[i as usize]);
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(nuevo),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e.to_string()),
            }
        }
    }

    fn recibir_texturas(&mut self, gl: &Gl, lienzo: &glow::Context) -> Result<bool, String> {
        let mut datos = [0u8; CABECERA];
        let mut sitio = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(TEXTURAS))];
        let mut aparte = RecvAncillaryBuffer::new(&mut sitio);
        let leido = match recvmsg(&self.enchufe, &mut [IoSliceMut::new(&mut datos)], &mut aparte, RecvFlags::CMSG_CLOEXEC) {
            Ok(r) => r.bytes,
            Err(rustix::io::Errno::AGAIN | rustix::io::Errno::INTR) => return Ok(false),
            Err(e) => return Err(e.to_string()),
        };
        if leido == 0 {
            return Err(t("papples terminó sin mandar nada", "papples ended without sending anything").into());
        }
        let archivos: Vec<OwnedFd> = aparte
            .drain()
            .filter_map(|m| if let RecvAncillaryMessage::ScmRights(a) = m { Some(a) } else { None })
            .flatten()
            .collect();
        let numero = |i: usize| u32::from_ne_bytes(datos[i..i + 4].try_into().unwrap());
        if leido != CABECERA || archivos.len() != TEXTURAS || &datos[..4] != b"TEL1" || (numero(4), numero(8)) != self.medida {
            return Err(t("papples es de otra versión", "papples is a different version").into());
        }
        let modificador = u64::from_ne_bytes(datos[16..24].try_into().unwrap());
        for (i, archivo) in archivos.iter().enumerate() {
            let (paso, inicio) = (numero(24 + i * 8), numero(28 + i * 8));
            let (ancho, alto) = self.medida;
            self.texturas.push(gl.importar(lienzo, archivo, Importar { ancho, alto, formato: numero(12), modificador, paso, inicio })?);
        }
        Ok(true)
    }

    fn mandar(&mut self, orden: u8) -> Result<(), String> {
        self.enchufe.write_all(&[orden]).map_err(|e| format!("papples: {e}"))
    }

    pub fn pausar(&mut self, si: bool) {
        if std::mem::replace(&mut self.pausado, si) != si {
            let _ = self.mandar(if si { b'p' } else { b's' });
        }
    }

    /// Con el contexto activo. Lo ya dibujado no depende de estas texturas.
    pub fn soltar(mut self, lienzo: Option<&glow::Context>) {
        if let Some(gl) = lienzo {
            // SAFETY: las texturas son de este contexto, que está activo.
            self.texturas.drain(..).for_each(|t| unsafe { gl.delete_texture(t) });
        }
        let _ = self.proceso.kill();
        std::thread::spawn(move || self.proceso.wait());
    }
}

/// Al lado de lockles, o donde se instala.
fn buscar_papples() -> Option<PathBuf> {
    let aqui = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("papples")));
    [aqui, Some(crate::tema::casa().join(".local/bin/papples"))].into_iter().flatten().find(|p| p.is_file())
}

const VERTICES: &str = "#version 300 es
void main() {
    gl_Position = vec4(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0, 0.0, 1.0);
}";

/// Promedio en luz lineal de cada bloque de `d` x `d`, como `desenfoque::reducir`.
const REDUCIR: &str = "#version 300 es
precision highp float;
precision highp int;
uniform sampler2D origen;
uniform int d;
out vec4 color;
vec3 lineal(vec3 v) { return mix(v / 12.92, pow((v + 0.055) / 1.055, vec3(2.4)), step(0.04045, v)); }
void main() {
    ivec2 esquina = ivec2(gl_FragCoord.xy) * d, fin = textureSize(origen, 0) - 1;
    vec3 suma = vec3(0.0);
    for (int y = 0; y < d; y++)
        for (int x = 0; x < d; x++) suma += lineal(texelFetch(origen, min(esquina + ivec2(x, y), fin), 0).rgb);
    color = vec4(suma / float(d * d), 1.0);
}";

const RADIO_MAXIMO: usize = 64;

const GAUSS: &str = "#version 300 es
precision highp float;
precision highp int;
uniform sampler2D origen;
uniform ivec2 hacia;
uniform int radio;
uniform float pesos[65];
out vec4 color;
void main() {
    ivec2 aqui = ivec2(gl_FragCoord.xy), fin = textureSize(origen, 0) - 1;
    vec3 suma = texelFetch(origen, aqui, 0).rgb * pesos[0];
    for (int i = 1; i <= radio; i++) {
        suma += (texelFetch(origen, min(aqui + hacia * i, fin), 0).rgb
               + texelFetch(origen, max(aqui - hacia * i, ivec2(0)), 0).rgb) * pesos[i];
    }
    color = vec4(suma, 1.0);
}";

/// Amplía con una B-spline cúbica (cuatro lecturas filtradas equivalen a las dieciséis), aplica el brillo de
/// cada altura y reparte el redondeo con el mismo ruido que la imagen fija.
const ACABAR: &str = "#version 300 es
precision highp float;
precision highp int;
uniform sampler2D origen;
uniform int d; // 0: el origen es el cuadro tal cual
uniform vec2 brillo; // arriba, y cuánto pierde abajo
uniform float alto;
out vec4 color;
vec3 srgb(vec3 v) { return mix(v * 12.92, 1.055 * pow(max(v, vec3(0.0)), vec3(1.0 / 2.4)) - 0.055, step(0.0031308, v)); }
vec3 ampliar(ivec2 aqui) {
    vec2 medida = vec2(textureSize(origen, 0));
    vec2 x = (vec2(aqui) + 0.5) / float(d) - 0.5, base = floor(x), t = x - base;
    vec2 a = (1.0 - t) * (1.0 - t) * (1.0 - t) / 6.0, b = (3.0 * t * t * t - 6.0 * t * t + 4.0) / 6.0;
    vec2 e = t * t * t / 6.0, c = 1.0 - a - b - e;
    vec2 g0 = a + b, g1 = c + e;
    vec2 p0 = (base - 0.5 + b / g0) / medida, p1 = (base + 1.5 + e / g1) / medida;
    return (texture(origen, p0).rgb * g0.x + texture(origen, vec2(p1.x, p0.y)).rgb * g1.x) * g0.y
         + (texture(origen, vec2(p0.x, p1.y)).rgb * g0.x + texture(origen, p1).rgb * g1.x) * g1.y;
}
float mezcla(uvec2 p, uint canal, uint semilla) {
    uint n = (p.x * 0x9E3779B1u) ^ (p.y * 0x85EBCA77u) ^ ((canal + semilla) * 0xC2B2AE3Du);
    n = (n ^ (n >> 15)) * 0x2C1B3C6Du;
    n = (n ^ (n >> 12)) * 0x297A2D39u;
    return float(n ^ (n >> 15)) / 4294967295.0;
}
void main() {
    ivec2 aqui = ivec2(gl_FragCoord.xy);
    vec3 v = d == 0 ? texelFetch(origen, aqui, 0).rgb : srgb(d == 1 ? texelFetch(origen, aqui, 0).rgb : ampliar(aqui));
    float y = clamp((float(aqui.y) / alto - 0.5) / 0.5, 0.0, 1.0);
    v *= brillo.x - brillo.y * y * y * (3.0 - 2.0 * y);
    uvec2 p = uvec2(aqui);
    vec3 ruido = vec3(mezcla(p, 0u, 1u) - mezcla(p, 0u, 17u), mezcla(p, 1u, 1u) - mezcla(p, 1u, 17u), mezcla(p, 2u, 1u) - mezcla(p, 2u, 17u));
    color = vec4(v + ruido * 0.5 / 255.0, 1.0);
}";

/// Los pasos en la tarjeta, comunes a todos los monitores.
pub struct Programas {
    reducir: glow::Program,
    gauss: glow::Program,
    acabar: glow::Program,
    vacio: glow::VertexArray,
    fbo: glow::Framebuffer,
}

impl Programas {
    pub fn nuevos(gl: &glow::Context) -> Result<Self, String> {
        // SAFETY: quien llama tiene el contexto activo.
        unsafe {
            Ok(Self {
                reducir: programa(gl, REDUCIR)?,
                gauss: programa(gl, GAUSS)?,
                acabar: programa(gl, ACABAR)?,
                vacio: gl.create_vertex_array()?,
                fbo: gl.create_framebuffer()?,
            })
        }
    }
}

/// Las texturas de un monitor: `salidas` son la de reposo y la de escribir, como en `Fondo`.
pub struct Acabado {
    gl: Arc<glow::Context>,
    /// El proyector del que vienen los cuadros.
    pub de: u64,
    medida: (u32, u32),
    pub salidas: [glow::Texture; 2],
    chicas: Option<(u32, [glow::Texture; 2])>,
}

impl Acabado {
    pub fn nuevo(gl: Arc<glow::Context>, de: u64, medida: (u32, u32)) -> Result<Self, String> {
        // SAFETY: contexto activo, igual que en el resto de este tipo.
        let salidas = unsafe { [textura(&gl, glow::RGBA8, medida)?, textura(&gl, glow::RGBA8, medida)?] };
        Ok(Self { gl, de, medida, salidas, chicas: None })
    }

    pub fn medida(&self) -> (u32, u32) {
        self.medida
    }

    pub fn pintar(&mut self, p: &Programas, cuadro: glow::Texture, a: Ajuste) -> Result<(), String> {
        let gl = self.gl.clone();
        let (reposo, escribiendo) = fondo::brillos(a);
        let desenfocado = (a.desenfocar != Desenfocar::Nunca).then(|| desenfoque::plan(fondo::sigma(a.desenfoque, self.medida.0.min(self.medida.1))));
        // SAFETY: contexto activo. El pintor de egui fija todo su estado antes de dibujar.
        unsafe {
            for que in [glow::BLEND, glow::SCISSOR_TEST, glow::DEPTH_TEST, glow::CULL_FACE, glow::STENCIL_TEST] {
                gl.disable(que);
            }
            gl.color_mask(true, true, true, true);
            gl.bind_vertex_array(Some(p.vacio));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(p.fbo));
            let borrosa = match desenfocado {
                Some((d, sigma)) => Some((d as i32, self.desenfocar(p, cuadro, d as u32, sigma)?)),
                None => None,
            };
            let nitido = borrosa.filter(|_| a.desenfocar == Desenfocar::Siempre).unwrap_or((0, cuadro));
            for (destino, (d, origen), brillo) in [(self.salidas[0], nitido, reposo), (self.salidas[1], borrosa.unwrap_or(nitido), escribiendo)] {
                gl.use_program(Some(p.acabar));
                gl.uniform_1_i32(gl.get_uniform_location(p.acabar, "d").as_ref(), d);
                gl.uniform_2_f32(gl.get_uniform_location(p.acabar, "brillo").as_ref(), brillo.0, brillo.1);
                gl.uniform_1_f32(gl.get_uniform_location(p.acabar, "alto").as_ref(), self.medida.1 as f32);
                paso(&gl, origen, destino, self.medida)?;
            }
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.bind_vertex_array(None);
            gl.use_program(None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        }
        Ok(())
    }

    /// # Safety
    /// Contexto activo, con el framebuffer de `p` puesto.
    unsafe fn desenfocar(&mut self, p: &Programas, cuadro: glow::Texture, d: u32, sigma: f32) -> Result<glow::Texture, String> {
        let gl = self.gl.clone();
        let medida = (self.medida.0.div_ceil(d), self.medida.1.div_ceil(d));
        unsafe {
            if self.chicas.is_none_or(|(antes, _)| antes != d) {
                if let Some((_, viejas)) = self.chicas.take() {
                    viejas.into_iter().for_each(|t| gl.delete_texture(t));
                }
                self.chicas = Some((d, [textura(&gl, glow::RGBA16F, medida)?, textura(&gl, glow::RGBA16F, medida)?]));
            }
            let Some((_, [a, b])) = self.chicas else { return Err(t("sin texturas", "no textures").into()) };
            gl.use_program(Some(p.reducir));
            gl.uniform_1_i32(gl.get_uniform_location(p.reducir, "d").as_ref(), d as i32);
            paso(&gl, cuadro, a, medida)?;
            if sigma < 0.05 {
                return Ok(a);
            }
            let radio = ((sigma * 3.2).ceil() as usize).min(RADIO_MAXIMO);
            let mut pesos: Vec<f32> = (0..=radio).map(|i| (-0.5 * (i as f32 / sigma).powi(2)).exp()).collect();
            let suma = pesos[0] + 2.0 * pesos[1..].iter().sum::<f32>();
            pesos.iter_mut().for_each(|p| *p /= suma);
            gl.use_program(Some(p.gauss));
            gl.uniform_1_i32(gl.get_uniform_location(p.gauss, "radio").as_ref(), radio as i32);
            gl.uniform_1_f32_slice(gl.get_uniform_location(p.gauss, "pesos").as_ref(), &pesos);
            for (de, hasta, x, y) in [(a, b, 1, 0), (b, a, 0, 1)] {
                gl.uniform_2_i32(gl.get_uniform_location(p.gauss, "hacia").as_ref(), x, y);
                paso(&gl, de, hasta, medida)?;
            }
            Ok(a)
        }
    }
}

impl Drop for Acabado {
    /// `salidas` no: son del pintor de egui, que las borra él.
    fn drop(&mut self) {
        if let Some((_, viejas)) = self.chicas.take() {
            // SAFETY: se suelta con el contexto activo.
            viejas.into_iter().for_each(|t| unsafe { self.gl.delete_texture(t) });
        }
    }
}

/// # Safety
/// Contexto activo, con un framebuffer propio y el programa puestos.
unsafe fn paso(gl: &glow::Context, origen: glow::Texture, destino: glow::Texture, medida: (u32, u32)) -> Result<(), String> {
    unsafe {
        gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(destino), 0);
        if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            return Err(t("la tarjeta no puede pintar en esta textura", "the GPU cannot draw on this texture").into());
        }
        gl.viewport(0, 0, medida.0 as i32, medida.1 as i32);
        gl.bind_texture(glow::TEXTURE_2D, Some(origen));
        gl.draw_arrays(glow::TRIANGLES, 0, 3);
    }
    Ok(())
}

/// # Safety
/// Contexto activo.
unsafe fn textura(gl: &glow::Context, formato: u32, medida: (u32, u32)) -> Result<glow::Texture, String> {
    unsafe {
        let t = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(t));
        crate::gl::sin_repetir(gl);
        gl.tex_storage_2d(glow::TEXTURE_2D, 1, formato, medida.0 as i32, medida.1 as i32);
        gl.bind_texture(glow::TEXTURE_2D, None);
        Ok(t)
    }
}

/// # Safety
/// Contexto activo.
unsafe fn programa(gl: &glow::Context, pixeles: &str) -> Result<glow::Program, String> {
    unsafe {
        let programa = gl.create_program()?;
        for (tipo, codigo) in [(glow::VERTEX_SHADER, VERTICES), (glow::FRAGMENT_SHADER, pixeles)] {
            let s = gl.create_shader(tipo)?;
            gl.shader_source(s, codigo);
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
