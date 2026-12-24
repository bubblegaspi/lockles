//! candado: pantalla de bloqueo para Wayland.

mod animado;
mod bloqueo;
mod desenfoque;
mod fondo;
mod gl;
mod interfaz;
mod letras;
mod musica;
mod opciones;
mod pam;
mod piezas;
mod sombras;
mod tema;
mod ventana;
mod vigia;

use std::os::fd::AsRawFd;
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

/// El compositor no dejó bloquear: volver a intentarlo no sirve.
pub const SALIDA_SIN_BLOQUEO: i32 = 3;

/// Tras una caída, lo que no hace falta para bloquear se deja fuera.
pub const SIN_VIDEO: &str = "CANDADO_SIN_VIDEO";

const AYUDA: &str = "\
candado                   bloquea la pantalla
candado probar [segundos] bloquea y se abre solo al rato (10 segundos si no se indica)
candado opciones          abre la ventana de opciones, con vista previa
candado preparar          deja listos los fondos, para que ya estén al bloquear
pkill -USR1 candado       abre desde fuera (por ejemplo, desde otra TTY)";

fn main() -> ExitCode {
    // SAFETY: antes de crear hilos. La señal que abre es solo para la pantalla; en lo demás (la ventana de
    // opciones, el vigilante) se ignora, porque `pkill` la manda a todos los que se llaman candado.
    unsafe { libc::signal(libc::SIGUSR1, libc::SIG_IGN) };
    let argumentos: Vec<String> = std::env::args().skip(1).collect();
    let segundos = |defecto: f32| argumentos.get(1).map_or(Some(defecto), |s| s.parse().ok()).filter(|s| (0.1..86400.0).contains(s));
    match argumentos.first().map(String::as_str) {
        None => vigilar(&[]),
        Some("probar") => match segundos(10.0) {
            Some(s) => vigilar(&["--probar".into(), s.to_string()]),
            None => ayuda(),
        },
        Some("opciones") => ventana::abrir(),
        Some("preparar") => preparar(),
        // Lo que ejecuta `vigilar`.
        Some("--pantalla") => pantalla(None),
        Some("--probar") => pantalla(segundos(10.0).map(Duration::from_secs_f32)),
        _ => ayuda(),
    }
}

fn ayuda() -> ExitCode {
    eprintln!("{AYUDA}");
    ExitCode::FAILURE
}

fn pantalla(probar: Option<Duration>) -> ExitCode {
    // SAFETY: llamadas simples, antes de crear hilos. Impide que otro proceso lea la contraseña de la memoria.
    unsafe {
        libc::signal(libc::SIGUSR1, libc::SIG_DFL);
        libc::prctl(libc::PR_SET_DUMPABLE, 0);
        // El cerrojo de `unico` lo guarda esta pantalla, pero no lo que lance (música, tipografías, vídeo): si
        // algo de eso la sobreviviera, el próximo bloqueo creería que ya hay uno.
        libc::close_range(3, libc::c_uint::MAX, libc::CLOSE_RANGE_CLOEXEC as i32);
    }
    // Salir de golpe: no hay nada que guardar y así no se espera a OpenGL ni a los hilos.
    std::process::exit(bloqueo::bloquear(probar))
}

/// Lanza la pantalla y la vuelve a lanzar si se cae. Mientras tanto el compositor deja todo tapado.
fn vigilar(argumentos: &[String]) -> ExitCode {
    let Some(_unico) = unico() else {
        eprintln!("candado: la pantalla ya está bloqueada");
        return ExitCode::SUCCESS;
    };
    let programa = std::env::current_exe().unwrap_or_else(|_| "candado".into());
    let mut caidas = 0;
    loop {
        let inicio = Instant::now();
        let mut orden = Command::new(&programa);
        if argumentos.is_empty() { orden.arg("--pantalla") } else { orden.args(argumentos) };
        if caidas > 0 {
            orden.env(SIN_VIDEO, "1");
        }
        match orden.status().map(|e| e.code()) {
            Ok(Some(0)) => return ExitCode::SUCCESS,
            Ok(Some(SALIDA_SIN_BLOQUEO)) => return ExitCode::from(SALIDA_SIN_BLOQUEO as u8),
            otro => eprintln!("candado: la pantalla se cayó ({otro:?}), se lanza de nuevo sin fondo animado"),
        }
        caidas = if inicio.elapsed() < Duration::from_secs(5) { caidas + 1 } else { 1 };
        if caidas >= 5 {
            eprintln!("candado: se cae siempre, se deja de intentar");
            return ExitCode::FAILURE;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Un cerrojo de archivo que también hereda la pantalla: dura mientras viva cualquiera de los dos.
fn unico() -> Option<std::fs::File> {
    let carpeta = std::env::var_os("XDG_RUNTIME_DIR").unwrap_or_else(|| "/tmp".into());
    let ruta = std::path::Path::new(&carpeta).join("candado.lock");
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
        eprintln!("candado: no se encontraron monitores");
        return ExitCode::FAILURE;
    }
    let (opciones, del_tema) = (opciones::Opciones::leer(), tema::fondos());
    let uno = |nombre: &str, (ancho, alto): (u32, u32)| {
        let Some(ruta) = opciones.fondo(&del_tema, nombre) else {
            println!("{nombre}: sin fondo");
            return true;
        };
        let ajuste = (&opciones).into();
        if fondo::guardado(&ruta, ancho, alto, ajuste).is_some() {
            println!("{nombre}: ya estaba listo, {}", ruta.display());
            return true;
        }
        match fondo::preparar(&ruta, ancho, alto, ajuste) {
            Ok(_) => println!("{nombre}: listo, {}", ruta.display()),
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
