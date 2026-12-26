//! El cliente de Wayland: pide el bloqueo, cubre cada monitor y recibe el teclado y el ratón.
//!
//! El orden importa: primero se bloquea con el fondo ya preparado (memoria compartida, sin GPU)
//! y recién después se arranca OpenGL, que es lo lento.

use crate::acceso::{self, Acceso};
use crate::animado::{Acabado, Programas, Proyector};
use crate::fondo::{self, Ajuste, Fondo};
use crate::gl::{self, Gl, Lienzo};
use crate::idioma::t;
use crate::interfaz::{self, Accion, Estado, Fase, Texturas, Vista};
use crate::letras::Letras;
use crate::musica::{self, LADO_CARATULA, Novedad};
use crate::opciones::Opciones;
use crate::piezas::{self, Que};
use crate::{SALIDA_SIN_BLOQUEO, SIN_VIDEO, pam, paralaje, tema, vigia};
use egui::{Event, PointerButton, Pos2, RawInput, Rect, Vec2, pos2};
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, FrameCallbackData};
use smithay_client_toolkit::output::{OutputHandler, OutputInfo, OutputState};
use smithay_client_toolkit::reexports::calloop::channel::{self, Sender};
use smithay_client_toolkit::reexports::calloop::signals::{Signal, Signals};
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::reexports::calloop::generic::Generic;
use smithay_client_toolkit::reexports::calloop::{EventLoop, Interest, LoopHandle, Mode, PostAction};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::reexports::protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState, SimpleGlobal};
use smithay_client_toolkit::registry_handlers;
use smithay_client_toolkit::seat::keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers};
use smithay_client_toolkit::seat::pointer::cursor_shape::CursorShapeManager;
use smithay_client_toolkit::seat::pointer::{BTN_LEFT, PointerEvent, PointerEventKind, PointerHandler};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::session_lock::{SessionLock, SessionLockHandler, SessionLockState, SessionLockSurface, SessionLockSurfaceConfigure};
use smithay_client_toolkit::shm::{Shm, ShmHandler, raw::RawPool};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::{wl_buffer, wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface};
use wayland_client::{Connection, QueueHandle};
use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};
use wayland_protocols_wlr::output_power_management::v1::client::zwlr_output_power_manager_v1::ZwlrOutputPowerManagerV1;
use wayland_protocols_wlr::output_power_management::v1::client::zwlr_output_power_v1::{Mode as Encendido, ZwlrOutputPowerV1};
use zeroize::Zeroizing;

/// Si un monitor no pide otro cuadro en este tiempo, está apagado: el vídeo se pausa.
const APAGADO: Duration = Duration::from_millis(700);
/// Reservado de una vez: si la cadena creciera, quedarían copias de la contraseña en memoria.
const LARGO_CLAVE: usize = 512;

/// La imagen, sus ajustes y lo que tiene que medir.
type Pedido = (PathBuf, Ajuste, (u32, u32));

struct Monitor {
    salida: wl_output::WlOutput,
    nombre: String,
    superficie: SessionLockSurface,
    vista_wl: Option<wp_viewport::WpViewport>,
    /// Medida en puntos y en píxeles reales.
    logica: (u32, u32),
    real: (u32, u32),
    fondo: Option<Fondo>,
    /// De qué imagen y con qué ajustes es el fondo pedido.
    pedido: Option<Pedido>,
    gl: Option<Dibujo>,
    esperando_cuadro: bool,
    ultimo_cuadro: Instant,
    /// El proyector de su fondo animado.
    proyector: Option<u64>,
    sucio: bool,
    eventos: Vec<Event>,
}

struct Dibujo {
    lienzo: Lienzo,
    egui: egui::Context,
    vista: Vista,
    texturas: Texturas,
    animado: Option<Acabado>,
}

enum Mensaje {
    Clave(Result<(), String>),
    Fondo(String, Pedido, Result<Fondo, String>),
    /// Las tipografías elegidas, y los nombres con los que se pidieron.
    Letras([String; 2], Letras),
    /// Una con los signos que faltaban.
    Tipografia(Arc<egui::FontData>),
}

struct App {
    inicio: Instant,
    conexion: Connection,
    qh: QueueHandle<Self>,
    bucle: LoopHandle<'static, Self>,
    registro: RegistryState,
    asientos: SeatState,
    salidas: OutputState,
    compositor: CompositorState,
    shm: Shm,
    viewporter: SimpleGlobal<wp_viewporter::WpViewporter, 1>,
    cursores: Option<CursorShapeManager>,
    bloqueo: Option<SessionLock>,
    monitores: Vec<Monitor>,
    fondos: tema::Fondos,
    videos: tema::Fondos,
    proyectores: Vec<Proyector>,
    programas: Option<Programas>,
    /// Cuántos proyectores se han lanzado; también sirve para darles nombre.
    lanzados: u64,
    sin_video: bool,

    teclado: Option<wl_keyboard::WlKeyboard>,
    puntero: Option<wl_pointer::WlPointer>,
    forma: Option<WpCursorShapeDeviceV1>,
    entrada_puntero: u32,
    cursor: Option<Shape>,
    teclas: Modifiers,

    gl: Option<Gl>,
    gl_fallo: bool,
    clave: Zeroizing<String>,
    estado: Estado,
    principal: Option<wl_surface::WlSurface>,
    ultima_actividad: Instant,
    /// Lo último que se tocó, también mover el ratón.
    ultimo_gesto: Instant,
    /// Hasta cuándo hay gracia, contando el tiempo suspendido, y dónde estaba el ratón.
    gracia: Option<(Duration, Option<Pos2>)>,
    energia: SimpleGlobal<ZwlrOutputPowerManagerV1, 1>,
    /// Los monitores apagados.
    apagados: Vec<ZwlrOutputPowerV1>,
    hora: String,
    caratula: Option<(String, Vec<u8>)>,
    letras: Letras,
    /// Se buscan mientras arranca OpenGL.
    buscando: Option<std::thread::JoinHandle<Letras>>,
    tipografia: Option<Arc<egui::FontData>>,
    tipografia_pedida: bool,
    mensajes: Sender<Mensaje>,
    /// Ya se entró: no se dibuja nada más, para que el compositor pueda cerrarse sin cuadros a medias.
    quieto: bool,
    fin: Option<i32>,
}

