//! Window-system backend abstraction (MS-203).
//!
//! `Window` owns the backend (native X11 today, native Wayland in progress) and
//! exposes the small surface `App` needs: logical size, damage presentation,
//! event polling, window state/geometry, monitors, key lookup and the clipboard /
//! drag-and-drop channels. The X11 implementation is the existing direct one; a
//! Wayland variant is added without changing the renderer, layout or hit-testing
//! code, which all speak logical coordinates.
//!
//! `Event` keeps the X11 event type behind an enum until the Wayland event
//! translation exists, so the X11 input path remains byte-for-byte identical
//! during the transition.

use x11rb::protocol::xproto::{Atom, SelectionRequestEvent};

use crate::config::WindowPlacement;
use crate::gfx::Px;
use crate::window::{Monitor, WindowRecord, WindowState};
use crate::x11::{ClipboardAtoms, WmAtoms, X11, XdndAtoms};

pub enum Backend {
    X11(X11),
}

pub enum Event {
    X11(x11rb::protocol::Event),
}

pub struct Window {
    /// Logical window size. X11 stores physical geometry separately; Wayland's
    /// xdg-shell configure size is already logical, so `App` can use one field.
    pub w: u16,
    pub h: u16,
    pub atoms: WmAtoms,
    pub clipboard_atoms: ClipboardAtoms,
    pub xdnd: XdndAtoms,
    pub monitors: Vec<Monitor>,
    pub initial_state: WindowState,
    backend: Backend,
}

impl Window {
    pub fn open(
        width: u16,
        height: u16,
        title: &str,
        placement: WindowPlacement,
        record: Option<&WindowRecord>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let x = X11::open(width, height, title, placement, record)?;
        let w = x.w;
        let h = x.h;
        let atoms = x.atoms;
        let clipboard_atoms = x.clipboard_atoms;
        let xdnd = x.xdnd;
        let monitors = x.monitors.clone();
        let initial_state = x.initial_state;
        Ok(Self {
            w,
            h,
            atoms,
            clipboard_atoms,
            xdnd,
            monitors,
            initial_state,
            backend: Backend::X11(x),
        })
    }

    fn x11(&self) -> &X11 {
        match &self.backend {
            Backend::X11(x) => x,
        }
    }
    fn x11_mut(&mut self) -> &mut X11 {
        match &mut self.backend {
            Backend::X11(x) => x,
        }
    }

    pub fn poll_event(&mut self) -> Option<Event> {
        self.x11_mut().poll_event().map(Event::X11)
    }

    /// Block until input or timeout. The X11 backend polls its socket; a Wayland
    /// backend will dispatch its event loop here.
    pub fn wait(&self, timeout_ms: i32) {
        crate::x11::wait_readable(self.x11().fd(), timeout_ms);
    }

    pub fn flush(&self) {
        self.x11().flush();
    }
    pub fn set_title(&self, title: &str) {
        self.x11().set_title(title);
    }
    pub fn set_scale(&mut self, scale: f32) {
        self.x11_mut().set_scale(scale);
    }
    pub fn xft_dpi(&self) -> Option<f32> {
        self.x11().xft_dpi()
    }
    pub fn window_geometry(&self) -> Option<(i32, i32, u16, u16)> {
        self.x11().window_geometry()
    }
    pub fn window_state(&self) -> WindowState {
        self.x11().window_state()
    }
    pub fn put_image(&mut self, x: i32, y: i32, w: u32, h: u32, px: &[Px]) {
        self.x11_mut().put_image(x, y, w, h, px);
    }
    pub fn copy_area(&self, src_y: i32, dst_y: i32, x: i32, w: u32, h: u32) {
        self.x11().copy_area(src_y, dst_y, x, w, h);
    }
    pub fn keysym(&self, keycode: u8, shift: bool) -> Option<u32> {
        self.x11().keys.lookup(keycode, shift)
    }

    // ------------------------------------------------------------- clipboard
    pub fn own_clipboard(&self) {
        self.x11().own_clipboard();
    }
    pub fn request_uri_list(&self) {
        self.x11().request_uri_list();
    }
    pub fn read_paste_property(&self) -> Option<String> {
        self.x11().read_paste_property()
    }
    pub fn respond_selection(
        &self,
        ev: &SelectionRequestEvent,
        text: Option<&str>,
        files: Option<&[std::path::PathBuf]>,
        cut: bool,
    ) {
        self.x11().respond_selection(ev, text, files, cut);
    }

    // ----------------------------------------------------------------- XDND
    pub fn grab_drag(&self) {
        self.x11().grab_drag();
    }
    pub fn ungrab_drag(&self) {
        self.x11().ungrab_drag();
    }
    pub fn pointer_root(&self) -> Option<(i16, i16)> {
        self.x11().pointer_root()
    }
    pub fn find_xdnd_target(&self) -> Option<u32> {
        self.x11().find_xdnd_target()
    }
    pub fn root_to_local(&self, x: i16, y: i16) -> Option<(i32, i32)> {
        self.x11().root_to_local(x, y)
    }
    pub fn xdnd_offers_uri_list(&self, source: u32, more: bool, types: [u32; 3]) -> bool {
        self.x11().xdnd_offers_uri_list(source, more, types)
    }
    pub fn own_xdnd_selection(&self) {
        self.x11().own_xdnd_selection();
    }
    pub fn xdnd_enter(&self, target: u32, types: &[Atom]) {
        self.x11().xdnd_enter(target, types);
    }
    pub fn xdnd_position(&self, target: u32, root_x: i16, root_y: i16, action: Atom, time: u32) {
        self.x11()
            .xdnd_position(target, root_x, root_y, action, time);
    }
    pub fn xdnd_leave(&self, target: u32) {
        self.x11().xdnd_leave(target);
    }
    pub fn xdnd_drop(&self, target: u32, time: u32) {
        self.x11().xdnd_drop(target, time);
    }
    pub fn xdnd_status(&self, source: u32, accept: bool, action: Atom) {
        self.x11().xdnd_status(source, accept, action);
    }
    pub fn xdnd_finished(&self, source: u32, success: bool, action: Atom) {
        self.x11().xdnd_finished(source, success, action);
    }
    pub fn respond_xdnd_selection(
        &self,
        ev: &SelectionRequestEvent,
        uris: &[String],
        action: Atom,
    ) -> bool {
        self.x11().respond_xdnd_selection(ev, uris, action)
    }
    pub fn refuse_selection(&self, ev: &SelectionRequestEvent) {
        self.x11().refuse_selection(ev);
    }
    pub fn request_xdnd_uris(&self, time: u32) {
        self.x11().request_xdnd_uris(time);
    }
    pub fn read_xdnd_property(&self) -> Option<String> {
        self.x11().read_xdnd_property()
    }
}
