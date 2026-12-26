//! Lo que se ve. `Estado` es común a todos los monitores; `Vista` guarda las animaciones de cada uno.

use crate::musica::Cancion;
use crate::acceso::{Acceso, Energia};
use crate::letras::Letras;
use crate::paralaje::Paralaje;
use crate::opciones::{Desenfocar, Forma, FormatoFecha, Opciones};
use crate::piezas::{Pieza, Que, Tono, Zona};
use crate::sombras::Sombras;
use crate::idioma::t;
use crate::tema::{Avisos, Clima, Colores};
use egui::epaint::RectShape;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind,
    TextureId, Ui, pos2, vec2,
};
use std::cell::Cell;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;
use std::time::Instant;

#[derive(Clone, PartialEq)]
pub enum Fase {
    Escribiendo,
    Comprobando,
    Error(String),
    Abriendo,
}

pub struct Estado {
    pub fase: Fase,
    pub desde: Instant,
    /// Cuándo se escribió cada letra. La contraseña misma no pasa por aquí.
    pub letras: Vec<Instant>,
    pub mayus: bool,
    pub despierto: bool,
    pub colores: Colores,
    pub opciones: Opciones,
    /// Al iniciar sesión, entre qué se elige.
    pub acceso: Option<Acceso>,
    pub clima: Option<Clima>,
    pub avisos: Avisos,
    /// Cuántas contraseñas se rechazaron desde que se bloqueó, y a qué hora fue la última.
    pub intentos: (u32, String),
    /// Se acaba de bloquear sola y basta con mover el ratón.
    pub gracia: bool,
    pub cancion: Option<Cancion>,
}

impl Estado {
    pub fn pasar_a(&mut self, fase: Fase) {
        self.fase = fase;
        self.desde = Instant::now();
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Accion {
    Enviar,
    Despertar,
    Musica(&'static str),
    Usuario(usize),
    Sesion(usize),
    Energia(Energia),
}

#[derive(Clone, Copy, Default)]
pub struct Texturas {
    pub nitido: Option<TextureId>,
    pub borroso: Option<TextureId>,
    pub caratula: Option<TextureId>,
    /// Desde cuándo aparece el fondo actual, si llegó tarde o reemplaza a otro.
    pub tarde: Option<Instant>,
    /// El fondo al que reemplaza: se ve debajo mientras tanto.
    pub previos: Option<[TextureId; 2]>,
    /// El fondo animado, encima del fijo: en reposo y al escribir.
    pub video: Option<[TextureId; 2]>,
    /// Aparece mientras sea verdad y se va cuando deja de serlo.
    pub video_visible: bool,
}

pub struct Vista {
    nacida: Instant,
    /// 1 en el monitor donde se escribe; al cambiar de monitor se funde uno mientras aparece el otro.
    foco: f32,
    video: f32,
    paralaje: Paralaje,
    ultimo: Instant,
    despierta: f32,
    puntos: f32,
    boton: f32,
    musica: f32,
    mayus: f32,
    cancion: Option<Cancion>,
    hora: String,
    hora_previa: String,
    cambio: Option<Instant>,
    /// La lista desplegada, dónde está lo que la abre y cuánto se ve.
    lista: Option<(Que, Rect)>,
    lista_abierta: bool,
    lista_vista: f32,
    sombras: Sombras,
    /// Lo que dibuja el campo de contraseña, que tiene su propia caja y no lleva sombra.
    sin_sombra: Cell<(usize, usize)>,
    /// Dónde quedó cada elemento la última vez.
    cajas: Vec<(Que, Rect)>,
}

pub struct Salida {
    pub sigue: bool,
    pub accion: Option<Accion>,
    pub sobre_boton: bool,
}

/// Lo que necesita cada elemento para dibujarse.
struct Pincel<'a> {
    e: &'a Estado,
    pieza: &'a Pieza,
    k: f32,
    alfa: f32,
    t: Instant,
}

impl Pincel<'_> {
    fn color(&self, a: f32) -> Color32 {
        let c = &self.e.colores;
        let tono = match self.pieza.tono {
            Tono::Tema => c.sobre_fondo,
            Tono::Acento => c.acento,
            Tono::Blanco => Color32::WHITE,
            Tono::Negro => Color32::BLACK,
            Tono::Propio([r, g, b]) => Color32::from_rgb(r, g, b),
        };
        tono.gamma_multiply(a * self.alfa * self.pieza.opacidad as f32 / 100.0)
    }
}

/// La hora repartida en líneas, con la medida de sus celdas.
struct Reloj {
    letra: FontId,
    celda: f32,
    dos_puntos: f32,
    /// De la parte de arriba del texto a la de arriba de las cifras, y lo que miden estas.
    aire: f32,
    alto: f32,
    /// Hueco a la izquierda de la primera cifra dentro de su celda.
    lado: f32,
    lineas: Vec<String>,
}

const ENTRE_LINEAS: f32 = 1.24;

/// Lo que tarda una cifra en cambiar.
const GIRO: f32 = 0.55;
const RELOJ: &str = "reloj";
pub const FUERTE: &str = "fuerte";
pub const ICONOS: &str = "iconos";

pub fn tipografias(letras: &Letras, extra: Option<Arc<FontData>>) -> FontDefinitions {
    let mut f = FontDefinitions::empty();
    let mut poner = |nombre: &str, datos: &'static [u8]| {
        f.font_data.insert(nombre.into(), Arc::new(FontData::from_static(datos)));
    };
    poner("texto", include_bytes!("../recursos/Inter-Texto.ttf"));
    poner(FUERTE, include_bytes!("../recursos/Inter-Fuerte.ttf"));
    poner(RELOJ, include_bytes!("../recursos/Inter-Reloj.ttf"));
    poner(ICONOS, include_bytes!("../recursos/Iconos.ttf"));
    let mut familias = vec![
        (FontFamily::Proportional, vec!["texto".to_owned(), ICONOS.into()]),
        (FontFamily::Monospace, vec!["texto".to_owned()]),
        (FontFamily::Name(FUERTE.into()), vec![FUERTE.to_owned()]),
        (FontFamily::Name(RELOJ.into()), vec![RELOJ.to_owned()]),
        (FontFamily::Name(ICONOS.into()), vec![ICONOS.to_owned()]),
    ];
    // Las elegidas van delante; si les falta un signo, lo pone Inter.
    for (nombre, elegida, donde) in [("reloj-elegida", &letras.reloj, 3), ("texto-elegida", &letras.texto, 0), ("fuerte-elegida", &letras.fuerte, 2)] {
        if let Some(datos) = elegida {
            f.font_data.insert(nombre.into(), datos.clone());
            familias[donde].1.insert(0, nombre.into());
        }
    }
    if let Some(extra) = extra {
        f.font_data.insert("extra".into(), extra);
        for (_, lista) in &mut familias {
            lista.push("extra".into());
        }
    }
    f.families.extend(familias);
    f
}

