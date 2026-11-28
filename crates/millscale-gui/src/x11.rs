//! Minimal X11 layer: one window, one GC, PutImage + CopyArea.
//!
//! Deliberately no MIT-SHM. Scrolling uses a server-side `CopyArea` and repaints
//! only the newly exposed strip, which keeps per-frame traffic at ~100 KiB
//! instead of ~13 MiB. A full repaint (on navigation) is one banded `PutImage`.
//! If frame times ever show the upload dominating, SHM is the next step and this
//! module is the only place that changes.

use std::os::unix::io::AsRawFd;

use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use crate::gfx::{self, Px};

#[derive(Clone, Copy, Debug)]
pub struct WmAtoms {
    pub wm_delete: Atom,
    pub wm_protocols: Atom,
}

#[derive(Clone, Copy, Debug)]
pub struct ClipboardAtoms {
    pub clipboard: Atom,
    pub targets: Atom,
    pub utf8: Atom,
}

pub struct KeyMap {
    /// keysyms indexed by keycode - min_keycode, then by column.
    syms: Vec<Keysym>,
    per: usize,
    min: u8,
}

impl KeyMap {
    pub fn lookup(&self, keycode: u8, shift: bool) -> Option<Keysym> {
        if keycode < self.min {
            return None;
        }
        let idx = (keycode - self.min) as usize;
        let base = idx * self.per;
        if base >= self.syms.len() {
            return None;
        }
        let col = if shift && self.per > 1 { 1 } else { 0 };
        let s = self.syms[base + col];
        if s == 0 {
            Some(self.syms[base])
        } else {
            Some(s)
        }
    }
}

pub struct X11 {
    pub conn: RustConnection,
    pub win: Window,
    pub gc: Gcontext,
    pub depth: u8,
    pub w: u16,
    pub h: u16,
    pub atoms: WmAtoms,
    pub clipboard_atoms: ClipboardAtoms,
    pub keys: KeyMap,
    max_request_bytes: usize,
    wire: Vec<u8>,
}

impl X11 {
    pub fn open(width: u16, height: u16, title: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let (conn, screen_num) = x11rb::connect(None)?;
        let screen = conn.setup().roots[screen_num].clone();

        // Locate the root visual so we know the real channel masks; guessing
        // 0x00RRGGBB works on almost every server, but "almost" is how you get a
        // blue window on the one server that disagrees.
        let mut depth = screen.root_depth;
        let mut masks = (0x00ff_0000u32, 0x0000_ff00, 0x0000_00ff);
        'outer: for d in &screen.allowed_depths {
            for v in &d.visuals {
                if v.visual_id == screen.root_visual {
                    depth = d.depth;
                    masks = (v.red_mask, v.green_mask, v.blue_mask);
                    break 'outer;
                }
            }
        }
        gfx::set_pixel_format(depth, masks.0, masks.1, masks.2);

        let win = conn.generate_id()?;
        let aux = CreateWindowAux::new().background_pixel(0).event_mask(
            EventMask::EXPOSURE
                | EventMask::KEY_PRESS
                | EventMask::KEY_RELEASE
                | EventMask::BUTTON_PRESS
                | EventMask::BUTTON_RELEASE
                | EventMask::POINTER_MOTION
                | EventMask::STRUCTURE_NOTIFY
                | EventMask::FOCUS_CHANGE,
        );
        // Centre the window on the screen, clamped so a small display still
        // shows the whole frame.
        let sw = screen.width_in_pixels;
        let sh = screen.height_in_pixels;
        let ww = width.min(sw);
        let wh = height.min(sh);
        // Top-left placement is predictable on multi-monitor desktops; centring
        // on the combined screen can land in a seam between displays.
        let wx = 48i16;
        let wy = 48i16;
        conn.create_window(
            depth,
            win,
            screen.root,
            wx,
            wy,
            ww,
            wh,
            0,
            WindowClass::INPUT_OUTPUT,
            screen.root_visual,
            &aux,
        )?;

        // Minimum usable size for window managers that honour hints.
        let hints = x11rb::properties::WmSizeHints {
            min_size: Some((900, 600)),
            ..Default::default()
        };
        let _ = hints.set_normal_hints(&conn, win);