/// Bloquea hasta que se abra. Devuelve el código de salida del proceso.
/// Con `acceso` no desbloquea nada: sirve para iniciar una sesión.
/// `sola`: se bloqueó por no usarla, y durante la gracia de las opciones se abre con solo mover el ratón.
pub fn bloquear(probar: Option<Duration>, sola: bool, acceso: Option<Acceso>) -> i32 {
    let inicio = Instant::now();
    let Ok(conexion) = Connection::connect_to_env() else {
        eprintln!("lockles: {}", t("no hay una sesión de Wayland", "there is no Wayland session"));
        return SALIDA_SIN_BLOQUEO;
    };
    let (globales, mut cola) = match registry_queue_init(&conexion) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("lockles: {e}");
            return SALIDA_SIN_BLOQUEO;
        }
    };
    let qh: QueueHandle<App> = cola.handle();
    let mut eventos: EventLoop<App> = EventLoop::try_new().expect("epoll");
    let bucle = eventos.handle();
    let (mensajes, recibir) = channel::channel();

    let (Ok(compositor), Ok(shm)) = (CompositorState::bind(&globales, &qh), Shm::bind(&globales, &qh)) else {
        eprintln!("lockles: {} (wl_compositor, wl_shm)", t("el compositor no ofrece lo básico", "the compositor lacks the basics"));
        return SALIDA_SIN_BLOQUEO;
    };
    let pedir = SessionLockState::new(&globales, &qh);
    let mut app = App {
        inicio,
        conexion: conexion.clone(),
        bucle: bucle.clone(),
        registro: RegistryState::new(&globales),
        asientos: SeatState::new(&globales, &qh),
        salidas: OutputState::new(&globales, &qh),
        compositor,
        shm,
        viewporter: SimpleGlobal::bind(&globales, &qh).expect("versión de wp_viewporter"),
        cursores: CursorShapeManager::bind(&globales, &qh).ok(),
        bloqueo: None,
        monitores: Vec::new(),
        fondos: tema::fondos(),
        videos: tema::videos(),
        proyectores: Vec::new(),
        programas: None,
        lanzados: 0,
        sin_video: std::env::var_os(SIN_VIDEO).is_some(),
        teclado: None,
        puntero: None,
        forma: None,
        entrada_puntero: 0,
        cursor: None,
        teclas: Modifiers::default(),
        gl: None,
        gl_fallo: false,
        clave: Zeroizing::new(String::with_capacity(LARGO_CLAVE)),
        estado: Estado {
            fase: Fase::Escribiendo,
            desde: inicio,
            letras: Vec::new(),
            mayus: false,
            despierto: false,
            colores: tema::Colores::leer(),
            opciones: leer_opciones(acceso.as_ref()),
            acceso,
            clima: tema::clima(),
            avisos: tema::avisos(),
            intentos: (0, String::new()),
            gracia: false,
            cancion: None,
        },
        principal: None,
        ultima_actividad: inicio,
        ultimo_gesto: inicio,
        gracia: None,
        energia: SimpleGlobal::bind(&globales, &qh).expect("zwlr_output_power_manager_v1"),
        apagados: Vec::new(),
        hora: String::new(),
        caratula: None,
        letras: Letras::default(),
        buscando: None,
        tipografia: None,
        tipografia_pedida: false,
        mensajes,
        quieto: false,
        fin: None,
        qh: qh.clone(),
    };

    // Tras una caída ya no: sería una forma de abrirla.
    if sola && !app.sin_video && app.estado.opciones.gracia > 0 {
        app.gracia = Some((desde_que_arranco() + Duration::from_secs(app.estado.opciones.gracia as u64), None));
        app.estado.gracia = true;
    }

    // Nombres y medidas de los monitores.
    if let Err(e) = cola.roundtrip(&mut app) {
        eprintln!("lockles: {e}");
        return SALIDA_SIN_BLOQUEO;
    }
    match pedir.lock(&qh) {
        Ok(b) => app.bloqueo = Some(b),
        Err(_) => {
            eprintln!("lockles: {} (ext-session-lock)", t("este compositor no permite bloquear la pantalla", "this compositor cannot lock the screen"));
            return SALIDA_SIN_BLOQUEO;
        }
    }
    for salida in app.salidas.outputs().collect::<Vec<_>>() {
        app.cubrir(salida);
    }

    let o = &app.estado.opciones;
    if !(o.letra.is_empty() && o.letra_reloj.is_empty()) {
        let (reloj, texto) = (o.letra_reloj.clone(), o.letra.clone());
        app.buscando = Some(std::thread::spawn(move || Letras::buscar(&reloj, &texto)));
    }
    WaylandSource::new(conexion, cola).insert(bucle.clone()).expect("fuente de Wayland");
    let fuente = |r: Result<_, _>| {
        if r.is_err() {
            eprintln!("lockles: {}", t("no se pudo agregar una fuente de eventos", "could not add an event source"));
        }
    };
    fuente(bucle.insert_source(recibir, |e, _, app: &mut App| {
        if let channel::Event::Msg(m) = e {
            app.mensaje(m);
        }
    }).map(drop).map_err(drop));
    // `pkill -USR1 lockles` abre, igual que con hyprlock: sirve desde una TTY si algo va mal.
    if app.estado.acceso.is_none() {
        fuente(match Signals::new(&[Signal::SIGUSR1]) {
            Ok(s) => bucle.insert_source(s, |_, _, app: &mut App| app.abrir()).map(drop).map_err(drop),
            Err(_) => Err(()),
        });
    }
    fuente(bucle.insert_source(Timer::from_duration(Duration::from_secs(1)), |_, _, app: &mut App| {
        app.cada_segundo();
        // Justo después de cada segundo, para que los del reloj no se salten ninguno.
        let pasado = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_millis());
        TimeoutAction::ToDuration(Duration::from_millis(1005 - pasado as u64))
    }).map(drop).map_err(drop));
    if let Some(v) = vigia::nuevo() {
        fuente(bucle.insert_source(v, |_, archivo, app: &mut App| {
            if vigia::leer(archivo) {
                app.releer();
            }
            Ok(PostAction::Continue)
        }).map(drop).map_err(drop));
    }
    if let Some(espera) = probar {
        fuente(bucle.insert_source(Timer::from_duration(espera), |_, _, app: &mut App| {
            app.abrir();
            TimeoutAction::Drop
        }).map(drop).map_err(drop));
    }

    while app.fin.is_none() {
        if let Err(e) = eventos.dispatch(None, &mut app) {
            eprintln!("lockles: {}: {e}", t("se perdió la conexión con el compositor", "lost the connection to the compositor"));
            return SALIDA_SIN_BLOQUEO;
        }
        gl::atender_cola(&app.conexion);
        app.arrancar_gl();
    }
    app.fin.unwrap_or(0)
}

/// El tiempo desde que arrancó el equipo, también el que estuvo suspendido.
fn desde_que_arranco() -> Duration {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `t` es válido.
    unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut t) };
    Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}

fn leer_opciones(acceso: Option<&Acceso>) -> Opciones {
    let mut o = Opciones::leer();
    if let Some(a) = acceso {
        piezas::para_entrar(&mut o.piezas, a.usuarios.len() > 1);
        o.para_entrar();
    }
    o
}

