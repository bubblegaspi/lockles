//! Los elementos de la pantalla: cuáles hay, dónde va cada uno y con qué aspecto.
//!
//! La pantalla tiene nueve zonas. Los elementos de una zona se apilan en el orden de la lista, y uno marcado
//! como `junto` va en la misma línea que el anterior.

use crate::idioma::t;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Que {
    Reloj,
    Fecha,
    Clima,
    Saludo,
    Frase,
    Musica,
    Avisos,
    Pista,
    Clave,
    Intentos,
    Energia,
    // Estas dos solo salen al iniciar sesión: no se guardan ni se eligen.
    Usuario,
    Sesion,
}

/// Con su nombre en el archivo.
pub const TODAS: [(Que, &str); 11] = [
    (Que::Reloj, "reloj"),
    (Que::Fecha, "fecha"),
    (Que::Clima, "clima"),
    (Que::Saludo, "saludo"),
    (Que::Frase, "frase"),
    (Que::Musica, "musica"),
    (Que::Avisos, "avisos"),
    (Que::Intentos, "intentos"),
    (Que::Pista, "pista"),
    (Que::Energia, "energia"),
    (Que::Clave, "contraseña"),
];

impl Que {
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Reloj => t("Hora", "Clock"),
            Self::Fecha => t("Fecha", "Date"),
            Self::Clima => t("Clima", "Weather"),
            Self::Saludo => t("Saludo", "Greeting"),
            Self::Frase => t("Frase propia", "Your own text"),
            Self::Musica => t("Música", "Music"),
            Self::Avisos => t("Avisos sin leer", "Unread notifications"),
            Self::Intentos => t("Intentos fallidos", "Failed attempts"),
            Self::Pista => t("Ayuda para entrar", "Unlock hint"),
            Self::Energia => t("Suspender y apagar", "Suspend and power off"),
            Self::Clave => t("Contraseña", "Password"),
            Self::Usuario => t("Usuario", "User"),
            Self::Sesion => t("Sesión", "Session"),
        }
    }
}

/// Fila y columna, de 0 a 2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zona {
    pub fila: u8,
    pub columna: u8,
}

const FILAS: [&str; 3] = ["arriba", "medio", "abajo"];
const COLUMNAS: [&str; 3] = ["izquierda", "centro", "derecha"];

impl Zona {
    pub const fn nueva(fila: u8, columna: u8) -> Self {
        Self { fila, columna }
    }

