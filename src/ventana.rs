//! `lockles opciones`: los ajustes, junto a una vista previa que dibuja el mismo código que la pantalla real.

use crate::fondo::{self, Ajuste, Fondo};
use crate::interfaz::{self, Accion, Estado, Fase, Texturas, Vista};
use crate::musica::Cancion;
use crate::letras::{self, Letras};
use crate::opciones::{ANCHOS, Desenfocar, Forma, FormatoFecha, MARGENES, Opciones};
use crate::piezas::{self, Que, TAMANOS, TONOS, Zona};
use crate::{bloqueo, tema};
use eframe::egui::{
    self, Align, Button, Color32, ColorImage, CornerRadius, Frame, Layout, Margin, Rect, RichText, ScrollArea, Slider, Stroke, TextureHandle,
    TextureOptions, Ui, UiBuilder, Vec2, vec2,
};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

const ALTO_PREVIA: u32 = 1080;

struct Pedido {
    ruta: PathBuf,
    ancho: u32,
    ajuste: Ajuste,
}

#[derive(Clone, Copy, PartialEq)]
enum Parte {
    Fondo,
    Elementos,
}

enum NovedadLetras {
    Instaladas(Vec<String>),
    Abiertas(Letras),
}

struct Ventana {
    opciones: Opciones,
    guardadas: Opciones,
    del_tema: Vec<(String, PathBuf)>,
    monitores: Vec<(String, (u32, u32))>,
    monitor: usize,

    estado: Estado,
    vista: Vista,
    texturas: Texturas,
    imagenes: Option<[TextureHandle; 2]>,
    pedido: Option<(PathBuf, u32, Ajuste)>,
    pedir: Sender<Pedido>,
    recibir: Receiver<Result<Fondo, String>>,
    elegidas: (Sender<(String, PathBuf)>, Receiver<(String, PathBuf)>),
    parte: Parte,
    elegido: Que,
    /// El elemento que se está arrastrando. Se guarda al soltarlo.
    arrastre: Option<Que>,
    /// Las instaladas llegan solas, y los nombres de las que se están usando.
    familias: Vec<String>,
    letras: [String; 2],
    de_letras: (Sender<NovedadLetras>, Receiver<NovedadLetras>),
    error: Option<String>,
}

