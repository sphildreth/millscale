//! Native Wayland backend (MS-203 phase 2).
//!
//! Built on the Smithay client toolkit: xdg-shell window lifecycle, wl_shm
//! software rendering, wl_seat keyboard (xkbcommon layouts) and pointer, and
//! wl_output display information. The renderer and `App` keep working in logical
//! coordinates; this module owns the physical shared-memory framebuffer and
//! presents just the damaged region of each frame. Clipboard and drag-and-drop
//! are implemented through `wl_data_device`; no XWayland is used.
//!
//! No XWayland: when this backend is active the process talks the Wayland
//! protocol directly.

use std::collections::VecDeque;
use std::io::Read;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use smithay_client_toolkit::reexports::calloop::{Interest, Mode, PostAction, generic::Generic};
use smithay_client_toolkit::reexports::protocols::wp::viewporter::client::{
    wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};
use smithay_client_toolkit::{
    activation::{ActivationHandler, ActivationState, RequestData},
    compositor::{CompositorHandler, CompositorState},
    data_device_manager::{
        DataDeviceManagerState, WritePipe,
        data_device::{DataDevice, DataDeviceHandler},
        data_offer::{DataOfferHandler, DragOffer},
        data_source::{DataSourceData, DataSourceHandler, DragSource},
    },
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

use crate::gfx::Px;
use crate::platform::{WakeFd, Waker};
use crate::window::{Monitor, WindowState};

#[derive(Clone, Copy, Debug, Default)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub logo: bool,
}

#[derive(Clone, Debug)]
pub enum Event {
    Configure {
        width: u16,
        height: u16,
    },
    Close,
    Redraw,
    Key {
        keysym: u32,
        mods: Mods,
        repeat: bool,
    },
    PointerPress {
        x: i32,
        y: i32,
        button: u8,
        ctrl: bool,
        shift: bool,
        /// Compositor event timestamp in milliseconds, used to measure the
        /// double-click interval from the event rather than from the time the
        /// UI thread got around to handling it.
        time: u32,
    },
    PointerRelease {
        x: i32,
        y: i32,
        shift: bool,
        time: u32,
    },
    Motion {
        x: i32,
        y: i32,
    },
    Axis {
        x: i32,
        y: i32,
        vertical: i32,
        ctrl: bool,
    },
    ScaleChanged(i32),
    ClipboardUris(String),
    ClipboardText(String),
    ClipboardLost,
    DropUris {
        x: i32,
        y: i32,
        uris: String,
    },
    /// A compositor-mediated move completed; the destination took ownership.
    DragMove(Vec<PathBuf>),
    DragFinished,
}

/// Bound for clipboard and drag-and-drop pipe reads, matching the X11
/// property limit. A hostile selection owner cannot force an unbounded read.
const MAX_PIPE_BYTES: u64 = 1 << 20;

/// Wheel/touchpad accumulation. Continuous sources report sub-pixel deltas and
/// emit a stop event when the gesture ends; `value120` is the high-resolution
/// wheel unit (120 = one detent). Pure so it is testable without a compositor.
#[derive(Default, Debug)]
struct AxisAccumulator {
    v120: i32,
    px: f64,
}

const AXIS_STEP_PX: f64 = 24.0;

impl AxisAccumulator {
    fn feed(&mut self, absolute: f64, discrete: i32, value120: i32, stop: bool) -> i32 {
        if stop {
            self.v120 = 0;
            self.px = 0.0;
            return 0;
        }
        if value120 != 0 {
            self.v120 += value120;
            let steps = self.v120 / 120;
            self.v120 %= 120;
            return steps;
        }
        if discrete != 0 {
            return discrete;
        }
        if absolute.abs() < f64::EPSILON {
            return 0;
        }
        self.px += absolute;
        let steps = (self.px / AXIS_STEP_PX).trunc() as i32;
        self.px -= (steps as f64) * AXIS_STEP_PX;
        steps
    }
}

/// Linux evdev mouse buttons as Wayland reports them, mapped to the X11 button
/// numbers the rest of the application already speaks.
fn map_linux_button(button: u32) -> Option<u8> {
    match button {
        0x110 => Some(1),
        0x111 => Some(3),
        0x112 => Some(2),
        0x113 => Some(8),
        0x114 => Some(9),
        b @ 0x115..=0x11f => Some((((b - 0x113) + 8).min(255)) as u8),
        _ => None,
    }
}

/// Derive the App-logical size and the physical shared-memory buffer size from
/// a surface-logical configure size, the compositor output scale and the
/// application UI scale. Keeping `physical == round(app_logical * scale)` means
/// `put_image` never crops a fractional `--ui-scale` frame.
fn buffer_dims(width: u16, height: u16, output_scale: f32, scale: f32) -> (u32, u32, u32, u32) {
    let os = output_scale.max(1.0);
    let s = scale.max(1.0);
    let app_w = (((width as f32) * os) / s).round().max(1.0) as u32;
    let app_h = (((height as f32) * os) / s).round().max(1.0) as u32;
    let physical_w = ((app_w as f32) * s).round().max(1.0) as u32;
    let physical_h = ((app_h as f32) * s).round().max(1.0) as u32;
    (app_w, app_h, physical_w, physical_h)
}

/// A non-empty launcher token is the only input that may activate a Wayland
/// surface; an absent protocol or token degrades to a no-op.
fn activation_token(startup_id: Option<&str>) -> Option<&str> {
    startup_id.filter(|token| !token.is_empty())
}

