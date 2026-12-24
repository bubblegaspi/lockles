//! Mueve el ratón (y hace clic) en un compositor de pruebas: raton <ancho> <alto> <x> <y> [clic]

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_pointer::ButtonState, wl_registry, wl_seat::WlSeat};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1, zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
};

struct Nada;
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Nada {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}
delegate_noop!(Nada: ignore WlSeat);
delegate_noop!(Nada: ZwlrVirtualPointerManagerV1);
delegate_noop!(Nada: ZwlrVirtualPointerV1);

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let n: Vec<u32> = a.iter().take(4).map(|x| x.parse().expect("número")).collect();
    let conexion = Connection::connect_to_env().unwrap();
    let (globales, mut cola) = registry_queue_init::<Nada>(&conexion).unwrap();
    let qh = cola.handle();
    let gestor: ZwlrVirtualPointerManagerV1 = globales.bind(&qh, 1..=2, ()).unwrap();
    let raton = gestor.create_virtual_pointer(None, &qh, ());
    let pausa = || std::thread::sleep(std::time::Duration::from_millis(60));
    for d in [1, 0] {
        raton.motion_absolute(0, n[2] + d, n[3], n[0], n[1]);
        raton.frame();
        cola.roundtrip(&mut Nada).unwrap();
        pausa();
    }
    // `arrastra x y`: aprieta aquí, va por el camino y suelta allí.
    if a.get(4).is_some_and(|x| x == "arrastra") {
        let hasta: Vec<u32> = a[5..7].iter().map(|x| x.parse().expect("número")).collect();
        raton.button(0, 0x110, ButtonState::Pressed);
        raton.frame();
        for i in 0..=12 {
            let va = |de: u32, a: u32| (de as f32 + (a as f32 - de as f32) * i as f32 / 12.0) as u32;
            raton.motion_absolute(0, va(n[2], hasta[0]), va(n[3], hasta[1]), n[0], n[1]);
            raton.frame();
            cola.roundtrip(&mut Nada).unwrap();
            pausa();
        }
        if a.get(7).is_some() {
            std::thread::sleep(std::time::Duration::from_millis(1500)); // para verlo a medio camino
        }
        raton.button(0, 0x110, ButtonState::Released);
        raton.frame();
        cola.roundtrip(&mut Nada).unwrap();
        pausa();
    } else if a.get(4).is_some() {
        for estado in [ButtonState::Pressed, ButtonState::Released] {
            raton.button(0, 0x110, estado);
            raton.frame();
            cola.roundtrip(&mut Nada).unwrap();
            pausa();
        }
    }
}
