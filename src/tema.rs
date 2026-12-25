//! Lo que ya existe en el escritorio: colores del tema, fondos de bloqueo, clima y avisos.

use egui::Color32;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

static OTRA: RwLock<Option<PathBuf>> = RwLock::new(None);

/// De quién son el tema, los fondos y las opciones.
pub fn casa() -> PathBuf {
    let otra = OTRA.read().unwrap_or_else(|e| e.into_inner()).clone();
    otra.unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()))
}

/// Desde ahora, los de otra casa: al iniciar sesión, los de la persona elegida.
pub fn mudar(casa: PathBuf) {
    *OTRA.write().unwrap_or_else(|e| e.into_inner()) = Some(casa);
}

#[derive(Clone, Copy, PartialEq)]
pub struct Colores {
    pub panel: Color32,
    pub texto: Color32,
    pub tenue: Color32,
    pub acento: Color32,
    pub sobre_acento: Color32,
    pub error: Color32,
    /// Texto que va directamente sobre el fondo de pantalla.
    pub sobre_fondo: Color32,
}

impl Colores {
    /// Los que escribe `bin/theme` para la pantalla de bloqueo.
    pub fn leer() -> Self {
        let texto = std::fs::read_to_string(casa().join(".cache/osd-theme/hyprlock-colors.conf")).unwrap_or_default();
        let mapa: HashMap<&str, Color32> = texto
            .lines()
            .filter_map(|l| {
                let (nombre, valor) = l.strip_prefix('$')?.split_once('=')?;
                let hex = valor.trim().strip_prefix("rgba(")?.strip_suffix(')')?;
                let n = u32::from_str_radix(hex.get(..6)?, 16).ok()?;
                Some((nombre.trim(), Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)))
            })
            .collect();
        let c = |nombre: &str, defecto: u32| {
            mapa.get(nombre).copied().unwrap_or(Color32::from_rgb((defecto >> 16) as u8, (defecto >> 8) as u8, defecto as u8))
        };
        Self {
            panel: c("panel", 0x181a20),
            texto: c("fg", 0xeef1f9),
            tenue: c("dim", 0xa2aac3),
            acento: c("accent", 0xdfe5f0),
            sobre_acento: c("accentText", 0x040c1b),
            error: c("error", 0xff6b6b),
            sobre_fondo: c("wallText", 0xeef1f9),
        }
    }
}

/// Fondos de cada monitor, por su nombre sin guiones.
pub type Fondos = Vec<(String, PathBuf)>;

pub fn es_video(ruta: &Path) -> bool {
    let e = ruta.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    ["mp4", "mkv", "webm", "mov", "avi", "m4v", "gif"].contains(&e.as_str())
}

fn paredes() -> String {
    std::fs::read_to_string(casa().join(".config/hypr/hyprlock-wallpapers.conf")).unwrap_or_default()
}

/// La imagen de bloqueo de cada monitor, el mismo archivo que cambia `bin/lock wallpaper`.
pub fn fondos() -> Fondos {
    let propios = leer_fondos(&paredes(), "$wall_");
    if propios.is_empty() { de_papples() } else { propios }
}

/// Sin fondos de bloqueo, los del escritorio, si los pone papples.
fn de_papples() -> Fondos {
    use std::io::{Read, Write};
    let preguntar = || {
        let enchufe = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join("papples.sock");
        let mut s = std::os::unix::net::UnixStream::connect(enchufe).ok()?;
        s.set_read_timeout(Some(std::time::Duration::from_millis(150))).ok()?;
        s.write_all(br#"{"order":"status"}"#).ok()?;
        s.shutdown(std::net::Shutdown::Write).ok()?;
        let mut texto = String::new();
        s.read_to_string(&mut texto).ok()?;
        serde_json::from_str::<serde_json::Value>(&texto).ok()
    };
    let v = preguntar().unwrap_or_default();
    let uno = |(m, x): (&String, &serde_json::Value)| Some((m.replace('-', ""), PathBuf::from(x["path"].as_str()?)));
    v["monitors"].as_object().map(|m| m.iter().filter_map(uno).collect()).unwrap_or_default()
}

/// El vídeo del que se sacó esa imagen, en los monitores donde lo hay.
pub fn videos() -> Fondos {
    let texto = paredes();
    if leer_fondos(&texto, "$wall_").is_empty() { de_papples() } else { leer_fondos(&texto, "$video_") }
}

fn leer_fondos(texto: &str, cual: &str) -> Fondos {
    texto
        .lines()
        .filter_map(|l| {
            let (nombre, ruta) = l.strip_prefix(cual)?.split_once('=')?;
            let ruta = ruta.trim().replace("##", "#");
            let ruta = match ruta.strip_prefix("~/") {
                Some(resto) => casa().join(resto),
                None => PathBuf::from(ruta),
            };
            Some((nombre.trim().to_owned(), ruta))
        })
        .collect()
}

/// Un monitor sin fondo propio usa el primero.
pub fn fondo_de(fondos: &[(String, PathBuf)], monitor: &str) -> Option<PathBuf> {
    pared_de(fondos, monitor).map(|(_, r)| r.clone())
}

fn pared_de<'a>(fondos: &'a [(String, PathBuf)], monitor: &str) -> Option<&'a (String, PathBuf)> {
    let clave = monitor.replace('-', "");
    fondos.iter().find(|(n, _)| *n == clave).or(fondos.first())
}

