//! `~/.config/lockles/opciones`: líneas `nombre = valor`. Lo que falte o no se entienda queda por defecto.

use crate::piezas::{self, Pieza, Que, Zona};
use crate::tema::{self, casa};
use crate::paralaje;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desenfocar {
    Nunca,
    AlEscribir,
    Siempre,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatoFecha {
    Larga,
    Corta,
    Numeros,
    /// 2026-12-25
    Iso,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Forma {
    Capsula,
    Recta,
    Linea,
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
    /// Cuánto se mueve el fondo al contrario que el ratón, en % del monitor. 0: nada.
    pub paralaje: u32,
    /// Segundos que tarda en alcanzarlo.
    pub paralaje_dura: f32,
    /// También al iniciar sesión, con loggles.
    pub paralaje_inicio: bool,

    /// Siempre están todos los elementos; el orden es el de apilarlos.
    pub piezas: Vec<Pieza>,
    /// Distancia a los bordes, en píxeles de una pantalla de 1080.
    pub margen: u32,
    /// Nombre de una tipografía instalada. Vacío: Inter.
    pub letra_reloj: String,
    pub letra: String,

    pub doce_horas: bool,
    pub segundos: bool,
    /// Horas y minutos uno encima del otro.
    pub apilado: bool,
    pub fecha: FormatoFecha,
    pub frase: String,
    /// Para el saludo. Vacío: el del usuario.
    pub nombre: String,
    pub caratula: bool,
    pub controles: bool,

    pub campo: Forma,
    /// Ancho del campo de contraseña, en píxeles de una pantalla de 1080.
    pub campo_ancho: u32,
    pub campo_siempre: bool,
    pub candado: bool,
    /// Lo que dice el campo vacío. Sin nada: «Contraseña».
    pub texto_campo: String,

    /// Sombra de los textos, de 0 a 100.
    pub sombras: u32,
    /// Qué programas mandaron los avisos, y no solo cuántos son.
    pub avisos_de: bool,
    /// Segundos sin escribir hasta que se va el campo de contraseña.
    pub reposo: u32,
    /// Segundos en los que se abre con solo mover el ratón, si se bloqueó sola (`lockles idle`). 0: nunca.
    pub gracia: u32,
    /// Minutos sin tocar nada hasta que se apagan los monitores. 0: nunca.
    pub apagar: u32,
}

pub const MARGENES: std::ops::RangeInclusive<u32> = 16..=240;
pub const REPOSOS: std::ops::RangeInclusive<u32> = 3..=60;
pub const GRACIAS: std::ops::RangeInclusive<u32> = 0..=30;
pub const APAGADOS: std::ops::RangeInclusive<u32> = 0..=60;
pub const PARALAJES: std::ops::RangeInclusive<u32> = 0..=20;
pub const PARALAJE_DURA: std::ops::RangeInclusive<f32> = 0.1..=3.0;
pub const ANCHOS: std::ops::RangeInclusive<u32> = 240..=700;

impl Default for Opciones {
    fn default() -> Self {
        Self {
            desenfocar: Desenfocar::AlEscribir,
            desenfoque: 50,
            brillo: 88,
            fondos: BTreeMap::new(),
            animado: true,
            paralaje: 0,
            paralaje_dura: 0.4,
            paralaje_inicio: false,
            piezas: piezas::iniciales(),
            margen: 64,
            letra_reloj: String::new(),
            letra: String::new(),
            doce_horas: false,
            segundos: false,
            apilado: false,
            fecha: FormatoFecha::Larga,
            frase: String::new(),
            nombre: String::new(),
            caratula: true,
            controles: true,
            campo: Forma::Capsula,
            campo_ancho: 360,
            campo_siempre: false,
            candado: true,
            texto_campo: String::new(),
            sombras: 100,
            avisos_de: false,
            reposo: 10,
            gracia: 0,
            apagar: 0,
        }
    }
}

const FECHAS: [(FormatoFecha, &str); 4] =
    [(FormatoFecha::Larga, "larga"), (FormatoFecha::Corta, "corta"), (FormatoFecha::Numeros, "numeros"), (FormatoFecha::Iso, "iso")];
const FORMAS: [(Forma, &str); 3] = [(Forma::Capsula, "capsula"), (Forma::Recta, "recta"), (Forma::Linea, "linea")];

fn elegir<T: Copy>(lista: &[(T, &str)], valor: &str, antes: T) -> T {
    lista.iter().find(|x| x.1 == valor).map_or(antes, |x| x.0)
}

fn nombre_de<T: PartialEq>(lista: &[(T, &'static str)], valor: T) -> &'static str {
    lista.iter().find(|x| x.0 == valor).map_or("", |x| x.1)
}

fn archivo() -> PathBuf {
    casa().join(".config/lockles/opciones")
}

impl Opciones {
    pub fn leer() -> Self {
        Self::de_texto(&std::fs::read_to_string(archivo()).unwrap_or_default())
    }

    fn de_texto(texto: &str) -> Self {
        let mut o = Self::default();
        let mut leidas = 0;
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
                "paralaje" => o.paralaje = numero(o.paralaje, *PARALAJES.start(), *PARALAJES.end()),
                "paralaje-duracion" => {
                    if let Some(n) = valor.parse::<f32>().ok().filter(|n| n.is_finite()) {
                        o.paralaje_dura = n.clamp(*PARALAJE_DURA.start(), *PARALAJE_DURA.end());
                    }
                }
                "paralaje-inicio" => o.paralaje_inicio = si(o.paralaje_inicio),
                "margen" => o.margen = numero(o.margen, *MARGENES.start(), *MARGENES.end()),
                "letra" => o.letra = valor.into(),
                "letra-reloj" => o.letra_reloj = valor.into(),
                "12-horas" => o.doce_horas = si(o.doce_horas),
                "segundos" => o.segundos = si(o.segundos),
                "reloj-apilado" => o.apilado = si(o.apilado),
                "formato-fecha" => o.fecha = elegir(&FECHAS, valor, o.fecha),
                "frase" => o.frase = valor.replace("\\n", "\n"),
                "nombre" => o.nombre = valor.into(),
                "caratula" => o.caratula = si(o.caratula),
                "controles" => o.controles = si(o.controles),
                "campo" => o.campo = elegir(&FORMAS, valor, o.campo),
                "campo-ancho" => o.campo_ancho = numero(o.campo_ancho, *ANCHOS.start(), *ANCHOS.end()),
                "campo-siempre" => o.campo_siempre = si(o.campo_siempre),
                "candado" => o.candado = si(o.candado),
                "texto-campo" => o.texto_campo = valor.into(),
                "sombras" => o.sombras = numero(o.sombras, 0, 100),
                "avisos-programas" => o.avisos_de = si(o.avisos_de),
                "reposo" => o.reposo = numero(o.reposo, *REPOSOS.start(), *REPOSOS.end()),
                "gracia" => o.gracia = numero(o.gracia, *GRACIAS.start(), *GRACIAS.end()),
                "apagar-monitores" => o.apagar = numero(o.apagar, *APAGADOS.start(), *APAGADOS.end()),
                // Como se llamaban antes de que cada elemento tuviera su línea.
                "reloj" => {
                    if valor == "centro" {
                        for p in o.piezas.iter_mut().filter(|p| matches!(p.que, Que::Reloj | Que::Fecha | Que::Clima)) {
                            p.zona = Zona::nueva(0, 1);
                        }
                    }
                }
                "tamaño-reloj" => o.pieza_mut(Que::Reloj).tamano = numero(100, 50, 150),
                "clima" => o.pieza_mut(Que::Clima).visible = si(true),
                "musica" => o.pieza_mut(Que::Musica).visible = si(true),
                "avisos" => o.pieza_mut(Que::Avisos).visible = si(true),
                "pista" => o.pieza_mut(Que::Pista).visible = si(true),
                _ => {
                    if let Some(cual) = nombre.strip_prefix("elemento.") {
                        // En el orden en que aparecen; los que no estén quedan detrás.
                        if let Some((que, _)) = piezas::TODAS.iter().find(|p| p.1 == cual)
                            && let Some(i) = o.piezas.iter().skip(leidas).position(|p| p.que == *que)
                        {
                            let pieza = o.piezas.remove(leidas + i).leer(valor);
                            o.piezas.insert(leidas, pieza);
                            leidas += 1;
                        }
                    } else if let Some(monitor) = nombre.strip_prefix("fondo.")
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
            "# Opciones de lockles. Se cambian aquí o con: lockles settings\n\n\
             # nunca, al-escribir, siempre\ndesenfocar = {}\n\
             # 0 a 100\ndesenfoque = {}\n\
             # 20 a 100\nbrillo = {}\n\
             # si, no: los fondos que son un vídeo se mueven\nanimado = {}\n\
             # Cuánto se mueve el fondo al contrario que el ratón, 0 a 20 (% del monitor; 0: nada)\nparalaje = {}\n\
             # Segundos que tarda en alcanzarlo, 0.1 a 3\nparalaje-duracion = {}\n\
             # si, no: también en la pantalla de inicio de sesión, con loggles\nparalaje-inicio = {}\n\n\
             # Elementos, en el orden en que se apilan: si/no, arriba/medio/abajo, izquierda/centro/derecha,\n\
             # tamaño (50 a 250), color (tema, acento, blanco, negro, #rrggbb), opacidad (80%) y monitores (todos, activo).\n\
             # «junto» lo pone en la misma línea que el anterior.\n",
            match self.desenfocar {
                Desenfocar::Nunca => "nunca",
                Desenfocar::AlEscribir => "al-escribir",
                Desenfocar::Siempre => "siempre",
            },
            self.desenfoque,
            self.brillo,
            si(self.animado),
            self.paralaje,
            self.paralaje_dura,
            si(self.paralaje_inicio),
        );
        for p in &self.piezas {
            let nombre = piezas::TODAS.iter().find(|t| t.0 == p.que).map_or("", |t| t.1);
            t += &format!("elemento.{nombre} = {}\n", p.a_texto());
        }
        t += &format!(
            "\n# Distancia a los bordes, de 16 a 240\nmargen = {}\n\
             # Tipografías instaladas; vacío es Inter\nletra = {}\nletra-reloj = {}\n\n\
             12-horas = {}\nsegundos = {}\nreloj-apilado = {}\n\
             # larga, corta, numeros, iso\nformato-fecha = {}\n\
             # \\n separa líneas\nfrase = {}\n\
             # Para el saludo; vacío es el del usuario\nnombre = {}\n\
             # De la música\ncaratula = {}\ncontroles = {}\n\n\
             # Contraseña: capsula, recta, linea\ncampo = {}\ncampo-ancho = {}\ncampo-siempre = {}\ncandado = {}\n\
             # Lo que dice el campo vacío\ntexto-campo = {}\n\n\
             # Sombra de los textos, 0 a 100\nsombras = {}\n\
             # Qué programas mandaron los avisos, y no solo cuántos son\navisos-programas = {}\n\
             # Segundos sin escribir hasta que se va el campo\nreposo = {}\n\
             # Segundos en los que se abre con mover el ratón si se bloqueó sola, con: lockles idle (0: nunca)\ngracia = {}\n\
             # Minutos sin tocar nada hasta apagar los monitores (0: nunca)\napagar-monitores = {}\n\n\
             # Fondo propio de un monitor: fondo.DP-1 = /ruta/imagen.jpg, o un vídeo (sin esta línea usa el del tema)\n",
            self.margen,
            self.letra,
            self.letra_reloj,
            si(self.doce_horas),
            si(self.segundos),
            si(self.apilado),
            nombre_de(&FECHAS, self.fecha),
            self.frase.trim().replace('\n', "\\n"),
            self.nombre,
            si(self.caratula),
            si(self.controles),
            nombre_de(&FORMAS, self.campo),
            self.campo_ancho,
            si(self.campo_siempre),
            si(self.candado),
            self.texto_campo,
            self.sombras,
            si(self.avisos_de),
            self.reposo,
            self.gracia,
            self.apagar,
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

    /// Las que valen al iniciar sesión.
    pub fn para_entrar(&mut self) {
        if !self.paralaje_inicio {
            self.paralaje = 0;
        }
    }

    /// Lo que tiene que medir el fondo de un monitor de `real` píxeles.
    pub fn medida_del_fondo(&self, real: (u32, u32)) -> (u32, u32) {
        paralaje::medida(real, self.paralaje)
    }

    pub fn pieza(&self, que: Que) -> &Pieza {
        self.piezas.iter().find(|p| p.que == que).expect("siempre están todas")
    }

    pub fn pieza_mut(&mut self, que: Que) -> &mut Pieza {
        self.piezas.iter_mut().find(|p| p.que == que).expect("siempre están todas")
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
        let mut o = Opciones {
            desenfocar: Desenfocar::Siempre,
            desenfoque: 12,
            brillo: 70,
            animado: false,
            paralaje: 3,
            paralaje_dura: 1.5,
            paralaje_inicio: true,
            margen: 100,
            letra: "DejaVu Serif".into(),
            fecha: FormatoFecha::Corta,
            frase: "hola = #1\nadiós".into(),
            campo: Forma::Linea,
            segundos: true,
            texto_campo: "Pasa".into(),
            sombras: 30,
            avisos_de: true,
            reposo: 20,
            gracia: 5,
            apagar: 15,
            ..Default::default()
        };
        piezas::mover(&mut o.piezas, Que::Musica, Zona::nueva(0, 2), 0);
        o.pieza_mut(Que::Frase).visible = true;
        o.fondos.insert("DP-1".into(), "/a/b = c #1.png".into());
        assert_eq!(Opciones::de_texto(&o.a_texto()), o);
    }

    #[test]
    fn se_entiende_el_archivo_anterior() {
        let o = Opciones::de_texto("reloj = izquierda\ntamaño-reloj = 150\nclima = si\nmusica = no\navisos = si\npista = no\n");
        let mut debe = Opciones::default();
        debe.pieza_mut(Que::Reloj).tamano = 150;
        debe.pieza_mut(Que::Musica).visible = false;
        debe.pieza_mut(Que::Pista).visible = false;
        assert_eq!(o, debe);
    }

    #[test]
    fn faltan_elementos_o_se_repiten() {
        let o = Opciones::de_texto("elemento.musica = arriba\nelemento.musica = no\nelemento.nada = si\nelemento.reloj = 9000\n");
        assert_eq!(o.piezas.len(), piezas::TODAS.len());
        assert_eq!((o.piezas[0].que, o.piezas[1].que), (Que::Musica, Que::Reloj));
        assert_eq!((o.piezas[0].zona, o.piezas[1].tamano), (Zona::nueva(0, 2), 250));
    }

    #[test]
    fn lo_raro_no_rompe() {
        let o = Opciones::de_texto("brillo = 5\ndesenfoque = mucho\nclima=quizas\nsuelta\nfondo.DP-3 = tema\nparalaje = 90\nparalaje-duracion = NaN\n");
        assert_eq!(o, Opciones { brillo: 20, paralaje: 20, ..Default::default() });
    }

    #[test]
    fn el_paralaje_al_entrar_se_pide_aparte() {
        for (inicio, queda) in [("no", 0), ("si", 4)] {
            let mut o = Opciones::de_texto(&format!("paralaje = 4\nparalaje-inicio = {inicio}\n"));
            o.para_entrar();
            assert_eq!(o.paralaje, queda);
        }
    }
}
