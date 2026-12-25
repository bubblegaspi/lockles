//! Lo mínimo de libpam para comprobar una contraseña.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use crate::idioma::t;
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
const PAM_TEXT_INFO: c_int = 4;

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
                // faillock cuenta que la cuenta está bloqueada, y por cuánto, en dos mensajes informativos: sin
                // ellos una contraseña correcta parecería mala.
                PAM_ERROR_MSG | PAM_TEXT_INFO if !mensaje.texto.is_null() => {
                    let texto = CStr::from_ptr(mensaje.texto).to_string_lossy();
                    let aviso = datos.aviso.get_or_insert_default();
                    if !aviso.is_empty() {
                        aviso.push(' ');
                    }
                    aviso.push_str(texto.trim());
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

pub fn incorrecta() -> &'static str {
    t("Contraseña incorrecta", "Wrong password")
}

/// Bloquea el hilo hasta que PAM responde (unos 2 segundos si la contraseña está mal).
pub fn comprobar(clave: Zeroizing<String>) -> Result<(), String> {
    if cfg!(feature = "pruebas") {
        std::thread::sleep(std::time::Duration::from_millis(700));
        return if clave.as_str() == "prueba" { Ok(()) } else { Err(incorrecta().into()) };
    }
    let servicio = servicio().ok_or_else(|| t("Falta la configuración de PAM", "PAM is not set up"))?;
    let usuario = usuario().ok_or_else(|| t("No se encuentra tu usuario", "Your user was not found"))?;
    let clave = CString::new(clave.as_bytes()).map_err(|_| incorrecta())?;
    let mut datos = Datos { clave: Zeroizing::new(clave), aviso: None };
    let conversacion = Conversacion { funcion: conversar, datos: &raw mut datos as *mut c_void };
    let mut pamh = std::ptr::null_mut();
    // SAFETY: `datos` y `conversacion` viven hasta después de pam_end.
    let estado = unsafe {
        let estado = pam_start(servicio.as_ptr(), usuario.as_ptr(), &conversacion, &mut pamh);
        if estado != PAM_SUCCESS {
            return Err(t("PAM no responde", "PAM is not answering").into());
        }
        let estado = pam_authenticate(pamh, 0);
        pam_end(pamh, estado);
        estado
    };
    match estado {
        PAM_SUCCESS => Ok(()),
        PAM_AUTH_ERR | PAM_USER_UNKNOWN => Err(datos.aviso.unwrap_or_else(|| incorrecta().into())),
        PAM_MAXTRIES => Err(datos.aviso.unwrap_or_else(|| t("Demasiados intentos, espera un poco", "Too many attempts, wait a moment").into())),
        otro => Err(datos.aviso.unwrap_or_else(|| format!("{} (PAM {otro})", t("No se pudo comprobar", "Could not check it")))),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_cuenta_que_la_cuenta_esta_bloqueada() {
        let textos = [(PAM_TEXT_INFO, c"La cuenta está bloqueada."), (PAM_PROMPT_ECHO_OFF, c"Password: "), (PAM_TEXT_INFO, c"(9 minutos)\n")];
        let mensajes = textos.map(|(estilo, t)| Mensaje { estilo, texto: t.as_ptr() });
        let mut punteros: Vec<*const Mensaje> = mensajes.iter().map(|m| &raw const *m).collect();
        let mut datos = Datos { clave: Zeroizing::new(c"x".to_owned()), aviso: None };
        let mut salida = std::ptr::null_mut();
        assert_eq!(conversar(3, punteros.as_mut_ptr(), &mut salida, &raw mut datos as *mut c_void), PAM_SUCCESS);
        // SAFETY: `conversar` devolvió tres respuestas hechas con calloc y strdup.
        unsafe {
            assert!((*salida).texto.is_null() && CStr::from_ptr((*salida.add(1)).texto) == c"x");
            libc::free((*salida.add(1)).texto as *mut c_void);
            libc::free(salida as *mut c_void);
        }
        assert_eq!(datos.aviso.as_deref(), Some("La cuenta está bloqueada. (9 minutos)"));
    }
}