impl App {
    fn marca(&self, que: &str) {
        if std::env::var_os("LOCKLES_TIEMPOS").is_some() {
            eprintln!("lockles: {:>6.1} ms  {que}", self.inicio.elapsed().as_secs_f32() * 1000.0);
        }
    }

    // ---- monitores

    fn cubrir(&mut self, salida: wl_output::WlOutput) {
        let Some(bloqueo) = &self.bloqueo else { return };
        if self.monitores.iter().any(|m| m.salida == salida) {
            return;
        }
        let superficie = self.compositor.create_surface(&self.qh);
        let vista_wl = self.viewporter.get().ok().map(|v| v.get_viewport(&superficie, &self.qh, ()));
        let superficie = bloqueo.create_lock_surface(superficie, &salida, &self.qh);
        let nombre = self.salidas.info(&salida).and_then(|i| i.name).unwrap_or_default();
        self.monitores.push(Monitor {
            salida,
            nombre,
            superficie,
            vista_wl,
            logica: (0, 0),
            real: (0, 0),
            fondo: None,
            pedido: None,
            gl: None,
            esperando_cuadro: false,
            ultimo_cuadro: Instant::now(),
            proyector: None,
            sucio: false,
            eventos: Vec::new(),
        });
    }

    fn indice(&self, superficie: &wl_surface::WlSurface) -> Option<usize> {
        self.monitores.iter().position(|m| m.superficie.wl_surface() == superficie)
    }

    fn pedir_fondo(&mut self, i: usize) {
        let m = &mut self.monitores[i];
        let ajuste = (&self.estado.opciones).into();
        let Some(ruta) = self.estado.opciones.fondo(&self.fondos, &m.nombre) else { return };
        let medida = self.estado.opciones.medida_del_fondo(m.real);
        let (ancho, alto) = medida;
        m.pedido = Some((ruta.clone(), ajuste, medida));
        m.fondo = fondo::guardado(&ruta, ancho, alto, ajuste);
        if m.fondo.is_none() {
            let (nombre, enviar) = (m.nombre.clone(), self.mensajes.clone());
            std::thread::spawn(move || {
                let listo = fondo::preparar(&ruta, ancho, alto, ajuste);
                let _ = enviar.send(Mensaje::Fondo(nombre, (ruta, ajuste, medida), listo));
            });
        }
    }

    /// El primer cuadro, sin GPU: es lo que permite que el bloqueo sea inmediato.
    fn primer_cuadro(&mut self, i: usize) {
        let m = &self.monitores[i];
        let (ancho, alto) = m.real;
        let Ok(mut memoria) = RawPool::new(ancho as usize * alto as usize * 4, &self.shm) else {
            eprintln!("lockles: {}: {}", m.nombre, t("no hay memoria compartida", "no shared memory"));
            return;
        };
        let destino = memoria.mmap();
        // Xbgr8888 en memoria es R, G, B, x: se copia tal cual. Si no está, se cambia el orden.
        let directo = self.shm.formats().contains(&wl_shm::Format::Xbgr8888);
        match &m.fondo {
            Some(f) => {
                // Si le sobra para el paralaje, la parte del centro.
                let (x, y) = paralaje::centro(m.real, (f.ancho, f.alto));
                let filas = f.nitido.chunks_exact(f.ancho as usize * 4).skip(y as usize);
                for (d, o) in destino.chunks_exact_mut(ancho as usize * 4).zip(filas) {
                    let o = &o[x as usize * 4..][..d.len()];
                    if directo {
                        d.copy_from_slice(o);
                    } else {
                        d.chunks_exact_mut(4).zip(o.chunks_exact(4)).for_each(|(d, o)| d.copy_from_slice(&[o[2], o[1], o[0], 255]));
                    }
                }
            }
            None => destino.chunks_exact_mut(4).for_each(|d| d.copy_from_slice(&[13, 13, 13, 255])),
        }
        let formato = if directo { wl_shm::Format::Xbgr8888 } else { wl_shm::Format::Xrgb8888 };
        let bufer = memoria.create_buffer(0, ancho as i32, alto as i32, ancho as i32 * 4, formato, (), &self.qh);
        let s = m.superficie.wl_surface();
        s.attach(Some(&bufer), 0, 0);
        s.damage_buffer(0, 0, ancho as i32, alto as i32);
        s.commit();
        bufer.destroy();
    }

    // ---- dibujo

    fn arrancar_gl(&mut self) {
        if self.gl_fallo || self.fin.is_some() || self.monitores.iter().all(|m| m.gl.is_some() || m.real.0 == 0) {
            return;
        }
        if self.monitores.iter().any(|m| m.real.0 == 0) && self.gl.is_none() {
            return; // primero se cubren todos
        }
        let _ = self.conexion.flush();
        if self.gl.is_none() {
            match Gl::nuevo(&self.conexion) {
                Ok(gl) => self.gl = Some(gl),
                Err(e) => return self.sin_gl(&e),
            }
            self.marca("OpenGL listo");
            if let Some(letras) = self.buscando.take().and_then(|h| h.join().ok()) {
                self.letras = letras;
                self.marca("tipografías listas");
            }
            self.escuchar_musica();
        }
        for i in 0..self.monitores.len() {
            let m = &mut self.monitores[i];
            if m.gl.is_some() || m.real.0 == 0 {
                continue;
            }
            match self.gl.as_ref().unwrap().lienzo(m.superficie.wl_surface(), m.real.0, m.real.1) {
                Ok(lienzo) => {
                    let egui = egui::Context::default();
                    egui.set_fonts(interfaz::tipografias(&self.letras, self.tipografia.clone()));
                    m.gl = Some(Dibujo { lienzo, egui, vista: Vista::nueva(), texturas: Texturas::default(), animado: None });
                }
                Err(e) => return self.sin_gl(&e),
            }
            self.subir_fondo(i, false);
            self.subir_caratula(i);
            self.dibujar(i);
        }
        self.marca("interfaz visible");
        self.ajustar_videos();
    }

    /// Sin OpenGL queda el fondo a la vista y se puede escribir la contraseña a ciegas.
    fn sin_gl(&mut self, error: &str) {
        eprintln!("lockles: {}: {error}", t("sin OpenGL, se sigue solo con el fondo", "no OpenGL, only the wallpaper is shown"));
        self.gl_fallo = true;
    }