pub struct Wayland {
    conn: Connection,
    event_loop: smithay_client_toolkit::reexports::calloop::EventLoop<'static, State>,
    qh: QueueHandle<State>,
    state: State,
    pub scale: f32,
    paste_rx: Option<Receiver<(bool, Vec<u8>)>>,
    waker: Option<Waker>,
}

impl Wayland {
    pub fn open(
        width: u16,
        height: u16,
        title: &str,
        wake: Option<WakeFd>,
        waker: Option<Waker>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let conn = Connection::connect_to_env()?;
        let (globals, event_queue) = registry_queue_init(&conn)?;
        let qh = event_queue.handle();
        let event_loop: smithay_client_toolkit::reexports::calloop::EventLoop<'static, State> =
            smithay_client_toolkit::reexports::calloop::EventLoop::try_new()?;
        smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource::new(
            conn.clone(),
            event_queue,
        )
        .insert(event_loop.handle())?;
        if let Some(wf) = &wake {
            let wf = wf.clone();
            event_loop.handle().insert_source(
                Generic::new(wf.owned(), Interest::READ, Mode::Level),
                move |_, _, _| {
                    wf.drain();
                    Ok(PostAction::Continue)
                },
            )?;
        }
        let compositor = CompositorState::bind(&globals, &qh)?;
        let xdg_shell = XdgShell::bind(&globals, &qh)?;
        let shm = Shm::bind(&globals, &qh)?;
        let data_device_manager = DataDeviceManagerState::bind(&globals, &qh).ok();
        let activation = ActivationState::bind(&globals, &qh).ok();
        let viewporter = globals.bind::<WpViewporter, _, _>(&qh, 1..=1, ()).ok();
        let surface = compositor.create_surface(&qh);
        let window = xdg_shell.create_window(surface, WindowDecorations::RequestServer, &qh);
        let viewport = viewporter
            .as_ref()
            .map(|v| v.get_viewport(window.wl_surface(), &qh, ()));
        window.set_title(title);
        window.set_app_id("millscale");
        window.set_min_size(Some((320, 200)));
        window.commit();
        let pool = SlotPool::new((width as usize * height as usize * 4).max(4096), &shm)?;
        let mut state = State {
            registry_state: RegistryState::new(&globals),
            seat_state: SeatState::new(&globals, &qh),
            output_state: OutputState::new(&globals, &qh),
            shm,
            window,
            pool,
            buffer: None,
            width,
            height,
            configured: false,
            first_configure: true,
            events: VecDeque::new(),
            fb: vec![0; width as usize * height as usize],
            fb_w: width as u32,
            fb_h: height as u32,
            damage: None,
            buffer_initialized: false,
            scale: 1.0,
            surface_scale: 1,
            maximized: false,
            fullscreen: false,
            monitors: Vec::new(),
            mods: Mods::default(),
            axis: AxisAccumulator::default(),
            keys: 0,
            pointer: (0, 0),
            data_device_manager,
            activation,
            viewport,
            physical_w: width as u32,
            physical_h: height as u32,
            output_scale: 1.0,
            data_device: None,
            copy_source: None,
            drag_source: None,
            drag_paths: Vec::new(),
            drag_action: wayland_client::protocol::wl_data_device_manager::DndAction::Copy,
            dnd_pos: (0, 0),
            clipboard_text: String::new(),
            clipboard_uris: String::new(),
            waker: waker.clone(),
            serial: 0,
            seats: Vec::new(),
            drop_rx: None,
            drop_offer: None,
        };
        state.refresh_monitors();
        Ok(Self {
            conn,
            event_loop,
            qh,
            state,
            scale: 1.0,
            paste_rx: None,
            waker,
        })
    }

    /// Pump the compositor event loop for up to `timeout_ms`.
    pub fn dispatch(&mut self, timeout_ms: i32) {
        // A negative timeout means "sleep until an event arrives"; converting
        // it with max(0) would busy-spin at 0 ms instead.
        let timeout = (timeout_ms >= 0).then(|| Duration::from_millis(timeout_ms as u64));
        let _ = self.event_loop.dispatch(timeout, &mut self.state);
        self.state.sync_framebuffer();
    }

    pub fn poll_event(&mut self) -> Option<Event> {
        if let Some(rx) = &self.paste_rx
            && let Ok((uris, data)) = rx.try_recv()
        {
            self.paste_rx = None;
            if uris {
                return Some(Event::ClipboardUris(
                    String::from_utf8_lossy(&data).to_string(),
                ));
            }
            return Some(Event::ClipboardText(
                String::from_utf8_lossy(&data).to_string(),
            ));
        }
        if let Some(rx) = &self.state.drop_rx
            && let Ok((x, y, data)) = rx.try_recv()
        {
            self.state.drop_rx = None;
            if let Some(offer) = self.state.drop_offer.take() {
                offer.finish();
            }
            return Some(Event::DropUris {
                x,
                y,
                uris: String::from_utf8_lossy(&data).to_string(),
            });
        }
        self.state.events.pop_front()
    }

    /// Start a native Wayland drag of the selected files. The compositor owns
    /// the pointer grab and target negotiation; drop results arrive as events.
    pub fn start_file_drag(&mut self, paths: &[std::path::PathBuf]) {
        let Some(manager) = &self.state.data_device_manager else {
            return;
        };
        let Some(device) = &self.state.data_device else {
            return;
        };
        self.state.clipboard_text = paths
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join("\n");
        self.state.clipboard_uris = paths
            .iter()
            .map(|p| format!("{}\r\n", crate::x11::path_to_uri(p)))
            .collect();
        self.state.drag_paths = paths.to_vec();
        self.state.drag_action = wayland_client::protocol::wl_data_device_manager::DndAction::Copy;
        let source = manager.create_drag_and_drop_source(
            &self.qh,
            ["text/uri-list", "text/plain;charset=utf-8"],
            wayland_client::protocol::wl_data_device_manager::DndAction::Copy
                | wayland_client::protocol::wl_data_device_manager::DndAction::Move,
        );
        let surface = self.state.window.wl_surface().clone();
        source.start_drag(device, &surface, None, self.state.serial);
        self.state.drag_source = Some(source);
    }

