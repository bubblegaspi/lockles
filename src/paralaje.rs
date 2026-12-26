//! El fondo se mueve un poco al contrario que el ratón.

use egui::{Pos2, Rect, Vec2, pos2, vec2};
use std::time::Instant;

/// Lo que mide el fondo para que sobre `paralaje` (% del monitor) por donde moverse.
pub fn medida((ancho, alto): (u32, u32), paralaje: u32) -> (u32, u32) {
    (ancho + ancho * paralaje / 100, alto + alto * paralaje / 100)
}

/// Desde qué píxel se ve un fondo al que le sobra algo, con el ratón en el centro.
pub fn centro(monitor: (u32, u32), fondo: (u32, u32)) -> (u32, u32) {
    let medio = |a: u32, b: u32| en_pixeles(0.5, b.saturating_sub(a)) as u32;
    (medio(monitor.0, fondo.0), medio(monitor.1, fondo.1))
}

/// Cuántos píxeles enteros de lo que sobra quedan antes del borde.
fn en_pixeles(x: f32, sobra: u32) -> f32 {
    (x * sobra as f32).round()
}

/// Un número atado a su destino con un muelle que no rebota: arranca y frena poco a poco y, si el destino cambia
/// a medio camino, sigue con la velocidad que llevaba. Es el mismo de papples.
#[derive(Clone, Copy)]
struct Muelle {
    hasta: f32,
    /// Lo que falta es `(aparte + empuje * t) * exp(-fuerza * t)`.
    aparte: f32,
    empuje: f32,
    fuerza: f32,
    inicio: Instant,
}

impl Muelle {
    fn en(x: f32) -> Self {
        Self { hasta: x, aparte: 0.0, empuje: 0.0, fuerza: 1.0, inicio: Instant::now() }
    }

    /// Dónde está y a qué velocidad va.
    fn ahora(&self, t: Instant) -> (f32, f32) {
        if self.quieto(t) {
            return (self.hasta, 0.0);
        }
        let s = t.saturating_duration_since(self.inicio).as_secs_f32();
        let (queda, baja) = (self.aparte + self.empuje * s, (-self.fuerza * s).exp());
        (self.hasta + queda * baja, (self.empuje - self.fuerza * queda) * baja)
    }

    /// A los `dura` segundos solo falta el 1 %.
    fn ir(&mut self, x: f32, dura: f32, t: Instant) {
        if x != self.hasta {
            let (donde, velocidad) = self.ahora(t);
            let (fuerza, aparte) = (6.64 / dura, donde - x);
            *self = Self { hasta: x, aparte, empuje: velocidad + fuerza * aparte, fuerza, inicio: t };
        }
    }

    fn quieto(&self, t: Instant) -> bool {
        self.aparte == 0.0 && self.empuje == 0.0 || t.saturating_duration_since(self.inicio).as_secs_f32() * self.fuerza >= 10.0
    }
}

/// Dónde está el fondo de un monitor, de 0 a 1 en cada dirección.
pub struct Paralaje([Muelle; 2]);

impl Default for Paralaje {
    fn default() -> Self {
        Self([Muelle::en(0.5); 2])
    }
}

impl Paralaje {
    /// `donde`: el ratón, de 0 a 1 en cada dirección.
    pub fn seguir(&mut self, donde: Pos2, dura: f32, t: Instant) {
        self.0[0].ir(donde.x.clamp(0.0, 1.0), dura, t);
        self.0[1].ir(donde.y.clamp(0.0, 1.0), dura, t);
    }

    /// La parte del fondo que se ve en un monitor de `real` píxeles, y si todavía se mueve.
    pub fn parte(&self, real: Vec2, paralaje: u32, t: Instant) -> (Rect, bool) {
        if paralaje == 0 {
            return (Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), false);
        }
        let real = (real.x.round().max(1.0) as u32, real.y.round().max(1.0) as u32);
        let todo = medida(real, paralaje);
        let quieto = self.0.iter().all(|m| m.quieto(t));
        let uno = |m: &Muelle, real: u32, todo: u32| {
            let (x, sobra) = (m.ahora(t).0, todo - real);
            // Parado, en píxeles enteros, para que quede nítido.
            let antes = if quieto { en_pixeles(x, sobra) } else { x * sobra as f32 };
            (antes / todo as f32, real as f32 / todo as f32)
        };
        let ((x, ancho), (y, alto)) = (uno(&self.0[0], real.0, todo.0), uno(&self.0[1], real.1, todo.1));
        (Rect::from_min_size(pos2(x, y), vec2(ancho, alto)), !quieto)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::time::Duration;

    const REAL: Vec2 = vec2(1920.0, 1080.0);

    #[test]
    fn apagado_se_ve_entero() {
        let mut p = Paralaje::default();
        p.seguir(pos2(1.0, 0.0), 0.4, Instant::now());
        assert_eq!(p.parte(REAL, 0, Instant::now()), (Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), false));
        assert_eq!(medida((1920, 1080), 0), (1920, 1080));
    }

    #[test]
    fn empieza_donde_el_primer_cuadro() {
        for paralaje in 1..=20 {
            let todo = medida((1366, 768), paralaje);
            let (parte, sigue) = Paralaje::default().parte(vec2(1366.0, 768.0), paralaje, Instant::now());
            let desde = (parte.min.x * todo.0 as f32, parte.min.y * todo.1 as f32);
            let debe = centro((1366, 768), todo);
            assert!((desde.0 - debe.0 as f32).abs() < 0.01 && (desde.1 - debe.1 as f32).abs() < 0.01 && !sigue, "{paralaje}");
        }
    }

    #[test]
    fn va_al_contrario_y_no_se_sale() {
        let (mut p, t) = (Paralaje::default(), Instant::now());
        p.seguir(pos2(1.5, -1.0), 1.0, t);
        let mut antes = p.parte(REAL, 10, t).0;
        for ms in (5..2000).step_by(5) {
            let (parte, sigue) = p.parte(REAL, 10, t + Duration::from_millis(ms));
            assert!(parte.min.x >= antes.min.x - 1e-4 && parte.min.y <= antes.min.y + 1e-4);
            assert!(parte.min.x >= 0.0 && parte.max.x <= 1.0001 && parte.min.y >= -1e-4 && parte.max.y <= 1.0);
            assert!((parte.min.x - antes.min.x) * 2112.0 < 3.0, "salto a los {ms} ms");
            assert_eq!(sigue, ms < 1506);
            antes = parte;
        }
        // Con el ratón arriba a la derecha se ve esa esquina: la imagen se fue hacia abajo a la izquierda.
        assert!((antes.max.x - 1.0).abs() < 1e-5 && antes.min.y == 0.0);
    }

    #[test]
    fn cambiar_de_destino_no_da_tirones() {
        let (mut p, t) = (Paralaje::default(), Instant::now());
        p.seguir(pos2(1.0, 0.5), 1.0, t);
        let cambio = t + Duration::from_millis(150);
        let donde = |p: &Paralaje, t| p.0[0].ahora(t);
        let antes = donde(&p, cambio);
        p.seguir(pos2(0.0, 0.5), 1.0, cambio);
        let luego = donde(&p, cambio);
        assert!((antes.0 - luego.0).abs() < 1e-4 && (antes.1 - luego.1).abs() < 1e-3);
    }
}
