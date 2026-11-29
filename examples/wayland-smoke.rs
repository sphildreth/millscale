//! Native Wayland smoke client — development harness for the MS-203 backend.
//!
//! It uses the same toolkit the real backend will use (Smithay client toolkit:
//! xdg-shell, wl_shm, seats, outputs, xkbcommon) and proves that a Millscale
//! process can create a native Wayland window, render pixels through a shared
//! memory buffer, receive configure/resize, keyboard and pointer input, and exit
//! cleanly. It is not the application backend; it is the executable contract test
//! for the platform plumbing before App is wired to it.
//!
//! Usage: `cargo run --example wayland-smoke -- 5` (run seconds).

use std::time::{Duration, Instant};

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_registry,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
    },
    shell::{
        WaylandSurface,
        xdg::{
            XdgShell,
            window::{Window, WindowConfigure, WindowDecorations, WindowHandler},
        },
    },
    shm::{
        Shm, ShmHandler,
        slot::{Buffer, SlotPool},
    },
};
use wayland_client::{
    Connection, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface},
};

fn main() {
    let seconds = std::env::args()
        .nth(1)
        .and_then(|v| v.parse().ok())
        .unwrap_or(6u64);
    let conn = Connection::connect_to_env().expect("no Wayland compositor");
    let (globals, mut event_queue) = registry_queue_init(&conn).expect("registry");
    let qh = event_queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).expect("wl_compositor");
    let xdg_shell = XdgShell::bind(&globals, &qh).expect("xdg_wm_base");
    let shm = Shm::bind(&globals, &qh).expect("wl_shm");
    let surface = compositor.create_surface(&qh);
    let window = xdg_shell.create_window(surface, WindowDecorations::RequestServer, &qh);
    window.set_title("Millscale Wayland smoke");
    window.set_app_id("org.millscale.Millscale");
    window.set_min_size(Some((320, 200)));
    window.commit();
    let pool = SlotPool::new(640 * 480 * 4, &shm).expect("shm pool");
    let start = Instant::now();
    let mut state = Smoke {
        registry_state: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        shm,
        window,
        pool,
        buffer: None,
        width: 640,
        height: 480,
        first_configure: true,
        exit: false,
        start,
        seconds,
        keys: 0,
        motion: 0,
        scale: 1,
        outputs: 0,
    };
    println!("wayland-smoke: connected, waiting for configure");
    while !state.exit && start.elapsed() < Duration::from_secs(seconds) {
        conn.flush().ok();
        // Pump the default event queue with a short timeout.
        if let Err(e) = event_queue.dispatch_pending(&mut state) {
            eprintln!("dispatch: {e}");
            break;
        }
        if let Some(guard) = conn.prepare_read() {
            let fd = guard.connection_fd().as_raw_fd();
            if !crate::wait_readable_pub(fd, 16) {
                drop(guard);
                continue;
            }
            match guard.read() {
                Ok(_) => {
                    let _ = event_queue.dispatch_pending(&mut state);
                }
                Err(_) => continue,
            }
        }
        if state.first_configure {
            continue;
        }
        state.draw(&conn, &qh);
        std::thread::sleep(Duration::from_millis(16));
    }
    println!(
        "wayland-smoke: ok size={}x{} scale={} outputs={} keys={} motion={}",
        state.width, state.height, state.scale, state.outputs, state.keys, state.motion
    );
    std::process::exit(if state.first_configure { 2 } else { 0 });
}

use std::os::fd::AsRawFd;

struct Smoke {
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    shm: Shm,
    window: Window,
    pool: SlotPool,
    buffer: Option<Buffer>,
    width: u32,
    height: u32,
    first_configure: bool,
    exit: bool,
    start: Instant,
    seconds: u64,
    keys: u32,
    motion: u32,
    scale: i32,
    outputs: u32,
}