    /// Advertise a clipboard payload. `text` is a plain-text fallback; `files`
    /// become an RFC 3986 `text/uri-list`.
    pub fn set_clipboard(
        &mut self,
        text: Option<&str>,
        files: Option<&[std::path::PathBuf]>,
        _cut: bool,
    ) {
        let Some(manager) = &self.state.data_device_manager else {
            return;
        };
        self.state.clipboard_text = text.unwrap_or_default().to_string();
        self.state.clipboard_uris = files
            .map(|f| {
                f.iter()
                    .map(|p| format!("{}\r\n", crate::x11::path_to_uri(p)))
                    .collect()
            })
            .unwrap_or_default();
        let source = manager
            .data_device_manager()
            .create_data_source(&self.qh, DataSourceData::new(()));
        // Weston (15) currently exposes only the first offered type to a new
        // data offer; order by intent: files first for file copies, text first
        // for a plain-text clipboard.
        if files.is_some() {
            source.offer("text/uri-list".to_string());
            source.offer("text/plain;charset=utf-8".to_string());
            source.offer("UTF8_STRING".to_string());
        } else {
            source.offer("text/plain;charset=utf-8".to_string());
            source.offer("UTF8_STRING".to_string());
        }
        if let Some(device) = &self.state.data_device {
            device
                .inner()
                .set_selection(Some(&source), self.state.serial);
        }
        if let Some(old) = self.state.copy_source.replace(source) {
            old.destroy();
        }
    }

    /// Ask the current selection owner for a file list (or text fallback).
    pub fn start_paste(&mut self) {
        self.start_paste_preferring(false);
    }

    /// Ask the current selection owner for plain text, for a focused field.
    /// A URI list is not a useful answer there, so only text types are offered
    /// and an absent text offer reports an empty paste.
    pub fn start_paste_text(&mut self) {
        self.start_paste_preferring(true);
    }

    fn start_paste_preferring(&mut self, text_only: bool) {
        let Some(device) = &self.state.data_device else {
            self.state
                .events
                .push_back(Event::ClipboardText(String::new()));
            return;
        };
        let Some(offer) = device.data().selection_offer() else {
            self.state
                .events
                .push_back(Event::ClipboardText(String::new()));
            return;
        };
        let mime = offer.with_mime_types(|types| {
            let text = types.iter().find(|m| {
                m.as_str() == "text/plain;charset=utf-8"
                    || m.as_str() == "UTF8_STRING"
                    || m.as_str() == "text/plain"
            });
            let uris = types.iter().find(|m| m.as_str() == "text/uri-list");
            if text_only {
                text.cloned()
            } else {
                uris.cloned().or_else(|| text.cloned())
            }
        });
        // A file paste still probes plain text when the offer is unhelpful; a
        // text-field paste resolves to "nothing to paste" instead of hanging.
        let mime = mime.unwrap_or_else(|| {
            if text_only {
                String::new()
            } else {
                "text/plain;charset=utf-8".to_string()
            }
        });
        if mime.is_empty() {
            self.state
                .events
                .push_back(Event::ClipboardText(String::new()));
            return;
        }
        let uris = mime == "text/uri-list";
        let Ok(pipe) = offer.receive(mime) else {
            if text_only {
                self.state
                    .events
                    .push_back(Event::ClipboardText(String::new()));
            }
            return;
        };
        let (tx, rx) = mpsc::channel();
        let waker = self.waker.clone();
        std::thread::Builder::new()
            .name("ms-wl-paste".into())
            .spawn(move || {
                let mut pipe = pipe;
                let mut data = Vec::new();
                let _ = (&mut pipe).take(MAX_PIPE_BYTES).read_to_end(&mut data);
                let _ = tx.send((uris, data));
                if let Some(w) = &waker {
                    w.wake();
                }
            })
            .ok();
        self.paste_rx = Some(rx);
    }

    /// Physical buffer size requested by the user (`--w/--h`). The surface
    /// logical size is derived from it and the compositor output scale.
    pub fn set_physical_size(&mut self, width: u16, height: u16) {
        let os = self.state.output_scale.max(1.0);
        self.state.width = ((width as f32) / os).round().max(1.0) as u16;
        self.state.height = ((height as f32) / os).round().max(1.0) as u16;
        self.state.recompute_buffer_dims();
        self.state.sync_framebuffer();
    }

    /// Logical window size in App coordinates after the UI scale is applied.
    pub fn app_logical_size(&self) -> (u16, u16) {
        let (aws, ahs, _, _) = buffer_dims(
            self.state.width,
            self.state.height,
            self.state.output_scale,
            self.state.scale,
        );
        (
            aws.min(u16::MAX as u32) as u16,
            ahs.min(u16::MAX as u32) as u16,
        )
    }

    pub fn set_scale(&mut self, scale: f32) {
        let s = if self.state.viewport.is_some() {
            scale.clamp(1.0, 3.0)
        } else {
            scale.clamp(1.0, 3.0).round()
        };
        if (s - self.state.scale).abs() > f32::EPSILON {
            self.state.scale = s;
            self.scale = s;
            self.state.recompute_buffer_dims();
            self.state.sync_framebuffer();
        }
    }

