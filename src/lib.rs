//! Lo que comparten la pantalla de bloqueo (`lockles`) y la de inicio de sesión (`loggles`).

pub mod acceso;
mod animado;
pub mod bloqueo;
mod desenfoque;
pub mod fondo;
mod gl;
pub mod idioma;
pub mod interfaz;
mod letras;
mod musica;
pub mod opciones;
mod pam;
mod paralaje;
pub mod piezas;
mod sombras;
pub mod tema;
pub mod ventana;
mod vigia;

use idioma::t;
use std::os::fd::AsRawFd;
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

/// El compositor no dejó bloquear: volver a intentarlo no sirve.
pub const SALIDA_SIN_BLOQUEO: i32 = 3;

/// Cambia cuando cambia algo de lo que se ve en la pantalla (ver `build.rs`).
pub const HUELLA: &str = env!("LOCKLES_HUELLA");

/// Tras una caída, lo que no hace falta para bloquear se deja fuera.
pub const SIN_VIDEO: &str = "LOCKLES_SIN_VIDEO";

/// Lo primero que hace el proceso que recibe la contraseña, antes de crear hilos.
pub fn proteger() {
    // SAFETY: llamadas simples. Impide que otro proceso lea la contraseña de la memoria.
    unsafe {
        libc::prctl(libc::PR_SET_DUMPABLE, 0);
        // PAM da sus mensajes en el idioma que diga esto.
        libc::setlocale(libc::LC_CTYPE, c"".as_ptr());
        libc::setlocale(libc::LC_MESSAGES, c"".as_ptr());
        // El cerrojo de `unico` lo guarda esta pantalla, pero no lo que lance (música, tipografías, vídeo): si
        // algo de eso la sobreviviera, el próximo bloqueo creería que ya hay uno.
        libc::close_range(3, libc::c_uint::MAX, libc::CLOSE_RANGE_CLOEXEC as i32);
    }
}

/// Lanza la pantalla (este mismo programa con `argumentos`) y la vuelve a lanzar si se cae. Mientras tanto el compositor deja todo tapado.
pub fn vigilar(argumentos: &[String]) -> ExitCode {
    let Some(_unico) = unico() else {
        eprintln!("lockles: {}", t("la pantalla ya está bloqueada", "the screen is already locked"));
        return ExitCode::SUCCESS;
    };
    let programa = std::env::current_exe().unwrap_or_else(|_| "lockles".into());
    let mut caidas = 0;
    loop {
        let inicio = Instant::now();
        let mut orden = Command::new(&programa);
        orden.args(argumentos);
        if caidas > 0 {
            orden.env(SIN_VIDEO, "1");
        }
        match orden.status().map(|e| e.code()) {
            Ok(Some(0)) => return ExitCode::SUCCESS,
            Ok(Some(SALIDA_SIN_BLOQUEO)) => return ExitCode::from(SALIDA_SIN_BLOQUEO as u8),
            otro => eprintln!(
                "lockles: {} ({otro:?})",
                t("la pantalla se cayó, se lanza de nuevo sin fondo animado", "the lock screen crashed, starting it again without video")
            ),
        }
        caidas = if inicio.elapsed() < Duration::from_secs(5) { caidas + 1 } else { 1 };
        if caidas >= 5 {
            eprintln!("lockles: {}", t("se cae siempre, se deja de intentar", "it keeps crashing, giving up"));
            return ExitCode::FAILURE;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Un cerrojo de archivo que también hereda la pantalla: dura mientras viva cualquiera de los dos.
fn unico() -> Option<std::fs::File> {
    let carpeta = std::env::var_os("XDG_RUNTIME_DIR").unwrap_or_else(|| "/tmp".into());
    let ruta = std::path::Path::new(&carpeta).join("lockles.lock");
    let archivo = std::fs::File::options().create(true).truncate(false).write(true).open(ruta).ok()?;
    // SAFETY: el descriptor es de `archivo`, que sigue abierto.
    unsafe {
        if libc::flock(archivo.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) != 0 {
            return None;
        }
        libc::fcntl(archivo.as_raw_fd(), libc::F_SETFD, 0);
    }
    Some(archivo)
}

/// Prepara los fondos con la medida que tiene ahora cada monitor.
pub fn preparar() -> ExitCode {
    let medidas = bloqueo::medidas();
    if medidas.is_empty() {
        eprintln!("lockles: {}", t("no se encontraron monitores", "no monitors found"));
        return ExitCode::FAILURE;
    }
    let (opciones, del_tema) = (opciones::Opciones::leer(), tema::fondos());
    let uno = |nombre: &str, (ancho, alto): (u32, u32)| {
        let Some(ruta) = opciones.fondo(&del_tema, nombre) else {
            println!("{nombre}: {}", t("sin fondo", "no wallpaper"));
            return true;
        };
        let ajuste = (&opciones).into();
        let (ancho, alto) = opciones.medida_del_fondo((ancho, alto));
        if fondo::guardado(&ruta, ancho, alto, ajuste).is_some() {
            println!("{nombre}: {}, {}", t("ya estaba listo", "already prepared"), ruta.display());
            return true;
        }
        match fondo::preparar(&ruta, ancho, alto, ajuste) {
            Ok(_) => println!("{nombre}: {}, {}", t("listo", "ready"), ruta.display()),
            Err(e) => {
                eprintln!("{nombre}: {e}");
                return false;
            }
        }
        true
    };
    let bien = std::thread::scope(|s| {
        let trabajos: Vec<_> = medidas.iter().map(|(nombre, medida)| s.spawn(|| uno(nombre, *medida))).collect();
        trabajos.into_iter().all(|t| t.join().unwrap_or(false))
    });
    if bien { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