fn fuente(familia: &str, medida: f32) -> FontId {
    FontId::new(medida, FontFamily::Name(familia.into()))
}

fn suave(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    1.0 - (1.0 - x).powi(3)
}

/// Llega un poco más allá y vuelve.
fn rebote(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0) - 1.0;
    1.0 + 2.7 * x * x * x + 1.7 * x * x
}

/// Acerca `valor` a `meta`; devuelve si todavía se mueve.
fn seguir(valor: &mut f32, meta: f32, dt: f32, rapidez: f32) -> bool {
    *valor += (meta - *valor) * (1.0 - (-dt * rapidez).exp());
    if (*valor - meta).abs() < 0.002 {
        *valor = meta;
        return false;
    }
    true
}

fn fecha_y_hora() -> libc::tm {
    // SAFETY: localtime_r solo escribe en `tm`.
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm
    }
}

/// Como `21:16`, o `9:16:05`.
pub fn hora(o: &Opciones) -> String {
    let tm = fecha_y_hora();
    let mut hora = match (o.doce_horas, tm.tm_hour) {
        (true, h) => format!("{}:{:02}", (h + 11) % 12 + 1, tm.tm_min),
        (false, h) => format!("{h:02}:{:02}", tm.tm_min),
    };
    if o.segundos {
        hora += &format!(":{:02}", tm.tm_sec);
    }
    hora
}

/// La hora sin segundos, para contar cuándo pasó algo.
pub fn hora_simple(o: &Opciones) -> String {
    hora(&Opciones { segundos: false, ..o.clone() })
}

fn fecha(formato: FormatoFecha) -> String {
    const DIAS: [(&str, &str); 7] = [
        ("Domingo", "Sunday"),
        ("Lunes", "Monday"),
        ("Martes", "Tuesday"),
        ("Miércoles", "Wednesday"),
        ("Jueves", "Thursday"),
        ("Viernes", "Friday"),
        ("Sábado", "Saturday"),
    ];
    const MESES: [(&str, &str); 12] = [
        ("enero", "January"),
        ("febrero", "February"),
        ("marzo", "March"),
        ("abril", "April"),
        ("mayo", "May"),
        ("junio", "June"),
        ("julio", "July"),
        ("agosto", "August"),
        ("septiembre", "September"),
        ("octubre", "October"),
        ("noviembre", "November"),
        ("diciembre", "December"),
    ];
    let ingles = t("es", "en") == "en";
    let tm = fecha_y_hora();
    let una = |(es, en)| t(es, en);
    let (dia, mes) = (una(DIAS[tm.tm_wday as usize]), una(MESES[tm.tm_mon as usize]));
    let tres = |s: &str| s.chars().take(3).collect::<String>();
    match formato {
        FormatoFecha::Larga if ingles => format!("{dia}, {mes} {}", tm.tm_mday),
        FormatoFecha::Larga => format!("{dia}, {} de {mes}", tm.tm_mday),
        FormatoFecha::Corta => format!("{} {} {}", tres(dia), tm.tm_mday, tres(mes)),
        FormatoFecha::Numeros if mes_primero() => format!("{}/{}/{}", tm.tm_mon + 1, tm.tm_mday, tm.tm_year + 1900),
        FormatoFecha::Numeros => format!("{:02}/{:02}/{}", tm.tm_mday, tm.tm_mon + 1, tm.tm_year + 1900),
        FormatoFecha::Iso => format!("{}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday),
    }
}

/// 12/25/2026, como en Estados Unidos.
fn mes_primero() -> bool {
    let puesto = ["LC_ALL", "LC_TIME", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|x| !x.is_empty()));
    puesto.is_some_and(|l| l.starts_with("en_US"))
}

fn avisos(a: &Avisos, con_programas: bool) -> String {
    let n = a.total;
    if con_programas && !a.de.is_empty() {
        const CABEN: usize = 3;
        let uno = |(nombre, n): &(String, u64)| if *n > 1 { format!("{nombre} ({n})") } else { nombre.clone() };
        let mut lista: Vec<String> = a.de.iter().take(CABEN).map(uno).collect();
        if a.de.len() > CABEN {
            lista.push(format!("+{}", a.de.len() - CABEN));
        }
        return lista.join(", ");
    }
    match n {
        1 => t("1 aviso sin leer", "1 unread notification").into(),
        _ => format!("{n} {}", t("avisos sin leer", "unread notifications")),
    }
}

fn intentos((n, hora): &(u32, String)) -> String {
    match n {
        1 => format!("{} {hora}", t("1 intento fallido a las", "1 failed attempt at")),
        _ => format!("{n} {} {hora}", t("intentos fallidos, el último a las", "failed attempts, the last one at")),
    }
}

fn saludo(e: &Estado) -> String {
    let o = &e.opciones;
    let saludo = match fecha_y_hora().tm_hour {
        6..=11 => t("Buenos días", "Good morning"),
        12 => t("Buenos días", "Good afternoon"),
        13..=17 => t("Buenas tardes", "Good afternoon"),
        18..=20 => t("Buenas tardes", "Good evening"),
        _ => t("Buenas noches", "Good evening"),
    };
    let nombre = match (&e.acceso, o.nombre.trim()) {
        (Some(a), "") => a.usuarios.get(a.usuario).cloned().unwrap_or_default(),
        (_, "") => usuario(),
        (_, propio) => propio.to_owned(),
    };
    if nombre.is_empty() { saludo.into() } else { format!("{saludo}, {nombre}") }
}

/// El nombre de la sesión, con mayúscula.
pub fn usuario() -> String {
    con_mayuscula(&std::env::var("USER").unwrap_or_default())
}

pub fn con_mayuscula(nombre: &str) -> String {
    let mut letras = nombre.chars();
    letras.next().map_or_else(String::new, |c| c.to_uppercase().chain(letras).collect())
}

impl Vista {
    pub fn nueva() -> Self {
        let t = Instant::now();
        Self {
            nacida: t,
            foco: 0.0,
            video: 0.0,
            paralaje: Paralaje::default(),
            ultimo: t,
            despierta: 0.0,
            puntos: 0.0,
            boton: 0.0,
            musica: 0.0,
            mayus: 0.0,
            cancion: None,
            hora: String::new(),
            hora_previa: String::new(),
            cambio: None,
            lista: None,
            lista_abierta: false,
            lista_vista: 0.0,
            sombras: Sombras::default(),
            sin_sombra: Cell::default(),
            cajas: Vec::new(),
        }
    }

    /// Cuánto se ve del fondo animado, de 0 a 1.
    pub fn video(&self) -> f32 {
        self.video
    }

    /// El ratón se movió por este monitor. `donde` va de 0 a 1 en cada dirección.
    pub fn raton(&mut self, donde: Pos2, o: &Opciones) {
        if o.paralaje > 0 {
            self.paralaje.seguir(donde, o.paralaje_dura, Instant::now());
        }
    }

