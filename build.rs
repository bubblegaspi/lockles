//! La huella de lo que se ve en la pantalla: con ella `loggles` sabe si lleva dentro otra versión de lockles.

use std::path::{Path, PathBuf};

fn main() {
    let mut archivos = Vec::new();
    for carpeta in ["src", "recursos"] {
        println!("cargo::rerun-if-changed={carpeta}");
        juntar(Path::new(carpeta), &mut archivos);
    }
    // La ventana de opciones y las órdenes no salen en la pantalla.
    archivos.retain(|a| !a.ends_with("main.rs") && !a.ends_with("ventana.rs"));
    archivos.sort();
    // FNV-1a: no protege de nada, solo distingue.
    let mut huella = 0xcbf2_9ce4_8422_2325_u64;
    for a in archivos {
        for b in std::fs::read(&a).unwrap_or_default() {
            huella = (huella ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
    }
    println!("cargo::rustc-env=LOCKLES_HUELLA={huella:016x}");
}

fn juntar(carpeta: &Path, archivos: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(carpeta).into_iter().flatten().flatten() {
        if e.path().is_dir() { juntar(&e.path(), archivos) } else { archivos.push(e.path()) }
    }
}
