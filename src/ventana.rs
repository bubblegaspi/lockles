//! `lockles settings`: los ajustes, junto a una vista previa que dibuja el mismo código que la pantalla real.

use crate::fondo::{self, Ajuste, Fondo};
use crate::interfaz::{self, Accion, Estado, Fase, Texturas, Vista};
use crate::musica::Cancion;
use crate::letras::{self, Letras};
use crate::idioma::t;
use crate::opciones::{ANCHOS, APAGADOS, Desenfocar, Forma, FormatoFecha, GRACIAS, MARGENES, Opciones, PARALAJE_DURA, PARALAJES, REPOSOS};
use crate::piezas::{self, OPACIDADES, Que, TAMANOS, TONOS, Tono, Zona};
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
/// Donde lo deja su instalador.
const LOGGLES: &str = "/usr/local/lib/loggles/loggles";
const SEGUIDO: std::time::Duration = std::time::Duration::from_millis(700);

struct Pedido {
    ruta: PathBuf,
    ancho: u32,
    ajuste: Ajuste,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Parte {
    Diseno,
    Elementos,
    Fondo,
    Texto,
    Clave,
    Uso,
}

impl Parte {
    fn todas() -> [(Self, &'static str, &'static str); 6] {
        [
            (Self::Diseno, "\u{f056e}", t("Diseño", "Layout")),
            (Self::Elementos, "\u{f0328}", t("Elementos", "Elements")),
            (Self::Fondo, "\u{f02e9}", t("Fondo", "Wallpaper")),
            (Self::Texto, "\u{f027f}", t("Texto", "Text")),
            (Self::Clave, "\u{f033e}", t("Contraseña", "Password")),
            (Self::Uso, "\u{f0493}", t("Comportamiento", "Behaviour")),
        ]
    }

