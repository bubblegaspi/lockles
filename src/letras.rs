//! Tipografías elegidas por su nombre. Sin elegir ninguna se usa Inter, que va dentro del programa.

use egui::FontData;
use std::process::Command;
use std::sync::Arc;

#[derive(Clone, Default)]
pub struct Letras {
    pub reloj: Option<Arc<FontData>>,
    pub texto: Option<Arc<FontData>>,
    pub fuerte: Option<Arc<FontData>>,
}

impl Letras {
    /// Busca y abre los archivos. Un nombre que ya no está instalado se ignora.
    pub fn buscar(reloj: &str, texto: &str) -> Self {
        std::thread::scope(|s| {
            let una = |familia: &str, grosor: &'static str| {
                let familia = familia.to_owned();
                (!familia.is_empty()).then(|| s.spawn(move || abrir(&familia, grosor)))
            };
            let (reloj, normal, fuerte) = (una(reloj, "semibold"), una(texto, "regular"), una(texto, "semibold"));
            let fin = |h: Option<std::thread::ScopedJoinHandle<Option<Arc<FontData>>>>| h.and_then(|h| h.join().ok().flatten());
            Self { reloj: fin(reloj), texto: fin(normal), fuerte: fin(fuerte) }
        })
    }
}

fn abrir(familia: &str, grosor: &str) -> Option<Arc<FontData>> {
    // En un patrón de fontconfig estos signos separan cosas.
    let limpia: String = familia.chars().flat_map(|c| if "\\-:,".contains(c) { vec!['\\', c] } else { vec![c] }).collect();
    let r = Command::new("fc-match").env("HOME", crate::tema::casa()).args(["-f", "%{family}\n%{file}\n%{index}", &format!("{limpia}:{grosor}")]).output().ok()?;
    let r = String::from_utf8_lossy(&r.stdout).into_owned();
    let mut lineas = r.lines();
    let (hallada, ruta, indice) = (lineas.next()?, lineas.next()?, lineas.next().unwrap_or("0"));
    // Si no está, fontconfig da otra cualquiera.
    if !hallada.split(',').any(|f| f.trim().eq_ignore_ascii_case(familia)) {
        return None;
    }
    let mut f = FontData::from_owned(std::fs::read(ruta).ok()?);
    f.index = indice.trim().parse::<u32>().unwrap_or(0) & 0xffff;
    Some(Arc::new(f))
}

/// Las que tienen letras del español, por su nombre principal.
pub fn instaladas() -> Vec<String> {
    let Ok(r) = Command::new("fc-list").args([":lang=es", "family"]).output() else { return Vec::new() };
    let mut lista: Vec<String> = String::from_utf8_lossy(&r.stdout)
        .lines()
        .filter_map(|l| l.split(',').next())
        .map(|f| f.trim().replace('\\', ""))
        .filter(|f| !f.is_empty())
        .collect();
    lista.sort_by_key(|f| f.to_lowercase());
    lista.dedup();
    lista
}