    /// A Wayland client cannot raise or focus itself; activation requires the
    /// compositor to accept an xdg-activation token from the launcher. The
    /// forwarded request still opens the tab and the compositor decides focus.
    /// Without the protocol or a token this degrades to a no-op.
    pub fn raise(&mut self, startup_id: Option<&str>) {
        let Some(token) = activation_token(startup_id) else {
            return;
        };
        let Some(activation) = self.state.activation.as_ref() else {
            return;
        };
        activation.activate::<State>(self.state.window.wl_surface(), token.to_string());
        self.conn.flush().ok();
    }

    pub fn set_title(&self, title: &str) {
        self.state.window.set_title(title);
    }

    pub fn set_maximized(&self) {
        self.state.window.set_maximized();
    }

    pub fn set_fullscreen(&self) {
        self.state.window.set_fullscreen(None);
    }

    pub fn window_state(&self) -> WindowState {
        if self.state.fullscreen {
            WindowState::Fullscreen
        } else if self.state.maximized {
            WindowState::Maximized
        } else {
            WindowState::Normal
        }
    }

    pub fn window_geometry(&self) -> Option<(i32, i32, u16, u16)> {
        // Wayland compositors own placement; only the logical size is meaningful
        // for session restoration.
        Some((0, 0, self.state.width.max(1), self.state.height.max(1)))
    }

    pub fn monitors(&self) -> &[Monitor] {
        &self.state.monitors
    }

    pub fn put_image(&mut self, x: i32, y: i32, w: u32, h: u32, px: &[Px]) {
        let s = self.state.scale.max(1.0);
        // The source canvas is already physical: its width is the logical damage
        // width multiplied by the display scale, rounded the same way the
        // presenter rounded it. Using the logical width as the source stride here
        // duplicated rows/columns at scale > 1.
        let src_w = ((w as f32) * s).round() as i32;
        let src_h = ((h as f32) * s).round() as i32;
        let (fx, fy) = (
            (((x as f32) * s).round() as i32).max(0),
            (((y as f32) * s).round() as i32).max(0),
        );
        if src_w <= 0 || src_h <= 0 {
            return;
        }
        let fw = src_w.min(self.state.fb_w as i32 - fx).max(0);
        let fh = src_h.min(self.state.fb_h as i32 - fy).max(0);
        if fw <= 0 || fh <= 0 {
            return;
        }
        let dst_stride = self.state.fb_w as usize;
        for row in 0..fh as usize {
            let src = row * src_w as usize;
            let dst = (fy as usize + row) * dst_stride + fx as usize;
            let n = fw as usize;
            if src + n <= px.len() && dst + n <= self.state.fb.len() {
                for i in 0..n {
                    self.state.fb[dst + i] = (px[src + i] & 0x00ff_ffff) | 0xff00_0000;
                }
            }
        }
        self.state.add_damage(fx, fy, fw, fh);
    }

    pub fn copy_area(&mut self, src_y: i32, dst_y: i32, x: i32, w: u32, h: u32) {
        let s = self.state.scale.max(1.0);
        let px = ((x as f32) * s).round() as i32;
        let psrc = ((src_y as f32) * s).round() as i32;
        let pdst = ((dst_y as f32) * s).round() as i32;
        let pw = ((w as f32) * s).round() as i32;
        let ph = ((h as f32) * s).round() as i32;
        let Some((x0, y0, x1, y1)) = copy_fb_area(
            &mut self.state.fb,
            self.state.fb_w,
            self.state.fb_h,
            psrc,
            pdst,
            px,
            pw,
            ph,
        ) else {
            return;
        };
        self.state.add_damage(x0, y0, x1 - x0, y1 - y0);
    }

    pub fn flush(&mut self) {
        if !self.state.configured || self.state.damage.is_none() {
            self.conn.flush().ok();
            return;
        }
        self.state.present(&self.qh);
        self.conn.flush().ok();
    }

    pub fn wait(&mut self, timeout_ms: i32) {
        self.dispatch(timeout_ms);
    }
}

struct State {
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    shm: Shm,
    window: Window,
    pool: SlotPool,
    buffer: Option<Buffer>,
    width: u16,
    height: u16,
    scale: f32,
    surface_scale: i32,
    configured: bool,
    first_configure: bool,
    maximized: bool,
    fullscreen: bool,
    events: VecDeque<Event>,
    fb: Vec<u32>,
    fb_w: u32,
    fb_h: u32,
    /// Coalesced inclusive-exclusive physical damage `(x0, y0, x1, y1)`.
    damage: Option<(i32, i32, i32, i32)>,
    /// True when the current shm buffer holds a complete copy of `fb`.
    buffer_initialized: bool,
    monitors: Vec<Monitor>,
    mods: Mods,
    axis: AxisAccumulator,
    keys: u32,
    pointer: (i32, i32),
    data_device_manager: Option<DataDeviceManagerState>,
    activation: Option<ActivationState>,
    viewport: Option<WpViewport>,
    physical_w: u32,
    physical_h: u32,
    output_scale: f32,
    data_device: Option<DataDevice>,
    copy_source: Option<wayland_client::protocol::wl_data_source::WlDataSource>,
    drag_source: Option<DragSource>,
    drag_paths: Vec<PathBuf>,
    drag_action: wayland_client::protocol::wl_data_device_manager::DndAction,
    dnd_pos: (i32, i32),
    clipboard_text: String,
    clipboard_uris: String,
    waker: Option<Waker>,
    serial: u32,
    seats: Vec<wl_seat::WlSeat>,
    drop_rx: Option<Receiver<(i32, i32, Vec<u8>)>>,
    /// Offer whose data a worker is reading; finished when the read ends.
    drop_offer: Option<smithay_client_toolkit::data_device_manager::data_offer::DragOffer>,
}

