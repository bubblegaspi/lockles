//! Lo que se ve. `Estado` es común a todos los monitores; `Vista` guarda las animaciones de cada uno.

use crate::musica::Cancion;
use crate::opciones::{Desenfocar, Lugar, Opciones};
use crate::tema::{Clima, Colores};
use egui::epaint::RectShape;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind,
    TextureId, Ui, pos2, vec2,
};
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
    pub clima: Option<Clima>,
    pub avisos: u64,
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
    ultimo: Instant,
    despierta: f32,
    puntos: f32,
    boton: f32,
    musica: f32,
    mayus: f32,
    cancion: Option<Cancion>,
    hora: [char; 4],
    hora_previa: [char; 4],
    cambio: Option<Instant>,
}

pub struct Salida {
    pub sigue: bool,
    pub accion: Option<Accion>,
    pub sobre_boton: bool,
}

const RELOJ: &str = "reloj";
const FUERTE: &str = "fuerte";
const ICONOS: &str = "iconos";

pub fn tipografias(extra: Option<Arc<FontData>>) -> FontDefinitions {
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

pub struct Ahora {
    pub hora: [char; 4],
    pub fecha: String,
}

pub fn ahora() -> Ahora {
    const DIAS: [&str; 7] = ["Domingo", "Lunes", "Martes", "Miércoles", "Jueves", "Viernes", "Sábado"];
    const MESES: [&str; 12] =
        ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];
    // SAFETY: localtime_r solo escribe en `tm`.
    let tm = unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm
    };
    let cifra = |n: i32| char::from(b'0' + n as u8);
    Ahora {
        hora: [cifra(tm.tm_hour / 10), cifra(tm.tm_hour % 10), cifra(tm.tm_min / 10), cifra(tm.tm_min % 10)],
        fecha: format!("{}, {} de {}", DIAS[tm.tm_wday as usize], tm.tm_mday, MESES[tm.tm_mon as usize]),
    }
}

impl Vista {
    pub fn nueva() -> Self {
        let (t, hora) = (Instant::now(), ahora().hora);
        Self {
            nacida: t,
            foco: 0.0,
            video: 0.0,
            ultimo: t,
            despierta: 0.0,
            puntos: 0.0,
            boton: 0.0,
            musica: 0.0,
            mayus: 0.0,
            cancion: None,
            hora,
            hora_previa: hora,
            cambio: None,
        }
    }

    /// Cuánto se ve del fondo animado, de 0 a 1.
    pub fn video(&self) -> f32 {
        self.video
    }

