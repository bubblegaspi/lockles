//! Desenfoque gaussiano en luz lineal. Los radios grandes se calculan en una imagen reducida, siempre con
//! detalle de sobra para que al ampliarla con una curva cúbica no se note.

use image::RgbaImage;
use rayon::prelude::*;
use std::sync::LazyLock;

type Punto = [f32; 4];

pub struct Lineal {
    pub ancho: usize,
    pub alto: usize,
    pub puntos: Vec<Punto>,
}

static A_LINEAL: LazyLock<[f32; 256]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let v = i as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    })
});

pub fn a_srgb(v: f32) -> f32 {
    if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

/// Cuánto reducir para desenfocar con `sigma`, y qué sigma queda para la imagen reducida.
pub fn plan(sigma: f32) -> (usize, f32) {
    let d = match sigma {
        s if s < 6.0 => 1,
        s if s < 14.0 => 2,
        s if s < 32.0 => 4,
        _ => 8,
    };
    // Reducir y ampliar ya desenfocan un poco (1/12 y 1/3 de píxel de varianza): se descuenta.
    let varianza = (sigma / d as f32).powi(2) - if d > 1 { 1.0 / 12.0 + 1.0 / 3.0 } else { 0.0 };
    (d, varianza.max(0.0).sqrt())
}

/// `sigma` en píxeles de la imagen original. Cualquier valor cambia el resultado, también los menores de 1.
pub fn desenfocar(imagen: &RgbaImage, sigma: f32) -> Lineal {
    let (ancho, alto) = (imagen.width() as usize, imagen.height() as usize);
    let (d, sigma) = plan(sigma);
    let chica = gaussiano(reducir(imagen, d), sigma);
    if d == 1 { chica } else { ampliar(&chica, ancho, alto, d) }
}

/// Promedio de cada bloque de `d` x `d`.
fn reducir(imagen: &RgbaImage, d: usize) -> Lineal {
    let (w, h) = (imagen.width() as usize, imagen.height() as usize);
    let (ancho, alto) = (w.div_ceil(d), h.div_ceil(d));
    let datos = imagen.as_raw();
    let tabla = &*A_LINEAL;
    let mut puntos = vec![[0.0; 4]; ancho * alto];
    puntos.par_chunks_mut(ancho).enumerate().for_each(|(y, fila)| {
        for (x, p) in fila.iter_mut().enumerate() {
            let mut suma = [0.0f32; 4];
            for yy in y * d..(y + 1) * d {
                for xx in x * d..(x + 1) * d {
                    let i = (yy.min(h - 1) * w + xx.min(w - 1)) * 4;
                    for c in 0..3 {
                        suma[c] += tabla[datos[i + c] as usize];
                    }
                }
            }
            *p = suma.map(|s| s / (d * d) as f32);
        }
    });
    Lineal { ancho, alto, puntos }
}

fn gaussiano(entrada: Lineal, sigma: f32) -> Lineal {
    if sigma < 0.05 {
        return entrada;
    }
    let radio = (sigma * 3.2).ceil() as usize;
    let mut pesos: Vec<f32> = (0..=2 * radio).map(|i| (-0.5 * ((i as f32 - radio as f32) / sigma).powi(2)).exp()).collect();
    let suma: f32 = pesos.iter().sum();
    pesos.iter_mut().for_each(|p| *p /= suma);
    let Lineal { ancho, alto, puntos } = entrada;

    let mut medio = vec![[0.0; 4]; puntos.len()];
    medio.par_chunks_mut(ancho).zip(puntos.par_chunks(ancho)).for_each_init(
        || vec![[0.0f32; 4]; ancho + 2 * radio],
        |larga, (sale, entra)| {
            larga[..radio].fill(entra[0]);
            larga[radio..radio + ancho].copy_from_slice(entra);
            larga[radio + ancho..].fill(entra[ancho - 1]);
            for (x, p) in sale.iter_mut().enumerate() {
                *p = mezclar(larga[x..].iter().zip(&pesos));
            }
        },
    );
    let mut fin = puntos;
    fin.par_chunks_mut(ancho).enumerate().for_each(|(y, sale)| {
        sale.fill([0.0; 4]);
        for (i, peso) in pesos.iter().enumerate() {
            let yy = (y + i).saturating_sub(radio).min(alto - 1);
            sumar(sale, &medio[yy * ancho..(yy + 1) * ancho], *peso);
        }
    });
    Lineal { ancho, alto, puntos: fin }
}

fn mezclar<'a>(pares: impl Iterator<Item = (&'a Punto, &'a f32)>) -> Punto {
    let mut suma = [0.0f32; 4];
    for (p, peso) in pares {
        for c in 0..4 {
            suma[c] += p[c] * peso;
        }
    }
    suma
}