    fn subir_fondo(&mut self, i: usize, tarde: bool) {
        let m = &mut self.monitores[i];
        let (Some(gl), Some(d)) = (&self.gl, &mut m.gl) else { return };
        let Some(mut f) = m.fondo.take() else { return };
        f.completar();
        if gl.usar(&d.lienzo).is_err() {
            return;
        }
        // El actual pasa a ser el previo, y el previo anterior deja su lugar al nuevo.
        let libres = d.texturas.previos.take();
        d.texturas.previos = d.texturas.nitido.zip(d.texturas.borroso).map(|(n, b)| [n, b]);
        d.texturas.nitido = Some(d.lienzo.textura(libres.map(|l| l[0]), &f.nitido, f.ancho, f.alto));
        d.texturas.borroso = Some(d.lienzo.textura(libres.map(|l| l[1]), &f.borroso, f.ancho, f.alto));
        d.texturas.tarde = tarde.then(Instant::now);
    }

    // ---- fondo animado. Todo lo que falle aquí deja a la vista la imagen fija.

    /// Lanza los vídeos que hacen falta y suelta los que ya no.
    fn ajustar_videos(&mut self) {
        if self.sin_video || self.gl.is_none() || self.gl_fallo {
            return;
        }
        for i in 0..self.monitores.len() {
            let m = &self.monitores[i];
            let ruta = self.estado.opciones.video(&self.fondos, &self.videos, &m.nombre).filter(|_| m.gl.is_some());
            let medida = self.estado.opciones.medida_del_fondo(m.real);
            let proyector = ruta.and_then(|ruta| {
                let ya = self.proyectores.iter().find(|p| p.ruta == ruta && p.medida == medida).map(|p| p.id);
                ya.or_else(|| self.lanzar(&ruta, medida).inspect_err(|e| eprintln!("lockles: {}: {e}", t("fondo animado", "video wallpaper"))).ok())
            });
            let m = &mut self.monitores[i];
            if m.proyector != proyector {
                m.proyector = proyector;
                if let Some(d) = &mut m.gl {
                    d.texturas.video_visible = false;
                }
            }
        }
        let monitores = &self.monitores;
        let sobran: Vec<Proyector> = self.proyectores.extract_if(.., |p| !monitores.iter().any(|m| m.proyector == Some(p.id))).collect();
        for p in sobran {
            self.soltar_video(p);
        }
    }

    fn lanzar(&mut self, ruta: &Path, medida: (u32, u32)) -> Result<u64, String> {
        self.lanzados += 1;
        let id = self.lanzados;
        let p = Proyector::nuevo(id, ruta, medida)?;
        let escucha = p.escucha().map_err(|e| e.to_string())?;
        self.bucle
            .insert_source(Generic::new(escucha, Interest::READ, Mode::Level), move |_, _, app: &mut App| Ok(app.cuadro_de_video(id)))
            .map_err(|e| e.to_string())?;
        self.proyectores.push(p);
        Ok(id)
    }

    fn soltar_video(&self, p: Proyector) {
        let activo = self.gl.as_ref().zip(self.monitores.iter().find_map(|m| m.gl.as_ref())).filter(|(gl, d)| gl.usar(&d.lienzo).is_ok());
        p.soltar(activo.map(|(_, d)| d.lienzo.pintor.gl().as_ref()));
    }

    fn cuadro_de_video(&mut self, id: u64) -> PostAction {
        let Some(n) = self.proyectores.iter().position(|p| p.id == id) else { return PostAction::Remove };
        if let Err(e) = self.pintar_video(n) {
            eprintln!("lockles: {}: {e}", t("fondo animado", "video wallpaper"));
            let p = self.proyectores.remove(n);
            self.soltar_video(p);
            for i in 0..self.monitores.len() {
                if self.monitores[i].proyector == Some(id) {
                    if let Some(d) = &mut self.monitores[i].gl {
                        d.texturas.video_visible = false;
                    }
                    self.dibujar(i);
                }
            }
            return PostAction::Remove;
        }
        PostAction::Continue
    }

    fn pintar_video(&mut self, n: usize) -> Result<(), String> {
        let gl = self.gl.as_ref().ok_or("sin OpenGL")?;
        let Some(d) = self.monitores.iter().find_map(|m| m.gl.as_ref()) else { return Ok(()) };
        gl.usar(&d.lienzo)?;
        let suyo = d.lienzo.pintor.gl().clone();
        let id = self.proyectores[n].id;
        let Some(cuadro) = self.proyectores[n].recibir(gl, &suyo)? else { return Ok(()) };
        if self.programas.is_none() {
            self.programas = Some(Programas::nuevos(&suyo)?);
            self.marca("primer cuadro del vídeo");
        }
        let ajuste = Ajuste::from(&self.estado.opciones);
        for i in 0..self.monitores.len() {
            let m = &mut self.monitores[i];
            let (Some(d), true) = (&mut m.gl, m.proyector == Some(id)) else { continue };
            let medida = self.estado.opciones.medida_del_fondo(m.real);
            if d.animado.as_ref().is_none_or(|a| a.de != id || a.medida() != medida) {
                // El de antes termina de irse; otro cuadro llegará.
                if d.texturas.video.is_some() && d.vista.video() > 0.0 && !d.texturas.video_visible {
                    continue;
                }
                if let Some(viejas) = d.texturas.video.take() {
                    viejas.into_iter().for_each(|t| d.lienzo.pintor.free_texture(t));
                }
                let a = Acabado::nuevo(suyo.clone(), id, medida)?;
                d.texturas.video = Some(a.salidas.map(|t| d.lienzo.pintor.register_native_texture(t)));
                d.animado = Some(a);
            }
            let (Some(a), Some(programas)) = (&mut d.animado, &self.programas) else { continue };
            a.pintar(programas, cuadro, ajuste)?;
            d.texturas.video_visible = true;
            self.dibujar(i);
        }
        Ok(())
    }

    /// Con los monitores apagados no se decodifica nada.
    fn pausar_videos(&mut self) {
        for p in &mut self.proyectores {
            let visible = |m: &Monitor| m.proyector == Some(p.id) && !(m.esperando_cuadro && m.ultimo_cuadro.elapsed() >= APAGADO);
            let alguno = self.monitores.iter().any(visible);
            p.pausar(!alguno);
        }
    }

    fn subir_caratula(&mut self, i: usize) {
        let (Some(gl), Some(d)) = (&self.gl, &mut self.monitores[i].gl) else { return };
        let actual = self.estado.cancion.as_ref().map(|c| c.caratula.as_str());
        match &self.caratula {
            Some((direccion, pixeles)) if actual == Some(direccion) => {
                if gl.usar(&d.lienzo).is_ok() {
                    d.texturas.caratula = Some(d.lienzo.textura(d.texturas.caratula, pixeles, LADO_CARATULA, LADO_CARATULA));
                }
            }
            // La textura vieja no se libera: son 150 KB y la próxima canción la reemplaza.
            _ if actual.is_some() => d.texturas.caratula = None,
            _ => {}
        }
    }

    fn redibujar(&mut self) {
        for i in 0..self.monitores.len() {
            self.dibujar(i);
        }
    }