        let atom = |name: &str| -> Result<Atom, Box<dyn std::error::Error>> {
            Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom)
        };
        let wm_delete = atom("WM_DELETE_WINDOW")?;
        let wm_protocols = atom("WM_PROTOCOLS")?;
        let net_wm_name = atom("_NET_WM_NAME")?;
        let utf8 = atom("UTF8_STRING")?;
        let net_wm_pid = atom("_NET_WM_PID")?;
        let net_wm_type = atom("_NET_WM_WINDOW_TYPE")?;
        let type_normal = atom("_NET_WM_WINDOW_TYPE_NORMAL")?;
        let class_hint = atom("WM_CLASS")?;
        let clipboard = atom("CLIPBOARD")?;
        let clipboard_targets = atom("TARGETS")?;

        conn.change_property8(PropMode::REPLACE, win, net_wm_name, utf8, title.as_bytes())?;
        conn.change_property32(
            PropMode::REPLACE,
            win,
            wm_protocols,
            AtomEnum::ATOM,
            &[wm_delete],
        )?;
        conn.change_property32(
            PropMode::REPLACE,
            win,
            net_wm_pid,
            AtomEnum::CARDINAL,
            &[std::process::id()],
        )?;
        conn.change_property32(
            PropMode::REPLACE,
            win,
            net_wm_type,
            AtomEnum::ATOM,
            &[type_normal],
        )?;
        // WM_CLASS is two NUL-terminated strings; Cinnamon/Muffin uses it for
        // taskbar grouping and window rules.
        let mut class = Vec::new();
        class.extend_from_slice(b"millscale\0");
        class.extend_from_slice(b"Millscale\0");
        conn.change_property8(PropMode::REPLACE, win, class_hint, AtomEnum::STRING, &class)?;

        let gc = conn.generate_id()?;
        conn.create_gc(gc, win, &CreateGCAux::new())?;

        let setup = conn.setup();
        let min = setup.min_keycode;
        let count = setup.max_keycode - setup.min_keycode + 1;
        let km = conn.get_keyboard_mapping(min, count)?.reply()?;
        let keys = KeyMap {
            syms: km.keysyms.clone(),
            per: km.keysyms_per_keycode as usize,
            min,
        };

        conn.map_window(win)?;
        conn.set_input_focus(InputFocus::POINTER_ROOT, win, x11rb::CURRENT_TIME)?;
        conn.flush()?;

        // Bounded by the classic 256 KiB request limit; BIG-REQUESTS is not
        // enabled, so a full-window repaint is split into bands below.
        let max_request_bytes = 240 * 1024;

        Ok(Self {
            conn,
            win,
            gc,
            depth,
            w: width,
            h: height,
            atoms: WmAtoms {
                wm_delete,
                wm_protocols,
            },
            clipboard_atoms: ClipboardAtoms {
                clipboard,
                targets: clipboard_targets,
                utf8,
            },
            keys,
            max_request_bytes,
            wire: Vec::new(),
        })
    }

    /// Become the CLIPBOARD owner. The text itself is held by the application;
    /// this only claims the selection so requests are routed to this window.
    pub fn own_clipboard(&self) {
        let _ = self.conn.set_selection_owner(
            self.win,
            self.clipboard_atoms.clipboard,
            x11rb::CURRENT_TIME,
        );
        self.flush();
    }

    /// Answer a SelectionRequest with TARGETS or UTF8_STRING. This is a
    /// non-destructive, explicitly user-initiated action: only the path text is
    /// shared, never file contents.
    pub fn respond_selection(&self, ev: &SelectionRequestEvent, text: Option<&str>) {
        use x11rb::protocol::xproto::SelectionNotifyEvent;
        if ev.selection != self.clipboard_atoms.clipboard {
            return;
        }
        let none: Atom = AtomEnum::NONE.into();
        let string: Atom = AtomEnum::STRING.into();
        let property = if ev.property == none {
            ev.target
        } else {
            ev.property
        };
        let mut ok = false;
        if ev.target == self.clipboard_atoms.targets {
            let atoms = [
                self.clipboard_atoms.utf8,
                string,
                self.clipboard_atoms.targets,
            ];
            ok = self
                .conn
                .change_property32(
                    PropMode::REPLACE,
                    ev.requestor,
                    property,
                    AtomEnum::ATOM,
                    &atoms,
                )
                .is_ok();
        } else if (ev.target == self.clipboard_atoms.utf8 || ev.target == string)
            && let Some(t) = text
        {
            let ty = if ev.target == self.clipboard_atoms.utf8 {
                self.clipboard_atoms.utf8
            } else {
                string
            };
            ok = self
                .conn
                .change_property8(PropMode::REPLACE, ev.requestor, property, ty, t.as_bytes())
                .is_ok();
        }
        let notify = SelectionNotifyEvent {
            response_type: x11rb::protocol::xproto::SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: ev.time,
            requestor: ev.requestor,
            selection: ev.selection,
            target: ev.target,
            property: if ok { property } else { none },
        };
        let _ = self
            .conn
            .send_event(false, ev.requestor, EventMask::NO_EVENT, notify);
        self.flush();
    }

    pub fn set_title(&self, title: &str) {
        if let (Ok(name), Ok(utf8)) = (
            self.conn.intern_atom(false, b"_NET_WM_NAME"),
            self.conn.intern_atom(false, b"UTF8_STRING"),
        ) && let (Ok(n), Ok(u)) = (name.reply(), utf8.reply())
        {
            let _ = self.conn.change_property8(
                PropMode::REPLACE,
                self.win,
                n.atom,
                u.atom,
                title.as_bytes(),
            );
            // Legacy WM_NAME for tools that ignore EWMH.
            let _ = self.conn.change_property8(
                PropMode::REPLACE,
                self.win,
                AtomEnum::WM_NAME,
                u.atom,
                title.as_bytes(),
            );
        }
    }

    /// Upload a `0x00RRGGBB` rectangle, split into bands that fit the server's
    /// maximum request length. A 4K full-window PutImage would otherwise be a
    /// `BadLength` error, which is a fun way to lose an afternoon.
    pub fn put_image(&mut self, x: i32, y: i32, w: u32, h: u32, px: &[Px]) {
        if w == 0 || h == 0 {
            return;
        }
        gfx::to_wire(px, &mut self.wire);
        let row_bytes = (w as usize) * 4;
        let max_rows = (self.max_request_bytes.saturating_sub(4096) / row_bytes).max(1);
        let mut row = 0usize;
        while row < h as usize {
            let n = max_rows.min(h as usize - row);
            let start = row * row_bytes;
            let end = start + n * row_bytes;
            let _ = self.conn.put_image(
                ImageFormat::Z_PIXMAP,
                self.win,
                self.gc,
                w as u16,
                n as u16,
                x as i16,
                (y as usize + row) as i16,
                0,
                self.depth,
                &self.wire[start..end],
            );
            row += n;
        }
    }

    /// Shift the already-painted pixels of the window. Server-side, no upload.
    pub fn copy_area(&self, src_y: i32, dst_y: i32, x: i32, w: u32, h: u32) {
        if w == 0 || h == 0 || src_y == dst_y {
            return;
        }
        let _ = self.conn.copy_area(
            self.win,
            self.win,
            self.gc,
            x as i16,
            src_y as i16,
            x as i16,
            dst_y as i16,
            w as u16,
            h as u16,
        );
    }

    pub fn fd(&self) -> i32 {
        self.conn.stream().as_raw_fd()
    }

    pub fn poll_event(&mut self) -> Option<Event> {
        self.conn.poll_for_event().unwrap_or_default()
    }

    pub fn flush(&self) {
        let _ = self.conn.flush();
    }
}