impl State {
    /// Extend the pending physical damage rectangle.
    fn add_damage(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let x0 = x.clamp(0, self.fb_w as i32);
        let y0 = y.clamp(0, self.fb_h as i32);
        let x1 = (x + w).clamp(0, self.fb_w as i32);
        let y1 = (y + h).clamp(0, self.fb_h as i32);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        self.damage = Some(match self.damage {
            Some((ax0, ay0, ax1, ay1)) => (ax0.min(x0), ay0.min(y0), ax1.max(x1), ay1.max(y1)),
            None => (x0, y0, x1, y1),
        });
    }

    fn recompute_buffer_dims(&mut self) {
        let (_, _, pw, ph) = buffer_dims(self.width, self.height, self.output_scale, self.scale);
        self.physical_w = pw;
        self.physical_h = ph;
    }

    /// Convert compositor surface-local pointer coordinates into App logical
    /// coordinates (which shrink as `--ui-scale` grows).
    fn to_app(&self, x: f64, y: f64) -> (i32, i32) {
        let f = self.output_scale.max(1.0) / self.scale.max(1.0);
        ((x * f as f64).round() as i32, (y * f as f64).round() as i32)
    }

    /// Keep the physical framebuffer, buffer scale and viewport destination in
    /// step with the surface size and display scale. Returns nothing; the
    /// caller presents the accumulated damage.
    fn sync_framebuffer(&mut self) {
        let w = self.physical_w.max(1);
        let h = self.physical_h.max(1);
        if self.fb_w != w || self.fb_h != h {
            self.fb_w = w;
            self.fb_h = h;
            self.fb = vec![0; (w as usize * h as usize).max(1)];
            self.buffer = None;
            self.buffer_initialized = false;
            let _ = self.pool.resize((w as usize * h as usize * 8).max(4096));
            self.add_damage(0, 0, w as i32, h as i32);
        }
        let buf_scale = if self.viewport.is_some() {
            1
        } else {
            self.output_scale.round().max(1.0) as i32
        };
        if self.surface_scale != buf_scale {
            self.surface_scale = buf_scale;
            self.window.wl_surface().set_buffer_scale(buf_scale);
        }
        if let Some(vp) = &self.viewport {
            vp.set_destination(self.width as i32, self.height as i32);
        }
    }

    fn start_drop_read(
        &mut self,
        offer: &smithay_client_toolkit::data_device_manager::data_offer::DragOffer,
    ) {
        let mime = offer
            .with_mime_types(|types| {
                types
                    .iter()
                    .find(|m| m.as_str() == "text/uri-list")
                    .cloned()
            })
            .unwrap_or_default();
        if mime.is_empty() {
            return;
        }
        let Ok(pipe) = offer.receive(mime) else {
            return;
        };
        let (x, y) = (offer.x.round() as i32, offer.y.round() as i32);
        self.drop_offer = Some(offer.clone());
        let (tx, rx) = mpsc::channel();
        let waker = self.waker.clone();
        std::thread::Builder::new()
            .name("ms-wl-drop".into())
            .spawn(move || {
                let mut pipe = pipe;
                let mut data = Vec::new();
                let _ = (&mut pipe).take(MAX_PIPE_BYTES).read_to_end(&mut data);
                let _ = tx.send((x, y, data));
                if let Some(w) = &waker {
                    w.wake();
                }
            })
            .ok();
        self.drop_rx = Some(rx);
    }
    fn refresh_monitors(&mut self) {
        self.monitors.clear();
        for output in self.output_state.outputs() {
            if let Some(info) = self.output_state.info(&output) {
                let (x, y) = info.logical_position.unwrap_or((0, 0));
                let (w, h) = info.logical_size.unwrap_or((0, 0));
                self.monitors.push(Monitor {
                    name: if info.model.is_empty() {
                        info.make.clone()
                    } else {
                        info.model.clone()
                    },
                    x,
                    y,
                    w,
                    h,
                    primary: self.monitors.is_empty(),
                });
            }
        }
    }

    fn present(&mut self, qh: &QueueHandle<Self>) {
        let Some((x0, y0, x1, y1)) = self.damage.take() else {
            return;
        };
        if let Some(vp) = &self.viewport {
            vp.set_destination(self.width as i32, self.height as i32);
        }
        let w = self.fb_w.max(1);
        let h = self.fb_h.max(1);
        let stride = w as i32 * 4;
        let needed = (w as usize * h as usize * 8).max(4096);
        let _ = self.pool.resize(needed);

        // A fresh buffer must be painted in full; a recycled one only needs the
        // damaged rows copied.
        let full = self.buffer.is_none() || !self.buffer_initialized;
        if full {
            let (b, canvas) =
                match self
                    .pool
                    .create_buffer(w as i32, h as i32, stride, wl_shm::Format::Argb8888)
                {
                    Ok(v) => v,
                    Err(_) => return,
                };
            write_full(canvas, &self.fb);
            self.buffer = Some(b);
            self.buffer_initialized = true;
        } else {
            let buffer = self.buffer.as_ref().unwrap();
            match self.pool.canvas(buffer) {
                Some(canvas) => write_damage(canvas, w as usize, &self.fb, x0, y0, x1, y1),
                None => {
                    // The compositor still holds the previous buffer: allocate
                    // another and paint it in full.
                    let (b, canvas) = match self.pool.create_buffer(
                        w as i32,
                        h as i32,
                        stride,
                        wl_shm::Format::Argb8888,
                    ) {
                        Ok(v) => v,
                        Err(_) => return,
                    };
                    write_full(canvas, &self.fb);
                    self.buffer = Some(b);
                    self.buffer_initialized = true;
                }
            }
        }
        self.window
            .wl_surface()
            .damage_buffer(x0, y0, x1 - x0, y1 - y0);
        if let Some(b) = self.buffer.as_ref() {
            let _ = b.attach_to(self.window.wl_surface());
        }
        self.window.commit();
        let _ = qh;
    }
}