    /// Devuelve la memoria de la tarjeta.
    ///
    /// # Safety
    /// El contexto con el que se pintó tiene que estar activo.
    pub unsafe fn soltar(&self, gl: &egui_glow::glow::Context) {
        unsafe { self.sombras.soltar(gl) }
    }

    /// Dónde quedó cada elemento, para moverlos en la ventana de opciones.
    pub fn cajas(&self) -> &[(Que, Rect)] {
        &self.cajas
    }

    /// `principal`: el monitor donde se escribe; los demás solo muestran los elementos que van en todos.
    pub fn pintar(&mut self, ui: &mut Ui, e: &Estado, principal: bool, tex: &Texturas) -> Salida {
        let t = Instant::now();
        // Tras un rato quieta, la primera animación no debe dar un salto.
        let dt = (t - self.ultimo).as_secs_f32().min(1.0 / 30.0);
        self.ultimo = t;
        let todo = ui.max_rect();
        let k = escala(todo.size());
        let p = ui.painter().clone();
        let mut accion = None;
        let mut sobre_boton = false;

        let abriendo = e.fase == Fase::Abriendo;
        let mut sigue = seguir(&mut self.despierta, if e.despierto { 1.0 } else { 0.0 }, dt, 11.0);
        sigue |= seguir(&mut self.puntos, e.letras.len() as f32, dt, 20.0);
        sigue |= seguir(&mut self.boton, if e.letras.is_empty() { 0.0 } else { 1.0 }, dt, 16.0);
        sigue |= seguir(&mut self.mayus, if e.mayus { 1.0 } else { 0.0 }, dt, 14.0);
        sigue |= seguir(&mut self.musica, if e.cancion.is_some() { 1.0 } else { 0.0 }, dt, 9.0);
        if e.cancion.is_some() {
            self.cancion.clone_from(&e.cancion);
        }

        sigue |= seguir(&mut self.video, if tex.video_visible { 1.0 } else { 0.0 }, dt, 7.0);

        let entrada = suave((t - self.nacida).as_secs_f32() / 0.35);
        sigue |= entrada < 1.0 || abriendo;
        let salida = if abriendo { 1.0 - suave((t - e.desde).as_secs_f32() / 0.22) } else { 1.0 };
        let visible = entrada * salida;

        // ---- fondo
        let (uv, se_mueve) = self.paralaje.parte(todo.size() * ui.ctx().pixels_per_point(), e.opciones.paralaje, t);
        sigue |= se_mueve;
        let llegada = tex.tarde.map_or(1.0, |d| suave((t - d).as_secs_f32() / 0.7));
        sigue |= llegada < 1.0;
        p.rect_filled(todo, 0.0, Color32::from_rgb(12, 13, 16));
        let previos = tex.previos.filter(|_| llegada < 1.0);
        if let Some([id, _]) = previos {
            p.image(id, todo, uv, Color32::WHITE);
        }
        if let Some(id) = tex.nitido {
            p.image(id, todo, uv, Color32::WHITE.gamma_multiply(llegada));
        }
        let video = tex.video.filter(|_| self.video > 0.0);
        if let Some([id, _]) = video {
            p.image(id, todo, uv, Color32::WHITE.gamma_multiply(self.video));
        }
        if self.despierta > 0.0 {
            match tex.borroso {
                Some(_) if e.opciones.desenfocar != Desenfocar::Nunca && video.is_some() && self.video >= 1.0 => {
                    p.image(video.unwrap()[1], todo, uv, Color32::WHITE.gamma_multiply(self.despierta));
                }
                Some(id) if e.opciones.desenfocar != Desenfocar::Nunca => {
                    if let Some([_, id]) = previos {
                        p.image(id, todo, uv, Color32::WHITE.gamma_multiply(self.despierta));
                    }
                    p.image(id, todo, uv, Color32::WHITE.gamma_multiply(llegada * self.despierta));
                    if let Some([_, id]) = video {
                        p.image(id, todo, uv, Color32::WHITE.gamma_multiply(self.video * self.despierta));
                    }
                }
                // Sin desenfoque basta con oscurecer un poco para que se lea el campo.
                _ => {
                    p.rect_filled(todo, 0.0, Color32::from_black_alpha((95.0 * self.despierta) as u8));
                }
            }
        }
        if ui.interact(todo, ui.scope_id().with("fondo"), Sense::click()).clicked() && !std::mem::take(&mut self.lista_abierta) {
            accion = Some(Accion::Despertar);
        }

        // ---- elementos
        let foco = if principal { 1.0 } else { 0.0 };
        if (t - self.nacida).as_secs_f32() < 0.3 {
            self.foco = foco; // recién bloqueado todavía no se sabe dónde está el ratón: sin transición
        }
        sigue |= seguir(&mut self.foco, foco, dt, 9.0);
        sigue |= self.contar_hora(&e.opciones, t);
        self.cajas.clear();
        self.sin_sombra.set((0, 0));
        let debajo = p.add(Shape::Noop);
        for zona in Zona::todas() {
            for (pieza, caja, presencia) in self.colocar(&p, e, zona, todo, k, t) {
                let alfa = presencia * if pieza.que == Que::Clave { entrada } else { visible };
                let pincel = Pincel { e, pieza: &pieza, k: k * pieza.tamano as f32 / 100.0, alfa, t };
                let (orden, encima, anima) = self.pintar_pieza(ui, &pincel, tex, caja);
                if principal {
                    accion = orden.or(accion);
                    sobre_boton |= encima;
                }
                sigue |= anima;
                self.cajas.push((pieza.que, caja));
            }
        }
        let (desde, hasta) = self.sin_sombra.get();
        let formas = ui.ctx().graphics(|g| {
            let todas = g.get(ui.layer_id()).into_iter().flat_map(|l| l.all_entries()).enumerate().skip(debajo.0 + 1);
            todas.filter(|(i, _)| !(desde..hasta).contains(i)).map(|(_, f)| f.clone()).collect()
        });
        p.set(debajo, if e.opciones.sombras > 0 { self.sombras.de(ui.ctx(), formas, todo, k, e.opciones.sombras as f32 / 100.0) } else { Shape::Noop });
        self.lista_abierta &= principal && !matches!(e.fase, Fase::Comprobando | Fase::Abriendo);
        sigue |= seguir(&mut self.lista_vista, if self.lista_abierta { 1.0 } else { 0.0 }, dt, 18.0);
        if let Some(orden) = self.desplegar(ui, e, k, visible) {
            self.lista_abierta = false;
            accion = Some(orden);
        }
        sigue |= (t - self.nacida).as_secs_f32() < 2.0;
        Salida { sigue, accion, sobre_boton }
    }