    pub fn todas() -> impl Iterator<Item = Self> {
        (0..9).map(|i| Self::nueva(i / 3, i % 3))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tono {
    Tema,
    Acento,
    Blanco,
    Negro,
    Propio([u8; 3]),
}

/// Los que tienen nombre; uno propio se escribe `#rrggbb`.
pub const TONOS: [(Tono, &str); 4] = [(Tono::Tema, "tema"), (Tono::Acento, "acento"), (Tono::Blanco, "blanco"), (Tono::Negro, "negro")];

fn leer_color(texto: &str) -> Option<[u8; 3]> {
    let hex = texto.strip_prefix('#').filter(|h| h.len() == 6)?;
    let n = u32::from_str_radix(hex, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pieza {
    pub que: Que,
    pub visible: bool,
    pub zona: Zona,
    pub junto: bool,
    /// En tanto por ciento.
    pub tamano: u32,
    /// También en tanto por ciento.
    pub opacidad: u32,
    pub tono: Tono,
    /// En todos los monitores, o solo en el que se está usando.
    pub en_todos: bool,
}

pub const TAMANOS: std::ops::RangeInclusive<u32> = 50..=250;
pub const OPACIDADES: std::ops::RangeInclusive<u32> = 20..=100;

impl Pieza {
    const fn nueva(que: Que, fila: u8, columna: u8) -> Self {
        let en_todos = matches!(que, Que::Reloj | Que::Fecha | Que::Clima | Que::Saludo | Que::Frase);
        Self { que, visible: true, zona: Zona::nueva(fila, columna), junto: false, tamano: 100, opacidad: 100, tono: Tono::Tema, en_todos }
    }

    const fn junto(mut self) -> Self {
        self.junto = true;
        self
    }

    const fn oculta(mut self) -> Self {
        self.visible = false;
        self
    }

    const fn al(mut self, tamano: u32) -> Self {
        self.tamano = tamano;
        self
    }

    /// `si abajo izquierda 100 tema todos [junto] [80%]`
    pub fn a_texto(self) -> String {
        format!(
            "{} {} {} {} {} {}{}{}",
            if self.visible { "si" } else { "no" },
            FILAS[self.zona.fila as usize],
            COLUMNAS[self.zona.columna as usize],
            self.tamano,
            match self.tono {
                Tono::Propio([r, g, b]) => format!("#{r:02x}{g:02x}{b:02x}"),
                tono => TONOS.iter().find(|t| t.0 == tono).map_or("tema", |t| t.1).to_owned(),
            },
            if self.en_todos { "todos" } else { "activo" },
            if self.junto { " junto" } else { "" },
            if self.opacidad < 100 { format!(" {}%", self.opacidad) } else { String::new() },
        )
    }

    /// Las palabras valen en cualquier orden; las que falten o no se entiendan dejan lo que había.
    pub fn leer(mut self, texto: &str) -> Self {
        (self.junto, self.opacidad) = (false, 100);
        for palabra in texto.split_whitespace() {
            let en = |lista: &[&str]| lista.iter().position(|p| *p == palabra).map(|i| i as u8);
            match palabra {
                "si" | "sí" => self.visible = true,
                "no" => self.visible = false,
                "junto" => self.junto = true,
                "todos" => self.en_todos = true,
                "activo" => self.en_todos = false,
                _ => {
                    if let Some(f) = en(&FILAS) {
                        self.zona.fila = f;
                    } else if let Some(c) = en(&COLUMNAS) {
                        self.zona.columna = c;
                    } else if let Some(t) = TONOS.iter().find(|t| t.1 == palabra) {
                        self.tono = t.0;
                    } else if let Some(c) = leer_color(palabra) {
                        self.tono = Tono::Propio(c);
                    } else if let Some(n) = palabra.strip_suffix('%').and_then(|n| n.parse::<u32>().ok()) {
                        self.opacidad = n.clamp(*OPACIDADES.start(), *OPACIDADES.end());
                    } else if let Ok(n) = palabra.parse::<u32>() {
                        self.tamano = n.clamp(*TAMANOS.start(), *TAMANOS.end());
                    }
                }
            }
        }
        self
    }
}

/// Diseños ya hechos: nombre, elementos, y si la hora va en dos líneas.
pub fn disenos() -> [(&'static str, Vec<Pieza>, bool); 5] {
    use Que::*;
    let p = Pieza::nueva;
    [
        (
            t("Esquina", "Corner"),
            vec![
                p(Saludo, 2, 0).oculta(),
                p(Fecha, 2, 0),
                p(Clima, 2, 0).junto(),
                p(Reloj, 2, 0),
                p(Frase, 2, 1).oculta(),
                p(Pista, 2, 1),
                p(Avisos, 2, 2),
                p(Musica, 2, 2),
                p(Clave, 1, 1),
            ],
            false,
        ),
        (
            t("Centrado", "Centered"),
            vec![
                p(Fecha, 0, 1),
                p(Clima, 0, 1).junto(),
                p(Reloj, 0, 1).al(130),
                p(Saludo, 1, 1).oculta(),
                p(Clave, 1, 1),
                p(Frase, 2, 1).oculta(),
                p(Avisos, 2, 1),
                p(Musica, 2, 1),
                p(Pista, 2, 1),
            ],
            false,
        ),
        (
            t("Gigante", "Giant"),
            vec![
                p(Reloj, 1, 0).al(230),
                p(Fecha, 1, 0).al(130),
                p(Clima, 2, 0),
                p(Saludo, 0, 0).oculta(),
                p(Frase, 0, 0).oculta(),
                p(Clave, 1, 1),
                p(Pista, 2, 1),
                p(Avisos, 2, 2),
                p(Musica, 2, 2),
            ],
            true,
        ),
        (
            t("Bienvenida", "Welcome"),
            vec![
                p(Reloj, 0, 0).al(70),
                p(Fecha, 0, 0),
                p(Clima, 0, 2),
                p(Saludo, 1, 1).al(170),
                p(Frase, 1, 1).oculta(),
                p(Clave, 1, 1),
                p(Pista, 1, 1),
                p(Avisos, 2, 2),
                p(Musica, 2, 0),
            ],
            false,
        ),
        (
            t("Mínimo", "Minimal"),
            vec![
                p(Reloj, 1, 1).al(120),
                p(Clave, 1, 1),
                p(Fecha, 2, 1).oculta(),
                p(Clima, 2, 1).oculta(),
                p(Saludo, 2, 1).oculta(),
                p(Frase, 2, 1).oculta(),
                p(Musica, 2, 1).oculta(),
                p(Avisos, 2, 1).oculta(),
                p(Pista, 2, 1).oculta(),
            ],
            false,
        ),
    ]    .map(|(nombre, mut piezas, apilado)| {
        // Estos hay que pedirlos: ningún diseño los enseña.
        piezas.extend([p(Intentos, 2, 1).oculta(), p(Energia, 0, 2).oculta()]);
        (nombre, piezas, apilado)
    })
}

pub fn iniciales() -> Vec<Pieza> {
    disenos()[0].1.clone()
}

/// Lleva `que` a `zona`, delante del elemento número `antes_de` de esa zona (sin contarlo a él) o al final.
pub fn mover(piezas: &mut Vec<Pieza>, que: Que, zona: Zona, antes_de: usize) {
    let Some(i) = piezas.iter().position(|p| p.que == que) else { return };
    let orden = |p: &[Pieza]| p.iter().filter(|p| p.zona == zona && p.visible).map(|p| p.que).collect::<Vec<_>>();
    let antes = piezas.clone();
    let mut pieza = piezas.remove(i);
    // Quien iba en su línea pasa a encabezarla, en vez de unirse a la de más arriba.
    if !pieza.junto
        && let Some(sigue) = piezas[i..].iter_mut().find(|p| p.zona == pieza.zona && p.visible)
    {
        sigue.junto = false;
    }
    pieza.junto = false;
    pieza.zona = zona;
    let en_zona: Vec<usize> = piezas.iter().enumerate().filter(|(_, p)| p.zona == zona && p.visible).map(|(i, _)| i).collect();
    let donde = en_zona.get(antes_de).copied().unwrap_or(piezas.len());
    piezas.insert(donde, pieza);
    if orden(piezas) == orden(&antes) {
        *piezas = antes; // no se movió: tampoco se separa nada
    }
}

/// Lo que cambia al iniciar sesión: arriba a la derecha, quién entra, a qué y los botones de apagar.
/// Lo que necesita una sesión abierta no sale.
pub fn para_entrar(piezas: &mut Vec<Pieza>, varios: bool) {
    for p in piezas.iter_mut().filter(|p| matches!(p.que, Que::Musica | Que::Avisos | Que::Clima | Que::Intentos)) {
        p.visible = false;
    }
    piezas.retain(|p| p.que != Que::Energia);
    let nuevas = [(Que::Usuario, varios, false), (Que::Sesion, true, varios), (Que::Energia, true, true)];
    let nuevas = nuevas.map(|(que, visible, junto)| Pieza { que, visible, zona: Zona::nueva(0, 2), junto, ..Pieza::nueva(que, 0, 2) });
    piezas.splice(0..0, nuevas);
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn los_disenos_tienen_todos_los_elementos() {
        for (nombre, piezas, _) in disenos() {
            for (que, _) in TODAS {
                assert_eq!(piezas.iter().filter(|p| p.que == que).count(), 1, "{nombre}: {que:?}");
            }
        }
    }

    #[test]
    fn ida_y_vuelta() {
        let raras = [Pieza { opacidad: 40, tono: Tono::Propio([1, 171, 255]), ..Pieza::nueva(Que::Reloj, 1, 2) }];
        for pieza in disenos().into_iter().flat_map(|d| d.1).chain(raras) {
            let vacia = Pieza { visible: !pieza.visible, tamano: 77, ..Pieza::nueva(pieza.que, 0, 0) };
            assert_eq!(vacia.leer(&pieza.a_texto()), pieza);
        }
    }

    #[test]
    fn mover_cambia_zona_y_orden() {
        let mut p = iniciales();
        mover(&mut p, Que::Reloj, Zona::nueva(2, 2), 1);
        let orden = |p: &[Pieza]| p.iter().filter(|p| p.zona == Zona::nueva(2, 2) && p.visible).map(|p| p.que).collect::<Vec<_>>();
        assert_eq!(orden(&p), [Que::Avisos, Que::Reloj, Que::Musica]);
        mover(&mut p, Que::Reloj, Zona::nueva(2, 2), 9);
        assert_eq!(orden(&p), [Que::Avisos, Que::Musica, Que::Reloj]);
        assert_eq!(p.len(), TODAS.len());

        let mut p = iniciales();
        mover(&mut p, Que::Fecha, Zona::nueva(2, 0), 0);
        assert_eq!(p, iniciales());
        mover(&mut p, Que::Fecha, Zona::nueva(0, 0), 0);
        assert!(!p.iter().find(|p| p.que == Que::Clima).unwrap().junto);
    }
}