    fn nombre(self) -> &'static str {
        Self::todas().into_iter().find(|p| p.0 == self).map_or("", |p| p.2)
    }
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
    /// Si se ven sus ajustes en la lista.
    abierto: bool,
    /// Lo que había antes de cada cambio, y cuándo fue: lo que se mueve seguido cuenta como un solo cambio.
    anteriores: Vec<(Opciones, Instant)>,
    deshaciendo: bool,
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
        eprintln!("lockles: {}", t("no se encontraron monitores", "no monitors found"));
        return ExitCode::FAILURE;
    }
    let marco = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(t("lockles: opciones", "lockles: settings"))
            .with_app_id("lockles")
            .with_inner_size([1280.0, 760.0])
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
                clima: tema::clima().or(Some(tema::Clima { icono: "\u{f0599}".into(), texto: t("21° Despejado", "21° Clear").into() })),
                avisos: tema::Avisos { total: 3, de: vec![("Discord".into(), 2), (t("Correo", "Mail").into(), 1)] },
                intentos: (2, "18:40".into()),
                gracia: false,
                cancion: Some(Cancion { titulo: t("Título de la canción", "Song title").into(), artista: t("Artista", "Artist").into(), suena: true, ..Default::default() }),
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
            abierto: false,
            anteriores: Vec::new(),
            deshaciendo: false,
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
            self.error = self.opciones.guardar().err().map(|e| format!("{}: {e}", t("No se pudo guardar", "Could not save")));
            let antes = std::mem::replace(&mut self.guardadas, self.opciones.clone());
            let ahora = Instant::now();
            match self.anteriores.last_mut() {
                _ if std::mem::take(&mut self.deshaciendo) => {}
                Some((_, cuando)) if ahora - *cuando < SEGUIDO => *cuando = ahora,
                _ => self.anteriores.push((antes, ahora)),
            }
            if self.anteriores.len() > 200 {
                self.anteriores.remove(0);
            }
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
                Err(e) => self.error = Some(format!("{}: {e}", t("No se pudo abrir el fondo", "Could not open the wallpaper"))),
            }
        }
    }

    fn navegar(&mut self, ui: &mut Ui, estrecha: bool) {
        for (parte, icono, nombre) in Parte::todas() {
            let r = renglon(ui, 38.0, self.parte == parte, |ui| {
                ui.label(RichText::new(icono).size(18.0));
                if !estrecha {
                    ui.add_space(4.0);
                    ui.label(nombre);
                }
            });
            let r = if estrecha { r.on_hover_text(nombre) } else { r };
            if r.clicked() {
                self.parte = parte;
                self.escribir(parte == Parte::Clave);
            }
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            let hay = self.opciones != Opciones::default();
            let texto = |icono: &str, que: &str| if estrecha { icono.to_owned() } else { format!("{icono}  {que}") };
            let (todo, atras) = (t("Restablecer todo", "Reset everything"), t("Deshacer", "Undo"));
            if ui.add_enabled(hay, Button::new(texto("\u{f099b}", todo)).frame(false)).on_hover_text(todo).clicked() {
                self.opciones = Opciones::default();
            }
            let boton = Button::new(texto("\u{f054c}", atras)).frame(false);
            if ui.add_enabled(!self.anteriores.is_empty(), boton).on_hover_text("Ctrl+Z").clicked() {
                self.deshacer();
            }
        });
    }

    fn deshacer(&mut self) {
        if let Some((antes, _)) = self.anteriores.pop() {
            self.opciones = antes;
            self.deshaciendo = true;
        }
    }

    fn controles(&mut self, ui: &mut Ui) {
        ui.label(RichText::new(self.parte.nombre()).size(22.0).family(egui::FontFamily::Name(interfaz::FUERTE.into())));
        ui.add_space(6.0);
        match self.parte {
            Parte::Diseno => self.de_disenos(ui),
            Parte::Elementos => self.de_elementos(ui),
            Parte::Fondo => self.del_fondo(ui),
            Parte::Texto => self.del_texto(ui),
            Parte::Clave => tarjeta(ui, |ui| del_campo(ui, &mut self.opciones)),
            Parte::Uso => self.del_uso(ui),
        }
    }

    /// Los diseños ya hechos, cada uno con un dibujo de dónde pone las cosas.
    fn de_disenos(&mut self, ui: &mut Ui) {
        nota(ui, t("Un punto de partida: luego puedes mover y cambiar lo que quieras.", "A starting point: you can move and change anything afterwards."));
        ui.add_space(4.0);
        let ancho = (ui.available_width() - 10.0) / 2.0;
        let medida = vec2(ancho, (ancho * 9.0 / 16.0).round());
        let colores = self.estado.colores;
        let imagen = self.imagenes.as_ref().map(|i| (i[0].id(), i[0].resolution_vec2()));
        let mut elegido = false;
        egui::Grid::new("disenos").spacing(vec2(10.0, 12.0)).show(ui, |ui| {
            for (i, (nombre, lista, apilado)) in piezas::disenos().into_iter().enumerate() {
                let o = &mut self.opciones;
                // El diseño decide dónde va todo y qué se ve; los colores son de cada uno.
                let clave = |p: &piezas::Pieza| (!matches!(p.que, Que::Intentos | Que::Energia)).then_some((p.que, p.visible, p.zona, p.junto));
                let puesto = o.apilado == apilado && o.piezas.iter().filter_map(clave).eq(lista.iter().filter_map(clave));
                ui.vertical(|ui| {
                    let (caja, r) = ui.allocate_exact_size(medida, egui::Sense::click());
                    miniatura(ui, caja, &lista, apilado, &colores, imagen);
                    let borde = if puesto { colores.acento } else { colores.texto.gamma_multiply(if r.hovered() { 0.4 } else { 0.12 }) };
                    ui.painter().rect_stroke(caja, 9.0, Stroke::new(if puesto { 2.0 } else { 1.0 }, borde), egui::StrokeKind::Inside);
                    ui.label(if puesto { RichText::new(nombre).color(colores.texto) } else { RichText::new(nombre).weak() });
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        let antes = std::mem::replace(&mut o.piezas, lista);
                        o.apilado = apilado;
                        for a in antes {
                            let p = o.pieza_mut(a.que);
                            (p.tono, p.opacidad, p.en_todos) = (a.tono, a.opacidad, a.en_todos);
                            if matches!(a.que, Que::Intentos | Que::Energia) {
                                *p = a;
                            }
                        }
                        elegido = true;
                    }
                });
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        if elegido {
            self.escribir(false);
        }
    }

    fn de_elementos(&mut self, ui: &mut Ui) {
        nota(ui, t("Arrástralos en la vista previa, o ábrelos aquí para cambiarlos.", "Drag them on the preview, or open them here to change them."));
        for (que, _) in piezas::TODAS {
            let abierto = self.elegido == que && self.abierto;
            tarjeta(ui, |ui| {
                ui.horizontal(|ui| {
                    // Sin el campo de contraseña no se sabría qué se está escribiendo.
                    let fija = que == Que::Clave;
                    let mut siempre = true;
                    let marca = if fija { &mut siempre } else { &mut self.opciones.pieza_mut(que).visible };
                    ui.add_enabled_ui(!fija, |ui| interruptor(ui, marca));
                    let r = renglon(ui, 26.0, false, |ui| {
                        ui.label(que.nombre());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(if abierto { "\u{f0140}" } else { "\u{f0142}" }).weak());
                        });
                    });
                    if r.clicked() {
                        (self.elegido, self.abierto) = (que, !abierto);
                        self.escribir(fija && !abierto);
                    }
                });
                if abierto {
                    ui.add_space(2.0);
                    self.del_elegido(ui);
                }
            });
        }
    }

    /// Los ajustes de un solo elemento.
    fn del_elegido(&mut self, ui: &mut Ui) {
        let que = self.elegido;
        let o = &mut self.opciones;
        match que {
            Que::Reloj => {
                marcar(ui, t("De 12 horas", "12-hour clock"), &mut o.doce_horas);
                marcar(ui, t("Con segundos", "Show seconds"), &mut o.segundos);
                marcar(ui, t("Horas y minutos en dos líneas", "Hours and minutes on two lines"), &mut o.apilado);
            }
            Que::Fecha => segmentos(
                ui,
                &mut o.fecha,
                &[
                    (FormatoFecha::Larga, t("Completa", "Long")),
                    (FormatoFecha::Corta, t("Corta", "Short")),
                    (FormatoFecha::Numeros, t("Números", "Numbers")),
                    (FormatoFecha::Iso, "ISO"),
                ],
            ),
            Que::Saludo => escribir(ui, t("Tu nombre", "Your name"), &mut o.nombre, &interfaz::usuario(), 60),
            Que::Frase => {
                let hueco = t("Lo que quieras", "Anything you like");
                ui.add(egui::TextEdit::multiline(&mut o.frase).hint_text(hueco).desired_rows(2).desired_width(f32::INFINITY).char_limit(300));
            }
            Que::Musica => {
                marcar(ui, t("Carátula", "Cover art"), &mut o.caratula);
                marcar(ui, t("Controles", "Controls"), &mut o.controles);
            }
            Que::Avisos => {
                marcar(ui, t("Decir de qué programas son", "Say which apps they come from"), &mut o.avisos_de);
                nota(ui, t("Nunca se enseña lo que dicen.", "What they say is never shown."));
            }
            Que::Intentos => nota(
                ui,
                t("Cuántas contraseñas se rechazaron desde que se bloqueó, y a qué hora.", "How many passwords were rejected since it was locked, and when."),
            ),
            Que::Energia => nota(ui, t("Funcionan sin la contraseña: cualquiera podría apagar.", "They work without the password: anyone could power it off.")),
            Que::Clave => del_campo(ui, o),
            Que::Clima | Que::Pista | Que::Usuario | Que::Sesion => {}
        }
        let encabeza = {
            let p = *o.pieza(que);
            o.piezas.iter().filter(|x| x.zona == p.zona && x.visible).position(|x| x.que == que).is_none_or(|i| i == 0)
        };
        let zona = o.pieza(que).zona;
        fila(ui, t("Lugar", "Position"), |ui| {
            if let Some(nueva) = elegir_zona(ui, zona) {
                piezas::mover(&mut o.piezas, que, nueva, usize::MAX);
            }
        });
        let p = o.pieza_mut(que);
        deslizador(ui, t("Tamaño", "Size"), &mut p.tamano, TAMANOS, " %");
        deslizador(ui, t("Opacidad", "Opacity"), &mut p.opacidad, OPACIDADES, " %");
        let colores = self.estado.colores;
        fila(ui, "Color", |ui| elegir_tono(ui, &mut p.tono, &colores));
        if que != Que::Clave {
            if self.monitores.len() > 1 {
                segmentos(ui, &mut p.en_todos, &[(true, t("En todos los monitores", "On every monitor")), (false, t("En el activo", "Active one"))]);
            }
            if !encabeza {
                marcar(ui, t("En la misma línea que el anterior", "On the same line as the previous one"), &mut p.junto);
            }
        }
    }

    fn del_texto(&mut self, ui: &mut Ui) {
        let familias = std::mem::take(&mut self.familias);
        let o = &mut self.opciones;
        tarjeta(ui, |ui| {
            tipografia(ui, t("Letra", "Font"), &mut o.letra, &familias);
            tipografia(ui, t("De la hora", "Clock font"), &mut o.letra_reloj, &familias);
        });
        tarjeta(ui, |ui| {
            deslizador(ui, t("Sombra", "Shadow"), &mut o.sombras, 0..=100, " %");
            nota(ui, t("Ayuda a leer sobre fondos claros o con mucho detalle.", "Helps reading over bright or busy wallpapers."));
        });
        tarjeta(ui, |ui| deslizador(ui, t("Margen a los bordes", "Edge margin"), &mut o.margen, MARGENES, " px"));
        self.familias = familias;
    }

    fn del_uso(&mut self, ui: &mut Ui) {
        let o = &mut self.opciones;
        tarjeta(ui, |ui| {
            hasta(ui, t("Segundos de gracia", "Grace seconds"), &mut o.gracia, GRACIAS, " s");
            nota(
                ui,
                t(
                    "Si se bloquea sola, durante ese rato vuelve con solo mover el ratón. Para eso hypridle tiene que usar «lockles idle».",
                    "When it locks by itself, moving the mouse during that time is enough to come back. For that, hypridle has to run “lockles idle”.",
                ),
            );
        });
        tarjeta(ui, |ui| {
            hasta(ui, t("Apagar los monitores", "Turn the monitors off"), &mut o.apagar, APAGADOS, " min");
            nota(ui, t("Tras ese rato bloqueada sin tocar nada.", "After being locked that long with nothing touched."));
        });
        tarjeta(ui, |ui| {
            deslizador(ui, t("Esconder el campo", "Hide the field after"), &mut o.reposo, REPOSOS, " s");
            nota(ui, t("Tras ese rato sin escribir, vuelve al reposo.", "With nothing typed for that long, it goes back to rest."));
        });
    }

    fn del_fondo(&mut self, ui: &mut Ui) {
        let monitor = self.nombre();
        let varios = self.monitores.len() > 1;
        let o = &mut self.opciones;
        tarjeta(ui, |ui| {
            if varios {
                nota(ui, &format!("{} {monitor}", t("Imagen o vídeo de", "Image or video for")));
            }
            let mut propio = o.fondos.contains_key(&monitor);
            let antes = propio;
            segmentos(ui, &mut propio, &[(false, t("El del escritorio", "The desktop's")), (true, t("Otro", "Another"))]);
            if antes && !propio {
                o.fondos.remove(&monitor);
            }
            let actual = o.fondo(&self.del_tema, &monitor);
            let elegir = !antes && propio;
            ui.horizontal(|ui| {
                let cambiar = antes && ui.button(format!("\u{f0770}  {}", t("Cambiar…", "Change…"))).clicked();
                if elegir || cambiar {
                    elegir_imagen(ui.ctx().clone(), self.elegidas.0.clone(), monitor.clone(), actual.as_deref());
                }
                if let Some(n) = actual.as_ref().and_then(|r| r.file_name()) {
                    ui.add(egui::Label::new(RichText::new(n.to_string_lossy()).weak()).truncate());
                }
            });
            if varios && antes && ui.button(t("Usar este en todos los monitores", "Use this one on every monitor")).clicked()
                && let Some(ruta) = o.fondos.get(&monitor).cloned()
            {
                o.fondos.extend(self.monitores.iter().map(|m| (m.0.clone(), ruta.clone())));
            }
            marcar(ui, t("Animado, si es un vídeo", "Play it, if it is a video"), &mut o.animado);
        });
        tarjeta(ui, |ui| {
            ui.label(t("Desenfocar", "Blur"));
            segmentos(
                ui,
                &mut o.desenfocar,
                &[
                    (Desenfocar::Nunca, t("Nunca", "Never")),
                    (Desenfocar::AlEscribir, t("Al escribir", "While typing")),
                    (Desenfocar::Siempre, t("Siempre", "Always")),
                ],
            );
            let si = o.desenfocar != Desenfocar::Nunca;
            ui.add_enabled_ui(si, |ui| deslizador(ui, t("Intensidad", "Strength"), &mut o.desenfoque, 0..=100, " %"));
            deslizador(ui, t("Brillo", "Brightness"), &mut o.brillo, 20..=100, " %");
        });
        tarjeta(ui, |ui| {
            deslizador(ui, t("Moverse con el ratón", "Move with the mouse"), &mut o.paralaje, PARALAJES, " %");
            nota(ui, t("El fondo se desplaza un poco al contrario. Pruébalo en la vista previa.", "The wallpaper shifts slightly the other way. Try it on the preview."));
            ui.add_enabled_ui(o.paralaje > 0, |ui| {
                fila(ui, t("Tarda", "Takes"), |ui| {
                    ui.spacing_mut().slider_width = 120.0;
                    ui.add(Slider::new(&mut o.paralaje_dura, PARALAJE_DURA).step_by(0.1).fixed_decimals(1).suffix(" s"));
                });
                if Path::new(LOGGLES).exists() {
                    marcar(ui, t("También al iniciar sesión", "On the login screen too"), &mut o.paralaje_inicio);
                }
            });
        });
    }

    fn previa(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let mut escribiendo = self.estado.despierto;
            segmentos_de(ui, 0.0, &mut escribiendo, &[(false, t("En reposo", "At rest")), (true, t("Al escribir", "While typing"))]);
            self.escribir(escribiendo);
            if self.monitores.len() > 1 {
                let lista: Vec<(usize, &str)> = self.monitores.iter().enumerate().map(|(i, m)| (i, m.0.as_str())).collect();
                segmentos_de(ui, 0.0, &mut self.monitor, &lista);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(format!("\u{f0208}  {}", t("Probar 10 s", "Try it for 10 s"))).on_hover_text(t("Bloquea la pantalla de verdad y se abre sola", "Really locks the screen, and unlocks by itself")).clicked() {
                    std::thread::spawn(|| {
                        crate::preparar();
                        if let Ok(programa) = std::env::current_exe() {
                            let _ = std::process::Command::new(programa).args(["test", "10"]).status();
                        }
                    });
                }
            });
        });
        ui.add_space(8.0);
        let (ancho, alto) = self.monitores[self.monitor].1;
        let libre = ui.available_rect_before_wrap();
        let escala = (libre.width() / ancho as f32).min((libre.height() - 30.0) / alto as f32).max(0.05);
        // Centrada, también en un monitor vertical.
        let medida = vec2(ancho as f32, alto as f32) * escala;
        let marco = Rect::from_min_size(libre.min + vec2((libre.width() - medida.x) / 2.0, 0.0), medida);
        let mut dentro = ui.new_child(UiBuilder::new().max_rect(marco).id_salt("previa"));
        dentro.set_clip_rect(marco);
        if let Some(raton) = ui.input(|i| i.pointer.hover_pos()).filter(|r| marco.contains(*r)) {
            self.vista.raton(((raton - marco.min) / marco.size()).to_pos2(), &self.opciones);
        }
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
            None => ui.label(RichText::new(t("Los cambios se guardan solos", "Changes are saved automatically")).weak()),
        };
    }

    /// Encima de la vista previa: elegir un elemento y arrastrarlo a otra zona.
    fn mover(&mut self, ui: &mut Ui, marco: Rect) {
        let k = interfaz::escala(marco.size());
        let acento = self.estado.colores.acento;
        let p = ui.painter().with_clip_rect(marco);
        let cajas = self.vista.cajas().to_vec();
        for (que, caja) in &cajas {
            let zona = caja.expand(12.0 * k).intersect(marco);
            let r = ui.interact(zona, ui.scope_id().with(("elemento", *que)), egui::Sense::click_and_drag());
            if r.clicked() || r.drag_started() {
                (self.elegido, self.abierto) = (*que, true);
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
        if !ui.ctx().egui_wants_keyboard_input() && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z)) {
            self.deshacer();
        }
        self.al_dia(&ui.ctx().clone());
        let c = self.estado.colores;
        let ancho = ui.max_rect().width();
        let estrecha = ancho < 1080.0;
        let lado = Frame::new().fill(ui.visuals().window_fill).inner_margin(Margin::symmetric(10, 18));
        egui::Panel::left("partes").exact_size(if estrecha { 62.0 } else { 196.0 }).resizable(false).show_separator_line(false).frame(lado).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            self.navegar(ui, estrecha);
        });
        let medio = Frame::new().fill(c.panel).inner_margin(Margin { left: 20, right: 8, top: 18, bottom: 0 });
        egui::Panel::left("controles").exact_size((ancho * 0.31).clamp(330.0, 420.0)).resizable(false).show_separator_line(false).frame(medio).show(ui, |ui| {
            // Cada parte recuerda por dónde iba.
            ScrollArea::vertical().id_salt(self.parte).auto_shrink(false).show(ui, |ui| {
                Frame::new().inner_margin(Margin { right: 12, bottom: 18, ..Default::default() }).show(ui, |ui| self.controles(ui));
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

/// El campo de contraseña.
fn del_campo(ui: &mut Ui, o: &mut Opciones) {
    segmentos(
        ui,
        &mut o.campo,
        &[(Forma::Capsula, t("Redondo", "Round")), (Forma::Recta, t("Recto", "Square")), (Forma::Linea, t("Solo línea", "Line"))],
    );
    deslizador(ui, t("Ancho", "Width"), &mut o.campo_ancho, ANCHOS, " px");
    escribir(ui, t("Texto", "Text"), &mut o.texto_campo, Que::Clave.nombre(), 40);
    marcar(ui, t("Dibujo del candado", "Padlock"), &mut o.candado);
    marcar(ui, t("Siempre a la vista", "Always visible"), &mut o.campo_siempre);
}

/// Dónde pone las cosas un diseño, en pequeño.
fn miniatura(ui: &Ui, caja: Rect, lista: &[piezas::Pieza], apilado: bool, c: &tema::Colores, imagen: Option<(egui::TextureId, Vec2)>) {
    let p = ui.painter().with_clip_rect(caja);
    p.rect_filled(caja, 9.0, c.panel);
    if let Some((id, medida)) = imagen {
        // La parte del centro que tenga la forma de la caja.
        let cabe = caja.size() / medida;
        let uv = Rect::from_center_size(egui::pos2(0.5, 0.5), cabe / cabe.max_elem());
        egui::Image::new((id, caja.size())).uv(uv).corner_radius(9).tint(Color32::from_gray(120)).paint_at(ui, caja);
    }
    let k = caja.height() / 1080.0;
    for zona in Zona::todas() {
        let mut filas: Vec<Vec<egui::Vec2>> = Vec::new();
        for pieza in lista.iter().filter(|p| p.visible && p.zona == zona) {
            let medida = match pieza.que {
                Que::Reloj if apilado => vec2(230.0, 300.0),
                Que::Reloj => vec2(400.0, 130.0),
                Que::Clave => vec2(420.0, 70.0),
                Que::Musica => vec2(460.0, 90.0),
                Que::Pista => vec2(360.0, 30.0),
                _ => vec2(280.0, 40.0),
            } * (pieza.tamano as f32 / 100.0)
                * k;
            match filas.last_mut() {
                Some(f) if pieza.junto => f.push(medida),
                _ => filas.push(vec![medida]),
            }
        }
        let (hueco, margen) = (36.0 * k, 70.0 * k);
        let altos: Vec<f32> = filas.iter().map(|f| f.iter().map(|m| m.y).fold(0.0, f32::max)).collect();
        let total = altos.iter().sum::<f32>() + hueco * altos.len().saturating_sub(1) as f32;
        let mut y = [caja.top() + margen, caja.center().y - total / 2.0, caja.bottom() - margen - total][zona.fila as usize];
        for (f, alto) in filas.iter().zip(altos) {
            let ancho = f.iter().map(|m| m.x).sum::<f32>() + hueco * (f.len() - 1) as f32;
            let mut x = [caja.left() + margen, caja.center().x - ancho / 2.0, caja.right() - margen - ancho][zona.columna as usize];
            for m in f {
                p.rect_filled(Rect::from_min_size(egui::pos2(x, y), *m), (m.y / 2.0).min(4.0), Color32::from_white_alpha(215));
                x += m.x + hueco;
            }
            y += alto + hueco;
        }
    }
}

fn elegir_imagen(ctx: egui::Context, enviar: Sender<(String, PathBuf)>, monitor: String, actual: Option<&Path>) {
    let carpeta = actual.and_then(Path::parent).map(Path::to_path_buf).unwrap_or_else(tema::casa);
    std::thread::spawn(move || {
        let elegida = rfd::FileDialog::new()
            .set_title(format!("{} {monitor}", t("Fondo de bloqueo para", "Lock screen wallpaper for")))
            .add_filter(t("Imágenes y vídeos", "Images and videos"), &["jpg", "jpeg", "png", "webp", "mp4", "mkv", "webm", "mov", "avi", "m4v", "gif"])
            .set_directory(carpeta)
            .pick_file();
        if let Some(ruta) = elegida {
            let _ = enviar.send((monitor, ruta));
            ctx.request_repaint();
        }
    });
}

fn tipografia(ui: &mut Ui, nombre: &str, valor: &mut String, familias: &[String]) {
    fila(ui, nombre, |ui| {
        let normal = t("Inter (normal)", "Inter (default)");
        let elegida = if valor.is_empty() { normal.to_owned() } else { valor.clone() };
        egui::ComboBox::from_id_salt(nombre).width(190.0).truncate().height(360.0).selected_text(elegida).show_ui(ui, |ui| {
            ui.selectable_value(valor, String::new(), normal);
            for f in familias {
                ui.selectable_value(valor, f.clone(), f);
            }
        });
    });
}

fn tarjeta(ui: &mut Ui, dentro: impl FnOnce(&mut Ui)) {
    Frame::new().fill(ui.visuals().faint_bg_color).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        dentro(ui);
    });
}

fn nota(ui: &mut Ui, texto: &str) {
    ui.label(RichText::new(texto).weak().size(13.5));
}

/// Algo que se puede pulsar a todo lo ancho.
fn renglon(ui: &mut Ui, alto: f32, elegido: bool, dentro: impl FnOnce(&mut Ui)) -> egui::Response {
    let (caja, r) = ui.allocate_exact_size(vec2(ui.available_width(), alto), egui::Sense::click());
    let v = ui.visuals();
    if elegido {
        ui.painter().rect_filled(caja, 9.0, v.selection.bg_fill);
    } else if r.hovered() {
        ui.painter().rect_filled(caja, 9.0, v.widgets.inactive.bg_fill.gamma_multiply(0.7));
    }
    let tinta = if elegido { v.selection.stroke.color } else { v.widgets.inactive.fg_stroke.color };
    let mut hijo = ui.new_child(UiBuilder::new().max_rect(caja.shrink2(vec2(10.0, 0.0))).layout(Layout::left_to_right(Align::Center)));
    hijo.style_mut().interaction.selectable_labels = false;
    hijo.visuals_mut().override_text_color = elegido.then_some(tinta);
    dentro(&mut hijo);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// El nombre a la izquierda y con qué se cambia a la derecha.
fn fila(ui: &mut Ui, nombre: &str, dentro: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.label(nombre);
        ui.with_layout(Layout::right_to_left(Align::Center), dentro);
    });
}

fn marcar(ui: &mut Ui, nombre: &str, valor: &mut bool) {
    fila(ui, nombre, |ui| interruptor(ui, valor));
}

fn escribir(ui: &mut Ui, nombre: &str, valor: &mut String, hueco: &str, largo: usize) {
    fila(ui, nombre, |ui| {
        ui.add(egui::TextEdit::singleline(valor).hint_text(hueco).desired_width(180.0).char_limit(largo));
    });
}

fn interruptor(ui: &mut Ui, valor: &mut bool) {
    let (caja, mut r) = ui.allocate_exact_size(vec2(38.0, 22.0), egui::Sense::click());
    if r.clicked() {
        *valor = !*valor;
        r.mark_changed();
    }
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *valor, ""));
    let a = ui.ctx().animate_bool_responsive(r.id, *valor);
    let v = ui.visuals();
    let fuerza = if ui.is_enabled() { 1.0 } else { 0.45 };
    let fondo = v.widgets.inactive.bg_fill.lerp_to_gamma(v.selection.bg_fill, a).gamma_multiply(fuerza);
    let bola = v.widgets.inactive.fg_stroke.color.lerp_to_gamma(v.selection.stroke.color, a).gamma_multiply(fuerza);
    let p = ui.painter();
    p.rect_filled(caja, 11.0, fondo);
    if r.has_focus() {
        p.rect_stroke(caja, 11.0, Stroke::new(1.5, v.widgets.inactive.fg_stroke.color), egui::StrokeKind::Outside);
    }
    p.circle_filled(egui::pos2(egui::lerp(caja.left() + 11.0..=caja.right() - 11.0, a), caja.center().y), 7.5, bola);
    r.on_hover_cursor(egui::CursorIcon::PointingHand);
}