fn sumar(sale: &mut [Punto], entra: &[Punto], peso: f32) {
    for (s, e) in sale.iter_mut().zip(entra) {
        for c in 0..4 {
            s[c] += e[c] * peso;
        }
    }
}

/// Por cada píxel grande, los cuatro chicos que lo forman y su peso (B-spline cúbica: sin bordes ni escalones).
fn cubica(largo: usize, chico: usize, d: usize) -> Vec<([usize; 4], [f32; 4])> {
    (0..largo)
        .map(|i| {
            let x = (i as f32 + 0.5) / d as f32 - 0.5;
            let (base, t) = (x.floor(), x - x.floor());
            let pesos = [
                (1.0 - t).powi(3) / 6.0,
                (3.0 * t.powi(3) - 6.0 * t * t + 4.0) / 6.0,
                (-3.0 * t.powi(3) + 3.0 * t * t + 3.0 * t + 1.0) / 6.0,
                t.powi(3) / 6.0,
            ];
            (std::array::from_fn(|k| (base as i64 + k as i64 - 1).clamp(0, chico as i64 - 1) as usize), pesos)
        })
        .collect()
}

fn ampliar(chica: &Lineal, ancho: usize, alto: usize, d: usize) -> Lineal {
    let (columnas, filas) = (cubica(ancho, chica.ancho, d), cubica(alto, chica.alto, d));
    let mut puntos = vec![[0.0; 4]; ancho * alto];
    puntos.par_chunks_mut(ancho).zip(&filas).for_each_init(
        || vec![[0.0f32; 4]; chica.ancho],
        |fila, (sale, (cuales, pesos))| {
            fila.fill([0.0; 4]);
            for (y, peso) in cuales.iter().zip(pesos) {
                sumar(fila, &chica.puntos[y * chica.ancho..(y + 1) * chica.ancho], *peso);
            }
            for (p, (cuales, pesos)) in sale.iter_mut().zip(&columnas) {
                *p = mezclar(cuales.iter().map(|&x| &fila[x]).zip(pesos));
            }
        },
    );
    Lineal { ancho, alto, puntos }
}

/// Ruido de -1 a 1 (triangular) para repartir el redondeo a 8 bits: sin él, los degradados salen en franjas.
pub fn ruido(x: usize, y: usize, canal: usize) -> f32 {
    let mezcla = |semilla: u32| {
        let mut n = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ (canal as u32 + semilla).wrapping_mul(0xC2B2_AE3D);
        n = (n ^ (n >> 15)).wrapping_mul(0x2C1B_3C6D);
        n = (n ^ (n >> 12)).wrapping_mul(0x297A_2D39);
        (n ^ (n >> 15)) as f32 / u32::MAX as f32
    };
    mezcla(1) - mezcla(17)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn borde() -> RgbaImage {
        RgbaImage::from_fn(640, 64, |x, _| if x < 320 { image::Rgba([0, 0, 0, 255]) } else { image::Rgba([255; 4]) })
    }

    /// Ancho de la transición de un borde: crece con sigma, y en proporción.
    fn transicion(sigma: f32) -> f32 {
        let l = desenfocar(&borde(), sigma);
        let fila = &l.puntos[32 * l.ancho..33 * l.ancho];
        // Desviación típica de la derivada.
        let (mut m0, mut m1, mut m2) = (0.0f64, 0.0f64, 0.0f64);
        for (x, par) in fila.windows(2).enumerate() {
            let (d, x) = ((par[1][0] - par[0][0]) as f64, x as f64);
            m0 += d;
            m1 += d * x;
            m2 += d * x * x;
        }
        ((m2 / m0 - (m1 / m0).powi(2)).max(0.0)).sqrt() as f32
    }

    #[test]
    fn mide_lo_que_se_pide() {
        for sigma in [0.6, 1.0, 2.0, 5.9, 6.1, 13.9, 14.1, 31.0, 33.0, 60.0] {
            let real = transicion(sigma);
            assert!((real - sigma).abs() < sigma * 0.05 + 0.05, "sigma {sigma}: salió {real}");
        }
    }

    #[test]
    fn conserva_un_color_liso() {
        let lisa = RgbaImage::from_pixel(101, 67, image::Rgba([200, 90, 10, 255]));
        for sigma in [0.5, 9.0, 50.0] {
            let l = desenfocar(&lisa, sigma);
            assert_eq!(l.puntos.len(), 101 * 67);
            for p in &l.puntos {
                assert!((a_srgb(p[0]) * 255.0 - 200.0).abs() < 0.1 && (a_srgb(p[2]) * 255.0 - 10.0).abs() < 0.1);
            }
        }
    }
}
