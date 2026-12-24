//! Avisa cuando cambian los archivos del tema o las opciones, para seguirlos con la pantalla ya bloqueada.

use crate::tema::casa;
use smithay_client_toolkit::reexports::calloop::generic::Generic;
use smithay_client_toolkit::reexports::calloop::{Interest, Mode};
use std::ffi::CString;
use std::fs::File;
use std::io::Read;
use std::os::fd::FromRawFd;
use std::os::unix::ffi::OsStrExt;

/// Se vigilan las carpetas y no los archivos, porque se escriben aparte y se renombran encima.
const CARPETAS: [&str; 3] = [".config/hypr", ".cache/osd-theme", ".config/candado"];
const ARCHIVOS: [&[u8]; 3] = [b"hyprlock-wallpapers.conf", b"hyprlock-colors.conf", b"opciones"];

pub fn nuevo() -> Option<Generic<File>> {
    // SAFETY: el descriptor recién creado pasa a ser de `File`, que lo cierra.
    let archivo = unsafe {
        let fd = libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC);
        if fd < 0 {
            return None;
        }
        for carpeta in CARPETAS {
            if let Ok(ruta) = CString::new(casa().join(carpeta).as_os_str().as_bytes()) {
                libc::inotify_add_watch(fd, ruta.as_ptr(), libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO);
            }
        }
        File::from_raw_fd(fd)
    };
    Some(Generic::new(archivo, Interest::READ, Mode::Level))
}

/// Vacía los avisos pendientes; dice si alguno es de un archivo que interesa.
pub fn leer(mut archivo: &File) -> bool {
    let mut importa = false;
    let mut datos = [0u8; 4096];
    while let Ok(n) = archivo.read(&mut datos)
        && n > 0
    {
        importa |= ARCHIVOS.iter().any(|a| datos[..n].windows(a.len() + 1).any(|v| v[..a.len()] == **a && v[a.len()] == 0));
    }
    importa
}
