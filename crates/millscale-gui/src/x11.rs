//! Minimal X11 layer: one window, one GC, PutImage + CopyArea.
//!
//! Deliberately no MIT-SHM. Scrolling uses a server-side `CopyArea` and repaints
//! only the newly exposed strip, which keeps per-frame traffic at ~100 KiB
//! instead of ~13 MiB. A full repaint (on navigation) is one banded `PutImage`.
//! If frame times ever show the upload dominating, SHM is the next step and this
//! module is the only place that changes.

use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::io::AsRawFd;

use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::randr;
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use crate::config::WindowPlacement;
use crate::gfx::{self, Px};
use crate::window::{Monitor, WindowRecord, WindowState};

#[derive(Clone, Copy, Debug)]
pub struct WmAtoms {
    pub wm_delete: Atom,
    pub wm_protocols: Atom,
    pub net_wm_state: Atom,
    pub max_vert: Atom,
    pub max_horz: Atom,
    pub fullscreen: Atom,
}

#[derive(Clone, Copy, Debug)]
pub struct ClipboardAtoms {
    pub clipboard: Atom,
    pub targets: Atom,
    pub utf8: Atom,
    pub text_plain: Atom,
    pub uri_list: Atom,
    pub paste_prop: Atom,
    pub gnome_copied: Atom,
    pub kde_cut: Atom,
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
    pub root: Window,
    pub gc: Gcontext,
    pub depth: u8,
    pub w: u16,
    pub h: u16,
    pub atoms: WmAtoms,
    pub clipboard_atoms: ClipboardAtoms,
    pub keys: KeyMap,
    /// Monitors reported by RandR at startup; empty when the extension is
    /// unavailable (the caller then uses a synthetic screen-sized monitor).
    pub monitors: Vec<Monitor>,
    pub initial_state: WindowState,
    max_request_bytes: usize,
    wire: Vec<u8>,
}

impl X11 {
    pub fn open(
        width: u16,
        height: u16,
        title: &str,
        placement: WindowPlacement,
        record: Option<&WindowRecord>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let (conn, screen_num) = x11rb::connect(None)?;
        let screen = conn.setup().roots[screen_num].clone();
        let monitors = query_monitors(
            &conn,
            screen.root,
            screen.width_in_pixels,
            screen.height_in_pixels,
        );
        let start = crate::window::compute_start(placement, record, &monitors, (width, height));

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
        // Position and size come from the validated placement record. The
        // window manager remains free to adjust either; the application saves
        // what it observes, not what it requested.
        conn.create_window(
            depth,
            win,
            screen.root,
            start.x as i16,
            start.y as i16,
            start.w,
            start.h,
            0,
            WindowClass::INPUT_OUTPUT,
            screen.root_visual,
            &aux,
        )?;

        let hints = x11rb::properties::WmSizeHints {
            position: Some((
                x11rb::properties::WmSizeHintsSpecification::UserSpecified,
                start.x,
                start.y,
            )),
            min_size: Some((900, 600)),
            ..Default::default()
        };
        let _ = hints.set_normal_hints(&conn, win);

        let atom = |name: &str| -> Result<Atom, Box<dyn std::error::Error>> {
            Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom)
        };
        let wm_delete = atom("WM_DELETE_WINDOW")?;
        let wm_protocols = atom("WM_PROTOCOLS")?;
        let net_wm_state = atom("_NET_WM_STATE")?;
        let max_vert = atom("_NET_WM_STATE_MAXIMIZED_VERT")?;
        let max_horz = atom("_NET_WM_STATE_MAXIMIZED_HORZ")?;
        let fullscreen = atom("_NET_WM_STATE_FULLSCREEN")?;
        let net_wm_name = atom("_NET_WM_NAME")?;
        let utf8 = atom("UTF8_STRING")?;
        let net_wm_pid = atom("_NET_WM_PID")?;
        let net_wm_type = atom("_NET_WM_WINDOW_TYPE")?;
        let type_normal = atom("_NET_WM_WINDOW_TYPE_NORMAL")?;
        let net_wm_icon = atom("_NET_WM_ICON")?;
        let class_hint = atom("WM_CLASS")?;
        let clipboard = atom("CLIPBOARD")?;
        let clipboard_targets = atom("TARGETS")?;
        let text_plain = atom("text/plain;charset=utf-8")?;
        let uri_list = atom("text/uri-list")?;
        let paste_prop = atom("_MILLSCALE_PASTE")?;
        let gnome_copied = atom("x-special/gnome-copied-files")?;
        let kde_cut = atom("application/x-kde-cutselection")?;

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

        // EWMH window/taskbar icon. Panels and title bars prefer this over
        // WM_HINTS, and it keeps the bundled mark visible when the binary is
        // launched directly from a terminal rather than an installed .desktop
        // entry. The property is set before the window is mapped.
        if let Some(icon) = crate::brand::window_icon() {
            let _ = conn.change_property32(
                PropMode::REPLACE,
                win,
                net_wm_icon,
                AtomEnum::CARDINAL,
                &icon,
            );
        }

