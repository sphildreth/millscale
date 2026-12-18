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
    pub net_wm_pid: Atom,
    pub wm_client_machine: Atom,
}

/// XDND (version 5) atoms. The protocol is a client-message handshake on top of
/// the X selection mechanism; no external library is involved.
#[derive(Clone, Copy, Debug)]
pub struct XdndAtoms {
    pub aware: Atom,
    pub enter: Atom,
    pub position: Atom,
    pub status: Atom,
    pub leave: Atom,
    pub drop: Atom,
    pub finished: Atom,
    pub selection: Atom,
    pub type_list: Atom,
    pub action_copy: Atom,
    pub action_move: Atom,
    pub data_prop: Atom,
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
    pub xdnd: XdndAtoms,
    pub keys: KeyMap,
    /// Monitors reported by RandR at startup; empty when the extension is
    /// unavailable (the caller then uses a synthetic screen-sized monitor).
    pub monitors: Vec<Monitor>,
    pub initial_state: WindowState,
    /// Physical pixels per logical pixel. All drawing and window geometry APIs
    /// take logical coordinates and convert here, so the renderer and hit
    /// testing stay in one coordinate space.
    pub scale: f32,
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
        let wm_client_machine = atom("WM_CLIENT_MACHINE")?;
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
        let xdnd = XdndAtoms {
            aware: atom("XdndAware")?,
            enter: atom("XdndEnter")?,
            position: atom("XdndPosition")?,
            status: atom("XdndStatus")?,
            leave: atom("XdndLeave")?,
            drop: atom("XdndDrop")?,
            finished: atom("XdndFinished")?,
            selection: atom("XdndSelection")?,
            type_list: atom("XdndTypeList")?,
            action_copy: atom("XdndActionCopy")?,
            action_move: atom("XdndActionMove")?,
            data_prop: atom("_MILLSCALE_XDND_DATA")?,
        };

