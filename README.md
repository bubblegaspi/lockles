# candado

Pantalla de bloqueo para Wayland (`ext-session-lock`) en Rust + egui. Primero bloquea, con el fondo ya preparado, y después arranca OpenGL: por eso no depende del tamaño de la imagen.

```
candado                   bloquea la pantalla
candado probar [segundos] bloquea y se abre solo al rato (10 si no se indica)
candado opciones          ventana de opciones con vista previa
candado preparar          deja listos los fondos, para que ya estén al bloquear
pkill -USR1 candado       abre desde fuera (por ejemplo, desde otra TTY)
```

- `src/bloqueo.rs`: cliente de Wayland, teclado, ratón y monitores. `src/interfaz.rs`: lo que se ve. `src/gl.rs`: EGL y texturas.
- `src/fondo.rs`: fondos preparados en `~/.cache/candado`. `src/pam.rs`: comprobar la contraseña. `src/musica.rs`: playerctl.
- `src/animado.rs`: fondos animados. Si el fondo es un vídeo, `telon` (`~/Proyectos/telon`) lo decodifica en otro proceso y entrega los cuadros; aquí se les da el mismo acabado que a la imagen. Primero se ve siempre la imagen, y si telon no está, falla o se cuelga, se queda. Tras una caída de candado se vuelve sin vídeo.
- `src/acceso.rs`: la misma pantalla para iniciar sesión; la usa `umbral` (`~/Proyectos/umbral`), que toma candado como biblioteca (`src/lib.rs`).
- `src/tema.rs`: lee lo que ya usa el escritorio: `hyprlock-wallpapers.conf`, `hyprlock-colors.conf` y `~/.cache/osd-lock`.
- `src/vigia.rs`: sigue los cambios de tema y de opciones con la pantalla ya bloqueada.
- `src/piezas.rs`: los elementos (hora, fecha, clima, saludo, frase, música, avisos, ayuda, contraseña) y los diseños ya hechos. La pantalla son nueve zonas; los de una misma zona se apilan en orden. `src/interfaz.rs` los mide, los coloca y los pinta.
- `src/sombras.rs`: la sombra de todo lo que va suelto sobre el fondo, difuminada en la tarjeta (luz, si el texto es oscuro).
- `src/letras.rs`: tipografías del sistema, por su nombre. Sin elegir ninguna, Inter, que va dentro del programa.
- `src/opciones.rs`: `~/.config/candado/opciones`, un archivo de texto (entiende también el formato de antes de los elementos). `src/ventana.rs`: la ventana que lo edita; en la vista previa los elementos se arrastran.
- Usa el servicio de PAM `candado` si existe; si no, `hyprlock` o `system-auth`.
- `CANDADO_TIEMPOS=1` muestra cuánto tarda cada paso.

Pruebas en un compositor aparte: `cargo build --release --features pruebas --target-dir target-pruebas` (la contraseña pasa a ser `prueba`; no instalar ese binario). `examples/raton.rs` mueve el ratón ahí dentro, hace clic y arrastra.