pub fn abrir() -> ExitCode {
    let monitores = bloqueo::medidas();
    if monitores.is_empty() {
        eprintln!("lockles: no se encontraron monitores");
        return ExitCode::FAILURE;
    }
    let marco = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("lockles: opciones")
            .with_app_id("lockles")
            .with_inner_size([1180.0, 660.0])
            .with_min_inner_size([860.0, 520.0]),
        ..Default::default()
    };
    match eframe::run_native("lockles", marco, Box::new(|cc| Ok(Box::new(Ventana::nueva(cc, monitores))))) {
        Ok(()) => {
            // Con la ventana ya cerrada, para que el próximo bloqueo no espere nada.
            crate::preparar()
        }
        Err(e) => {
            eprintln!("lockles: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Un hilo que prepara la vista previa. La imagen abierta se conserva: mover un control solo repite el acabado.
fn preparador(ctx: egui::Context) -> (Sender<Pedido>, Receiver<Result<Fondo, String>>) {
    let (pedir, pedidos) = channel::<Pedido>();
    let (enviar, recibir) = channel();
    std::thread::spawn(move || {
        let mut abierta: Option<(PathBuf, u32, image::RgbaImage)> = None;
        while let Ok(mut p) = pedidos.recv() {
            while let Ok(nuevo) = pedidos.try_recv() {
                p = nuevo;
            }
            if abierta.as_ref().is_none_or(|(r, a, _)| *r != p.ruta || *a != p.ancho) {
                match fondo::abrir(&p.ruta, p.ancho, ALTO_PREVIA) {
                    Ok(i) => abierta = Some((p.ruta.clone(), p.ancho, i)),
                    Err(e) => {
                        abierta = None;
                        let _ = enviar.send(Err(e));
                        ctx.request_repaint();
                        continue;
                    }
                }
            }
            let imagen = &abierta.as_ref().unwrap().2;
            if enviar.send(Ok(fondo::acabar(imagen, p.ajuste))).is_err() {
                break;
            }
            ctx.request_repaint();
        }
    });
    (pedir, recibir)
}

impl Ventana {
    fn nueva(cc: &eframe::CreationContext<'_>, monitores: Vec<(String, (u32, u32))>) -> Self {
        let colores = tema::Colores::leer();
        cc.egui_ctx.set_fonts(interfaz::tipografias(&Letras::default(), None));
        estilo(&cc.egui_ctx, &colores);
        let opciones = Opciones::leer();
        let (pedir, recibir) = preparador(cc.egui_ctx.clone());
        let ahora = Instant::now();
        let de_letras = channel();
        let (enviar, ctx) = (de_letras.0.clone(), cc.egui_ctx.clone());
        std::thread::spawn(move || {
            let _ = enviar.send(NovedadLetras::Instaladas(letras::instaladas()));
            ctx.request_repaint();
        });
        Self {
            guardadas: opciones.clone(),
            del_tema: tema::fondos(),
            monitores,
            monitor: 0,
            estado: Estado {
                fase: Fase::Escribiendo,
                desde: ahora,
                letras: Vec::new(),
                mayus: false,
                despierto: false,
                colores,
                opciones: opciones.clone(),
                acceso: None,
                clima: tema::clima().or(Some(tema::Clima { icono: "\u{f0599}".into(), texto: "21° Despejado".into() })),
                avisos: 3,
                cancion: Some(Cancion { titulo: "Título de la canción".into(), artista: "Artista".into(), suena: true, ..Default::default() }),
            },
            opciones,
            vista: Vista::nueva(),
            texturas: Texturas::default(),
            imagenes: None,
            pedido: None,
            pedir,
            recibir,
            elegidas: channel(),
            parte: Parte::Elementos,
            elegido: Que::Reloj,
            arrastre: None,
            familias: Vec::new(),
            letras: Default::default(),
            de_letras,
            error: None,
        }
    }

    fn nombre(&self) -> String {
        self.monitores[self.monitor].0.clone()
    }

    fn al_dia(&mut self, ctx: &egui::Context) {
        while let Ok((monitor, ruta)) = self.elegidas.1.try_recv() {
            self.opciones.fondos.insert(monitor, ruta);
        }
        if self.estado.opciones != self.opciones {
            self.estado.opciones = self.opciones.clone();
        }
        if self.opciones != self.guardadas && self.arrastre.is_none() {
            self.error = self.opciones.guardar().err().map(|e| format!("No se pudo guardar: {e}"));
            self.guardadas = self.opciones.clone();
        }
        let nombres = [self.opciones.letra_reloj.clone(), self.opciones.letra.clone()];
        if nombres != self.letras {
            self.letras = nombres.clone();
            let (enviar, ctx) = (self.de_letras.0.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _ = enviar.send(NovedadLetras::Abiertas(Letras::buscar(&nombres[0], &nombres[1])));
                ctx.request_repaint();
            });
        }
        while let Ok(n) = self.de_letras.1.try_recv() {
            match n {
                NovedadLetras::Instaladas(lista) => self.familias = lista,
                // Los controles también cambian de letra: así se ve cómo queda en pequeño.
                NovedadLetras::Abiertas(letras) => ctx.set_fonts(interfaz::tipografias(&letras, None)),
            }
        }
        let (nombre, (ancho, alto)) = &self.monitores[self.monitor];
        let ancho = (ALTO_PREVIA as f32 * *ancho as f32 / *alto as f32).round() as u32;
        let ajuste = Ajuste::from(&self.opciones);
        if let Some(ruta) = self.opciones.fondo(&self.del_tema, nombre) {
            let pedido = (ruta, ancho, ajuste);
            if self.pedido.as_ref() != Some(&pedido) {
                let _ = self.pedir.send(Pedido { ruta: pedido.0.clone(), ancho, ajuste });
                self.pedido = Some(pedido);
            }
        }
        while let Ok(r) = self.recibir.try_recv() {
            match r {
                Ok(f) => {
                    let imagen = |a: u32, b: u32, px: &[u8]| ColorImage::from_rgba_unmultiplied([a as usize, b as usize], px);
                    let (nitido, borroso) = (imagen(f.ancho, f.alto, &f.nitido), imagen(f.ancho, f.alto, &f.borroso));
                    let nuevas = [
                        ctx.load_texture("nitido", nitido, TextureOptions::LINEAR),
                        ctx.load_texture("borroso", borroso, TextureOptions::LINEAR),
                    ];
                    (self.texturas.nitido, self.texturas.borroso) = (Some(nuevas[0].id()), Some(nuevas[1].id()));
                    self.imagenes = Some(nuevas);
                    self.error = None;
                }
                Err(e) => self.error = Some(format!("No se pudo abrir el fondo: {e}")),
            }
        }
    }

    fn controles(&mut self, ui: &mut Ui) {
        segmentos(ui, &mut self.parte, &[(Parte::Elementos, "Elementos"), (Parte::Fondo, "Fondo")]);
        ui.add_space(10.0);
        match self.parte {
            Parte::Fondo => self.del_fondo(ui),
            Parte::Elementos => self.de_elementos(ui),
        }
    }

    fn de_elementos(&mut self, ui: &mut Ui) {
        titulo(ui, "Diseño");
        ui.horizontal_wrapped(|ui| {
            for (nombre, lista, apilado) in piezas::disenos() {
                let o = &mut self.opciones;
                // El diseño decide dónde va todo y qué se ve; los colores son de cada uno.
                let puesto = o.apilado == apilado && o.piezas.iter().map(|p| (p.que, p.visible, p.zona, p.junto)).eq(lista.iter().map(|p| (p.que, p.visible, p.zona, p.junto)));
                if ui.selectable_label(puesto, nombre).clicked() {
                    let tonos: Vec<_> = o.piezas.iter().map(|p| (p.que, p.tono, p.en_todos)).collect();
                    (o.piezas, o.apilado) = (lista, apilado);
                    for (que, tono, en_todos) in tonos {
                        let p = o.pieza_mut(que);
                        (p.tono, p.en_todos) = (tono, en_todos);
                    }
                }
            }
        });

        titulo(ui, "Elementos");
        ui.label(RichText::new("Arrástralos en la vista previa para moverlos").weak());
        let mut elegido = self.elegido;
        for (que, _, nombre) in piezas::TODAS {
            ui.horizontal(|ui| {
                // Sin el campo de contraseña no se sabría qué se está escribiendo.
                let fija = que == Que::Clave;
                let mut siempre = true;
                let marca = if fija { &mut siempre } else { &mut self.opciones.pieza_mut(que).visible };
                ui.add_enabled(!fija, egui::Checkbox::without_text(marca));
                let fila = vec2(ui.available_width(), 24.0);
                if ui.add_sized(fila, Button::selectable(elegido == que, nombre).right_text("")).clicked() {
                    elegido = que;
                }
            });
        }
        if elegido != self.elegido {
            self.elegido = elegido;
            self.escribir(elegido == Que::Clave);
        }
        self.del_elegido(ui);

        titulo(ui, "Todos los elementos");
        deslizador(ui, "Margen", &mut self.opciones.margen, MARGENES, " px");
        let familias = std::mem::take(&mut self.familias);
        tipografia(ui, "Letra", &mut self.opciones.letra, &familias);
        tipografia(ui, "De la hora", &mut self.opciones.letra_reloj, &familias);
        self.familias = familias;
    }

    /// Los ajustes de un solo elemento.
    fn del_elegido(&mut self, ui: &mut Ui) {
        let que = self.elegido;
        titulo(ui, piezas::TODAS.iter().find(|p| p.0 == que).map_or("", |p| p.2));
        let o = &mut self.opciones;
        match que {
            Que::Reloj => {
                ui.checkbox(&mut o.doce_horas, "De 12 horas");
                ui.checkbox(&mut o.segundos, "Con segundos");
                ui.checkbox(&mut o.apilado, "Horas y minutos en dos líneas");
            }
            Que::Fecha => segmentos(
                ui,
                &mut o.fecha,
                &[(FormatoFecha::Larga, "Completa"), (FormatoFecha::Corta, "Corta"), (FormatoFecha::Numeros, "Números")],
            ),
            Que::Saludo => {
                ui.add(egui::TextEdit::singleline(&mut o.nombre).hint_text(interfaz::usuario()).char_limit(60));
            }
            Que::Frase => {
                ui.add(egui::TextEdit::multiline(&mut o.frase).hint_text("Lo que quieras").desired_rows(2).char_limit(300));
            }
            Que::Musica => {
                ui.checkbox(&mut o.caratula, "Carátula");
                ui.checkbox(&mut o.controles, "Controles");
            }
            Que::Clave => {
                segmentos(ui, &mut o.campo, &[(Forma::Capsula, "Redondo"), (Forma::Recta, "Recto"), (Forma::Linea, "Solo línea")]);
                deslizador(ui, "Ancho", &mut o.campo_ancho, ANCHOS, " px");
                ui.checkbox(&mut o.candado, "Dibujo del candado");
                ui.checkbox(&mut o.campo_siempre, "Siempre a la vista");
            }
            Que::Clima | Que::Avisos | Que::Pista | Que::Usuario | Que::Sesion | Que::Energia => {}
        }
        let encabeza = {
            let p = *o.pieza(que);
            o.piezas.iter().filter(|x| x.zona == p.zona && x.visible).position(|x| x.que == que).is_none_or(|i| i == 0)
        };
        let p = o.pieza_mut(que);
        deslizador(ui, "Tamaño", &mut p.tamano, TAMANOS, " %");
        segmentos(ui, &mut p.tono, &TONOS.map(|t| (t.0, t.2)));
        if que != Que::Clave {
            segmentos(ui, &mut p.en_todos, &[(true, "En todos los monitores"), (false, "En el activo")]);
            if !encabeza {
                ui.checkbox(&mut p.junto, "En la misma línea que el anterior");
            }
        }
    }

    fn del_fondo(&mut self, ui: &mut Ui) {
        let o = &mut self.opciones;
        titulo(ui, "Imagen o vídeo");
        if self.monitores.len() > 1 {
            let lista: Vec<(usize, &str)> = self.monitores.iter().enumerate().map(|(i, m)| (i, m.0.as_str())).collect();
            segmentos(ui, &mut self.monitor, &lista);
            ui.add_space(4.0);
        }
        let monitor = self.monitores[self.monitor].0.clone();
        let mut propio = o.fondos.contains_key(&monitor);
        let antes = propio;
        segmentos(ui, &mut propio, &[(false, "El del tema"), (true, "Otro")]);
        if antes && !propio {
            o.fondos.remove(&monitor);
        }
        let actual = o.fondo(&self.del_tema, &monitor);
        let elegir = !antes && propio;
        ui.horizontal(|ui| {
            let cambiar = antes && ui.button("Cambiar…").clicked();
            if elegir || cambiar {
                elegir_imagen(ui.ctx().clone(), self.elegidas.0.clone(), monitor.clone(), actual.as_deref());
            }
            if let Some(n) = actual.as_ref().and_then(|r| r.file_name()) {
                ui.add(egui::Label::new(RichText::new(n.to_string_lossy()).weak()).truncate());
            }
        });

        ui.checkbox(&mut o.animado, "Animado, si es un vídeo");

        ui.add_space(8.0);
        ui.label("Desenfocar");
        segmentos(
            ui,
            &mut o.desenfocar,
            &[(Desenfocar::Nunca, "Nunca"), (Desenfocar::AlEscribir, "Al escribir"), (Desenfocar::Siempre, "Siempre")],
        );
        ui.add_enabled_ui(o.desenfocar != Desenfocar::Nunca, |ui| deslizador(ui, "Intensidad", &mut o.desenfoque, 0..=100, " %"));
        deslizador(ui, "Brillo", &mut o.brillo, 20..=100, " %");
    }

    fn previa(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let mut escribiendo = self.estado.despierto;
            segmentos(ui, &mut escribiendo, &[(false, "En reposo"), (true, "Al escribir")]);
            self.escribir(escribiendo);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Probar 10 segundos").on_hover_text("Bloquea la pantalla de verdad y se abre sola").clicked() {
                    std::thread::spawn(|| {
                        crate::preparar();
                        if let Ok(programa) = std::env::current_exe() {
                            let _ = std::process::Command::new(programa).args(["probar", "10"]).status();
                        }
                    });
                }
            });
        });
        ui.add_space(8.0);
        let (ancho, alto) = self.monitores[self.monitor].1;
        let libre = ui.available_rect_before_wrap();
        let escala = (libre.width() / ancho as f32).min((libre.height() - 30.0) / alto as f32).max(0.05);
        let marco = Rect::from_min_size(libre.min, vec2(ancho as f32, alto as f32) * escala);
        let mut dentro = ui.new_child(UiBuilder::new().max_rect(marco).id_salt("previa"));
        dentro.set_clip_rect(marco);
        let r = self.vista.pintar(&mut dentro, &self.estado, true, &self.texturas);
        self.mover(ui, marco);
        if r.accion == Some(Accion::Despertar) && self.arrastre.is_none() {
            self.escribir(!self.estado.despierto);
        }
        if r.sigue {
            ui.ctx().request_repaint();
        }
        ui.painter().rect_stroke(marco, 0.0, Stroke::new(1.0, self.estado.colores.texto.gamma_multiply(0.15)), egui::StrokeKind::Outside);
        ui.advance_cursor_after_rect(marco);
        ui.add_space(6.0);
        match &self.error {
            Some(e) => ui.colored_label(self.estado.colores.error, e),
            None => ui.label(RichText::new("Los cambios se guardan solos").weak()),
        };
    }

    /// Encima de la vista previa: elegir un elemento y arrastrarlo a otra zona.
    fn mover(&mut self, ui: &mut Ui, marco: Rect) {
        let k = marco.height() / 1080.0;
        let acento = self.estado.colores.acento;
        let p = ui.painter().with_clip_rect(marco);
        let cajas = self.vista.cajas().to_vec();
        for (que, caja) in &cajas {
            let zona = caja.expand(12.0 * k).intersect(marco);
            let r = ui.interact(zona, ui.scope_id().with(("elemento", *que)), egui::Sense::click_and_drag());
            if r.clicked() || r.drag_started() {
                self.elegido = *que;
                self.parte = Parte::Elementos;
            }
            if r.drag_started() {
                self.arrastre = Some(*que);
            }
            if r.hovered() || r.dragged() {
                ui.ctx().set_cursor_icon(if r.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
            }
            if (r.hovered() && self.arrastre.is_none()) || (self.elegido == *que && self.parte == Parte::Elementos) {
                let fuerza = if self.elegido == *que { 0.9 } else { 0.4 };
                p.rect_stroke(zona, 6.0, Stroke::new(1.5, acento.gamma_multiply(fuerza)), egui::StrokeKind::Inside);
            }
        }
        let Some(que) = self.arrastre else { return };
        if !ui.input(|i| i.pointer.primary_down()) {
            self.arrastre = None;
            return;
        }
        ui.ctx().request_repaint();
        let Some(raton) = ui.input(|i| i.pointer.latest_pos()) else { return };
        let tercio = |x: f32| (x * 3.0).clamp(0.0, 2.0) as u8;
        let bajo = (raton - marco.min) / marco.size();
        let destino = Zona::nueva(tercio(bajo.y), tercio(bajo.x));
        for zona in Zona::todas() {
            let medida = marco.size() / 3.0;
            let caja = Rect::from_min_size(marco.min + vec2(zona.columna as f32, zona.fila as f32) * medida, medida).shrink(4.0);
            let fuerza = if zona == destino { 0.22 } else { 0.0 };
            p.rect(caja, 8.0, acento.gamma_multiply(fuerza), Stroke::new(1.0, acento.gamma_multiply(0.7)), egui::StrokeKind::Inside);
        }
        // Entre los que ya están en esa zona, según la altura. Nunca en medio de una línea compartida.
        let en_zona: Vec<_> = self.opciones.piezas.iter().filter(|p| p.zona == destino && p.visible && p.que != que).collect();
        let altura = |q: Que| cajas.iter().find(|c| c.0 == q).map(|c| c.1.center().y);
        let antes_de = en_zona
            .iter()
            .enumerate()
            .find(|(i, p)| (*i == 0 || !p.junto) && altura(p.que).is_some_and(|y| raton.y < y))
            .map_or(en_zona.len(), |(i, _)| i);
        piezas::mover(&mut self.opciones.piezas, que, destino, antes_de);
    }

    fn escribir(&mut self, si: bool) {
        if si != self.estado.despierto {
            self.estado.despierto = si;
            self.estado.letras = if si { vec![Instant::now(); 7] } else { Vec::new() };
        }
    }
}