    /// Cuánto está un elemento, de 0 a 1. Al irse encoge también su sitio, y los demás se acomodan.
    fn presencia(&self, pieza: &Pieza, e: &Estado, t: Instant) -> f32 {
        let o = &e.opciones;
        let espera = (t - self.nacida).as_secs_f32();
        let propia = match pieza.que {
            _ if !pieza.visible && pieza.que != Que::Clave => 0.0,
            Que::Clave if o.campo_siempre => 1.0,
            Que::Clave => self.despierta,
            Que::Musica => self.musica,
            Que::Avisos => (e.avisos.total > 0) as u8 as f32,
            Que::Intentos => (e.intentos.0 > 0) as u8 as f32 * (1.0 - self.despierta),
            Que::Clima => e.clima.is_some() as u8 as f32,
            Que::Frase => !o.frase.trim().is_empty() as u8 as f32,
            // Para quien no sabe qué hacer: tarda un poco en salir.
            Que::Pista if e.gracia => 1.0,
            Que::Pista => suave((espera - 1.2) / 0.8) * (1.0 - self.despierta) * if o.campo_siempre { 0.0 } else { 1.0 },
            Que::Energia => 1.0,
            Que::Usuario | Que::Sesion => e.acceso.is_some() as u8 as f32,
            Que::Reloj | Que::Fecha | Que::Saludo => 1.0,
        };
        propia * if pieza.en_todos && pieza.que != Que::Clave { 1.0 } else { self.foco }
    }

    /// Los elementos de una zona, con su sitio.
    fn colocar(&self, p: &Painter, e: &Estado, zona: Zona, todo: Rect, k: f32, t: Instant) -> Vec<(Pieza, Rect, f32)> {
        let mut filas: Vec<Vec<(Pieza, egui::Vec2, f32)>> = Vec::new();
        for pieza in e.opciones.piezas.iter().filter(|p| p.zona == zona) {
            let presencia = self.presencia(pieza, e, t);
            if presencia <= 0.0 {
                continue;
            }
            let pincel = Pincel { e, pieza, k: k * pieza.tamano as f32 / 100.0, alfa: presencia, t };
            let una = (*pieza, self.medir(p, &pincel), presencia);
            match filas.last_mut() {
                Some(fila) if pieza.junto => fila.push(una),
                _ => filas.push(vec![una]),
            }
        }
        // Lo que ocupa cada fila crece y encoge con sus elementos, incluida la separación.
        let hueco = 28.0 * k;
        let medidas: Vec<(f32, f32)> = filas
            .iter()
            .map(|f| (f.iter().map(|x| x.1.y).fold(0.0, f32::max), f.iter().map(|x| x.2).fold(0.0, f32::max)))
            .collect();
        let total: f32 = medidas.iter().map(|(alto, a)| (alto + hueco) * a).sum::<f32>() - hueco * medidas.iter().map(|m| m.1).fold(0.0, f32::max);
        let margen = e.opciones.margen as f32 * k;
        let mut y = match zona.fila {
            0 => todo.top() + margen,
            1 => todo.center().y - total / 2.0,
            _ => todo.bottom() - margen - total,
        };
        let mut salida = Vec::new();
        for (fila, (alto, presente)) in filas.into_iter().zip(medidas) {
            let entre = 42.0 * k;
            let ancho = fila.iter().map(|x| x.1.x).sum::<f32>() + entre * (fila.len() - 1) as f32;
            let mut x = match zona.columna {
                0 => todo.left() + margen,
                1 => todo.center().x - ancho / 2.0,
                _ => todo.right() - margen - ancho,
            };
            // Mientras aparece llega desde un poco más abajo.
            let medio = y + alto * presente / 2.0 + (1.0 - presente) * 14.0 * k;
            for (i, (pieza, medida, presencia)) in fila.into_iter().enumerate() {
                if i > 0 {
                    let pincel = Pincel { e, pieza: &pieza, k, alfa: presencia, t };
                    p.circle_filled(pos2(x - entre / 2.0, medio + 1.0 * k), 2.0 * k, pincel.color(0.5));
                }
                salida.push((pieza, Rect::from_min_size(pos2(x, medio - medida.y / 2.0), medida), presencia));
                x += medida.x + entre;
            }
            y += (alto + hueco) * presente;
        }
        salida
    }

    fn medir(&self, p: &Painter, c: &Pincel) -> egui::Vec2 {
        let o = &c.e.opciones;
        match c.pieza.que {
            Que::Reloj => {
                let r = self.reloj(p, c);
                let ancho = r.lineas.iter().map(|l| r.ancho(l)).fold(0.0, f32::max);
                vec2(ancho - 2.0 * r.lado, r.alto * (1.0 + ENTRE_LINEAS * (r.lineas.len() - 1) as f32))
            }
            Que::Musica => {
                let (titulo, artista) = self.cancion.as_ref().map_or_else(Default::default, |m| lineas_de_cancion(p, m, c));
                let texto = titulo.map_or(0.0, |g| g.size().x).max(artista.map_or(0.0, |g| g.size().x));
                let lado = if o.caratula { (84.0 + 18.0) * c.k } else { 0.0 };
                let botones = if o.controles { (42.0 * 3.0 + 12.0) * c.k } else { 0.0 };
                vec2(lado + texto + botones, if o.caratula { 84.0 } else { 52.0 } * c.k)
            }
            // En el centro el campo queda justo en medio; abajo no hace falta tanto aire.
            Que::Clave => {
                let arriba: f32 = if o.candado { 74.0 } else { 0.0 };
                let abajo = if c.pieza.zona.fila == 1 { arriba.max(44.0) } else { 44.0 };
                vec2(o.campo_ancho as f32, 58.0 + arriba + abajo) * c.k
            }
            Que::Clima | Que::Avisos | Que::Intentos => {
                let (icono, texto) = icono_y_texto(p, c);
                vec2(icono.size().x + 16.0 * c.k + texto.size().x, texto.size().y)
            }
            Que::Usuario | Que::Sesion => vec2(elegido(p, c).size().x + 24.0 * c.k, 38.0 * c.k),
            Que::Energia => vec2(BOTONES.len() as f32 * 44.0 - 14.0, 38.0) * c.k,
            _ => renglones(p, c).size(),
        }
    }

    fn pintar_pieza(&mut self, ui: &mut Ui, c: &Pincel, tex: &Texturas, caja: Rect) -> (Option<Accion>, bool, bool) {
        let p = ui.painter().clone();
        match c.pieza.que {
            Que::Reloj => self.pintar_reloj(&p, c, caja),
            Que::Musica => {
                if let Some(cancion) = self.cancion.clone() {
                    let (accion, encima) = self.tarjeta(ui, &cancion, tex.caratula, c, caja);
                    return (accion, encima, false);
                }
            }
            Que::Clave => return self.capsula(ui, c, caja),
            Que::Usuario | Que::Sesion => return (None, self.elegible(ui, c, caja), false),
            Que::Energia => {
                let (accion, encima) = energia(ui, c, caja);
                return (accion, encima, false);
            }
            Que::Clima | Que::Avisos | Que::Intentos => {
                let (icono, texto) = icono_y_texto(&p, c);
                p.galley(pos2(caja.left(), caja.center().y - icono.size().y / 2.0), icono, Color32::WHITE);
                p.galley(caja.right_top() - vec2(texto.size().x, 0.0), texto, Color32::WHITE);
            }
            _ => {
                let g = renglones(&p, c);
                // Con varios renglones, el texto se mide desde el lado al que se alinea.
                let x = [caja.left(), caja.center().x, caja.right()][c.pieza.zona.columna as usize];
                p.galley(pos2(x, caja.top()), g, Color32::WHITE);
            }
        }
        (None, false, false)
    }