impl Smoke {
    fn draw(&mut self, _conn: &Connection, qh: &QueueHandle<Self>) {
        let width = self.width.max(1);
        let height = self.height.max(1);
        let stride = width as i32 * 4;
        let buffer = self.buffer.get_or_insert_with(|| {
            self.pool
                .create_buffer(
                    width as i32,
                    height as i32,
                    stride,
                    wl_shm::Format::Argb8888,
                )
                .expect("buffer")
                .0
        });
        let canvas = match self.pool.canvas(buffer) {
            Some(c) => c,
            None => {
                let (next, c) = self
                    .pool
                    .create_buffer(
                        width as i32,
                        height as i32,
                        stride,
                        wl_shm::Format::Argb8888,
                    )
                    .expect("buffer");
                *buffer = next;
                c
            }
        };
        let t = self.start.elapsed().as_millis() as u32;
        for (i, px) in canvas.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = (i as u32) % width;
            let y = (i as u32) / width;
            let stripe = ((x + t / 8) % 160) < 40;
            let r = if stripe {
                0xF2
            } else {
                0x15 + (x * 40 / width) as u8
            };
            let g = if stripe {
                0x8C
            } else {
                0x18 + (y * 30 / height) as u8
            };
            let b = if stripe {
                0x28
            } else {
                0x1C + ((x + y) * 30 / (width + height)) as u8
            };
            px.copy_from_slice(&[b, g, r, 0xFF]);
        }
        self.window
            .wl_surface()
            .damage_buffer(0, 0, width as i32, height as i32);
        buffer.attach_to(self.window.wl_surface()).expect("attach");
        self.window.commit();
        let _ = qh;
    }
}

impl CompositorHandler for Smoke {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        factor: i32,
    ) {
        self.scale = factor;
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(
        &mut self,
        conn: &Connection,
        qh: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: u32,
    ) {
        self.draw(conn, qh);
    }
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for Smoke {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.outputs += 1;
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.outputs = self.outputs.saturating_sub(1);
    }
}

impl WindowHandler for Smoke {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {
        self.exit = true;
    }
    fn configure(
        &mut self,
        conn: &Connection,
        qh: &QueueHandle<Self>,
        _: &Window,
        configure: WindowConfigure,
        _serial: u32,
    ) {
        self.width = configure.new_size.0.map(|v| v.get()).unwrap_or(640);
        self.height = configure.new_size.1.map(|v| v.get()).unwrap_or(480);
        self.buffer = None;
        if self.first_configure {
            self.first_configure = false;
            println!("wayland-smoke: configured {}x{}", self.width, self.height);
            self.draw(conn, qh);
        }
    }
}

impl SeatHandler for Smoke {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard {
            let _ = self.seat_state.get_keyboard(qh, &seat, None);
        }
        if capability == Capability::Pointer {
            let _ = self.seat_state.get_pointer(qh, &seat);
        }
    }
    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        _: Capability,
    ) {
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl KeyboardHandler for Smoke {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
    }
    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
    ) {
    }
    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.keys += 1;
        if event.keysym == Keysym::Escape {
            self.exit = true;
        }
        if self.start.elapsed() > Duration::from_secs(self.seconds.saturating_sub(1)) {
            self.exit = true;
        }
    }
    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }
    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }
    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
    }
}

impl PointerHandler for Smoke {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            if &event.surface != self.window.wl_surface() {
                continue;
            }
            if matches!(event.kind, PointerEventKind::Motion { .. }) {
                self.motion += 1;
            }
        }
    }
}

impl ShmHandler for Smoke {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for Smoke {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState,];
}

delegate_registry!(Smoke);
smithay_client_toolkit::delegate_dispatch2!(Smoke);

/// Small non-blocking poll on a raw fd.
pub fn wait_readable_pub(fd: i32, timeout_ms: i32) -> bool {
    #[repr(C)]
    struct PollFd {
        fd: i32,
        events: i16,
        revents: i16,
    }
    let mut p = PollFd {
        fd,
        events: 1,
        revents: 0,
    };
    let r = unsafe {
        millscale_sys::raw::syscall3(
            millscale_sys::SYS_poll,
            &mut p as *mut PollFd as usize,
            1,
            timeout_ms as usize,
        )
    };
    r > 0
}