/// Block until `fd` is readable or `timeout_ms` elapses. Used to sleep instead of
/// spinning, so idle CPU is ~0.
pub fn wait_readable(fd: i32, timeout_ms: i32) {
    #[repr(C)]
    struct PollFd {
        fd: i32,
        events: i16,
        revents: i16,
    }
    let mut p = PollFd {
        fd,
        events: 1, // POLLIN
        revents: 0,
    };
    unsafe {
        millscale_sys::raw::syscall3(
            millscale_sys::SYS_poll,
            &mut p as *mut PollFd as usize,
            1,
            timeout_ms as usize,
        );
    }
}

// ---------------------------------------------------------------- keysyms

pub const KEY_BACKSPACE: u32 = 0xff08;
pub const KEY_TAB: u32 = 0xff09;
pub const KEY_RETURN: u32 = 0xff0d;
pub const KEY_ESCAPE: u32 = 0xff1b;
pub const KEY_HOME: u32 = 0xff50;
pub const KEY_LEFT: u32 = 0xff51;
pub const KEY_UP: u32 = 0xff52;
pub const KEY_RIGHT: u32 = 0xff53;
pub const KEY_DOWN: u32 = 0xff54;
pub const KEY_PRIOR: u32 = 0xff55;
pub const KEY_NEXT: u32 = 0xff56;
pub const KEY_END: u32 = 0xff57;
pub const KEY_F10: u32 = 0xffc7;
pub const KEY_SPACE: u32 = 0x20;
pub const KEY_DELETE: u32 = 0xffff;
