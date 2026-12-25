//! La misma pantalla, pero para iniciar una sesión en vez de abrir la que ya hay. La usa `loggles`.

use std::process::{Command, Stdio};
use std::sync::Arc;
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Energia {
    Suspender,
    Reiniciar,
    Apagar,
}

/// Usuario, sesión y contraseña. Espera la respuesta: se llama desde otro hilo.
pub type Entrar = Arc<dyn Fn(usize, usize, Zeroizing<String>) -> Result<(), String> + Send + Sync>;

pub struct Acceso {
    /// Los nombres que se ven, y cuál está elegido.
    pub usuarios: Vec<String>,
    pub usuario: usize,
    pub sesiones: Vec<String>,
    pub sesion: usize,
    pub entrar: Entrar,
    /// Al elegir otro usuario, la sesión que usó la última vez.
    pub ultima: Box<dyn Fn(usize) -> usize>,
    /// Al elegir otro usuario, antes de leer de nuevo el tema: para pasar a los suyos con `tema::mudar`.
    pub al_elegir: Box<dyn Fn(usize)>,
    pub energia: fn(Energia),
    /// Ya se entró y la pantalla terminó de irse. Queda el fondo a la vista hasta que se cierre el compositor:
    /// sin una sesión detrás, desbloquear dejaría un escritorio vacío.
    /// Sin esto se desbloquea, como lockles: para verla desde una sesión abierta.
    pub salir: Option<Box<dyn Fn()>>,
}

pub fn energia(que: Energia) {
    let orden = match que {
        Energia::Suspender => "suspend",
        Energia::Reiniciar => "reboot",
        Energia::Apagar => "poweroff",
    };
    match Command::new("systemctl").arg(orden).stdin(Stdio::null()).spawn() {
        // Que no quede sin recoger.
        Ok(mut p) => drop(std::thread::spawn(move || p.wait())),
        Err(e) => eprintln!("lockles: systemctl {orden}: {e}"),
    }
}
