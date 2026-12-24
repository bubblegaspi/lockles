//! Lo mínimo de libpam para comprobar una contraseña.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use zeroize::Zeroizing;

#[repr(C)]
struct Mensaje {
    estilo: c_int,
    texto: *const c_char,
}

#[repr(C)]
struct Respuesta {
    texto: *mut c_char,
    codigo: c_int,
}

#[repr(C)]
struct Conversacion {
    funcion: extern "C" fn(c_int, *mut *const Mensaje, *mut *mut Respuesta, *mut c_void) -> c_int,
    datos: *mut c_void,
}

#[link(name = "pam")]
unsafe extern "C" {
    fn pam_start(servicio: *const c_char, usuario: *const c_char, conv: *const Conversacion, pamh: *mut *mut c_void) -> c_int;
    fn pam_authenticate(pamh: *mut c_void, opciones: c_int) -> c_int;
    fn pam_end(pamh: *mut c_void, estado: c_int) -> c_int;
}

const PAM_SUCCESS: c_int = 0;
const PAM_BUF_ERR: c_int = 5;
const PAM_AUTH_ERR: c_int = 7;
const PAM_USER_UNKNOWN: c_int = 10;
const PAM_MAXTRIES: c_int = 11;
const PAM_CONV_ERR: c_int = 19;
const PAM_PROMPT_ECHO_OFF: c_int = 1;
const PAM_PROMPT_ECHO_ON: c_int = 2;
const PAM_ERROR_MSG: c_int = 3;

struct Datos {
    clave: Zeroizing<CString>,
    aviso: Option<String>,
}

extern "C" fn conversar(n: c_int, mensajes: *mut *const Mensaje, salida: *mut *mut Respuesta, datos: *mut c_void) -> c_int {
    if n <= 0 || mensajes.is_null() || salida.is_null() || datos.is_null() {
        return PAM_CONV_ERR;
    }
    // SAFETY: PAM entrega `n` punteros válidos, y libera con free() lo que se le devuelve.
    unsafe {
        let datos = &mut *(datos as *mut Datos);
        let respuestas = libc::calloc(n as usize, size_of::<Respuesta>()) as *mut Respuesta;
        if respuestas.is_null() {
            return PAM_BUF_ERR;
        }
        for i in 0..n as usize {
            let mensaje = &**mensajes.add(i);
            match mensaje.estilo {
                PAM_PROMPT_ECHO_OFF | PAM_PROMPT_ECHO_ON => (*respuestas.add(i)).texto = libc::strdup(datos.clave.as_ptr()),
                PAM_ERROR_MSG if !mensaje.texto.is_null() => {
                    datos.aviso = Some(CStr::from_ptr(mensaje.texto).to_string_lossy().into_owned());
                }
                _ => {}
            }
        }
        *salida = respuestas;
    }
    PAM_SUCCESS
}

/// El servicio propio si está instalado; si no, uno que exista. Con uno que no exista, PAM
/// usaría "other", que lo niega todo, y no habría forma de desbloquear.
fn servicio() -> Option<&'static CStr> {
    [c"lockles", c"hyprlock", c"system-auth", c"login"]
        .into_iter()
        .find(|s| Path::new("/etc/pam.d").join(s.to_str().unwrap_or_default()).exists())
}

fn usuario() -> Option<CString> {
    // SAFETY: getpwuid devuelve nulo o una entrada válida hasta la próxima llamada; se copia enseguida.
    unsafe {
        let entrada = libc::getpwuid(libc::getuid());
        (!entrada.is_null()).then(|| CStr::from_ptr((*entrada).pw_name).to_owned())
    }
}

/// Bloquea el hilo hasta que PAM responde (unos 2 segundos si la contraseña está mal).
pub fn comprobar(clave: Zeroizing<String>) -> Result<(), String> {
    if cfg!(feature = "pruebas") {
        std::thread::sleep(std::time::Duration::from_millis(700));
        return if clave.as_str() == "prueba" { Ok(()) } else { Err("Contraseña incorrecta".into()) };
    }
    let servicio = servicio().ok_or("Falta la configuración de PAM")?;
    let usuario = usuario().ok_or("No se encuentra tu usuario")?;
    let clave = CString::new(clave.as_bytes()).map_err(|_| "Contraseña incorrecta")?;
    let mut datos = Datos { clave: Zeroizing::new(clave), aviso: None };
    let conversacion = Conversacion { funcion: conversar, datos: &raw mut datos as *mut c_void };
    let mut pamh = std::ptr::null_mut();
    // SAFETY: `datos` y `conversacion` viven hasta después de pam_end.
    let estado = unsafe {
        let estado = pam_start(servicio.as_ptr(), usuario.as_ptr(), &conversacion, &mut pamh);
        if estado != PAM_SUCCESS {
            return Err("PAM no responde".into());
        }
        let estado = pam_authenticate(pamh, 0);
        pam_end(pamh, estado);
        estado
    };
    match estado {
        PAM_SUCCESS => Ok(()),
        PAM_AUTH_ERR | PAM_USER_UNKNOWN => Err(datos.aviso.unwrap_or_else(|| "Contraseña incorrecta".into())),
        PAM_MAXTRIES => Err("Demasiados intentos, espera un poco".into()),
        otro => Err(datos.aviso.unwrap_or_else(|| format!("No se pudo comprobar (PAM {otro})"))),
    }
}