    /// Dibuja ahora, o en cuanto el monitor pida otro cuadro.
    fn dibujar(&mut self, i: usize) {
        let principal = self.principal.as_ref().and_then(|s| self.indice(s)).unwrap_or(0) == i;
        let m = &mut self.monitores[i];
        if m.esperando_cuadro || self.quieto {
            m.sucio = true;
            return;
        }
        let (Some(gl), Some(d)) = (&self.gl, &mut m.gl) else { return };
        m.sucio = false;
        if let Err(e) = gl.usar(&d.lienzo) {
            return eprintln!("lockles: {e}");
        }
        let escala = m.real.0 as f32 / m.logica.0 as f32;
        let mut entrada = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(m.logica.0 as f32, m.logica.1 as f32))),
            time: Some(self.inicio.elapsed().as_secs_f64()),
            events: std::mem::take(&mut m.eventos),
            focused: true,
            ..Default::default()
        };
        entrada.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(escala);
        let mut resultado = None;
        let mut cuadro = d.egui.run_ui(entrada, |ui| {
            let r = d.vista.pintar(ui, &self.estado, principal, &d.texturas);
            // egui puede repetir la pasada; un clic de la primera no se debe perder.
            let previa = resultado.take().and_then(|p: interfaz::Salida| p.accion);
            resultado = Some(interfaz::Salida { accion: r.accion.or(previa), ..r });
        });
        let formas = d.egui.tessellate(std::mem::take(&mut cuadro.shapes), cuadro.pixels_per_point);
        d.lienzo.pintor.clear([d.lienzo.ancho, d.lienzo.alto], [0.0, 0.0, 0.0, 1.0]);
        d.lienzo.pintor.paint_and_update_textures(
            [d.lienzo.ancho, d.lienzo.alto],
            cuadro.pixels_per_point,
            &formas,
            &mut cuadro.textures_delta,
        );
        let s = m.superficie.wl_surface();
        s.frame(&self.qh, FrameCallbackData(s.clone()));
        if let Err(e) = gl.mostrar(&d.lienzo) {
            eprintln!("lockles: {e}");
            return;
        }
        m.esperando_cuadro = true;
        m.ultimo_cuadro = Instant::now();
        let repetir = cuadro.viewport_output.get(&egui::ViewportId::ROOT).is_some_and(|v| v.repaint_delay < Duration::from_millis(20));
        let Some(r) = resultado else { return };
        m.sucio = r.sigue || repetir;
        if principal && self.cursor.is_some() {
            self.poner_cursor(Some(if r.sobre_boton { Shape::Pointer } else { Shape::Default }));
        }
        match r.accion {
            Some(Accion::Enviar) => self.enviar(),
            Some(Accion::Despertar) => self.despertar(),
            Some(Accion::Musica(orden)) => {
                if let Some(c) = &self.estado.cancion {
                    musica::mandar(&c.reproductor, orden);
                }
            }
            Some(Accion::Usuario(i)) => self.elegir_usuario(i),
            Some(Accion::Sesion(i)) => self.elegir_sesion(i),
            Some(Accion::Energia(que)) => {
                self.estado.acceso.as_ref().map_or(acceso::energia as fn(_), |a| a.energia)(que);
            }
            None => {}
        }
    }

    fn elegir_sesion(&mut self, i: usize) {
        if let Some(a) = self.estado.acceso.as_mut().filter(|a| i < a.sesiones.len()) {
            a.sesion = i;
            self.redibujar();
        }
    }

    fn elegir_usuario(&mut self, i: usize) {
        let Some(a) = self.estado.acceso.as_mut().filter(|a| i < a.usuarios.len()) else { return };
        if a.usuario != i {
            (a.usuario, a.sesion) = (i, (a.ultima)(i));
            (a.al_elegir)(i);
            self.borrar_clave();
            self.estado.pasar_a(Fase::Escribiendo);
            return self.releer();
        }
        self.redibujar();
    }

    fn poner_cursor(&mut self, forma: Option<Shape>) {
        if self.cursor == forma {
            return;
        }
        self.cursor = forma;
        match (forma, &self.forma, &self.puntero) {
            (Some(f), Some(d), _) => d.set_shape(self.entrada_puntero, f),
            (None, _, Some(p)) => p.set_cursor(self.entrada_puntero, None, 0, 0),
            _ => {}
        }
    }

    // ---- contraseña

    fn despertar(&mut self) {
        self.ultima_actividad = Instant::now();
        if !self.estado.despierto {
            self.estado.despierto = true;
            self.redibujar();
        }
    }

    fn borrar_clave(&mut self) {
        self.clave = Zeroizing::new(String::with_capacity(LARGO_CLAVE));
        self.estado.letras.clear();
    }

    /// Se tocó algo. Devuelve si con eso bastaba: había gracia, o los monitores estaban apagados.
    fn gesto(&mut self) -> bool {
        self.ultimo_gesto = Instant::now();
        if self.gracia.take_if(|g| desde_que_arranco() < g.0).is_some() {
            self.abrir();
            return true;
        }
        self.encender()
    }

    fn apagar(&mut self) {
        let Ok(gestor) = self.energia.get() else { return };
        self.apagados = self.monitores.iter().map(|m| gestor.get_output_power(&m.salida, &self.qh, ())).collect();
        for m in &self.apagados {
            m.set_mode(Encendido::Off);
        }
    }

    fn encender(&mut self) -> bool {
        let habia = !self.apagados.is_empty();
        for m in self.apagados.drain(..) {
            m.set_mode(Encendido::On);
            m.destroy();
        }
        if habia {
            self.redibujar();
        }
        habia
    }

    fn tecla(&mut self, tecla: KeyEvent, repetida: bool) {
        if self.gesto() {
            return;
        }
        if matches!(self.estado.fase, Fase::Comprobando | Fase::Abriendo) {
            return;
        }
        self.ultima_actividad = Instant::now();
        let ctrl = self.teclas.ctrl;
        match tecla.keysym {
            Keysym::Return | Keysym::KP_Enter => {
                if !repetida {
                    self.estado.despierto = true;
                    self.enviar();
                }
            }
            Keysym::Escape => {
                self.borrar_clave();
                self.estado.pasar_a(Fase::Escribiendo);
                self.estado.despierto = false;
            }
            // Con flechas y tabulador, para quien no tenga el ratón a mano.
            Keysym::Up | Keysym::Down if self.estado.acceso.is_some() => {
                let a = self.estado.acceso.as_ref().map_or((0, 1), |a| (a.sesion, a.sesiones.len().max(1)));
                return self.elegir_sesion((a.0 + if tecla.keysym == Keysym::Down { 1 } else { a.1 - 1 }) % a.1);
            }
            Keysym::Tab if self.estado.acceso.is_some() => {
                let a = self.estado.acceso.as_ref().map_or((0, 1), |a| (a.usuario, a.usuarios.len().max(1)));
                return self.elegir_usuario((a.0 + 1) % a.1);
            }
            Keysym::BackSpace if ctrl => self.borrar_clave(),
            Keysym::BackSpace => {
                self.clave.pop();
                self.estado.letras.pop();
            }
            Keysym::u | Keysym::U if ctrl => self.borrar_clave(),
            _ => {
                if ctrl || self.teclas.alt || self.teclas.logo {
                    return;
                }
                let texto = Zeroizing::new(tecla.utf8.unwrap_or_default());
                let mut nuevas = texto.chars().filter(|c| !c.is_control()).peekable();
                if nuevas.peek().is_none() {
                    return;
                }
                self.estado.despierto = true;
                if self.estado.fase != Fase::Escribiendo {
                    self.estado.pasar_a(Fase::Escribiendo);
                }
                for c in nuevas {
                    if self.clave.len() + c.len_utf8() <= LARGO_CLAVE {
                        self.clave.push(c);
                        self.estado.letras.push(Instant::now());
                    }
                }
                self.poner_cursor(None);
            }
        }
        self.redibujar();
    }

    fn enviar(&mut self) {
        if self.clave.is_empty() || matches!(self.estado.fase, Fase::Comprobando | Fase::Abriendo) {
            return self.redibujar();
        }
        let clave = std::mem::replace(&mut self.clave, Zeroizing::new(String::with_capacity(LARGO_CLAVE)));
        let enviar = self.mensajes.clone();
        self.estado.pasar_a(Fase::Comprobando);
        let entrar = self.estado.acceso.as_ref().map(|a| (a.entrar.clone(), a.usuario, a.sesion));
        std::thread::spawn(move || {
            let r = match entrar {
                Some((entrar, usuario, sesion)) => entrar(usuario, sesion, clave),
                None => pam::comprobar(clave),
            };
            let _ = enviar.send(Mensaje::Clave(r));
        });
        self.redibujar();
    }

    fn mensaje(&mut self, m: Mensaje) {
        match m {
            Mensaje::Clave(Ok(())) => {
                self.estado.pasar_a(Fase::Abriendo);
                self.redibujar();
                let espera = Timer::from_duration(Duration::from_millis(if self.gl.is_some() { 230 } else { 0 }));
                let puesto = self.bucle.insert_source(espera, |_, _, app: &mut App| {
                    app.abrir();
                    TimeoutAction::Drop
                });
                if puesto.is_err() {
                    self.abrir();
                }
            }
            Mensaje::Clave(Err(texto)) => {
                self.estado.intentos = (self.estado.intentos.0 + 1, interfaz::hora_simple(&self.estado.opciones));
                self.borrar_clave();
                self.ultima_actividad = Instant::now();
                self.estado.pasar_a(Fase::Error(texto));
                self.redibujar();
            }
            Mensaje::Fondo(nombre, pedido, Ok(f)) => {
                self.marca("fondo preparado");
                // Si mientras tanto cambió el tema otra vez, este ya no sirve.
                let es = |m: &Monitor| m.nombre == nombre && m.pedido.as_ref() == Some(&pedido);
                if let Some(i) = self.monitores.iter().position(es) {
                    self.monitores[i].fondo = Some(f);
                    self.subir_fondo(i, true);
                    self.dibujar(i);
                }
            }
            Mensaje::Fondo(nombre, _, Err(e)) => eprintln!("lockles: {} {nombre}: {e}", t("fondo de", "wallpaper for")),
            Mensaje::Letras(nombres, letras) => {
                let o = &self.estado.opciones;
                if nombres == [o.letra_reloj.clone(), o.letra.clone()] {
                    self.letras = letras;
                    self.poner_letras();
                }
            }
            Mensaje::Tipografia(datos) => {
                self.tipografia = Some(datos);
                self.poner_letras();
            }
        }
    }

    fn poner_letras(&mut self) {
        for d in self.monitores.iter().filter_map(|m| m.gl.as_ref()) {
            d.egui.set_fonts(interfaz::tipografias(&self.letras, self.tipografia.clone()));
        }
        self.redibujar();
    }

    fn abrir(&mut self) {
        self.encender();
        if let Some(salir) = self.estado.acceso.as_ref().and_then(|a| a.salir.as_ref()) {
            salir();
            self.quieto = true;
            return self.marca("dentro");
        }
        if let Some(b) = self.bloqueo.take() {
            b.unlock();
            // Sin esperar la respuesta, el compositor podría ver morir al cliente antes que el desbloqueo.
            let _ = self.conexion.roundtrip();
            self.marca("abierto");
        }
        self.fin = Some(0);
    }

    // ---- lo que cambia solo

    fn cada_segundo(&mut self) {
        self.pausar_videos();
        let mut cambio = false;
        if self.estado.despierto
            && self.clave.is_empty()
            && matches!(self.estado.fase, Fase::Escribiendo | Fase::Error(_))
            && self.ultima_actividad.elapsed() > Duration::from_secs(self.estado.opciones.reposo as u64)
        {
            self.estado.despierto = false;
            self.estado.pasar_a(Fase::Escribiendo);
            cambio = true;
        }
        if self.gracia.take_if(|g| desde_que_arranco() >= g.0).is_some() {
            self.estado.gracia = false;
            cambio = true;
        }
        // En las pruebas los minutos son segundos.
        let espera = Duration::from_secs(self.estado.opciones.apagar as u64 * if cfg!(feature = "pruebas") { 1 } else { 60 });
        if !espera.is_zero() && self.estado.acceso.is_none() && self.apagados.is_empty() && self.ultimo_gesto.elapsed() >= espera {
            self.apagar();
        }
        // La hora se mira cada segundo, y no con una alarma, para que esté bien al volver de suspender.
        let hora = interfaz::hora(&self.estado.opciones);
        if hora != self.hora {
            self.hora = hora;
            self.estado.clima = tema::clima();
            cambio = true;
        }
        let avisos = tema::avisos();
        if avisos != self.estado.avisos {
            self.estado.avisos = avisos;
            cambio = true;
        }
        if cambio {
            self.redibujar();
        }
    }

    /// El tema o las opciones cambiaron con la pantalla ya bloqueada.
    fn releer(&mut self) {
        self.estado.colores = tema::Colores::leer();
        let antes = {
            let nuevas = leer_opciones(self.estado.acceso.as_ref());
            std::mem::replace(&mut self.estado.opciones, nuevas)
        };
        let nombres = [self.estado.opciones.letra_reloj.clone(), self.estado.opciones.letra.clone()];
        if nombres != [antes.letra_reloj, antes.letra] {
            let enviar = self.mensajes.clone();
            std::thread::spawn(move || {
                let letras = Letras::buscar(&nombres[0], &nombres[1]);
                let _ = enviar.send(Mensaje::Letras(nombres, letras));
            });
        }
        (self.fondos, self.videos) = (tema::fondos(), tema::videos());
        for i in 0..self.monitores.len() {
            let m = &self.monitores[i];
            let pedido = self.estado.opciones.fondo(&self.fondos, &m.nombre).map(|r| (r, Ajuste::from(&self.estado.opciones), self.estado.opciones.medida_del_fondo(m.real)));
            if m.real.0 > 0 && pedido.is_some() && pedido != m.pedido {
                self.pedir_fondo(i);
                self.subir_fondo(i, true);
            }
        }
        self.ajustar_videos();
        self.redibujar();
    }

    fn escuchar_musica(&mut self) {
        if !self.estado.opciones.pieza(Que::Musica).visible {
            return;
        }
        let (enviar, recibir) = channel::channel();
        musica::escuchar(enviar);
        let _ = self.bucle.insert_source(recibir, |e, _, app: &mut App| {
            let channel::Event::Msg(novedad) = e else { return };
            match novedad {
                Novedad::Cancion(nueva) => {
                    // Una canción en pausa solo se muestra si sonaba con la pantalla ya bloqueada.
                    let habia = app.estado.cancion.is_some();
                    let nueva = nueva.filter(|c| c.suena || habia);
                    if nueva == app.estado.cancion {
                        return;
                    }
                    if let Some(c) = &nueva {
                        app.buscar_tipografia(&format!("{}{}", c.titulo, c.artista));
                    }
                    app.estado.cancion = nueva;
                }
                Novedad::Caratula(direccion, pixeles) => app.caratula = Some((direccion, pixeles)),
            }
            for i in 0..app.monitores.len() {
                app.subir_caratula(i);
            }
            app.redibujar();
        });
    }

    /// Inter no tiene japonés, coreano, árabe...: si un título los usa, se busca una tipografía del sistema.
    fn buscar_tipografia(&mut self, texto: &str) {
        let Some(raro) = texto.chars().find(|&c| c as u32 >= 0x0530 && !(0x1E00..0x2E00).contains(&(c as u32))) else { return };
        if std::mem::replace(&mut self.tipografia_pedida, true) {
            return;
        }
        let enviar = self.mensajes.clone();
        std::thread::spawn(move || {
            let pedido = format!("sans-serif:charset={:x}", raro as u32);
            let Ok(r) = std::process::Command::new("fc-match").args(["-f", "%{file}\n%{index}", &pedido]).output() else { return };
            let r = String::from_utf8_lossy(&r.stdout).into_owned();
            let Some((ruta, indice)) = r.split_once('\n') else { return };
            if let Ok(datos) = std::fs::read(ruta) {
                let mut f = egui::FontData::from_owned(datos);
                f.index = indice.trim().parse::<u32>().unwrap_or(0) & 0xffff;
                let _ = enviar.send(Mensaje::Tipografia(Arc::new(f)));
            }
        });
    }
}