    /// Quién entra o a qué sesión: al pulsarlo se despliega la lista, si hay de dónde elegir.
    fn elegible(&mut self, ui: &mut Ui, c: &Pincel, caja: Rect) -> bool {
        let p = ui.painter().clone();
        let g = elegido(&p, c);
        let varios = c.e.acceso.as_ref().is_some_and(|a| if c.pieza.que == Que::Sesion { a.sesiones.len() } else { a.usuarios.len() } > 1);
        p.galley(pos2(caja.left(), caja.center().y - g.size().y / 2.0), g, Color32::WHITE);
        if !varios {
            return false;
        }
        let (punta, l) = (pos2(caja.right() - 6.0 * c.k, caja.center().y + 3.5 * c.k), 5.0 * c.k);
        p.add(Shape::line(vec![punta - vec2(l, l), punta, punta + vec2(l, -l)], Stroke::new(2.0 * c.k, c.color(0.8))));
        let r = ui.interact(caja.expand2(vec2(14.0, 4.0) * c.k), ui.scope_id().with(("elegible", c.pieza.que)), Sense::click());
        if r.clicked() {
            self.lista_abierta = !(self.lista_abierta && self.lista.is_some_and(|l| l.0 == c.pieza.que));
        }
        // Mientras está abierta sigue a lo que la abrió.
        if r.clicked() || self.lista.is_some_and(|l| l.0 == c.pieza.que) {
            self.lista = Some((c.pieza.que, caja));
        }
        r.hovered()
    }

    fn desplegar(&self, ui: &mut Ui, e: &Estado, k: f32, visible: f32) -> Option<Accion> {
        let (que, caja) = self.lista.filter(|_| self.lista_vista > 0.0)?;
        let a = e.acceso.as_ref()?;
        let (nombres, puesto) = if que == Que::Sesion { (&a.sesiones, a.sesion) } else { (&a.usuarios, a.usuario) };
        let (p, c) = (ui.painter().clone(), &e.colores);
        let alfa = self.lista_vista * visible;
        let filas: Vec<_> = nombres.iter().map(|n| una_linea(&p, n, FontId::proportional(18.0 * k), c.texto.gamma_multiply(alfa), 420.0 * k)).collect();
        let (fila, aire) = (40.0 * k, 6.0 * k);
        let ancho = filas.iter().map(|g| g.size().x).fold(0.0, f32::max) + 56.0 * k;
        let arriba = caja.bottom() + 10.0 * k - (1.0 - self.lista_vista) * 8.0 * k;
        let panel = Rect::from_min_size(pos2(caja.right() + 14.0 * k - ancho, arriba), vec2(ancho, fila * filas.len() as f32 + 2.0 * aire));
        let radio = CornerRadius::same((14.0 * k) as u8);
        let sombra = egui::Shadow { offset: [0, (6.0 * k) as i8], blur: (26.0 * k) as u8, spread: 0, color: Color32::from_black_alpha(90).gamma_multiply(alfa) };
        p.add(sombra.as_shape(panel, radio));
        p.rect(panel, radio, c.panel.gamma_multiply(0.96 * alfa), Stroke::new(1.0 * k, c.texto.gamma_multiply(0.14 * alfa)), StrokeKind::Inside);
        let mut accion = None;
        // Que un clic en el borde no llegue al fondo.
        ui.interact(panel, ui.scope_id().with("lista"), Sense::click());
        for (i, g) in filas.into_iter().enumerate() {
            let zona = Rect::from_min_size(panel.min + vec2(aire, aire + i as f32 * fila), vec2(ancho - 2.0 * aire, fila));
            let r = ui.interact(zona, ui.scope_id().with(("fila", i)), Sense::click());
            if r.hovered() {
                p.rect_filled(zona, 9.0 * k, c.texto.gamma_multiply(0.10 * alfa));
            }
            if i == puesto {
                p.circle_filled(pos2(zona.left() + 15.0 * k, zona.center().y), 3.6 * k, c.acento.gamma_multiply(alfa));
            }
            p.galley(pos2(zona.left() + 30.0 * k, zona.center().y - g.size().y / 2.0), g, Color32::WHITE);
            if r.clicked() && self.lista_abierta {
                accion = Some(if que == Que::Sesion { Accion::Sesion(i) } else { Accion::Usuario(i) });
            }
        }
        accion
    }

    /// Anota si cambió la hora. Devuelve si alguna cifra se está moviendo.
    fn contar_hora(&mut self, o: &Opciones, t: Instant) -> bool {
        let hora = hora(o);
        if hora != self.hora {
            self.hora_previa = std::mem::replace(&mut self.hora, hora);
            // Si cambió el formato no hay de qué cifra a cuál moverse.
            self.cambio = (self.hora_previa.len() == self.hora.len()).then_some(t);
        }
        if self.cambio.is_some_and(|c| (t - c).as_secs_f32() >= GIRO) {
            self.cambio = None;
        }
        self.cambio.is_some()
    }

    fn reloj(&self, p: &Painter, c: &Pincel) -> Reloj {
        let letra = fuente(RELOJ, 148.0 * c.k);
        let una = |x: char| p.layout_no_wrap(x.into(), letra.clone(), Color32::WHITE);
        let cero = una('0');
        let celda = ('0'..='9').map(|x| una(x).size().x).fold(0.0, f32::max);
        // Se mide la tinta y no el renglón: cada tipografía deja un aire distinto.
        let tinta = cero.mesh_bounds;
        let lineas = if c.e.opciones.apilado { self.hora.split(':').map(str::to_owned).collect() } else { vec![self.hora.clone()] };
        Reloj {
            celda,
            dos_puntos: una(':').size().x,
            aire: tinta.top(),
            alto: tinta.height(),
            lado: (celda - cero.size().x) / 2.0 + tinta.left(),
            letra,
            lineas,
        }
    }

