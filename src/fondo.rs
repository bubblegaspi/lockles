//! Fondos ya preparados: recortados al monitor, oscurecidos y con su versión desenfocada.
//! Se guardan sin comprimir para que bloquear no dependa de cuánto tarde en abrirse la imagen.

use crate::desenfoque::{self, Lineal};
use crate::opciones::{Desenfocar, Opciones};
use crate::tema;
use image::{RgbaImage, imageops};
use rayon::prelude::*;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Cambiarla invalida lo guardado (al tocar el oscurecido, el desenfoque o el formato).
const VERSION: u32 = 4;
const GUARDADOS: usize = 8;

/// Las opciones que cambian la imagen guardada.
#[derive(Clone, Copy, PartialEq)]
pub struct Ajuste {
    pub desenfocar: Desenfocar,
    pub desenfoque: u32,
    pub brillo: u32,
}

impl From<&Opciones> for Ajuste {
    fn from(o: &Opciones) -> Self {
        Self { desenfocar: o.desenfocar, desenfoque: o.desenfoque, brillo: o.brillo }
    }
}

/// `nitido` es lo que se ve en reposo (también desenfocado, si se pide siempre) y `borroso`, al escribir.
pub struct Fondo {
    pub ancho: u32,
    pub alto: u32,
    pub nitido: Vec<u8>,
    /// Vacío hasta `completar` si viene del disco: para bloquear no hace falta.
    pub borroso: Vec<u8>,
    resto: Option<std::fs::File>,
}

impl Fondo {
    pub fn completar(&mut self) {
        if let Some(mut f) = self.resto.take() {
            self.borroso = vec![0; self.nitido.len()];
            if f.read_exact(&mut self.borroso).is_err() {
                self.borroso.clone_from(&self.nitido);
            }
        }
    }
}

fn carpeta() -> PathBuf {
    tema::casa().join(".cache/lockles")
}

fn archivo(ruta: &Path, ancho: u32, alto: u32, a: Ajuste) -> Option<PathBuf> {
    let datos = std::fs::metadata(ruta).ok()?;
    let fecha = datos.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos();
    let clave = format!("{VERSION}|{}|{fecha}|{}|{:?}|{}|{}", ruta.display(), datos.len(), a.desenfocar, a.desenfoque, a.brillo);
    let huella = sha1_smol::Sha1::from(clave).digest().to_string();
    Some(carpeta().join(format!("{}-{ancho}x{alto}.fondo", &huella[..16])))
}

/// El fondo guardado, si está. Son pocos milisegundos.
pub fn guardado(ruta: &Path, ancho: u32, alto: u32, ajuste: Ajuste) -> Option<Fondo> {
    let mut f = std::fs::File::open(archivo(ruta, ancho, alto, ajuste)?).ok()?;
    let largo = ancho as usize * alto as usize * 4;
    if f.metadata().ok()?.len() != largo as u64 * 2 {
        return None;
    }
    let mut nitido = vec![0; largo];
    f.read_exact(&mut nitido).ok()?;
    Some(Fondo { ancho, alto, nitido, borroso: Vec::new(), resto: Some(f) })
}

/// Abre la imagen original, la prepara y la deja guardada.
pub fn preparar(ruta: &Path, ancho: u32, alto: u32, ajuste: Ajuste) -> Result<Fondo, String> {
    let destino = archivo(ruta, ancho, alto, ajuste).ok_or_else(|| format!("no se puede leer {}", ruta.display()))?;
    let fondo = acabar(&abrir(ruta, ancho, alto)?, ajuste);
    if let Err(e) = guardar(&destino, &fondo) {
        eprintln!("lockles: {}: {e}", crate::idioma::t("no se pudo guardar el fondo", "could not save the wallpaper"));
    }
    Ok(fondo)
}

/// La imagen recortada a la medida, sin más cambios. De un vídeo, un cuadro.
pub fn abrir(ruta: &Path, ancho: u32, alto: u32) -> Result<RgbaImage, String> {
    if tema::es_video(ruta) {
        return cuadro(ruta, ancho, alto);
    }
    let original = image::ImageReader::open(ruta)
        .and_then(|l| l.with_guessed_format())
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|e| format!("{}: {e}", ruta.display()))?;
    Ok(original.resize_to_fill(ancho, alto, imageops::FilterType::CatmullRom).into_rgba8())
}