/// Copy `h` physical rows of `fb` from `src_y` to `dst_y`, restricted to the
/// columns `[x, x+w)`. Returns the damaged physical rectangle. Pure so the
/// in-place scroll can be tested without a compositor.
#[allow(clippy::too_many_arguments)]
fn copy_fb_area(
    fb: &mut [u32],
    fb_w: u32,
    fb_h: u32,
    src_y: i32,
    dst_y: i32,
    x: i32,
    w: i32,
    h: i32,
) -> Option<(i32, i32, i32, i32)> {
    if src_y < 0 || dst_y < 0 || w <= 0 || h <= 0 {
        return None;
    }
    let x0 = x.clamp(0, fb_w as i32);
    let x1 = (x + w).clamp(0, fb_w as i32);
    if x0 >= x1 {
        return None;
    }
    let rows = h
        .min(fb_h as i32 - src_y)
        .min(fb_h as i32 - dst_y)
        .min(fb_h as i32);
    if rows <= 0 {
        return None;
    }
    let pw = (x1 - x0) as usize;
    let stride = fb_w as usize;
    if (dst_y as usize + rows as usize) * stride > fb.len() {
        return None;
    }
    if dst_y < src_y {
        for r in 0..rows as usize {
            let src = (src_y as usize + r) * stride + x0 as usize;
            let dst = (dst_y as usize + r) * stride + x0 as usize;
            if src + pw <= fb.len() {
                fb.copy_within(src..src + pw, dst);
            }
        }
    } else {
        for r in (0..rows as usize).rev() {
            let src = (src_y as usize + r) * stride + x0 as usize;
            let dst = (dst_y as usize + r) * stride + x0 as usize;
            if src + pw <= fb.len() {
                fb.copy_within(src..src + pw, dst);
            }
        }
    }
    Some((x0, dst_y, x1, dst_y + rows))
}

/// Paint the whole framebuffer into a wl_shm canvas. `0xAARRGGBB` stored as
/// `u32` becomes `[B, G, R, A]` on little-endian `Argb8888`.
fn write_full(canvas: &mut [u8], fb: &[u32]) {
    for (dst, src) in canvas
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(fb.iter().copied())
    {
        *dst = src.to_le_bytes();
    }
}

fn write_damage(
    canvas: &mut [u8],
    stride_px: usize,
    fb: &[u32],
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
) {
    for y in y0.max(0) as usize..y1.max(0) as usize {
        for x in x0.max(0) as usize..x1.max(0) as usize {
            let Some(src) = fb.get(y * stride_px + x) else {
                return;
            };
            let off = (y * stride_px + x) * 4;
            if let Some(dst) = canvas.get_mut(off..off + 4) {
                dst.copy_from_slice(&src.to_le_bytes());
            }
        }
    }
}

impl CompositorHandler for State {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        factor: i32,
    ) {
        // `output_scale` is the compositor's integer scale; the application
        // scale stays whatever the user chose (or App's auto-follow response
        // to this event sets it). Never overwrite the surface size here.
        let factor = factor.max(1) as f32;
        let changed = (factor - self.output_scale).abs() > f32::EPSILON;
        self.output_scale = factor;
        self.recompute_buffer_dims();
        self.sync_framebuffer();
        if changed {
            self.events
                .push_back(Event::ScaleChanged(factor.round() as i32));
        }
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {
        self.events.push_back(Event::Redraw);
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

impl OutputHandler for State {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.refresh_monitors();
        self.events.push_back(Event::Redraw);
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.refresh_monitors();
    }
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.refresh_monitors();
    }
}

impl WindowHandler for State {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {
        self.events.push_back(Event::Close);
    }
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &Window,
        configure: WindowConfigure,
        _serial: u32,
    ) {
        if let Some(w) = configure.new_size.0 {
            self.width = w.get().min(u16::MAX as u32) as u16;
        }
        if let Some(h) = configure.new_size.1 {
            self.height = h.get().min(u16::MAX as u32) as u16;
        }
        self.recompute_buffer_dims();
        self.sync_framebuffer();
        self.maximized = configure
            .state
            .contains(smithay_client_toolkit::reexports::csd_frame::WindowState::MAXIMIZED);
        self.fullscreen = configure
            .state
            .contains(smithay_client_toolkit::reexports::csd_frame::WindowState::FULLSCREEN);
        self.configured = true;
        self.first_configure = false;
        self.buffer = None;
        self.buffer_initialized = false;
        self.add_damage(0, 0, self.fb_w as i32, self.fb_h as i32);
        self.events.push_back(Event::Configure {
            width: self.width,
            height: self.height,
        });
    }
}

impl SeatHandler for State {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }
    fn new_seat(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat) {
        self.seats.push(seat.clone());
        if let Some(manager) = &self.data_device_manager {
            self.data_device = Some(manager.get_data_device(qh, &seat));
        }
    }
    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if self.data_device.is_none()
            && let Some(manager) = &self.data_device_manager
        {
            self.data_device = Some(manager.get_data_device(qh, &seat));
        }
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