    /// `principal`: el monitor donde se escribe; los demás solo muestran el fondo y la hora.
    pub fn pintar(&mut self, ui: &mut Ui, e: &Estado, principal: bool, tex: &Texturas) -> Salida {
        let t = Instant::now();
        // Tras un rato quieta, la primera animación no debe dar un salto.
        let dt = (t - self.ultimo).as_secs_f32().min(1.0 / 30.0);
        self.ultimo = t;
        let todo = ui.max_rect();
        let k = (todo.height() / 1080.0).clamp(0.3, 2.5);
        let p = ui.painter().clone();
        let mut accion = None;
        let mut sobre_boton = false;

        let abriendo = e.fase == Fase::Abriendo;
        let mut sigue = seguir(&mut self.despierta, if e.despierto { 1.0 } else { 0.0 }, dt, 11.0);
        sigue |= seguir(&mut self.puntos, e.letras.len() as f32, dt, 20.0);
        sigue |= seguir(&mut self.boton, if e.letras.is_empty() { 0.0 } else { 1.0 }, dt, 16.0);
        sigue |= seguir(&mut self.mayus, if e.mayus { 1.0 } else { 0.0 }, dt, 14.0);
        sigue |= seguir(&mut self.musica, if e.cancion.is_some() && e.opciones.musica { 1.0 } else { 0.0 }, dt, 9.0);
        if e.cancion.is_some() {
            self.cancion.clone_from(&e.cancion);
        }

        sigue |= seguir(&mut self.video, if tex.video_visible { 1.0 } else { 0.0 }, dt, 7.0);

        let entrada = suave((t - self.nacida).as_secs_f32() / 0.35);
        sigue |= entrada < 1.0 || abriendo;
        let salida = if abriendo { 1.0 - suave((t - e.desde).as_secs_f32() / 0.22) } else { 1.0 };
        let visible = entrada * salida;

        // ---- fondo
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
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
        if ui.interact(todo, ui.scope_id().with("fondo"), Sense::click()).clicked() {
            accion = Some(Accion::Despertar);
        }

        // ---- hora, fecha y clima
        let margen = 64.0 * k;
        let base = todo.bottom() - 68.0 * k;
        let sobre = |a: f32| e.colores.sobre_fondo.gamma_multiply(a * visible);
        let centrado = e.opciones.reloj == Lugar::Centro;
        let medida = 148.0 * k * e.opciones.tamano as f32 / 100.0;
        let base_reloj = if centrado { todo.top() + todo.height() * 0.3 } else { base };
        let ancla = if centrado { todo.center().x } else { todo.left() + margen };
        sigue |= self.reloj(&p, pos2(ancla, base_reloj), centrado, medida, sobre(1.0), t);

        let letra = FontId::proportional(23.0 * k);
        let fecha = p.layout_no_wrap(ahora().fecha, letra.clone(), sobre(0.95));
        let clima = e.clima.as_ref().filter(|_| e.opciones.clima).map(|c| {
            (p.layout_no_wrap(c.icono.clone(), fuente(ICONOS, 25.0 * k), sobre(0.8)), p.layout_no_wrap(c.texto.clone(), letra, sobre(0.8)))
        });
        let (al_punto, al_icono, al_texto) = (22.0 * k, 20.0 * k, 17.0 * k);
        let ancho = fecha.size().x + clima.as_ref().map_or(0.0, |(i, c)| al_punto + al_icono + i.size().x + al_texto + c.size().x);
        let linea = base_reloj - medida * 0.727 - 30.0 * k;
        let medio = linea - fecha.size().y / 2.0;
        let mut x = if centrado { ancla - ancho / 2.0 } else { ancla + 7.0 * k };
        let mut poner = |g: Arc<egui::Galley>, hueco: f32| {
            x += hueco;
            let medida = g.size();
            con_sombra(&p, pos2(x, medio - medida.y / 2.0), g, k);
            x += medida.x;
            x
        };
        let fin = poner(fecha, 0.0);
        if let Some((icono, texto)) = clima {
            p.circle_filled(pos2(fin + al_punto, medio + 1.0 * k), 2.0 * k, sobre(0.5));
            poner(icono, al_punto + al_icono);
            poner(texto, al_texto);
        }

        let foco = if principal { 1.0 } else { 0.0 };
        if (t - self.nacida).as_secs_f32() < 0.3 {
            self.foco = foco; // recién bloqueado todavía no se sabe dónde está el ratón: sin transición
        }
        sigue |= seguir(&mut self.foco, foco, dt, 9.0);
        if self.foco > 0.0 {
            let (visible, foco) = (visible * self.foco, self.foco);
            let sobre = |a: f32| e.colores.sobre_fondo.gamma_multiply(a * visible);
            let base = base + (1.0 - foco) * 16.0 * k;
            // ---- música y avisos
            let derecha = todo.right() - margen;
            let mut arriba = base;
            if self.musica > 0.0
                && let Some(c) = self.cancion.clone()
            {
                let alfa = visible * self.musica;
                let (alto, orden, encima) = self.tarjeta(ui, &c, tex.caratula, e, pos2(derecha, base + (1.0 - self.musica) * 14.0 * k), k, alfa);
                if principal {
                    accion = orden.or(accion);
                    sobre_boton |= encima;
                }
                arriba -= (alto + 26.0 * k) * self.musica;
            }
            if e.avisos > 0 && e.opciones.avisos {
                let cuantos = format!("{} aviso{} sin leer", e.avisos, if e.avisos == 1 { "" } else { "s" });
                let r = texto(&p, pos2(derecha, arriba), Align2::RIGHT_BOTTOM, cuantos, FontId::proportional(19.0 * k), sobre(0.9), k);
                texto(&p, pos2(r.left() - 15.0 * k, r.center().y), Align2::RIGHT_CENTER, "\u{f009a}", fuente(ICONOS, 21.0 * k), sobre(0.9), k);
            }

            // ---- pista para quien no sabe qué hacer
            let espera = (t - self.nacida).as_secs_f32();
            let pista = suave((espera - 1.2) / 0.8) * (1.0 - self.despierta);
            sigue |= espera < 2.0;
            if pista > 0.0 && e.opciones.pista {
                let frase = "Escribe tu contraseña para entrar";
                texto(&p, pos2(todo.center().x, base), Align2::CENTER_BOTTOM, frase, FontId::proportional(18.0 * k), sobre(0.7 * pista), k);
            }

            // ---- contraseña
            if self.despierta > 0.0 {
                let (orden, encima, anima) = self.capsula(ui, e, todo.center(), k, entrada * self.despierta * foco, t);
                if principal {
                    accion = orden.or(accion);
                    sobre_boton |= encima;
                }
                sigue |= anima;
            }
        }
        Salida { sigue, accion, sobre_boton }
    }

