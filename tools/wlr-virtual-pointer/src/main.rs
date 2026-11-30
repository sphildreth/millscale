//! Test-only virtual pointer for isolated wlroots/Sway verification.
use std::io::{BufRead, Write};
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    globals::{registry_queue_init, GlobalListContents},
    protocol::{wl_pointer::{Axis, ButtonState}, wl_registry},
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
};

struct State {
    pointer: Option<ZwlrVirtualPointerV1>,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut State,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {}
}
impl Dispatch<ZwlrVirtualPointerManagerV1, ()> for State {
    fn event(
        _: &mut State,
        _: &ZwlrVirtualPointerManagerV1,
        _: <ZwlrVirtualPointerManagerV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {}
}
impl Dispatch<ZwlrVirtualPointerV1, ()> for State {
    fn event(
        _: &mut State,
        _: &ZwlrVirtualPointerV1,
        _: <ZwlrVirtualPointerV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {}
}

fn main() {
    let conn = Connection::connect_to_env().expect("wayland");
    let (globals, mut queue) = registry_queue_init::<State>(&conn).expect("globals");
    let qh = queue.handle();
    let manager: ZwlrVirtualPointerManagerV1 = globals
        .bind(&qh, 1..=2, ())
        .expect("zwlr_virtual_pointer_manager_v1");
    let mut state = State { pointer: None };
    let pointer = manager.create_virtual_pointer(None, &qh, ());
    state.pointer = Some(pointer.clone());
    conn.flush().unwrap();
    queue.roundtrip(&mut state).unwrap();
    println!("READY");
    std::io::stdout().flush().unwrap();
    let time = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_millis() + (d.as_secs() as u32 % 1000) * 1000).unwrap_or(0);
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap_or_default();
        let mut it = line.split_whitespace();
        match it.next() {
            Some("move") => {
                let x: u32 = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                let y: u32 = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                pointer.motion_absolute(time(), x, y, 1600, 1000);
                pointer.frame();
            }
            Some("rel") => {
                let dx: f64 = it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
                let dy: f64 = it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
                pointer.motion(time(), dx, dy);
                pointer.frame();
            }
            Some("down") => {
                pointer.button(time(), 0x110, ButtonState::Pressed);
                pointer.frame();
            }
            Some("up") => {
                pointer.button(time(), 0x110, ButtonState::Released);
                pointer.frame();
            }
            Some("axis") => {
                let v: f64 = it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
                pointer.axis(time(), Axis::VerticalScroll, v);
                pointer.frame();
            }
            Some("quit") => break,
            _ => {}
        }
        conn.flush().unwrap();
        queue.roundtrip(&mut state).unwrap();
    }
    pointer.destroy();
    conn.flush().unwrap();
}