/// Las nueve zonas de la pantalla, en pequeño.
fn elegir_zona(ui: &mut Ui, puesta: Zona) -> Option<Zona> {
    let (caja, _) = ui.allocate_exact_size(vec2(84.0, 50.0), egui::Sense::hover());
    let (medida, mut nueva) = (caja.size() / 3.0, None);
    for zona in Zona::todas() {
        let una = Rect::from_min_size(caja.min + vec2(zona.columna as f32, zona.fila as f32) * medida, medida).shrink(1.5);
        let r = ui.interact(una, ui.scope_id().with(("zona", zona.fila, zona.columna)), egui::Sense::click());
        let v = ui.visuals();
        let color = if zona == puesta { v.selection.bg_fill } else if r.hovered() { v.widgets.active.bg_fill } else { v.widgets.inactive.bg_fill };
        ui.painter().rect_filled(una, 3.0, color);
        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && zona != puesta {
            nueva = Some(zona);
        }
    }
    nueva
}

fn elegir_tono(ui: &mut Ui, tono: &mut Tono, c: &tema::Colores) {
    ui.spacing_mut().item_spacing.x = 6.0;
    let mut propio = if let Tono::Propio(x) = *tono { x } else { [255, 170, 90] };
    let era = matches!(tono, Tono::Propio(_));
    let r = ui.color_edit_button_srgb(&mut propio).on_hover_text(t("El que quieras", "Any colour"));
    if r.changed() || (r.clicked() && !era) {
        *tono = Tono::Propio(propio);
    }
    if era {
        ui.painter().rect_stroke(r.rect.expand(2.5), 6.0, Stroke::new(1.5, c.texto), egui::StrokeKind::Outside);
    }
    for (cual, _) in TONOS.into_iter().rev() {
        let (color, nombre) = match cual {
            Tono::Tema => (c.sobre_fondo, t("Del tema", "From the theme")),
            Tono::Acento => (c.acento, t("Acento", "Accent")),
            Tono::Blanco => (Color32::WHITE, t("Blanco", "White")),
            _ => (Color32::BLACK, t("Negro", "Black")),
        };
        let (caja, r) = ui.allocate_exact_size(vec2(24.0, 24.0), egui::Sense::click());
        let p = ui.painter();
        p.circle(caja.center(), 9.0, color, Stroke::new(1.0, c.texto.gamma_multiply(0.35)));
        if *tono == cual {
            p.circle_stroke(caja.center(), 11.5, Stroke::new(1.5, c.texto));
        }
        if r.on_hover_text(nombre).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            *tono = cual;
        }
    }
}

