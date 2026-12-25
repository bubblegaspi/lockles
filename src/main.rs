//! lockles: pantalla de bloqueo para Wayland.

use lockles::idioma::t;
use lockles::{bloqueo, preparar, proteger, ventana, vigilar};
use std::process::ExitCode;
use std::time::Duration;

fn texto_de_ayuda() -> &'static str {
    t(
        "\
lockles                   bloquea la pantalla
lockles idle              lo mismo, para cuando se bloquea sola: durante los segundos de gracia de las opciones
                          se abre con solo mover el ratón
lockles test [segundos]   bloquea y se abre solo al rato (10 segundos si no se indica)
lockles settings          abre la ventana de opciones, con vista previa
lockles prepare           deja listos los fondos, para que ya estén al bloquear
pkill -USR1 lockles       abre desde fuera (por ejemplo, desde otra TTY)",
        "\
lockles                   locks the screen
lockles idle              the same, for when it locks by itself: during the grace seconds set in the settings,
                          moving the mouse is enough to unlock
lockles test [seconds]    locks and unlocks by itself after a while (10 seconds by default)
lockles settings          opens the settings window, with a live preview
lockles prepare           gets the wallpapers ready, so that locking shows them at once
pkill -USR1 lockles       unlocks from outside (from another TTY, for example)",
    )
}

fn main() -> ExitCode {
    // SAFETY: antes de crear hilos. La señal que abre es solo para la pantalla; en lo demás (la ventana de
    // opciones, el vigilante) se ignora, porque `pkill` la manda a todos los que se llaman lockles.
    unsafe { libc::signal(libc::SIGUSR1, libc::SIG_IGN) };
    let argumentos: Vec<String> = std::env::args().skip(1).collect();
    let segundos = |defecto: f32| argumentos.get(1).map_or(Some(defecto), |s| s.parse().ok()).filter(|s| (0.1..86400.0).contains(s));
    match argumentos.first().map(String::as_str) {
        None => vigilar(&["--screen".into()]),
        Some("idle") => vigilar(&["--screen".into(), "idle".into()]),
        Some("test") => match segundos(10.0) {
            Some(s) => vigilar(&["--test".into(), s.to_string()]),
            None => ayuda(),
        },
        Some("settings") => ventana::abrir(),
        Some("prepare") => preparar(),
        // Lo que ejecuta `vigilar`.
        Some("--screen") => pantalla(None, argumentos.get(1).is_some_and(|a| a == "idle")),
        Some("--test") => pantalla(segundos(10.0).map(Duration::from_secs_f32), false),
        // Para que loggles compare la suya.
        Some("--build") => {
            println!("{}", lockles::HUELLA);
            ExitCode::SUCCESS
        }
        Some("help" | "--help" | "-h") => {
            println!("{}", texto_de_ayuda());
            ExitCode::SUCCESS
        }
        _ => ayuda(),
    }
}

fn ayuda() -> ExitCode {
    eprintln!("{}", texto_de_ayuda());
    ExitCode::FAILURE
}

fn pantalla(probar: Option<Duration>, sola: bool) -> ExitCode {
    // SAFETY: antes de crear hilos.
    unsafe { libc::signal(libc::SIGUSR1, libc::SIG_DFL) };
    proteger();
    // Salir de golpe: no hay nada que guardar y así no se espera a OpenGL ni a los hilos.
    std::process::exit(bloqueo::bloquear(probar, sola, None))
}