impl KeyboardHandler for State {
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
        serial: u32,
        event: KeyEvent,
    ) {
        self.serial = serial;
        self.keys += 1;
        self.events.push_back(Event::Key {
            keysym: event.keysym.raw(),
            mods: self.mods,
            repeat: false,
        });
    }
    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.events.push_back(Event::Key {
            keysym: event.keysym.raw(),
            mods: self.mods,
            repeat: true,
        });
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
    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        self.mods = Mods {
            ctrl: modifiers.ctrl,
            shift: modifiers.shift,
            alt: modifiers.alt,
            logo: modifiers.logo,
        };
    }
}

impl PointerHandler for State {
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
            let (x, y) = self.to_app(event.position.0, event.position.1);
            match &event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    self.pointer = (x, y);
                    self.events.push_back(Event::Motion { x, y });
                }
                PointerEventKind::Leave { .. } => {}
                PointerEventKind::Press {
                    button,
                    time,
                    serial,
                    ..
                } => {
                    self.serial = *serial;
                    let Some(detail) = map_linux_button(*button) else {
                        continue;
                    };
                    self.events.push_back(Event::PointerPress {
                        x,
                        y,
                        button: detail,
                        ctrl: self.mods.ctrl,
                        shift: self.mods.shift,
                        time: *time,
                    });
                }
                PointerEventKind::Release { time, .. } => {
                    self.events.push_back(Event::PointerRelease {
                        x,
                        y,
                        shift: self.mods.shift,
                        time: *time,
                    });
                }
                PointerEventKind::Axis { vertical, .. } => {
                    let steps = self.axis.feed(
                        vertical.absolute,
                        vertical.discrete,
                        vertical.value120,
                        vertical.stop,
                    );
                    if steps != 0 {
                        self.events.push_back(Event::Axis {
                            x,
                            y,
                            vertical: steps,
                            ctrl: self.mods.ctrl,
                        });
                    }
                }
            }
        }
    }
}

impl DataDeviceHandler for State {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wayland_client::protocol::wl_data_device::WlDataDevice,
        x: f64,
        y: f64,
        _: &wl_surface::WlSurface,
    ) {
        self.dnd_pos = self.to_app(x, y);
        let Some(device) = &self.data_device else {
            return;
        };
        let Some(offer) = device.data().drag_offer() else {
            return;
        };
        if let Some(mime) = offer.with_mime_types(|types| {
            types
                .iter()
                .find(|m| m.as_str() == "text/uri-list")
                .cloned()
        }) {
            offer.accept_mime_type(offer.serial, Some(mime));
        }
        offer.set_actions(
            wayland_client::protocol::wl_data_device_manager::DndAction::Copy,
            wayland_client::protocol::wl_data_device_manager::DndAction::Copy,
        );
    }
    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wayland_client::protocol::wl_data_device::WlDataDevice,
    ) {
    }
    fn motion(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wayland_client::protocol::wl_data_device::WlDataDevice,
        x: f64,
        y: f64,
    ) {
        self.dnd_pos = self.to_app(x, y);
    }
    fn drop_performed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wayland_client::protocol::wl_data_device::WlDataDevice,
    ) {
        let offer = self
            .data_device
            .as_ref()
            .and_then(|d| d.data().drag_offer());
        if let Some(mut offer) = offer {
            offer.x = self.dnd_pos.0 as f64;
            offer.y = self.dnd_pos.1 as f64;
            offer.dropped = true;
            self.start_drop_read(&offer);
        }
    }
    fn selection(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wayland_client::protocol::wl_data_device::WlDataDevice,
    ) {
        let offer = self
            .data_device
            .as_ref()
            .and_then(|d| d.data().selection_offer());
        if offer.is_some() {
            if let Some(old) = self.copy_source.take() {
                old.destroy();
            }
            self.events.push_back(Event::ClipboardLost);
        }
    }
}

impl DataSourceHandler for State {
    fn accept_mime(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wayland_client::protocol::wl_data_source::WlDataSource,
        _: Option<String>,
    ) {
    }
    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wayland_client::protocol::wl_data_source::WlDataSource,
        mime: String,
        write_pipe: WritePipe,
    ) {
        use std::io::Write;
        let body = if mime == "text/uri-list" {
            self.clipboard_uris.clone()
        } else {
            self.clipboard_text.clone()
        };
        // A destination that stops reading must never block the compositor
        // thread (and therefore the whole UI). The pipe keeps the transfer
        // alive independently; a dead destination yields EPIPE in the worker.
        let _ = std::thread::Builder::new()
            .name("ms-wl-send".into())
            .spawn(move || {
                let mut pipe = write_pipe;
                let _ = pipe.write_all(body.as_bytes());
                let _ = pipe.flush();
            });
    }
    fn cancelled(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wayland_client::protocol::wl_data_source::WlDataSource,
    ) {
        if let Some(old) = self.copy_source.take() {
            old.destroy();
        }
        self.drag_source = None;
        self.drag_paths.clear();
        self.events.push_back(Event::DragFinished);
    }
    fn dnd_dropped(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wayland_client::protocol::wl_data_source::WlDataSource,
    ) {
    }
    fn dnd_finished(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wayland_client::protocol::wl_data_source::WlDataSource,
    ) {
        if let Some(old) = self.copy_source.take() {
            old.destroy();
        }
        self.drag_source = None;
        if self.drag_action & wayland_client::protocol::wl_data_device_manager::DndAction::Move
            != wayland_client::protocol::wl_data_device_manager::DndAction::None
            && !self.drag_paths.is_empty()
        {
            self.events
                .push_back(Event::DragMove(std::mem::take(&mut self.drag_paths)));
        } else {
            self.drag_paths.clear();
        }
        self.events.push_back(Event::DragFinished);
    }
    fn action(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wayland_client::protocol::wl_data_source::WlDataSource,
        action: wayland_client::protocol::wl_data_device_manager::DndAction,
    ) {
        self.drag_action = action;
    }
}