/// Los píxeles de verdad del monitor, también con escala fraccionaria o girado.
fn medida_real(info: Option<OutputInfo>, logica: (u32, u32)) -> (u32, u32) {
    let Some(info) = info else { return logica };
    let modo = info.modes.iter().find(|m| m.current).map(|m| m.dimensions);
    let girado = matches!(
        info.transform,
        wl_output::Transform::_90 | wl_output::Transform::_270 | wl_output::Transform::Flipped90 | wl_output::Transform::Flipped270
    );
    if let Some((a, b)) = modo {
        let (a, b) = if girado { (b, a) } else { (a, b) };
        let (ex, ey) = (a as f32 / logica.0 as f32, b as f32 / logica.1 as f32);
        if a > 0 && b > 0 && (ex - ey).abs() < 0.02 {
            return (a as u32, b as u32);
        }
    }
    let e = info.scale_factor.max(1) as u32;
    (logica.0 * e, logica.1 * e)
}

impl SessionLockHandler for App {
    fn locked(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        self.marca("bloqueado");
    }

    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        eprintln!(
            "lockles: {}",
            t("el compositor no dejó bloquear (¿ya hay otra pantalla de bloqueo?)", "the compositor refused to lock (is another lock screen running?)")
        );
        self.fin = Some(SALIDA_SIN_BLOQUEO);
    }

    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, superficie: SessionLockSurface, medida: SessionLockSurfaceConfigure, _: u32) {
        let Some(i) = self.indice(superficie.wl_surface()) else { return };
        let info = self.salidas.info(&self.monitores[i].salida);
        let m = &mut self.monitores[i];
        let logica = (medida.new_size.0.max(1), medida.new_size.1.max(1));
        let real = if m.vista_wl.is_some() { medida_real(info, logica) } else { logica };
        if let Some(v) = &m.vista_wl {
            v.set_destination(logica.0 as i32, logica.1 as i32);
        }
        let cambio = m.real != real;
        (m.logica, m.real) = (logica, real);
        if cambio {
            self.pedir_fondo(i);
        }
        if let Some(d) = &mut self.monitores[i].gl {
            d.lienzo.medir(real.0, real.1);
            // Hay que responder con un cuadro de la medida nueva aunque el anterior no se haya mostrado.
            self.monitores[i].esperando_cuadro = false;
            self.subir_fondo(i, false);
            self.dibujar(i);
            self.ajustar_videos();
        } else {
            self.primer_cuadro(i);
            self.marca("primer cuadro");
        }
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: i32) {}
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, superficie: &wl_surface::WlSurface, _: u32) {
        let Some(i) = self.indice(superficie) else { return };
        self.monitores[i].esperando_cuadro = false;
        if self.monitores[i].ultimo_cuadro.elapsed() >= APAGADO {
            self.pausar_videos(); // el monitor vuelve a encenderse
        }
        if self.monitores[i].sucio {
            self.dibujar(i);
        }
    }
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.salidas
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, salida: wl_output::WlOutput) {
        self.cubrir(salida);
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, salida: wl_output::WlOutput) {
        let Some(i) = self.monitores.iter().position(|m| m.salida == salida) else { return };
        let mut m = self.monitores.remove(i);
        if let (Some(gl), Some(d)) = (&self.gl, m.gl.take()) {
            if gl.usar(&d.lienzo).is_ok() {
                // SAFETY: es el contexto con el que se pintó, y acaba de quedar activo.
                unsafe { d.vista.soltar(d.lienzo.pintor.gl()) };
            }
            gl.soltar(d.lienzo);
        }
        if let Some(v) = &m.vista_wl {
            v.destroy();
        }
        if self.principal.as_ref() == Some(m.superficie.wl_surface()) {
            self.principal = None;
        }
        self.ajustar_videos();
        self.redibujar();
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.asientos
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, asiento: wl_seat::WlSeat, capacidad: Capability) {
        match capacidad {
            Capability::Keyboard if self.teclado.is_none() => {
                let repetir = Box::new(|app: &mut App, _: &wl_keyboard::WlKeyboard, e: KeyEvent| app.tecla(e, true));
                match self.asientos.get_keyboard_with_repeat(qh, &asiento, None, self.bucle.clone(), repetir) {
                    Ok(t) => self.teclado = Some(t),
                    Err(e) => eprintln!("lockles: {}: {e}", t("teclado", "keyboard")),
                }
            }
            Capability::Pointer if self.puntero.is_none() => {
                if let Ok(p) = self.asientos.get_pointer(qh, &asiento) {
                    self.forma = self.cursores.as_ref().map(|c| c.get_shape_device(&p, qh));
                    self.puntero = Some(p);
                }
            }
            _ => {}
        }
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, capacidad: Capability) {
        match capacidad {
            Capability::Keyboard => {
                if let Some(t) = self.teclado.take() {
                    t.release();
                }
            }
            Capability::Pointer => {
                if let Some(f) = self.forma.take() {
                    f.destroy();
                }
                if let Some(p) = self.puntero.take() {
                    p.release();
                }
            }
            _ => {}
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl KeyboardHandler for App {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        superficie: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
        if self.principal.is_none() {
            self.principal = Some(superficie.clone());
            self.redibujar();
        }
    }
    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: &wl_surface::WlSurface, _: u32) {}
    fn press_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, e: KeyEvent) {
        self.tecla(e, false);
    }
    fn repeat_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, e: KeyEvent) {
        self.tecla(e, true);
    }
    fn release_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, _: KeyEvent) {}
    fn update_modifiers(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, m: Modifiers, _: RawModifiers, _: u32) {
        self.teclas = m;
        if self.estado.mayus != m.caps_lock {
            self.estado.mayus = m.caps_lock;
            self.redibujar();
        }
    }
}