fn cuadro(ruta: &Path, ancho: u32, alto: u32) -> Result<RgbaImage, String> {
    // Un vídeo más corto que eso no da nada: entonces, el primero.
    for desde in [crate::animado::DESDE, 0.0] {
        let salida = std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-loglevel", "error", "-ss", &desde.to_string(), "-i"])
            .arg(ruta)
            .args(["-frames:v", "1", "-f", "image2pipe", "-c:v", "png", "-"])
            .output()
            .map_err(|e| format!("ffmpeg: {e}"))?;
        if let Ok(i) = image::load_from_memory(&salida.stdout) {
            return Ok(i.resize_to_fill(ancho, alto, imageops::FilterType::CatmullRom).into_rgba8());
        }
    }
    Err(format!("{}: no se pudo leer el vídeo", ruta.display()))
}

/// Desenfoque y brillo. La parte de abajo queda más oscura para que se lean la hora y la música.
pub fn acabar(imagen: &RgbaImage, a: Ajuste) -> Fondo {
    let (ancho, alto) = imagen.dimensions();
    let (reposo, escribiendo) = brillos(a);
    let curva = |(arriba, pierde): (f32, f32)| move |y: f32| arriba - pierde * suave((y - 0.5) / 0.5);
    let (reposo, escribiendo) = (curva(reposo), curva(escribiendo));
    let nublado = (a.desenfocar != Desenfocar::Nunca).then(|| desenfoque::desenfocar(imagen, sigma(a.desenfoque, alto.min(ancho))));
    let nitido = match &nublado {
        Some(n) if a.desenfocar == Desenfocar::Siempre => de_lineal(n, reposo),
        _ => oscurecer(imagen, reposo),
    };
    let borroso = nublado.map_or_else(|| nitido.clone(), |n| de_lineal(&n, escribiendo));
    Fondo { ancho, alto, nitido, borroso, resto: None }
}

/// El brillo de arriba y cuánto se pierde hacia abajo, en reposo y al escribir.
pub fn brillos(a: Ajuste) -> ((f32, f32), (f32, f32)) {
    let b = a.brillo as f32 / 100.0;
    ((b, b * 0.57), (b * 0.68, b * 0.23))
}

/// Curva en vez de recta: los valores bajos dan control fino y el máximo borra casi todo.
pub fn sigma(desenfoque: u32, lado: u32) -> f32 {
    80.0 * (desenfoque as f32 / 100.0).powf(1.7) * lado as f32 / 1080.0
}

fn suave(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Aplica a cada píxel (valores de 0 a 255) el brillo de su altura.
fn pintar(ancho: usize, alto: usize, brillo: impl Fn(f32) -> f32 + Sync, color: impl Fn(usize, usize) -> [f32; 3] + Sync) -> Vec<u8> {
    let mut salida = vec![255; ancho * alto * 4];
    salida.par_chunks_mut(ancho * 4).enumerate().for_each(|(y, fila)| {
        let b = brillo(y as f32 / alto as f32);
        for (x, p) in fila.chunks_exact_mut(4).enumerate() {
            let c = color(x, y);
            for i in 0..3 {
                p[i] = (c[i] * b + desenfoque::ruido(x, y, i) * 0.5 + 0.5) as u8;
            }
        }
    });
    salida
}

fn oscurecer(imagen: &RgbaImage, brillo: impl Fn(f32) -> f32 + Sync) -> Vec<u8> {
    pintar(imagen.width() as usize, imagen.height() as usize, brillo, |x, y| {
        let p = imagen.get_pixel(x as u32, y as u32).0;
        [p[0] as f32, p[1] as f32, p[2] as f32]
    })
}

fn de_lineal(l: &Lineal, brillo: impl Fn(f32) -> f32 + Sync) -> Vec<u8> {
    pintar(l.ancho, l.alto, brillo, |x, y| {
        let p = l.puntos[y * l.ancho + x];
        [0, 1, 2].map(|i| desenfoque::a_srgb(p[i]) * 255.0)
    })
}

fn guardar(destino: &Path, fondo: &Fondo) -> std::io::Result<()> {
    std::fs::create_dir_all(carpeta())?;
    // Dos monitores pueden preparar la misma imagen a la vez.
    static CUENTA: AtomicU32 = AtomicU32::new(0);
    let temporal = destino.with_extension(format!("tmp{}-{}", std::process::id(), CUENTA.fetch_add(1, Ordering::Relaxed)));
    let mut f = std::fs::File::create(&temporal)?;
    f.write_all(&fondo.nitido)?;
    f.write_all(&fondo.borroso)?;
    drop(f);
    std::fs::rename(&temporal, destino)?;
    limpiar();
    Ok(())
}

/// Solo quedan los últimos fondos preparados.
fn limpiar() {
    let Ok(lista) = std::fs::read_dir(carpeta()) else { return };
    let mut archivos: Vec<(SystemTime, PathBuf)> = lista
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "fondo"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    archivos.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (_, ruta) in archivos.into_iter().skip(GUARDADOS) {
        let _ = std::fs::remove_file(ruta);
    }
}