    /// Las cifras tienen todas el mismo ancho, y la que cambia sube mientras entra la nueva.
    fn reloj(&mut self, p: &Painter, origen: Pos2, centrado: bool, medida: f32, color: Color32, t: Instant) -> bool {
        let hora = ahora().hora;
        if hora != self.hora {
            self.hora_previa = self.hora;
            self.hora = hora;
            self.cambio = Some(t);
        }
        let avance = self.cambio.map_or(1.0, |c| (t - c).as_secs_f32() / 0.55);
        if avance >= 1.0 {
            self.cambio = None;
        }
        let letra = fuente(RELOJ, medida);
        let k = medida / 80.0; // la sombra crece con las cifras
        let ancho = |c: char| p.layout_no_wrap(c.into(), letra.clone(), color).size().x;
        let celda = ('0'..='9').map(ancho).fold(0.0, f32::max);
        let dos_puntos = ancho(':');
        let arriba = origen.y - medida * 0.969;
        let mut x = origen.x - if centrado { (celda * 4.0 + dos_puntos) / 2.0 } else { 0.0 };
        for i in 0..4 {
            if i == 2 {
                // Centrados a la altura de las cifras, no sobre la línea base.
                texto(p, pos2(x + dos_puntos / 2.0, arriba - medida * 0.075), Align2::CENTER_TOP, ':', letra.clone(), color.gamma_multiply(0.85), k);
                x += dos_puntos;
            }
            let centro = x + celda / 2.0;
            if avance < 1.0 && self.hora[i] != self.hora_previa[i] {
                let a = suave(avance);
                let salto = medida * 0.28;
                texto(p, pos2(centro, arriba - salto * a), Align2::CENTER_TOP, self.hora_previa[i], letra.clone(), color.gamma_multiply(1.0 - a), k);
                texto(p, pos2(centro, arriba + salto * (1.0 - a)), Align2::CENTER_TOP, self.hora[i], letra.clone(), color.gamma_multiply(a), k);
            } else {
                texto(p, pos2(centro, arriba), Align2::CENTER_TOP, self.hora[i], letra.clone(), color, k);
            }
            x += celda;
        }
        avance < 1.0
    }