impl eframe::App for Ventana {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.al_dia(&ui.ctx().clone());
        let c = self.estado.colores;
        let borde = Frame::new().fill(c.panel).inner_margin(Margin::same(20));
        egui::Panel::left("controles").exact_size(340.0).resizable(false).show_separator_line(false).frame(borde).show(ui, |ui| {
            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                if ui.add_enabled(self.opciones != Opciones::default(), Button::new("Restablecer todo")).clicked() {
                    self.opciones = Opciones::default();
                }
                ui.add_space(8.0);
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.controles(ui));
                });
            });
        });
        let fondo = Frame::new().fill(ui.visuals().window_fill).inner_margin(Margin::same(20));
        egui::CentralPanel::default().frame(fondo).show(ui, |ui| self.previa(ui));
        // Un clic de este cuadro se guarda y se ve en el siguiente.
        if self.opciones != self.guardadas || self.pedido.as_ref().is_some_and(|p| Some(&p.0) != self.opciones.fondo(&self.del_tema, &self.nombre()).as_ref()) {
            ui.ctx().request_repaint();
        }
    }
}

fn elegir_imagen(ctx: egui::Context, enviar: Sender<(String, PathBuf)>, monitor: String, actual: Option<&Path>) {
    let carpeta = actual.and_then(Path::parent).map(Path::to_path_buf).unwrap_or_else(tema::casa);
    std::thread::spawn(move || {
        let elegida = rfd::FileDialog::new()
            .set_title(format!("Fondo de bloqueo para {monitor}"))
            .add_filter("Imágenes y vídeos", &["jpg", "jpeg", "png", "webp", "mp4", "mkv", "webm", "mov", "avi", "m4v", "gif"])
            .set_directory(carpeta)
            .pick_file();
        if let Some(ruta) = elegida {
            let _ = enviar.send((monitor, ruta));
            ctx.request_repaint();
        }
    });
}