/// El vídeo que va con la imagen de `fondo_de`.
pub fn video_de(fondos: &[(String, PathBuf)], videos: &[(String, PathBuf)], monitor: &str) -> Option<PathBuf> {
    let (pared, _) = pared_de(fondos, monitor)?;
    videos.iter().find(|(n, _)| n == pared).map(|(_, r)| r.clone())
}

#[derive(Clone, Default, PartialEq)]
pub struct Clima {
    pub icono: String,
    pub texto: String,
}

/// `~/.cache/osd-lock/tiempo`, que la barra mantiene al día (con marcas de Pango).
pub fn clima() -> Option<Clima> {
    let texto = std::fs::read_to_string(casa().join(".cache/osd-lock/tiempo")).ok()?;
    leer_clima(&texto)
}

fn leer_clima(texto: &str) -> Option<Clima> {
    let mut plano = String::new();
    let mut dentro = false;
    for c in texto.chars() {
        match c {
            '<' => dentro = true,
            '>' => dentro = false,
            c if !dentro => plano.push(c),
            _ => {}
        }
    }
    let plano = plano.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&");
    let mut partes = plano.split_whitespace();
    let icono = partes.next()?.to_owned();
    let texto = partes.collect::<Vec<_>>().join(" ");
    (!texto.is_empty()).then_some(Clima { icono, texto })
}

/// Los avisos sin leer, y cuántos son de cada programa.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Avisos {
    pub total: u64,
    pub de: Vec<(String, u64)>,
}

/// Los que la barra publica en `~/.cache/osd-lock/estado.json`, si lo hace.
pub fn avisos() -> Avisos {
    leer_avisos(&std::fs::read_to_string(casa().join(".cache/osd-lock/estado.json")).unwrap_or_default())
}

fn leer_avisos(texto: &str) -> Avisos {
    let v: serde_json::Value = serde_json::from_str(texto).unwrap_or_default();
    let uno = |a: &serde_json::Value| Some((a["name"].as_str().filter(|n| !n.trim().is_empty())?.trim().to_owned(), a["count"].as_u64().unwrap_or(1)));
    Avisos { total: v["notices"].as_u64().unwrap_or(0), de: v["apps"].as_array().map(|a| a.iter().filter_map(uno).collect()).unwrap_or_default() }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn clima_sin_marcas() {
        let c = leer_clima("<span font_family=\"X\">\u{f0590}</span>  <b>20°</b>  Muy nublado").unwrap();
        assert_eq!(c.icono, "\u{f0590}");
        assert_eq!(c.texto, "20° Muy nublado");
        assert!(leer_clima("").is_none());
    }

    #[test]
    fn avisos_con_y_sin_programas() {
        assert_eq!(leer_avisos(r#"{"notices": 3}"#), Avisos { total: 3, de: vec![] });
        let a = leer_avisos(r#"{"notices": 3, "apps": [{"name": "Discord", "count": 2}, {"name": " "}, {"name": "Correo"}]}"#);
        assert_eq!(a.de, [("Discord".to_owned(), 2), ("Correo".to_owned(), 1)]);
        assert_eq!(leer_avisos(""), Avisos::default());
    }

    #[test]
    fn fondo_por_monitor() {
        let f = vec![("DP3".into(), PathBuf::from("/a")), ("DP1".into(), PathBuf::from("/b"))];
        assert_eq!(fondo_de(&f, "DP-1"), Some("/b".into()));
        assert_eq!(fondo_de(&f, "HDMI-A-1"), Some("/a".into()));
        let v = vec![("DP3".into(), PathBuf::from("/a.mp4"))];
        assert_eq!(video_de(&f, &v, "HDMI-A-1"), Some("/a.mp4".into()));
        assert_eq!(video_de(&f, &v, "DP-1"), None);
    }

    #[test]
    fn imagen_y_video_del_mismo_archivo() {
        let t = "# nota\n$wall_DP3 = /a.png\n$video_DP1 = /v ##1.mp4\n$wall_DP1 = /b.png\n";
        assert_eq!(leer_fondos(t, "$wall_").len(), 2);
        assert_eq!(leer_fondos(t, "$video_"), vec![("DP1".to_owned(), PathBuf::from("/v #1.mp4"))]);
    }
}