impl PointerHandler for App {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_pointer::WlPointer, eventos: &[PointerEvent]) {
        for e in eventos {
            let Some(i) = self.indice(&e.surface) else { continue };
            let donde = pos2(e.position.0 as f32, e.position.1 as f32);
            let suceso = match e.kind {
                PointerEventKind::Enter { serial } => {
                    self.entrada_puntero = serial;
                    // Al bloquear, el ratón quieto no se muestra.
                    self.cursor = Some(Shape::Default);
                    self.poner_cursor(None);
                    if self.principal.as_ref() != Some(&e.surface) {
                        self.principal = Some(e.surface.clone());
                        self.redibujar();
                    }
                    if let Some((_, antes)) = &mut self.gracia {
                        *antes = Some(donde);
                    }
                    Event::PointerMoved(donde)
                }
                PointerEventKind::Leave { .. } => Event::PointerGone,
                PointerEventKind::Motion { .. } => {
                    // Un roce no cuenta para la gracia.
                    let cerca = match &mut self.gracia {
                        Some((_, antes)) => antes.get_or_insert(donde).distance(donde) < 6.0,
                        None => false,
                    };
                    if !cerca && self.gesto() && self.fin.is_some() {
                        return;
                    }
                    if self.cursor.is_none() {
                        self.poner_cursor(Some(Shape::Default));
                    }
                    if self.estado.despierto {
                        self.ultima_actividad = Instant::now();
                    }
                    // Solo al moverlo: al bloquear, el fondo se queda quieto.
                    let m = &mut self.monitores[i];
                    if let Some(d) = &mut m.gl {
                        d.vista.raton(pos2(donde.x / m.logica.0 as f32, donde.y / m.logica.1 as f32), &self.estado.opciones);
                    }
                    Event::PointerMoved(donde)
                }
                PointerEventKind::Press { .. } if self.gesto() => continue,
                PointerEventKind::Press { button: BTN_LEFT, .. } | PointerEventKind::Release { button: BTN_LEFT, .. } => Event::PointerButton {
                    pos: donde,
                    button: PointerButton::Primary,
                    pressed: matches!(e.kind, PointerEventKind::Press { .. }),
                    modifiers: egui::Modifiers::NONE,
                },
                _ => continue,
            };
            self.monitores[i].eventos.push(suceso);
            self.dibujar(i);
        }
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registro
    }
    registry_handlers![OutputState, SeatState];
}