        match start.state {
            WindowState::Normal => {}
            WindowState::Maximized => {
                let _ = conn.change_property32(
                    PropMode::REPLACE,
                    win,
                    net_wm_state,
                    AtomEnum::ATOM,
                    &[max_vert, max_horz],
                );
            }
            WindowState::Fullscreen => {
                let _ = conn.change_property32(
                    PropMode::REPLACE,
                    win,
                    net_wm_state,
                    AtomEnum::ATOM,
                    &[fullscreen],
                );
            }
        }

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
            root: screen.root,
            gc,
            depth,
            w: width,
            h: height,
            atoms: WmAtoms {
                wm_delete,
                wm_protocols,
                net_wm_state,
                max_vert,
                max_horz,
                fullscreen,
            },
            clipboard_atoms: ClipboardAtoms {
                clipboard,
                targets: clipboard_targets,
                utf8,
                text_plain,
                uri_list,
                paste_prop,
                gnome_copied,
                kde_cut,
            },
            keys,
            monitors,
            initial_state: start.state,
            max_request_bytes,
            wire: Vec::new(),
        })
    }

    /// Current client geometry translated to root coordinates. The window
    /// manager's frame may add decorations; we persist the client rectangle,
    /// which is what a later `WM_NORMAL_HINTS` request can reproduce.
    pub fn window_geometry(&self) -> Option<(i32, i32, u16, u16)> {
        let geo = self.conn.get_geometry(self.win).ok()?.reply().ok()?;
        let tr = self
            .conn
            .translate_coordinates(self.win, self.root, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        Some((tr.dst_x as i32, tr.dst_y as i32, geo.width, geo.height))
    }

    /// Observed EWMH state. Maximised wins over fullscreen when both are set by
    /// a confused window manager; the state is only used for restore.
    pub fn window_state(&self) -> WindowState {
        let Ok(cookie) = self.conn.get_property(
            false,
            self.win,
            self.atoms.net_wm_state,
            AtomEnum::ATOM,
            0,
            32,
        ) else {
            return WindowState::Normal;
        };
        let Ok(reply) = cookie.reply() else {
            return WindowState::Normal;
        };
        let atoms: Vec<Atom> = reply.value32().map(|it| it.collect()).unwrap_or_default();
        if atoms.contains(&self.atoms.max_vert) || atoms.contains(&self.atoms.max_horz) {
            WindowState::Maximized
        } else if atoms.contains(&self.atoms.fullscreen) {
            WindowState::Fullscreen
        } else {
            WindowState::Normal
        }
    }

    /// Xft.dpi from the root resource database, if the desktop publishes it.
    /// This is a bounded property read at startup, not a per-frame operation.
    pub fn xft_dpi(&self) -> Option<f32> {
        let cookie = self
            .conn
            .get_property(
                false,
                self.root,
                AtomEnum::RESOURCE_MANAGER,
                AtomEnum::STRING,
                0,
                1 << 20,
            )
            .ok()?;
        let reply = cookie.reply().ok()?;
        let text = String::from_utf8_lossy(&reply.value);
        for line in text.lines() {
            let line = line.trim();
            let Some(rest) = line.strip_prefix("Xft.dpi:") else {
                continue;
            };
            if let Ok(v) = rest.trim().parse::<f32>()
                && (48.0..=768.0).contains(&v)
            {
                return Some(v);
            }
        }
        None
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

    /// Ask the current CLIPBOARD owner for a `text/uri-list`. The response is
    /// delivered as a SelectionNotify event; the UI never blocks on another
    /// application.
    pub fn request_uri_list(&self) {
        let _ = self.conn.convert_selection(
            self.win,
            self.clipboard_atoms.clipboard,
            self.clipboard_atoms.uri_list,
            self.clipboard_atoms.paste_prop,
            x11rb::CURRENT_TIME,
        );
        self.flush();
    }

    /// Read the property populated by a SelectionNotify. Returns UTF-8 text.
    pub fn read_paste_property(&self) -> Option<String> {
        let reply = self
            .conn
            .get_property(
                false,
                self.win,
                self.clipboard_atoms.paste_prop,
                AtomEnum::ANY,
                0,
                1 << 20,
            )
            .ok()?
            .reply()
            .ok()?;
        Some(String::from_utf8_lossy(&reply.value).to_string())
    }

    /// Answer a SelectionRequest with text, `text/uri-list` and the GNOME/KDE
    /// copy/cut markers. This is non-destructive and explicitly user-initiated:
    /// only names and metadata are shared, never file contents.
    pub fn respond_selection(
        &self,
        ev: &SelectionRequestEvent,
        text: Option<&str>,
        files: Option<&[std::path::PathBuf]>,
        cut: bool,
    ) {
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
        let uris: Vec<String> = files
            .map(|list| list.iter().map(|p| path_to_uri(p)).collect())
            .unwrap_or_default();
        let mut ok = false;
        if ev.target == self.clipboard_atoms.targets {
            let mut atoms = vec![
                self.clipboard_atoms.utf8,
                string,
                self.clipboard_atoms.targets,
                self.clipboard_atoms.text_plain,
                self.clipboard_atoms.uri_list,
                self.clipboard_atoms.gnome_copied,
                self.clipboard_atoms.kde_cut,
            ];
            if files.is_none() {
                atoms.truncate(4);
            }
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
        } else if ev.target == self.clipboard_atoms.uri_list && !uris.is_empty() {
            let body = format!("{}\r\n", uris.join("\r\n"));
            ok = self
                .conn
                .change_property8(
                    PropMode::REPLACE,
                    ev.requestor,
                    property,
                    self.clipboard_atoms.uri_list,
                    body.as_bytes(),
                )
                .is_ok();
        } else if ev.target == self.clipboard_atoms.gnome_copied && !uris.is_empty() {
            let body = format!(
                "{}\n{}\n",
                if cut { "cut" } else { "copy" },
                uris.join("\n")
            );
            ok = self
                .conn
                .change_property8(
                    PropMode::REPLACE,
                    ev.requestor,
                    property,
                    self.clipboard_atoms.gnome_copied,
                    body.as_bytes(),
                )
                .is_ok();
        } else if ev.target == self.clipboard_atoms.kde_cut && !uris.is_empty() {
            let body = if cut { "1" } else { "0" };
            ok = self
                .conn
                .change_property8(
                    PropMode::REPLACE,
                    ev.requestor,
                    property,
                    self.clipboard_atoms.kde_cut,
                    body.as_bytes(),
                )
                .is_ok();
        } else if (ev.target == self.clipboard_atoms.utf8
            || ev.target == string
            || ev.target == self.clipboard_atoms.text_plain)
            && let Some(t) = text
        {
            let ty = if ev.target == string {
                string
            } else if ev.target == self.clipboard_atoms.text_plain {
                self.clipboard_atoms.text_plain
            } else {
                self.clipboard_atoms.utf8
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

fn query_monitors(
    conn: &RustConnection,
    root: Window,
    screen_w: u16,
    screen_h: u16,
) -> Vec<Monitor> {
    if let Ok(cookie) = randr::get_monitors(conn, root, true)
        && let Ok(reply) = cookie.reply()
    {
        let mut out = Vec::new();
        for m in reply.monitors {
            let name = conn
                .get_atom_name(m.name)
                .ok()
                .and_then(|c| c.reply().ok())
                .map(|r| String::from_utf8_lossy(&r.name).to_string())
                .unwrap_or_default();
            out.push(Monitor {
                name,
                x: m.x as i32,
                y: m.y as i32,
                w: m.width as i32,
                h: m.height as i32,
                primary: m.primary,
            });
        }
        if !out.is_empty() {
            return out;
        }
    }
    vec![Monitor {
        name: String::new(),
        x: 0,
        y: 0,
        w: screen_w as i32,
        h: screen_h as i32,
        primary: true,
    }]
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

/// Serialise an absolute local path as an RFC 3986 `file:` URI. Bytes that are
/// not unreserved are percent-encoded, so spaces, `%` and non-UTF-8 names all
/// round-trip through `text/uri-list`.
pub fn path_to_uri(path: &std::path::Path) -> String {
    let mut out = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        let unreserved = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'/');
        if unreserved {
            out.push(b as char);
        } else {
            out.push('%');
            out.push_str(&format!("{b:02X}"));
        }
    }
    out
}

/// Parse a single `file:` URI back into a path. Rejects remote hosts and
/// malformed percent escapes; callers must treat unsupported input as a
/// rejected paste rather than guessing. Used by the M3 paste path and by the
/// clipboard round-trip tests.
#[allow(dead_code)]
pub fn uri_to_path(uri: &str) -> Option<std::path::PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    if !rest.starts_with('/') {
        return None;
    }
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let h = (bytes[i + 1] as char).to_digit(16)?;
            let l = (bytes[i + 2] as char).to_digit(16)?;
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Some(std::path::PathBuf::from(std::ffi::OsString::from_vec(out)))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uris_encode_spaces_unicode_and_percent() {
        let p = std::path::PathBuf::from("/tmp/a b/ü 100%/x\u{1f600}");
        let u = path_to_uri(&p);
        assert_eq!(u, "file:///tmp/a%20b/%C3%BC%20100%25/x%F0%9F%98%80");
        assert_eq!(uri_to_path(&u), Some(p));
    }

    #[test]
    fn malformed_and_remote_uris_are_rejected() {
        assert!(uri_to_path("http://example.com/a").is_none());
        assert!(uri_to_path("file://host/a").is_none());
        assert!(uri_to_path("file:///tmp/%zz").is_none());
        assert!(uri_to_path("file:///tmp/%2").is_none());
    }

    #[test]
    fn non_utf8_paths_round_trip() {
        let p = std::path::PathBuf::from(std::ffi::OsString::from_vec(b"/tmp/a\xffb".to_vec()));
        let u = path_to_uri(&p);
        assert_eq!(uri_to_path(&u), Some(p));
    }
}