    #[allow(clippy::too_many_arguments)]
    /// Carátula, título y controles, apoyados en la esquina `esquina` (abajo a la derecha).
    fn tarjeta(
        &self,
        ui: &mut Ui,
        c: &Cancion,
        caratula: Option<TextureId>,
        e: &Estado,
        esquina: Pos2,
        k: f32,
        alfa: f32,
    ) -> (f32, Option<Accion>, bool) {
        let p = ui.painter().clone();
        let lado = 84.0 * k;
        let color = |a: f32| e.colores.sobre_fondo.gamma_multiply(a * alfa);
        let mut accion = None;
        let mut encima = false;

        let paso = 42.0 * k;
        let y = esquina.y - lado / 2.0;
        for (i, orden) in ["next", "play-pause", "previous"].into_iter().enumerate() {
            let centro = pos2(esquina.x - paso * (i as f32 + 0.5) + 8.0 * k, y);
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
                "play-pause" if c.suena => {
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

        let derecha = esquina.x - paso * 3.0 - 12.0 * k;
        let titulo = una_linea(&p, &c.titulo, fuente(FUERTE, 21.0 * k), color(1.0), 330.0 * k);
        let artista = una_linea(&p, &c.artista, FontId::proportional(17.0 * k), color(0.85), 330.0 * k);
        let x = derecha - titulo.size().x.max(artista.size().x);
        if c.artista.is_empty() {
            con_sombra(&p, pos2(x, y - titulo.size().y / 2.0), titulo, k);
        } else {
            let alto = titulo.size().y + artista.size().y + 3.0 * k;
            let abajo = y - alto / 2.0 + titulo.size().y + 3.0 * k;
            con_sombra(&p, pos2(x, y - alto / 2.0), titulo, k);
            con_sombra(&p, pos2(x, abajo), artista, k);
        }

        let marco = Rect::from_min_size(pos2(x - 18.0 * k - lado, esquina.y - lado), vec2(lado, lado));
        let radio = CornerRadius::same((14.0 * k) as u8);
        match caratula {
            Some(id) => {
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                p.add(RectShape::filled(marco, radio, Color32::WHITE.gamma_multiply(alfa)).with_texture(id, uv));
            }
            None => {
                p.rect_filled(marco, radio, color(0.14));
                p.text(marco.center(), Align2::CENTER_CENTER, "\u{f075a}", fuente(ICONOS, 36.0 * k), color(0.8));
            }
        }
        (lado, accion, encima)
    }

    fn capsula(&self, ui: &mut Ui, e: &Estado, centro: Pos2, k: f32, alfa: f32, t: Instant) -> (Option<Accion>, bool, bool) {
        let p = ui.painter().clone();
        let c = &e.colores;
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
        let centro = centro + vec2(sacudida, (1.0 - alfa) * 18.0 * k);
        let medida = vec2(360.0, 58.0) * k;
        let caja = Rect::from_center_size(centro, medida);

        // ---- candado
        let tono = if error { c.error } else { c.sobre_fondo };
        let abierto = if e.fase == Fase::Abriendo { rebote(pasado / 0.18) } else { 0.0 };
        candado(&p, pos2(centro.x, caja.top() - 52.0 * k), k, tono.gamma_multiply(alfa), abierto);

        // ---- caja
        let borde = if error { c.error.gamma_multiply(0.9) } else { c.texto.gamma_multiply(0.16) };
        p.rect(
            caja,
            medida.y / 2.0,
            c.panel.gamma_multiply(0.62 * resto),
            Stroke::new(1.5 * k, borde.gamma_multiply(resto)),
            StrokeKind::Inside,
        );

        // ---- puntos: centrados, y al llenarse corren hacia la izquierda
        let hueco = Rect::from_min_max(caja.min + vec2(medida.y * 1.15, 0.0), caja.max - vec2(medida.y * 1.15, 0.0));
        let vacio = (1.0 - self.puntos).clamp(0.0, 1.0);
        if vacio > 0.0 && e.fase != Fase::Abriendo {
            p.text(centro, Align2::CENTER_CENTER, "Contraseña", FontId::proportional(18.0 * k), c.tenue.gamma_multiply(resto * vacio * 0.9));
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
            recorte.circle_filled(pos2(x, centro.y), 5.2 * k * rebote(edad / 0.2), c.texto.gamma_multiply(resto * borde * brillo));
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

        // ---- mensajes
        let bajo = pos2(centro.x - sacudida, caja.bottom() + 20.0 * k);
        if let Fase::Error(motivo) = &e.fase {
            let a = suave(pasado / 0.2);
            p.text(bajo, Align2::CENTER_TOP, motivo, FontId::proportional(18.0 * k), c.error.gamma_multiply(resto * a));
        } else if self.mayus > 0.0 {
            p.text(
                bajo,
                Align2::CENTER_TOP,
                "Bloq Mayús está activado",
                FontId::proportional(18.0 * k),
                c.sobre_fondo.gamma_multiply(resto * self.mayus * 0.9),
            );
        }
        (accion, encima, anima)
    }
}

/// Texto directamente sobre el fondo de pantalla, con una sombra suave para que se lea también si es claro.
fn con_sombra(p: &Painter, donde: Pos2, g: Arc<egui::Galley>, k: f32) -> Rect {
    let alfa = g.job.sections.first().map_or(1.0, |s| s.format.color.a() as f32 / 255.0);
    for (radio, fuerza) in [(1.0, 0.10), (2.2, 0.06), (3.6, 0.035)] {
        let sombra = Color32::BLACK.gamma_multiply(fuerza * alfa);
        for i in 0..8 {
            let lado = egui::Vec2::angled(i as f32 / 8.0 * TAU) * radio * k + vec2(0.0, 0.8 * k);
            p.galley_with_override_text_color(donde + lado, g.clone(), sombra);
        }
    }
    let r = Rect::from_min_size(donde, g.size());
    p.galley(donde, g, Color32::WHITE);
    r
}

fn texto(p: &Painter, donde: Pos2, ancla: Align2, que: impl ToString, letra: FontId, color: Color32, k: f32) -> Rect {
    let g = p.layout_no_wrap(que.to_string(), letra, color);
    con_sombra(p, ancla.anchor_size(donde, g.size()).min, g, k)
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