fn tipografia(ui: &mut Ui, nombre: &str, valor: &mut String, familias: &[String]) {
    ui.horizontal(|ui| {
        let ancho = ui.label(nombre).rect.width();
        ui.add_space((72.0 - ancho).max(0.0));
        let elegida = if valor.is_empty() { "Inter (normal)".to_owned() } else { valor.clone() };
        egui::ComboBox::from_id_salt(nombre).width(200.0).truncate().height(360.0).selected_text(elegida).show_ui(ui, |ui| {
            ui.selectable_value(valor, String::new(), "Inter (normal)");
            for f in familias {
                ui.selectable_value(valor, f.clone(), f);
            }
        });
    });
}

fn titulo(ui: &mut Ui, texto: &str) {
    if ui.cursor().top() > ui.max_rect().top() + 4.0 {
        ui.add_space(18.0);
    }
    ui.label(RichText::new(texto).size(18.0).family(egui::FontFamily::Name("fuerte".into())));
    ui.add_space(4.0);
}

/// Botones juntos de los que siempre hay uno elegido.
fn segmentos<T: PartialEq + Copy>(ui: &mut Ui, valor: &mut T, opciones: &[(T, &str)]) {
    Frame::new().fill(ui.visuals().extreme_bg_color).corner_radius(CornerRadius::same(9)).inner_margin(Margin::same(3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (v, texto) in opciones {
                ui.selectable_value(valor, *v, *texto);
            }
        });
    });
}