    /// Las cifras tienen todas el mismo ancho, y la que cambia sube mientras entra la nueva.
    fn pintar_reloj(&self, p: &Painter, c: &Pincel, caja: Rect) {
        let r = self.reloj(p, c);
        let avance = self.cambio.map_or(1.0, |x| (c.t - x).as_secs_f32() / GIRO);
        let color = c.color(1.0);
        let previa: Vec<char> = self.hora_previa.chars().collect();
        let mut n = 0;
        for (i, linea) in r.lineas.iter().enumerate() {
            let arriba = caja.top() - r.aire + i as f32 * r.alto * ENTRE_LINEAS;
            let sobra = caja.width() + 2.0 * r.lado - r.ancho(linea);
            let mut x = caja.left() - r.lado + sobra * c.pieza.zona.columna as f32 / 2.0;
            for cifra in linea.chars() {
                if cifra == ':' {
                    // Centrados a la altura de las cifras, no sobre la línea base.
                    let g = p.layout_no_wrap(":".into(), r.letra.clone(), color.gamma_multiply(0.85));
                    let tinta = g.mesh_bounds;
                    p.galley(pos2(x, caja.top() + i as f32 * r.alto * ENTRE_LINEAS + r.alto / 2.0 - tinta.center().y), g, Color32::WHITE);
                    x += r.dos_puntos;
                } else {
                    let centro = x + r.celda / 2.0;
                    let antes = previa.get(n).copied().unwrap_or(cifra);
                    let una = |x: char, baja: f32, a: f32| {
                        texto(p, pos2(centro, arriba + baja), Align2::CENTER_TOP, x, r.letra.clone(), color.gamma_multiply(a));
                    };
                    if avance < 1.0 && antes != cifra {
                        let (a, salto) = (suave(avance), r.letra.size * 0.28);
                        una(antes, -salto * a, 1.0 - a);
                        una(cifra, salto * (1.0 - a), a);
                    } else {
                        una(cifra, 0.0, 1.0);
                    }
                    x += r.celda;
                }
                n += 1;
            }
            // En dos líneas, los dos puntos no se dibujan pero siguen contando.
            n += c.e.opciones.apilado as usize;
        }
    }

