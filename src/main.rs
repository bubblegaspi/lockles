//! lockles: pantalla de bloqueo para Wayland.

use lockles::{bloqueo, preparar, proteger, ventana, vigilar};
use std::process::ExitCode;
use std::time::Duration;

const AYUDA: &str = "\
lockles                   bloquea la pantalla
lockles probar [segundos] bloquea y se abre solo al rato (10 segundos si no se indica)
lockles opciones          abre la ventana de opciones, con vista previa
lockles preparar          deja listos los fondos, para que ya estén al bloquear
pkill -USR1 lockles       abre desde fuera (por ejemplo, desde otra TTY)";

fn main() -> ExitCode {
    // SAFETY: antes de crear hilos. La señal que abre es solo para la pantalla; en lo demás (la ventana de
    // opciones, el vigilante) se ignora, porque `pkill` la manda a todos los que se llaman lockles.
    unsafe { libc::signal(libc::SIGUSR1, libc::SIG_IGN) };
    let argumentos: Vec<String> = std::env::args().skip(1).collect();
    let segundos = |defecto: f32| argumentos.get(1).map_or(Some(defecto), |s| s.parse().ok()).filter(|s| (0.1..86400.0).contains(s));
    match argumentos.first().map(String::as_str) {
        None => vigilar(&["--pantalla".into()]),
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
    // SAFETY: antes de crear hilos.
    unsafe { libc::signal(libc::SIGUSR1, libc::SIG_DFL) };
    proteger();
    // Salir de golpe: no hay nada que guardar y así no se espera a OpenGL ni a los hilos.
    std::process::exit(bloqueo::bloquear(probar, None))
}
