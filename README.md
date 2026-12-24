# lockles

Pantalla de bloqueo para Wayland que bloquea al instante, sea cual sea el fondo, y se personaliza arrastrando.

*A fast, customizable lock screen for Wayland (ext-session-lock), written in Rust with egui.*

![La pantalla bloqueada](docs/reposo.jpg)

- **Primero bloquea:** el fondo ya está preparado y OpenGL arranca después, así que no depende del tamaño de la imagen.
- **A tu gusto:** hora, fecha, clima, saludo, frase, música, avisos y contraseña se mueven, cambian de tamaño y color, o se
  quitan. Hay cinco diseños ya hechos.
- **Fondos animados** (opcional, con [papples](https://github.com/bubblegaspi/papples)). El vídeo se decodifica en otro
  proceso: si falla, queda la imagen.
- **Desenfoque** siempre, nunca o solo al escribir, con transiciones suaves.
- **Segura ante fallos:** si la pantalla se cae, la sesión sigue bloqueada y vuelve a aparecer.

| Al escribir | Opciones |
|---|---|
| ![Escribiendo la contraseña](docs/escribiendo.jpg) | ![La ventana de opciones](docs/opciones.jpg) |

## Instalar

Hace falta un compositor con `ext-session-lock`, OpenGL ES 3, PAM y Rust. Está probado en Hyprland con NVIDIA.
`playerctl` es opcional, para la música.

```sh
cargo build --release
install -Dm755 target/release/lockles ~/.local/bin/lockles
```

En Hyprland, para que pueda volver si se cae, `misc:allow_session_lock_restore` tiene que estar activado. Con `hypridle`:

```ini
general {
    lock_cmd = ~/.local/bin/lockles
    before_sleep_cmd = loginctl lock-session
}
```

La contraseña se comprueba con el servicio de PAM `lockles` si existe (`/etc/pam.d/lockles`); si no, con `hyprlock`,
`system-auth` o `login`. **Pruébalo antes con `lockles probar`**, que se abre solo a los 10 segundos.

## Usar

```
lockles                   bloquea la pantalla
lockles probar [segundos] bloquea y se abre solo al rato (10 si no se indica)
lockles opciones          ventana de opciones con vista previa
lockles preparar          deja listos los fondos, para que ya estén al bloquear
pkill -USR1 lockles       abre desde fuera (por ejemplo, desde otra TTY)
```

## Configurar

`lockles opciones` cambia todo y lo guarda en `~/.config/lockles/opciones`, un archivo de texto con cada opción explicada.
Los fondos se eligen ahí mismo (`fondo.DP-1 = /ruta/imagen.jpg`).

También toma lo que publiquen otros programas, si existe. Todo es opcional:

| Archivo | Qué da |
|---|---|
| `~/.config/hypr/hyprlock-wallpapers.conf` | fondos por monitor, sin guiones: `$wall_DP3 = /ruta/imagen.jpg`, y `$video_DP3` para el vídeo |
| `~/.cache/osd-theme/hyprlock-colors.conf` | colores: `$accent = rgba(dfe5f0ff)`; también `panel`, `fg`, `dim`, `accentText`, `error` y `wallText` |
| `~/.cache/osd-lock/tiempo` | el clima: un icono y un texto |
| `~/.cache/osd-lock/estado.json` | avisos sin leer: `{"notices": 3}` |

## Código

| Archivo | Qué hace |
|---|---|
| `src/bloqueo.rs` | cliente de Wayland: bloqueo, teclado, ratón y monitores |
| `src/interfaz.rs`, `src/piezas.rs` | lo que se ve: los elementos, sus zonas y los diseños |
| `src/fondo.rs`, `src/desenfoque.rs` | fondos preparados, en `~/.cache/lockles` |
| `src/gl.rs`, `src/sombras.rs` | EGL, texturas y sombras difuminadas en la tarjeta |
| `src/animado.rs` | fondos animados, con los cuadros que entrega papples |
| `src/pam.rs` | comprobar la contraseña |
| `src/tema.rs`, `src/vigia.rs` | tema y opciones, y sus cambios con la pantalla ya bloqueada |
| `src/opciones.rs`, `src/ventana.rs` | el archivo de opciones y la ventana que lo edita |
| `src/acceso.rs`, `src/lib.rs` | la misma pantalla para iniciar sesión; la usa loggles |

`LOCKLES_TIEMPOS=1` muestra cuánto tarda cada paso.

Para probar en un compositor aparte, `cargo build --release --features pruebas --target-dir target-pruebas` hace que la
contraseña sea `prueba`. **Ese binario no se debe instalar.** `examples/raton.rs` mueve el ratón ahí dentro.

## Relacionados

- [papples](https://github.com/bubblegaspi/papples): fondos de pantalla con imágenes y vídeos.
- [loggles](https://github.com/bubblegaspi/loggles): esta misma pantalla para iniciar sesión.

## Licencia

[MIT](LICENSE). Las fuentes de `recursos/` son de Inter y JetBrainsMono Nerd Font, con la
[SIL Open Font License](recursos/LICENCIA.txt).