    /// Carátula, título y controles.
    fn tarjeta(&self, ui: &mut Ui, m: &Cancion, caratula: Option<TextureId>, c: &Pincel, caja: Rect) -> (Option<Accion>, bool) {
        let p = ui.painter().clone();
        let (k, o) = (c.k, &c.e.opciones);
        let color = |a: f32| c.color(a);
        let mut accion = None;
        let mut encima = false;

        let paso = 42.0 * k;
        let y = caja.center().y;
        let botones: &[&'static str] = if o.controles { &["next", "play-pause", "previous"] } else { &[] };
        for (i, &orden) in botones.iter().enumerate() {
            let centro = pos2(caja.right() - paso * (i as f32 + 0.5) + 8.0 * k, y);
            let r = ui.interact(Rect::from_center_size(centro, vec2(paso, paso)), ui.scope_id().with(orden), Sense::click());
            if r.hovered() {
                encima = true;
                p.circle_filled(centro, paso / 2.0, color(0.14));
            }
            if r.clicked() {
                accion = Some(Accion::Musica(orden));
            }
            let brillo = color(if r.hovered() { 1.0 } else { 0.8 });
            match orden {
                "play-pause" if m.suena => {
                    for lado in [-1.0, 1.0] {
                        p.rect_filled(Rect::from_center_size(centro + vec2(lado * 4.5 * k, 0.0), vec2(5.0, 18.0) * k), 1.5 * k, brillo);
                    }
                }
                "play-pause" => triangulo(&p, centro + vec2(1.5 * k, 0.0), 9.5 * k, 1.0, brillo),
                _ => {
                    let sentido = if orden == "next" { 1.0 } else { -1.0 };
                    triangulo(&p, centro - vec2(sentido * 1.5 * k, 0.0), 7.0 * k, sentido, brillo);
                    p.rect_filled(Rect::from_center_size(centro + vec2(sentido * 7.0 * k, 0.0), vec2(2.6, 13.0) * k), 1.0 * k, brillo);
                }
            }
        }

        let lado = caja.height();
        let x = caja.left() + if o.caratula { lado + 18.0 * k } else { 0.0 };
        let (titulo, artista) = lineas_de_cancion(&p, m, c);
        let alto = [&titulo, &artista].into_iter().flatten().map(|g| g.size().y).sum::<f32>() + if artista.is_some() { 3.0 * k } else { 0.0 };
        let mut arriba = y - alto / 2.0;
        for g in [titulo, artista].into_iter().flatten() {
            let alto = g.size().y;
            p.galley(pos2(x, arriba), g, Color32::WHITE);
            arriba += alto + 3.0 * k;
        }
        if !o.caratula {
            return (accion, encima);
        }
        let marco = Rect::from_min_size(caja.min, vec2(lado, lado));
        let radio = CornerRadius::same((14.0 * k) as u8);
        match caratula {
            Some(id) => {
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                p.add(RectShape::filled(marco, radio, Color32::WHITE.gamma_multiply(c.alfa)).with_texture(id, uv));
            }
            None => {
                p.rect_filled(marco, radio, color(0.14));
                p.text(marco.center(), Align2::CENTER_CENTER, "\u{f075a}", fuente(ICONOS, 36.0 * k), color(0.8));
            }
        }
        (accion, encima)
    }

    fn capsula(&self, ui: &mut Ui, pincel: &Pincel, sitio: Rect) -> (Option<Accion>, bool, bool) {
        let p = ui.painter().clone();
        let Pincel { e, k, alfa, t, .. } = *pincel;
        let (c, o) = (&e.colores, &e.opciones);
        let pasado = (t - e.desde).as_secs_f32();
        let error = matches!(e.fase, Fase::Error(_));
        let mut anima = false;
        let mut accion = None;
        let mut encima = false;

        let sacudida = if error && pasado < 0.6 {
            anima = true;
            (pasado * 40.0).sin() * (-pasado * 7.0).exp() * 14.0 * k
        } else {
            0.0
        };
        // Al abrir, el candado se queda un instante a la vista mientras lo demás se va.
        let resto = if e.fase == Fase::Abriendo { alfa * (1.0 - suave(pasado / 0.18)) } else { alfa };
        let arriba = if o.candado { 74.0 * k } else { sitio.height() / 2.0 - 29.0 * k };
        let arriba = if pincel.pieza.zona.fila == 1 { arriba } else { arriba.min(if o.candado { 74.0 * k } else { 0.0 }) };
        let centro = pos2(sitio.center().x + sacudida, sitio.top() + arriba + 29.0 * k);
        let medida = vec2(o.campo_ancho as f32, 58.0) * k;
        let caja = Rect::from_center_size(centro, medida);

        // ---- candado
        let tono = if error { c.error.gamma_multiply(alfa) } else { pincel.color(1.0) };
        let abierto = if e.fase == Fase::Abriendo { rebote(pasado / 0.18) } else { 0.0 };
        if o.candado {
            candado(&p, pos2(centro.x, caja.top() - 52.0 * k), k, tono, abierto);
        }

        // ---- caja
        let inicio = p.add(Shape::Noop).0;
        let borde = if error { c.error.gamma_multiply(0.9) } else { c.texto.gamma_multiply(0.16) };
        let radio = if o.campo == Forma::Recta { 12.0 * k } else { medida.y / 2.0 };
        let trazo = Stroke::new(1.5 * k, borde.gamma_multiply(resto));
        // Sobre el fondo, sin caja, los puntos van del color del fondo de pantalla y no del panel.
        let (tinta, tenue) = if o.campo == Forma::Linea { (pincel.color(1.0), pincel.color(0.7)) } else { (c.texto, c.tenue) };
        if o.campo == Forma::Linea {
            let color = if error { c.error.gamma_multiply(resto) } else { pincel.color(0.55 + 0.45 * self.boton) };
            p.line_segment([caja.left_bottom() - vec2(0.0, 4.0 * k), caja.right_bottom() - vec2(0.0, 4.0 * k)], Stroke::new(2.0 * k, color));
        } else {
            p.rect(caja, radio, c.panel.gamma_multiply(0.62 * resto), trazo, StrokeKind::Inside);
        }

        // ---- puntos: centrados, y al llenarse corren hacia la izquierda
        let hueco = Rect::from_min_max(caja.min + vec2(medida.y * 1.15, 0.0), caja.max - vec2(medida.y * 1.15, 0.0));
        let vacio = (1.0 - self.puntos).clamp(0.0, 1.0);
        if vacio > 0.0 && e.fase != Fase::Abriendo {
            let dice = Some(o.texto_campo.trim()).filter(|x| !x.is_empty()).unwrap_or(Que::Clave.nombre());
            p.text(centro, Align2::CENTER_CENTER, dice, FontId::proportional(18.0 * k), tenue.gamma_multiply(resto * vacio * 0.9));
        }
        let separacion = 19.0 * k;
        let recorte = p.with_clip_rect(hueco);
        let ancho = (self.puntos - 1.0).max(0.0) * separacion;
        let primero = if ancho + 12.0 * k > hueco.width() { hueco.right() - 6.0 * k - ancho } else { centro.x - ancho / 2.0 };
        let latido = e.fase == Fase::Comprobando;
        for (i, nacido) in e.letras.iter().enumerate() {
            let edad = (t - *nacido).as_secs_f32();
            anima |= edad < 0.2;
            let x = primero + i as f32 * separacion;
            if x < hueco.left() - separacion {
                continue;
            }
            let borde = ((x - hueco.left()) / (separacion * 1.5)).clamp(0.0, 1.0);
            let brillo = if latido { 0.55 + 0.35 * (pasado * 7.0 - i as f32 * 0.55).sin() } else { 1.0 };
            recorte.circle_filled(pos2(x, centro.y), 5.2 * k * rebote(edad / 0.2), tinta.gamma_multiply(resto * borde * brillo));
        }

        // ---- botón de entrar, o la espera
        let boton = pos2(caja.right() - medida.y / 2.0, centro.y);
        if e.fase == Fase::Comprobando {
            anima = true;
            let giro = pasado * 6.0;
            let puntos = (0..=28).map(|i| boton + egui::Vec2::angled(giro + i as f32 / 28.0 * 1.35 * PI) * 11.0 * k).collect();
            p.add(Shape::line(puntos, Stroke::new(2.6 * k, c.acento.gamma_multiply(resto))));
        } else if self.boton > 0.0 {
            let radio = medida.y * 0.36 * self.boton;
            let r = ui.interact(Rect::from_center_size(boton, vec2(medida.y, medida.y)), ui.scope_id().with("entrar"), Sense::click());
            encima = r.hovered();
            if r.clicked() && !e.letras.is_empty() {
                accion = Some(Accion::Enviar);
            }
            let a = resto * self.boton;
            p.circle_filled(boton, radio, c.acento.gamma_multiply(a * if encima { 1.0 } else { 0.9 }));
            let trazo = Stroke::new(2.4 * k, c.sobre_acento.gamma_multiply(a));
            let l = 7.0 * k;
            p.line_segment([boton - vec2(l, 0.0), boton + vec2(l, 0.0)], trazo);
            p.add(Shape::line(vec![boton + vec2(l * 0.1, -l * 0.9), boton + vec2(l, 0.0), boton + vec2(l * 0.1, l * 0.9)], trazo));
        }

        if o.campo != Forma::Linea {
            self.sin_sombra.set((inicio, p.add(Shape::Noop).0));
        }

        // ---- mensajes
        let bajo = pos2(centro.x - sacudida, caja.bottom() + 20.0 * k);
        if let Fase::Error(motivo) = &e.fase {
            let a = suave(pasado / 0.2);
            // Lo que dice PAM puede ser largo.
            let mut job = LayoutJob::simple(motivo.clone(), FontId::proportional(18.0 * k), c.error.gamma_multiply(resto * a), 620.0 * k);
            job.halign = egui::Align::Center;
            p.galley(bajo, p.layout_job(job), Color32::WHITE);
        } else if self.mayus > 0.0 {
            p.text(
                bajo,
                Align2::CENTER_TOP,
                crate::idioma::t("Bloq Mayús está activado", "Caps Lock is on"),
                FontId::proportional(18.0 * k),
                pincel.color(resto * self.mayus * 0.9),
            );
        }
        (accion, encima, anima)
    }
}

impl Reloj {
    fn ancho(&self, linea: &str) -> f32 {
        linea.chars().map(|x| if x == ':' { self.dos_puntos } else { self.celda }).sum()
    }
}

/// Fecha, saludo, frase y ayuda: texto en uno o varios renglones, alineado hacia su lado de la pantalla.
fn renglones(p: &Painter, c: &Pincel) -> Arc<egui::Galley> {
    let o = &c.e.opciones;
    let (que, letra, brillo) = match c.pieza.que {
        Que::Fecha => (fecha(o.fecha), FontId::proportional(23.0 * c.k), 0.95),
        Que::Saludo => (saludo(c.e), fuente(FUERTE, 30.0 * c.k), 1.0),
        Que::Frase => (o.frase.trim().to_owned(), FontId::proportional(21.0 * c.k), 0.9),
        _ if c.e.gracia => {
            (t("Mueve el ratón para volver", "Move the mouse to come back").into(), FontId::proportional(18.0 * c.k), 0.7)
        }
        _ => (t("Escribe tu contraseña para entrar", "Type your password to unlock").into(), FontId::proportional(18.0 * c.k), 0.7),
    };
    let mut job = LayoutJob::simple(que, letra, c.color(brillo), 760.0 * c.k);
    job.halign = [egui::Align::LEFT, egui::Align::Center, egui::Align::RIGHT][c.pieza.zona.columna as usize];
    p.layout_job(job)
}

const BOTONES: [Energia; 3] = [Energia::Suspender, Energia::Reiniciar, Energia::Apagar];

/// El tamaño de todo, sobre una pantalla de 1080. En un monitor vertical manda el ancho, para que lo de los lados quepa.
pub fn escala(pantalla: egui::Vec2) -> f32 {
    (pantalla.y / 1080.0).min(pantalla.x / 1400.0).clamp(0.3, 2.5)
}

fn energia(ui: &mut Ui, c: &Pincel, caja: Rect) -> (Option<Accion>, bool) {
    let p = ui.painter().clone();
    let (k, mut accion, mut encima) = (c.k, None, false);
    // El nombre sale debajo, o encima si está al pie de la pantalla; y hacia dentro.
    let Zona { fila, columna } = c.pieza.zona;
    let y = if fila == 2 { caja.top() - 8.0 * k } else { caja.bottom() + 8.0 * k };
    let x = [caja.left(), caja.center().x, caja.right()][columna as usize];
    let ancla = Align2([
        [egui::Align::Min, egui::Align::Center, egui::Align::Max][columna as usize],
        if fila == 2 { egui::Align::Max } else { egui::Align::Min },
    ]);
    for (i, que) in BOTONES.into_iter().enumerate() {
        let nombre = match que {
            Energia::Suspender => t("Suspender", "Suspend"),
            Energia::Reiniciar => t("Reiniciar", "Restart"),
            Energia::Apagar => t("Apagar", "Power off"),
        };
        let centro = pos2(caja.left() + (15.0 + 44.0 * i as f32) * k, caja.center().y);
        let r = ui.interact(Rect::from_center_size(centro, vec2(44.0, 44.0) * k), ui.scope_id().with(nombre), Sense::click());
        let color = c.color(if r.hovered() { 1.0 } else { 0.8 });
        if r.hovered() {
            encima = true;
            p.circle_filled(centro, 20.0 * k, c.color(0.14));
            texto(&p, pos2(x, y), ancla, nombre, FontId::proportional(16.0 * k), c.color(0.9));
        }
        if r.clicked() && !matches!(c.e.fase, Fase::Comprobando | Fase::Abriendo) {
            accion = Some(Accion::Energia(que));
        }
        let trazo = Stroke::new(2.2 * k, color);
        let arco = |centro: Pos2, radio: f32, de: f32, a: f32| (0..=32).map(|n| centro + egui::Vec2::angled(de + (a - de) * n as f32 / 32.0) * radio * k).collect::<Vec<_>>();
        match que {
            // Una luna: un círculo de radio 9 mordido por otro de radio 7, con su centro 5 arriba a la derecha.
            Energia::Suspender => {
                let corte = ((81.0 + 25.0 - 49.0) / 90.0f32).acos();
                let mut puntos = arco(centro, 9.0, -PI / 4.0 + corte, 1.75 * PI - corte);
                let otro = centro + egui::Vec2::angled(-PI / 4.0) * 5.0 * k;
                let (a, b) = ((puntos[0] - otro).angle(), (puntos[32] - otro).angle());
                puntos.extend(&arco(otro, 7.0, b + if b < a { TAU } else { 0.0 }, a)[1..32]);
                p.add(Shape::closed_line(puntos, trazo));
            }
            Energia::Reiniciar => {
                let punta = centro + vec2(8.4, -3.8) * k;
                p.add(Shape::line(arco(centro, 9.2, 0.13 * PI - TAU, -0.135 * PI), trazo));
                p.add(Shape::line(vec![punta + vec2(0.0, -5.2) * k, punta, punta + vec2(-5.2, 0.0) * k], trazo));
            }
            Energia::Apagar => {
                p.add(Shape::line(arco(centro, 8.6, -0.28 * PI, 1.28 * PI), trazo));
                p.line_segment([centro - vec2(0.0, 10.5) * k, centro - vec2(0.0, 1.0) * k], trazo);
            }
        }
    }
    (accion, encima)
}

/// El nombre del usuario o de la sesión que está puesta.
fn elegido(p: &Painter, c: &Pincel) -> Arc<egui::Galley> {
    let nombre = c.e.acceso.as_ref().and_then(|a| if c.pieza.que == Que::Sesion { a.sesiones.get(a.sesion) } else { a.usuarios.get(a.usuario) });
    una_linea(p, nombre.map_or("", |n| n), FontId::proportional(19.0 * c.k), c.color(0.9), 420.0 * c.k)
}

fn icono_y_texto(p: &Painter, c: &Pincel) -> (Arc<egui::Galley>, Arc<egui::Galley>) {
    let (icono, que, brillo) = match (&c.pieza.que, &c.e.clima) {
        (Que::Clima, Some(clima)) => (clima.icono.clone(), clima.texto.clone(), 0.85),
        (Que::Intentos, _) => ("\u{f0026}".into(), intentos(&c.e.intentos), 0.9),
        _ => ("\u{f009a}".into(), avisos(&c.e.avisos, c.e.opciones.avisos_de), 0.9),
    };
    let (alto, icono_alto) = if c.pieza.que == Que::Clima { (23.0, 25.0) } else { (19.0, 21.0) };
    let color = c.color(brillo);
    (p.layout_no_wrap(icono, fuente(ICONOS, icono_alto * c.k), color), p.layout_no_wrap(que, FontId::proportional(alto * c.k), color))
}

fn lineas_de_cancion(p: &Painter, m: &Cancion, c: &Pincel) -> (Option<Arc<egui::Galley>>, Option<Arc<egui::Galley>>) {
    let una = |que: &str, letra: FontId, a: f32| (!que.is_empty()).then(|| una_linea(p, que, letra, c.color(a), 330.0 * c.k));
    (una(&m.titulo, fuente(FUERTE, 21.0 * c.k), 1.0), una(&m.artista, FontId::proportional(17.0 * c.k), 0.85))
}

fn texto(p: &Painter, donde: Pos2, ancla: Align2, que: impl ToString, letra: FontId, color: Color32) {
    let g = p.layout_no_wrap(que.to_string(), letra, color);
    p.galley(ancla.anchor_size(donde, g.size()).min, g, Color32::WHITE);
}

fn una_linea(p: &Painter, texto: &str, letra: FontId, color: Color32, ancho: f32) -> Arc<egui::Galley> {
    let mut job = LayoutJob::single_section(texto.to_owned(), TextFormat::simple(letra, color));
    job.wrap = TextWrapping { max_width: ancho, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    p.layout_job(job)
}

fn triangulo(p: &Painter, centro: Pos2, radio: f32, sentido: f32, color: Color32) {
    let puntos = vec![
        centro + vec2(sentido * radio, 0.0),
        centro + vec2(-sentido * radio * 0.7, radio),
        centro + vec2(-sentido * radio * 0.7, -radio),
    ];
    p.add(Shape::convex_polygon(puntos, color, Stroke::NONE));
}

/// `abierto` de 0 a 1 levanta el arco.
fn candado(p: &Painter, centro: Pos2, k: f32, color: Color32, abierto: f32) {
    let cuerpo = Rect::from_center_size(centro + vec2(0.0, 7.0 * k), vec2(27.0, 21.0) * k);
    p.rect_filled(cuerpo, 5.0 * k, color);
    let radio = 8.0 * k;
    let sube = abierto * 6.0 * k;
    let y = cuerpo.top() - 4.0 * k - sube;
    let mut arco = vec![pos2(centro.x - radio, cuerpo.top())];
    arco.extend((0..=20).map(|i| pos2(centro.x, y) + egui::Vec2::angled(PI + i as f32 / 20.0 * (TAU / 2.0)) * radio));
    arco.push(pos2(centro.x + radio, cuerpo.top() - sube));
    p.add(Shape::line(arco, Stroke::new(3.2 * k, color)));
}