        // Announce XDND version 5 so external drag sources can drop files here.
        conn.change_property32(PropMode::REPLACE, win, xdnd.aware, AtomEnum::ATOM, &[5u32])?;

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
                net_wm_pid,
                wm_client_machine,
            },
            xdnd,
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
            scale: 1.0,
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

    /// Ask the current CLIPBOARD owner for plain UTF-8 text. The response is
    /// delivered as a SelectionNotify event; a focused text field never blocks
    /// on another application.
    pub fn request_text(&self) {
        let _ = self.conn.convert_selection(
            self.win,
            self.clipboard_atoms.clipboard,
            self.clipboard_atoms.utf8,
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

    /// Grab the pointer for a row drag so motion and the release are still
    /// delivered after the pointer leaves this window (required for XDND).
    pub fn grab_drag(&self) {
        let _ = self.conn.grab_pointer(
            false,
            self.win,
            EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
            x11rb::NONE,
            x11rb::NONE,
            x11rb::CURRENT_TIME,
        );
        self.flush();
    }

    pub fn ungrab_drag(&self) {
        let _ = self.conn.ungrab_pointer(x11rb::CURRENT_TIME);
        self.flush();
    }

    /// Does the entering source offer `text/uri-list`? `more` is the XdndEnter
    /// "type list" flag: when set, the types live in a property on the source.
    pub fn xdnd_offers_uri_list(&self, source: Window, more: bool, types: [u32; 3]) -> bool {
        if more {
            if let Some(v) = self.atom_property_on(source, self.xdnd.type_list) {
                return v.contains(&self.clipboard_atoms.uri_list);
            }
            return false;
        }
        types.contains(&self.clipboard_atoms.uri_list)
    }

    /// Root pointer position, or `None` when the query fails. Used to decide
    /// whether a drag has left this window and which client is under it.
    pub fn pointer_root(&self) -> Option<(i16, i16)> {
        let r = self.conn.query_pointer(self.root).ok()?.reply().ok()?;
        Some((r.root_x, r.root_y))
    }

    fn atom_property_on(&self, w: Window, atom: Atom) -> Option<Vec<u32>> {
        let reply = self
            .conn
            .get_property(false, w, atom, AtomEnum::ANY, 0, 8)
            .ok()?
            .reply()
            .ok()?;
        Some(reply.value32().map(|it| it.collect()).unwrap_or_default())
    }

    /// Find the XDND-aware client under the pointer, if any.
    ///
    /// The window manager may reparent clients, so the root's immediate child is
    /// often a frame. Descend to the deepest window at the pointer, then walk up
    /// to the nearest `XdndAware` ancestor. This window itself is never a target.
    pub fn find_xdnd_target(&self) -> Option<Window> {
        let root_query = self.conn.query_pointer(self.root).ok()?.reply().ok()?;
        if root_query.child == 0 {
            return None;
        }
        let mut w = root_query.child;
        for _ in 0..32 {
            let q = self.conn.query_pointer(w).ok()?.reply().ok()?;
            if q.child == 0 {
                break;
            }
            w = q.child;
        }
        for _ in 0..32 {
            if w == 0 || w == self.root {
                return None;
            }
            if w == self.win {
                return None;
            }
            if self
                .atom_property_on(w, self.xdnd.aware)
                .map(|v| !v.is_empty())
                .unwrap_or(false)
            {
                // A client may redirect drags to a proxy window.
                if let Some(proxy) = self.atom_property_on(w, self.xdnd_proxy_atom())
                    && let Some(&p) = proxy.first()
                    && p != 0
                {
                    return Some(p);
                }
                return Some(w);
            }
            let tree = self.conn.query_tree(w).ok()?.reply().ok()?;
            w = tree.parent;
        }
        None
    }

    fn xdnd_proxy_atom(&self) -> Atom {
        // Interned lazily; the property is optional and usually absent.
        self.conn
            .intern_atom(false, b"XdndProxy")
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| r.atom)
            .unwrap_or(x11rb::NONE)
    }

    pub fn send_client_message(&self, target: Window, message: Atom, data: [u32; 5]) {
        let event = x11rb::protocol::xproto::ClientMessageEvent {
            response_type: x11rb::protocol::xproto::CLIENT_MESSAGE_EVENT,
            format: 32,
            sequence: 0,
            window: target,
            type_: message,
            data: data.into(),
        };
        let _ = self
            .conn
            .send_event(false, target, EventMask::NO_EVENT, event);
        self.flush();
    }

    pub fn xdnd_enter(&self, target: Window, types: &[Atom]) {
        let mut data = [self.win, 5u32 << 24, 0, 0, 0];
        for (i, t) in types.iter().take(3).enumerate() {
            data[2 + i] = *t;
        }
        self.send_client_message(target, self.xdnd.enter, data);
    }

    pub fn xdnd_position(&self, target: Window, root_x: i16, root_y: i16, action: Atom, time: u32) {
        let pos = ((root_x as u32) << 16) | (root_y as u32 & 0xffff);
        self.send_client_message(target, self.xdnd.position, [self.win, 0, pos, time, action]);
    }

    pub fn xdnd_leave(&self, target: Window) {
        self.send_client_message(target, self.xdnd.leave, [self.win, 0, 0, 0, 0]);
    }

    pub fn xdnd_drop(&self, target: Window, time: u32) {
        self.send_client_message(target, self.xdnd.drop, [self.win, 0, time, 0, 0]);
    }

    /// Target-side status. `accept` is the protocol accept bit; the negotiated
    /// action is echoed so the source knows whether the drop is a copy.
    pub fn xdnd_status(&self, source: Window, accept: bool, action: Atom) {
        self.send_client_message(
            source,
            self.xdnd.status,
            [self.win, u32::from(accept), 0, 0, action],
        );
    }

    pub fn xdnd_finished(&self, source: Window, success: bool, action: Atom) {
        self.send_client_message(
            source,
            self.xdnd.finished,
            [self.win, u32::from(success), 0, 0, action],
        );
    }

    /// Own `XdndSelection` so the drop target's conversion request reaches us.
    pub fn own_xdnd_selection(&self) {
        let _ = self
            .conn
            .set_selection_owner(self.win, self.xdnd.selection, x11rb::CURRENT_TIME);
        self.flush();
    }

    /// Answer the drop target's `XdndSelection` request. File drags advertise
    /// and serve `text/uri-list` only: Chromium prefetches every advertised type
    /// during `XdndPosition` and does not expose dropped files when plain-text
    /// types are also offered. A target may fetch this data before `XdndDrop`
    /// (Chromium does) and still expects the Drop afterwards, so serving data
    /// must not end the drag: the source keeps ownership and state until the
    /// target sends `XdndFinished`.
    pub fn respond_xdnd_selection(&self, ev: &SelectionRequestEvent, uris: &[String]) {
        let none: Atom = AtomEnum::NONE.into();
        let property = if ev.property == none {
            self.xdnd.data_prop
        } else {
            ev.property
        };
        let ok = if ev.target == self.clipboard_atoms.targets {
            self.conn
                .change_property32(
                    PropMode::REPLACE,
                    ev.requestor,
                    property,
                    AtomEnum::ATOM,
                    &[self.clipboard_atoms.uri_list],
                )
                .is_ok()
        } else if ev.target == self.clipboard_atoms.uri_list && !uris.is_empty() {
            let body = format!("{}\r\n", uris.join("\r\n"));
            self.conn
                .change_property8(
                    PropMode::REPLACE,
                    ev.requestor,
                    property,
                    self.clipboard_atoms.uri_list,
                    body.as_bytes(),
                )
                .is_ok()
        } else {
            false
        };
        self.send_selection_notify(ev, property, ok);
        self.flush();
    }

    /// May `requestor` read the drag? GTK-based targets (Firefox) request
    /// `XdndSelection` from a child window or another toplevel owned by the same
    /// client, so exact-window matching refuses legitimate drops. Accept the
    /// target, its descendants, and windows that report the same client
    /// identity. This is not an X11 security boundary (a client can spoof
    /// `_NET_WM_PID`); it keeps unrelated clipboard monitors from consuming the
    /// drag while allowing multi-window toolkits.
    pub fn is_drop_requestor(&self, requestor: Window, target: Window) -> bool {
        if self.is_within(requestor, target) {
            return true;
        }
        matches!(
            (self.client_identity(requestor), self.client_identity(target)),
            (Some(a), Some(b)) if a == b
        )
    }

    fn client_identity(&self, window: Window) -> Option<(u32, String)> {
        let pid = self
            .atom_property_on(window, self.atoms.net_wm_pid)?
            .first()
            .copied()?;
        let machine = self.string_property_on(window, self.atoms.wm_client_machine)?;
        Some((pid, machine))
    }

    fn string_property_on(&self, window: Window, atom: Atom) -> Option<String> {
        let reply = self
            .conn
            .get_property(false, window, atom, AtomEnum::ANY, 0, 1024)
            .ok()?
            .reply()
            .ok()?;
        if reply.value.is_empty() {
            return None;
        }
        Some(String::from_utf8_lossy(&reply.value).to_string())
    }

    fn is_within(&self, window: Window, ancestor: Window) -> bool {
        let mut w = window;
        for _ in 0..64 {
            if w == ancestor {
                return true;
            }
            if w == 0 {
                return false;
            }
            let Some(tree) = self.conn.query_tree(w).ok().and_then(|c| c.reply().ok()) else {
                return false;
            };
            if tree.parent == 0 || tree.parent == w {
                return false;
            }
            w = tree.parent;
        }
        false
    }

    /// Politely refuse an `XdndSelection` request from a client that is not our
    /// drop target (some desktops poll TARGETS when ownership changes).
    pub fn refuse_selection(&self, ev: &SelectionRequestEvent) {
        self.send_selection_notify(ev, x11rb::NONE, false);
        self.flush();
    }

    fn send_selection_notify(&self, ev: &SelectionRequestEvent, property: Atom, ok: bool) {
        use x11rb::protocol::xproto::SelectionNotifyEvent;
        let none: Atom = AtomEnum::NONE.into();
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
    }

    /// Request the dropped URI list from the drag source. The result arrives as
    /// a `SelectionNotify` for `_MILLSCALE_XDND_DATA`.
    pub fn request_xdnd_uris(&self, time: u32) {
        let _ = self.conn.convert_selection(
            self.win,
            self.xdnd.selection,
            self.clipboard_atoms.uri_list,
            self.xdnd.data_prop,
            time,
        );
        self.flush();
    }

    pub fn read_xdnd_property(&self) -> Option<String> {
        let reply = self
            .conn
            .get_property(
                false,
                self.win,
                self.xdnd.data_prop,
                AtomEnum::ANY,
                0,
                1 << 20,
            )
            .ok()?
            .reply()
            .ok()?;
        Some(String::from_utf8_lossy(&reply.value).to_string())
    }

    /// Translate a root coordinate into this window's coordinate space.
    pub fn root_to_local(&self, root_x: i16, root_y: i16) -> Option<(i32, i32)> {
        let tr = self
            .conn
            .translate_coordinates(self.root, self.win, root_x, root_y)
            .ok()?
            .reply()
            .ok()?;
        Some((tr.dst_x as i32, tr.dst_y as i32))
    }

    pub fn set_scale(&mut self, scale: f32) {
        self.scale = scale.clamp(1.0, 2.5);
    }

    #[inline]
    fn physical(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }

    /// Ask the window manager to activate this window. `_NET_ACTIVE_WINDOW`
    /// is the EWMH request; the map/stack call is the fallback for a window
    /// manager that ignores it.
    pub fn raise(&self, _startup_id: Option<&str>) {
        let active = self
            .conn
            .intern_atom(false, b"_NET_ACTIVE_WINDOW")
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| r.atom)
            .unwrap_or(x11rb::NONE);
        if active != x11rb::NONE {
            let event = x11rb::protocol::xproto::ClientMessageEvent {
                response_type: x11rb::protocol::xproto::CLIENT_MESSAGE_EVENT,
                format: 32,
                sequence: 0,
                window: self.win,
                type_: active,
                data: [1, x11rb::CURRENT_TIME, 0, 0, 0].into(),
            };
            let _ = self.conn.send_event(
                false,
                self.root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                event,
            );
        }
        let _ = self.conn.configure_window(
            self.win,
            &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
        );
        let _ = self
            .conn
            .set_input_focus(InputFocus::PARENT, self.win, x11rb::CURRENT_TIME);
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
        let (x, y) = (self.physical(x), self.physical(y));
        let w = self.physical(w as i32) as u32;
        let h = self.physical(h as i32) as u32;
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
        let (src_y, dst_y, x) = (self.physical(src_y), self.physical(dst_y), self.physical(x));
        let w = self.physical(w as i32) as u32;
        let h = self.physical(h as i32) as u32;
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

/// Wait for the X11 socket or the worker wake pipe. Returns true when the wake
/// pipe itself became readable (the caller drains it).
pub fn wait_readable_pair(fd: i32, wake_fd: i32, timeout_ms: i32) -> bool {
    let mut fds = [
        millscale_sys::inotify::PollFd {
            fd,
            events: 1, // POLLIN
            revents: 0,
        },
        millscale_sys::inotify::PollFd {
            fd: wake_fd,
            events: 1,
            revents: 0,
        },
    ];
    // Negative timeouts are passed through unchanged: poll(2) interprets -1 as
    // "block forever".
    let _ = millscale_sys::inotify::poll(&mut fds, timeout_ms);
    fds[1].revents & 1 != 0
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
