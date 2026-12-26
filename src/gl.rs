//! Contexto de OpenGL ES sobre las superficies de bloqueo, y el pintor de egui de cada monitor.

use egui::TextureId;
use egui_glow::{Painter, glow};
use glow::HasContext;
use khronos_egl as egl;
use std::ffi::c_void;
use std::os::fd::{AsRawFd, OwnedFd};
use std::sync::Arc;
use wayland_client::{Connection, Proxy, protocol::wl_surface::WlSurface};
use wayland_egl::WlEglSurface;

const EGL_PLATFORM_WAYLAND: egl::Enum = 0x31D8;

type Egl = egl::Instance<egl::Static>;

pub struct Gl {
    egl: Egl,
    pantalla: egl::Display,
    config: egl::Config,
    contexto: egl::Context,
}

pub struct Lienzo {
    superficie: egl::Surface,
    ventana: WlEglSurface,
    pub pintor: Painter,
    pub ancho: u32,
    pub alto: u32,
}

/// Cómo está guardada una textura de otro proceso.
pub struct Importar {
    pub ancho: u32,
    pub alto: u32,
    pub formato: u32,
    pub modificador: u64,
    pub paso: u32,
    pub inicio: u32,
}

/// Filtro lineal y bordes sin repetir, para la textura 2D activa.
///
/// # Safety
/// El contexto de `gl` tiene que estar activo.
pub unsafe fn sin_repetir(gl: &glow::Context) {
    for (que, valor) in [
        (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
        (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
        (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
        (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
    ] {
        unsafe { gl.tex_parameter_i32(glow::TEXTURE_2D, que, valor as i32) };
    }
}

#[link(name = "wayland-client")]
unsafe extern "C" {
    fn wl_display_dispatch_pending(pantalla: *mut c_void) -> i32;
}

/// El controlador de NVIDIA deja un aviso por cuadro en la cola por defecto de Wayland. wayland-client usa otra y no
/// la mira nunca, así que se quedaban en memoria hasta cerrar: hay que atenderla aparte.
pub fn atender_cola(conexion: &Connection) {
    // SAFETY: el puntero es el wl_display de la conexión, que sigue viva. No lee del compositor: solo reparte lo que ya
    // llegó, y si la conexión se rompió lo dice la fuente de Wayland del bucle.
    unsafe { wl_display_dispatch_pending(conexion.backend().display_ptr() as *mut c_void) };
}

impl Gl {
    pub fn nuevo(conexion: &Connection) -> Result<Self, String> {
        let egl = egl::Instance::new(egl::Static);
        let puntero = conexion.backend().display_ptr() as *mut c_void;
        let error = |que: &str, e: egl::Error| format!("{que}: {e}");
        // SAFETY: el puntero es el wl_display de la conexión, que vive tanto como el programa.
        let pantalla = unsafe { egl.get_platform_display(EGL_PLATFORM_WAYLAND, puntero, &[egl::ATTRIB_NONE]) }
            .map_err(|e| error("eglGetPlatformDisplay", e))?;
        egl.initialize(pantalla).map_err(|e| error("eglInitialize", e))?;
        egl.bind_api(egl::OPENGL_ES_API).map_err(|e| error("eglBindAPI", e))?;
        let atributos = [
            egl::SURFACE_TYPE,
            egl::WINDOW_BIT,
            egl::RENDERABLE_TYPE,
            egl::OPENGL_ES3_BIT,
            egl::RED_SIZE,
            8,
            egl::GREEN_SIZE,
            8,
            egl::BLUE_SIZE,
            8,
            egl::ALPHA_SIZE,
            0,
            egl::NONE,
        ];
        let config = egl
            .choose_first_config(pantalla, &atributos)
            .map_err(|e| error("eglChooseConfig", e))?
            .ok_or_else(|| crate::idioma::t("no hay una configuración de EGL que sirva", "no usable EGL configuration"))?;
        let contexto = egl
            .create_context(pantalla, config, None, &[egl::CONTEXT_CLIENT_VERSION, 3, egl::NONE])
            .map_err(|e| error("eglCreateContext", e))?;
        Ok(Self { egl, pantalla, config, contexto })
    }

    /// Una textura que pintó otro proceso, sin copiarla.
    pub fn importar(&self, gl: &glow::Context, archivo: &OwnedFd, t: Importar) -> Result<glow::Texture, String> {
        type Asociar = extern "system" fn(u32, *mut c_void);
        let asociar = self.egl.get_proc_address("glEGLImageTargetTexture2DOES").ok_or("GL_OES_EGL_image?")?;
        // SAFETY: es la función de la extensión, con su firma.
        let asociar = unsafe { std::mem::transmute::<extern "system" fn(), Asociar>(asociar) };
        // EGL_LINUX_DMA_BUF_EXT y sus atributos, para un solo plano.
        const DMABUF: egl::Enum = 0x3270;
        let atributos = [
            (egl::WIDTH as usize, t.ancho as usize),
            (egl::HEIGHT as usize, t.alto as usize),
            (0x3271, t.formato as usize),
            (0x3272, archivo.as_raw_fd() as usize),
            (0x3273, t.inicio as usize),
            (0x3274, t.paso as usize),
            (0x3443, (t.modificador & 0xffff_ffff) as usize),
            (0x3444, (t.modificador >> 32) as usize),
        ];
        let atributos: Vec<egl::Attrib> = atributos.iter().flat_map(|(a, b)| [*a, *b]).chain([egl::ATTRIB_NONE]).collect();
        // SAFETY: con este tipo de imagen EGL pide que contexto y origen sean nulos.
        let (contexto, origen) = unsafe { (egl::Context::from_ptr(egl::NO_CONTEXT), egl::ClientBuffer::from_ptr(std::ptr::null_mut())) };
        let imagen = self.egl.create_image(self.pantalla, contexto, DMABUF, origen, &atributos).map_err(|e| format!("eglCreateImage: {e}"))?;
        // SAFETY: contexto activo. La textura conserva la memoria aunque se destruya la imagen.
        let (textura, error) = unsafe {
            while gl.get_error() != glow::NO_ERROR {}
            let textura = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(textura));
            asociar(glow::TEXTURE_2D, imagen.as_ptr());
            sin_repetir(gl);
            gl.bind_texture(glow::TEXTURE_2D, None);
            (textura, gl.get_error())
        };
        let _ = self.egl.destroy_image(self.pantalla, imagen);
        if error == glow::NO_ERROR { Ok(textura) } else { Err(format!("textura compartida: error {error:#x} de OpenGL")) }
    }

    pub fn lienzo(&self, superficie: &WlSurface, ancho: u32, alto: u32) -> Result<Lienzo, String> {
        let ventana = WlEglSurface::new(superficie.id(), ancho as i32, alto as i32).map_err(|e| e.to_string())?;
        // SAFETY: `ventana` se guarda junto a la superficie y se suelta después de ella.
        let superficie = unsafe {
            self.egl.create_platform_window_surface(self.pantalla, self.config, ventana.ptr() as *mut c_void, &[egl::ATTRIB_NONE])
        }
        .map_err(|e| format!("eglCreatePlatformWindowSurface: {e}"))?;
        self.activar(superficie)?;
        // El ritmo lo marcan los avisos de cuadro de Wayland, no la espera del controlador.
        let _ = self.egl.swap_interval(self.pantalla, 0);
        // SAFETY: el contexto acaba de quedar activo en este hilo.
        let gl = unsafe {
            glow::Context::from_loader_function(|n| self.egl.get_proc_address(n).map_or(std::ptr::null(), |f| f as *const c_void))
        };
        let pintor = Painter::new(Arc::new(gl), "", None, true).map_err(|e| e.to_string())?;
        Ok(Lienzo { superficie, ventana, pintor, ancho, alto })
    }

    fn activar(&self, superficie: egl::Surface) -> Result<(), String> {
        self.egl
            .make_current(self.pantalla, Some(superficie), Some(superficie), Some(self.contexto))
            .map_err(|e| format!("eglMakeCurrent: {e}"))
    }

    pub fn usar(&self, lienzo: &Lienzo) -> Result<(), String> {
        self.activar(lienzo.superficie)
    }

    pub fn mostrar(&self, lienzo: &Lienzo) -> Result<(), String> {
        self.egl.swap_buffers(self.pantalla, lienzo.superficie).map_err(|e| format!("eglSwapBuffers: {e}"))
    }

    pub fn soltar(&self, mut lienzo: Lienzo) {
        if self.usar(&lienzo).is_ok() {
            lienzo.pintor.destroy();
        }
        let _ = self.egl.make_current(self.pantalla, None, None, None);
        let _ = self.egl.destroy_surface(self.pantalla, lienzo.superficie);
    }
}

impl Lienzo {
    pub fn medir(&mut self, ancho: u32, alto: u32) {
        (self.ancho, self.alto) = (ancho, alto);
        self.ventana.resize(ancho as i32, alto as i32, 0, 0);
    }

    /// Sube una imagen RGBA. El contexto de este lienzo tiene que estar activo.
    pub fn textura(&mut self, anterior: Option<TextureId>, pixeles: &[u8], ancho: u32, alto: u32) -> TextureId {
        let gl = self.pintor.gl().clone();
        // SAFETY: `pixeles` mide ancho x alto x 4, como comprueba la línea siguiente.
        assert_eq!(pixeles.len(), ancho as usize * alto as usize * 4);
        let nueva = unsafe {
            let t = gl.create_texture().expect("glGenTextures");
            gl.bind_texture(glow::TEXTURE_2D, Some(t));
            sin_repetir(&gl);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                ancho as i32,
                alto as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(pixeles)),
            );
            gl.bind_texture(glow::TEXTURE_2D, None);
            t
        };
        match anterior {
            Some(id) => {
                self.pintor.replace_native_texture(id, nueva);
                id
            }
            None => self.pintor.register_native_texture(nueva),
        }
    }
}