impl DataOfferHandler for State {
    fn source_actions(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &mut DragOffer,
        _: wayland_client::protocol::wl_data_device_manager::DndAction,
    ) {
    }
    fn selected_action(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &mut DragOffer,
        _: wayland_client::protocol::wl_data_device_manager::DndAction,
    ) {
    }
}

impl wayland_client::Dispatch<WpViewporter, ()> for State {
    fn event(
        _: &mut State,
        _: &WpViewporter,
        _: <WpViewporter as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
    }
}

impl wayland_client::Dispatch<WpViewport, ()> for State {
    fn event(
        _: &mut State,
        _: &WpViewport,
        _: <WpViewport as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
    }
}

impl ShmHandler for State {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for State {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState,];
}

impl ActivationHandler for State {
    type RequestUdata = ();

    fn new_token(&mut self, _token: String, _data: &RequestData<()>) {}
}

delegate_registry!(State);
smithay_client_toolkit::delegate_dispatch2!(State);

#[cfg(test)]
mod tests {
    use super::*;

    fn numbered(n: usize) -> Vec<u32> {
        (0..n as u32).collect()
    }

    #[test]
    fn copy_fb_area_shifts_up_and_down_without_aliasing() {
        // Scrolling down: expose rows at the bottom, move content up.
        let mut fb = numbered(100);
        let before = fb.clone();
        let damage = copy_fb_area(&mut fb, 10, 10, 5, 3, 0, 10, 5).unwrap();
        assert_eq!(damage, (0, 3, 10, 8));
        for row in 0..5 {
            let src = (5 + row) * 10..(5 + row) * 10 + 10;
            let dst = (3 + row) * 10..(3 + row) * 10 + 10;
            assert_eq!(&fb[dst], &before[src], "downward row {row}");
        }
        assert_eq!(&fb[0..30], &before[0..30], "rows above are untouched");
        assert_eq!(&fb[80..100], &before[80..100], "rows below are untouched");

        // Scrolling up: move content down in reverse order so a rising source
        // row cannot overwrite a row that has not been copied yet.
        let mut fb = numbered(100);
        let before = fb.clone();
        let damage = copy_fb_area(&mut fb, 10, 10, 2, 5, 2, 6, 4).unwrap();
        assert_eq!(damage, (2, 5, 8, 9));
        for row in 0..4 {
            let src = (2 + row) * 10 + 2..(2 + row) * 10 + 8;
            let dst = (5 + row) * 10 + 2..(5 + row) * 10 + 8;
            assert_eq!(&fb[dst], &before[src], "upward row {row}");
        }
        assert_eq!(&fb[0..22], &before[0..22], "left columns untouched");
        assert_eq!(&fb[28..30], &before[28..30], "right columns untouched");
    }

    #[test]
    fn axis_accumulator_ignores_zero_stop_and_accumulates_touchpad_deltas() {
        let mut a = AxisAccumulator::default();
        assert_eq!(a.feed(0.0, 0, 0, true), 0, "stop is not a direction");
        assert_eq!(a.feed(0.0, 0, 0, false), 0, "zero delta emits nothing");
        let six: Vec<i32> = (0..6).map(|_| a.feed(4.0, 0, 0, false)).collect();
        assert_eq!(six, vec![0, 0, 0, 0, 0, 1]);
        let mut a = AxisAccumulator::default();
        assert_eq!(a.feed(0.0, 0, -60, false), 0);
        assert_eq!(a.feed(0.0, 0, -60, false), -1);
        let mut a = AxisAccumulator::default();
        assert_eq!(a.feed(0.0, 2, 0, false), 2, "legacy discrete steps pass");
    }

    #[test]
    fn linux_mouse_buttons_map_side_buttons_to_x11_back_and_forward() {
        assert_eq!(map_linux_button(0x110), Some(1));
        assert_eq!(map_linux_button(0x111), Some(3));
        assert_eq!(map_linux_button(0x112), Some(2));
        assert_eq!(map_linux_button(0x113), Some(8));
        assert_eq!(map_linux_button(0x114), Some(9));
        assert_eq!(map_linux_button(0x115), Some(10));
        assert_eq!(map_linux_button(0x11f), Some(20));
        assert_eq!(map_linux_button(0x100), None);
    }

    #[test]
    fn recompute_buffer_dims_matches_put_image_at_fractional_ui_scale() {
        for scale in [1.75f32, 2.5] {
            let (app_w, _, physical_w, _) = buffer_dims(1600, 1000, 1.0, scale);
            assert_eq!(
                ((app_w as f32) * scale).round() as u32,
                physical_w,
                "scale {scale}: put_image must not crop"
            );
            assert!(app_w < 1600, "app coordinates shrink as UI scale grows");
        }
        let (app_w, app_h, pw, ph) = buffer_dims(800, 600, 2.0, 1.0);
        assert_eq!((app_w, app_h, pw, ph), (1600, 1200, 1600, 1200));
    }

    #[test]
    fn activation_token_requires_a_non_empty_launcher_value() {
        assert_eq!(activation_token(None), None);
        assert_eq!(activation_token(Some("")), None);
        assert_eq!(activation_token(Some("xdg-token")), Some("xdg-token"));
    }
}