fn deslizador(ui: &mut Ui, nombre: &str, valor: &mut u32, rango: std::ops::RangeInclusive<u32>, unidad: &str) {
    ui.horizontal(|ui| {
        let ancho = ui.label(nombre).rect.width();
        ui.add_space((72.0 - ancho).max(0.0));
        ui.spacing_mut().slider_width = 150.0;
        ui.add(Slider::new(valor, rango).suffix(unidad));
    });
}

fn estilo(ctx: &egui::Context, c: &tema::Colores) {
    let claro = c.panel.r() as u32 + c.panel.g() as u32 + c.panel.b() as u32 > 384;
    ctx.set_theme(if claro { egui::Theme::Light } else { egui::Theme::Dark });
    let mezcla = |a: f32| c.panel.lerp_to_gamma(c.texto, a);
    let oscuro = c.panel.lerp_to_gamma(Color32::BLACK, if claro { 0.06 } else { 0.4 });
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.button_padding = Vec2::new(11.0, 5.0);
        s.spacing.interact_size.y = 26.0;
        for f in s.text_styles.values_mut() {
            f.size = 15.0;
        }
        let v = &mut s.visuals;
        v.panel_fill = c.panel;
        v.window_fill = oscuro;
        v.extreme_bg_color = oscuro;
        v.weak_text_color = Some(c.tenue);
        v.selection.bg_fill = c.acento;
        v.selection.stroke = Stroke::new(1.0, c.sobre_acento);
        v.slider_trailing_fill = true;
        let w = &mut v.widgets;
        for (estado, fondo) in [(&mut w.noninteractive, 0.0), (&mut w.inactive, 0.15), (&mut w.hovered, 0.22), (&mut w.active, 0.28), (&mut w.open, 0.17)] {
            estado.bg_fill = mezcla(fondo);
            estado.weak_bg_fill = mezcla(fondo);
            estado.bg_stroke = Stroke::NONE;
            estado.fg_stroke = Stroke::new(1.5, c.texto);
            estado.corner_radius = CornerRadius::same(7);
            estado.expansion = 0.0;
        }
    });
}