impl AsMut<SimpleGlobal<ZwlrOutputPowerManagerV1, 1>> for App {
    fn as_mut(&mut self) -> &mut SimpleGlobal<ZwlrOutputPowerManagerV1, 1> {
        &mut self.energia
    }
}

wayland_client::delegate_noop!(App: ignore ZwlrOutputPowerManagerV1);
wayland_client::delegate_noop!(App: ignore ZwlrOutputPowerV1);

impl AsMut<SimpleGlobal<wp_viewporter::WpViewporter, 1>> for App {
    fn as_mut(&mut self) -> &mut SimpleGlobal<wp_viewporter::WpViewporter, 1> {
        &mut self.viewporter
    }
}

wayland_client::delegate_noop!(App: ignore wl_buffer::WlBuffer);
wayland_client::delegate_noop!(App: ignore wp_viewport::WpViewport);
wayland_client::delegate_noop!(App: ignore wp_viewporter::WpViewporter);
smithay_client_toolkit::delegate_registry!(App);
smithay_client_toolkit::delegate_dispatch2!(App);

/// Nombre y píxeles reales de cada monitor, sin bloquear nada.
pub fn medidas() -> Vec<(String, (u32, u32))> {
    struct Consulta(RegistryState, OutputState);
    impl OutputHandler for Consulta {
        fn output_state(&mut self) -> &mut OutputState {
            &mut self.1
        }
        fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
        fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
        fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    }
    impl ProvidesRegistryState for Consulta {
        fn registry(&mut self) -> &mut RegistryState {
            &mut self.0
        }
        registry_handlers![OutputState];
    }
    smithay_client_toolkit::delegate_registry!(Consulta);
    smithay_client_toolkit::delegate_dispatch2!(Consulta);

    let Ok(conexion) = Connection::connect_to_env() else { return Vec::new() };
    let Ok((globales, mut cola)) = registry_queue_init::<Consulta>(&conexion) else { return Vec::new() };
    let qh = cola.handle();
    let mut c = Consulta(RegistryState::new(&globales), OutputState::new(&globales, &qh));
    if cola.roundtrip(&mut c).is_err() {
        return Vec::new();
    }
    c.1.outputs()
        .filter_map(|o| c.1.info(&o))
        .filter_map(|i| {
            let (a, b) = i.logical_size?;
            Some((i.name.clone()?, medida_real(Some(i), (a.max(1) as u32, b.max(1) as u32))))
        })
        .collect()
}