/// Botones juntos de los que siempre hay uno elegido, a todo lo ancho.
fn segmentos<T: PartialEq + Copy>(ui: &mut Ui, valor: &mut T, opciones: &[(T, &str)]) {
    let ancho = ui.available_width() - 6.0;
    segmentos_de(ui, ancho, valor, opciones);
}

fn segmentos_de<T: PartialEq + Copy>(ui: &mut Ui, ancho: f32, valor: &mut T, opciones: &[(T, &str)]) {
    let v = ui.visuals();
    // Fuera de una tarjeta el fondo ya es el oscuro.
    let fondo = if ancho > 0.0 { v.extreme_bg_color } else { v.faint_bg_color };
    Frame::new().fill(fondo).corner_radius(CornerRadius::same(9)).inner_margin(Margin::same(3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.spacing_mut().button_padding.x = 4.0;
            // Lo que sobra se reparte: así caben los nombres largos junto a los cortos.
            let letra = egui::TextStyle::Button.resolve(ui.style());
            let medidas: Vec<f32> = opciones.iter().map(|o| ui.painter().layout_no_wrap(o.1.to_owned(), letra.clone(), Color32::WHITE).size().x + 10.0).collect();
            let sobra = (ancho - medidas.iter().sum::<f32>() - 2.0 * (opciones.len() - 1) as f32).max(0.0) / opciones.len() as f32;
            for ((v, texto), medida) in opciones.iter().zip(medidas) {
                if ui.add_sized(vec2(medida + sobra, 26.0), Button::selectable(*valor == *v, *texto)).clicked() {
                    *valor = *v;
                }
            }
        });
    });
}

fn deslizador(ui: &mut Ui, nombre: &str, valor: &mut u32, rango: std::ops::RangeInclusive<u32>, unidad: &str) {
    fila(ui, nombre, |ui| {
        ui.spacing_mut().slider_width = 120.0;
        ui.add(Slider::new(valor, rango).suffix(unidad));
    });
}

/// Como `deslizador`, pero en 0 no pasa nunca.
fn hasta(ui: &mut Ui, nombre: &str, valor: &mut u32, rango: std::ops::RangeInclusive<u32>, unidad: &str) {
    fila(ui, nombre, |ui| {
        ui.spacing_mut().slider_width = 100.0;
        let nunca = t("Nunca", "Never");
        ui.add(Slider::new(valor, rango).custom_formatter(|n, _| if n < 1.0 { nunca.to_owned() } else { format!("{n}{unidad}") }));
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
        v.faint_bg_color = mezcla(0.06);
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
