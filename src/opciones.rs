//! `~/.config/candado/opciones`: líneas `nombre = valor`. Lo que falte o no se entienda queda por defecto.

use crate::tema::{self, casa};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desenfocar {
    Nunca,
    AlEscribir,
    Siempre,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lugar {
    Izquierda,
    Centro,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Opciones {
    pub desenfocar: Desenfocar,
    /// De 0 a 100.
    pub desenfoque: u32,
    /// De 20 a 100.
    pub brillo: u32,
    /// Fondo propio por monitor. El que no esté usa el del tema.
    pub fondos: BTreeMap<String, PathBuf>,
    /// Si el fondo es un vídeo, que se mueva.
    pub animado: bool,
    pub reloj: Lugar,
    /// Tamaño del reloj en tanto por ciento, de 50 a 150.
    pub tamano: u32,
    pub clima: bool,
    pub musica: bool,
    pub avisos: bool,
    pub pista: bool,
}

impl Default for Opciones {
    fn default() -> Self {
        Self {
            desenfocar: Desenfocar::AlEscribir,
            desenfoque: 50,
            brillo: 88,
            fondos: BTreeMap::new(),
            animado: true,
            reloj: Lugar::Izquierda,
            tamano: 100,
            clima: true,
            musica: true,
            avisos: true,
            pista: true,
        }
    }
}

fn archivo() -> PathBuf {
    casa().join(".config/candado/opciones")
}

impl Opciones {
    pub fn leer() -> Self {
        Self::de_texto(&std::fs::read_to_string(archivo()).unwrap_or_default())
    }

    fn de_texto(texto: &str) -> Self {
        let mut o = Self::default();
        for linea in texto.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let Some((nombre, valor)) = linea.split_once('=') else { continue };
            let (nombre, valor) = (nombre.trim(), valor.trim());
            let si = |antes: bool| match valor {
                "si" | "sí" => true,
                "no" => false,
                _ => antes,
            };
            let numero = |antes: u32, menor: u32, mayor: u32| valor.parse::<u32>().map_or(antes, |n| n.clamp(menor, mayor));
            match nombre {
                "desenfocar" => {
                    o.desenfocar = match valor {
                        "nunca" => Desenfocar::Nunca,
                        "siempre" => Desenfocar::Siempre,
                        _ => Desenfocar::AlEscribir,
                    }
                }
                "desenfoque" => o.desenfoque = numero(o.desenfoque, 0, 100),
                "brillo" => o.brillo = numero(o.brillo, 20, 100),
                "animado" => o.animado = si(o.animado),
                "reloj" => o.reloj = if valor == "centro" { Lugar::Centro } else { Lugar::Izquierda },
                "tamaño-reloj" => o.tamano = numero(o.tamano, 50, 150),
                "clima" => o.clima = si(o.clima),
                "musica" => o.musica = si(o.musica),
                "avisos" => o.avisos = si(o.avisos),
                "pista" => o.pista = si(o.pista),
                _ => {
                    if let Some(monitor) = nombre.strip_prefix("fondo.")
                        && valor != "tema"
                        && !valor.is_empty()
                    {
                        let ruta = valor.strip_prefix("~/").map_or_else(|| PathBuf::from(valor), |r| casa().join(r));
                        o.fondos.insert(monitor.to_owned(), ruta);
                    }
                }
            }
        }
        o
    }

    fn a_texto(&self) -> String {
        let si = |b: bool| if b { "si" } else { "no" };
        let mut t = format!(
            "# Opciones de candado. Se cambian aquí o con: candado opciones\n\n\
             # nunca, al-escribir, siempre\ndesenfocar = {}\n\
             # 0 a 100\ndesenfoque = {}\n\
             # 20 a 100\nbrillo = {}\n\
             # si, no: los fondos que son un vídeo se mueven\nanimado = {}\n\n\
             # izquierda, centro\nreloj = {}\n\
             # 50 a 150\ntamaño-reloj = {}\n\n\
             # si, no\nclima = {}\nmusica = {}\navisos = {}\npista = {}\n\n\
             # Fondo propio de un monitor: fondo.DP-1 = /ruta/imagen.jpg, o un vídeo (sin esta línea usa el del tema)\n",
            match self.desenfocar {
                Desenfocar::Nunca => "nunca",
                Desenfocar::AlEscribir => "al-escribir",
                Desenfocar::Siempre => "siempre",
            },
            self.desenfoque,
            self.brillo,
            si(self.animado),
            if self.reloj == Lugar::Centro { "centro" } else { "izquierda" },
            self.tamano,
            si(self.clima),
            si(self.musica),
            si(self.avisos),
            si(self.pista),
        );
        for (monitor, ruta) in &self.fondos {
            t += &format!("fondo.{monitor} = {}\n", ruta.display());
        }
        t
    }

    pub fn guardar(&self) -> std::io::Result<()> {
        let destino = archivo();
        std::fs::create_dir_all(destino.parent().unwrap())?;
        let temporal = destino.with_extension(format!("tmp{}", std::process::id()));
        std::fs::write(&temporal, self.a_texto())?;
        std::fs::rename(temporal, destino)
    }

    fn propio(&self, monitor: &str) -> Option<PathBuf> {
        self.fondos.get(monitor).filter(|r| r.is_file()).cloned()
    }

    /// El fondo propio si el archivo sigue existiendo; si no, el del tema.
    pub fn fondo(&self, del_tema: &[(String, PathBuf)], monitor: &str) -> Option<PathBuf> {
        self.propio(monitor).or_else(|| tema::fondo_de(del_tema, monitor))
    }

    /// El vídeo de ese fondo, si es uno y se quiere animado.
    pub fn video(&self, del_tema: &[(String, PathBuf)], videos: &[(String, PathBuf)], monitor: &str) -> Option<PathBuf> {
        let ruta = self.propio(monitor).or_else(|| tema::video_de(del_tema, videos, monitor))?;
        (self.animado && tema::es_video(&ruta) && ruta.is_file()).then_some(ruta)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn ida_y_vuelta() {
        let mut o = Opciones { desenfocar: Desenfocar::Siempre, desenfoque: 12, brillo: 70, reloj: Lugar::Centro, tamano: 130, ..Default::default() };
        (o.musica, o.animado) = (false, false);
        o.fondos.insert("DP-1".into(), "/a/b = c #1.png".into());
        assert_eq!(Opciones::de_texto(&o.a_texto()), o);
    }

    #[test]
    fn lo_raro_no_rompe() {
        let o = Opciones::de_texto("brillo = 5\ndesenfoque = mucho\nclima=quizas\nsuelta\nfondo.DP-3 = tema\n");
        assert_eq!(o, Opciones { brillo: 20, ..Default::default() });
    }
}
