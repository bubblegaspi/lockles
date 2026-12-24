//! La canción que suena, por medio de playerctl.

use crate::tema::casa;
use smithay_client_toolkit::reexports::calloop::channel::Sender;
use std::io::{BufRead, BufReader};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

pub const LADO_CARATULA: u32 = 192;

#[derive(Clone, Default, PartialEq)]
pub struct Cancion {
    pub titulo: String,
    pub artista: String,
    pub caratula: String,
    pub reproductor: String,
    pub suena: bool,
}

pub enum Novedad {
    Cancion(Option<Cancion>),
    /// Dirección de la carátula y sus píxeles RGBA.
    Caratula(String, Vec<u8>),
}

pub fn escuchar(enviar: Sender<Novedad>) {
    std::thread::spawn(move || {
        let mut orden = Command::new("playerctl");
        orden
            .args(["-F", "metadata", "--format"])
            .arg("{{status}}\u{1f}{{title}}\u{1f}{{artist}}\u{1f}{{mpris:artUrl}}\u{1f}{{playerInstance}}")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // SAFETY: prctl se puede llamar entre fork y exec. Así playerctl muere con esta pantalla.
        unsafe {
            orden.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        let Ok(mut proceso) = orden.spawn() else { return };
        let mut ultima = String::new();
        for linea in BufReader::new(proceso.stdout.take().unwrap()).lines().map_while(Result::ok) {
            let cancion = leer(&linea);
            if let Some(c) = &cancion
                && c.caratula != ultima
            {
                ultima = c.caratula.clone();
                let (direccion, enviar) = (ultima.clone(), enviar.clone());
                std::thread::spawn(move || {
                    if let Some(pixeles) = caratula(&direccion) {
                        let _ = enviar.send(Novedad::Caratula(direccion, pixeles));
                    }
                });
            }
            if enviar.send(Novedad::Cancion(cancion)).is_err() {
                break;
            }
        }
        let _ = proceso.kill();
        let _ = proceso.wait();
    });
}

fn leer(linea: &str) -> Option<Cancion> {
    let p: Vec<&str> = linea.split('\u{1f}').collect();
    let [estado, titulo, artista, caratula, reproductor] = p[..] else { return None };
    (!titulo.trim().is_empty()).then(|| Cancion {
        titulo: titulo.trim().into(),
        artista: artista.trim().into(),
        caratula: caratula.into(),
        reproductor: reproductor.into(),
        suena: estado == "Playing",
    })
}

pub fn mandar(reproductor: &str, orden: &'static str) {
    let reproductor = reproductor.to_owned();
    std::thread::spawn(move || {
        let _ = Command::new("playerctl").args(["-p", &reproductor, orden]).stderr(Stdio::null()).status();
    });
}

/// Las carátulas de la web las descarga la barra; aquí solo se espera a que lleguen, sin usar la red.
fn caratula(direccion: &str) -> Option<Vec<u8>> {
    let ruta = match direccion.strip_prefix("file://") {
        Some(resto) => PathBuf::from(sin_porcentajes(resto)),
        None if direccion.starts_with("http") => {
            let huella = sha1_smol::Sha1::from(direccion).digest().to_string();
            casa().join(".cache/osd-lock").join(format!("art-{}", &huella[..16]))
        }
        None => return None,
    };
    for _ in 0..20 {
        if ruta.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    let imagen = image::ImageReader::open(ruta).ok()?.with_guessed_format().ok()?.decode().ok()?;
    Some(imagen.resize_to_fill(LADO_CARATULA, LADO_CARATULA, image::imageops::FilterType::CatmullRom).into_rgba8().into_raw())
}

fn sin_porcentajes(texto: &str) -> String {
    let b = texto.as_bytes();
    let mut salida = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let codigo = (b[i] == b'%').then(|| texto.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        salida.push(codigo.unwrap_or(b[i]));
        i += if codigo.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&salida).into_owned()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn porcentajes() {
        assert_eq!(sin_porcentajes("/a%20b/%C3%B1.jpg"), "/a b/ñ.jpg");
        assert_eq!(sin_porcentajes("100%"), "100%");
        assert_eq!(sin_porcentajes("%zz"), "%zz");
    }

    #[test]
    fn linea_de_playerctl() {
        let c = leer("Playing\u{1f}Título\u{1f}Alguien\u{1f}\u{1f}mpv").unwrap();
        assert!(c.suena && c.titulo == "Título" && c.reproductor == "mpv");
        assert!(leer("").is_none());
    }
}
