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
    X11(Box<X11>),
    Wayland(Box<crate::wayland::Wayland>),
    /// Test-only backend: no display server is contacted, every operation is a
    /// no-op. Headless tests construct `App` state against a deterministic size.
    #[cfg(test)]
    Headless,
}

pub enum Event {
    X11(x11rb::protocol::Event),
    Wayland(crate::wayland::Event),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BackendKind {
    #[default]
    Auto,
    X11,
    Wayland,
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
        kind: BackendKind,
        width: u16,
        height: u16,
        title: &str,
        placement: WindowPlacement,
        record: Option<&WindowRecord>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let use_wayland = match kind {
            BackendKind::X11 => false,
            BackendKind::Wayland => true,
            // Prefer native Wayland whenever the session exposes one; XWayland
            // may also set DISPLAY, and that must not silently select X11.
            BackendKind::Auto => std::env::var_os("WAYLAND_DISPLAY").is_some(),
        };
        if use_wayland {
            return Self::open_wayland(width, height, title, placement, record);
        }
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
            backend: Backend::X11(Box::new(x)),
        })
    }

    /// A display-free window used by headless unit tests. It has no socket,
    /// clipboard or input source; only geometry is meaningful.
    #[cfg(test)]
    pub fn headless(width: u16, height: u16) -> Self {
        Self {
            w: width,
            h: height,
            atoms: zero_wm_atoms(),
            clipboard_atoms: zero_clipboard_atoms(),
            xdnd: zero_xdnd_atoms(),
            monitors: Vec::new(),
            initial_state: WindowState::Normal,
            backend: Backend::Headless,
        }
    }

    fn open_wayland(
        width: u16,
        height: u16,
        title: &str,
        placement: WindowPlacement,
        record: Option<&WindowRecord>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let (mut width, mut height) = (width, height);
        if placement == WindowPlacement::Restore
            && let Some(r) = record
            && r.w > 0
            && r.h > 0
        {
            // Wayland compositors control position, not size; restore size only.
            width = r.w.clamp(1, u16::MAX as i32) as u16;
            height = r.h.clamp(1, u16::MAX as i32) as u16;
        }
        let wl = crate::wayland::Wayland::open(width, height, title)?;
        if let Some(r) = record {
            match r.state {
                WindowState::Maximized => wl.set_maximized(),
                WindowState::Fullscreen => wl.set_fullscreen(),
                WindowState::Normal => {}
            }
        }
        let monitors = wl.monitors().to_vec();
        let initial_state = match record.map(|r| r.state) {
            Some(WindowState::Maximized) => WindowState::Maximized,
            Some(WindowState::Fullscreen) => WindowState::Fullscreen,
            _ => WindowState::Normal,
        };
        Ok(Self {
            w: width,
            h: height,
            atoms: zero_wm_atoms(),
            clipboard_atoms: zero_clipboard_atoms(),
            xdnd: zero_xdnd_atoms(),
            monitors,
            initial_state,
            backend: Backend::Wayland(Box::new(wl)),
        })
    }

    pub fn poll_event(&mut self) -> Option<Event> {
        match &mut self.backend {
            Backend::X11(x) => x.poll_event().map(Event::X11),
            Backend::Wayland(w) => w.poll_event().map(Event::Wayland),
            #[cfg(test)]
            Backend::Headless => None,
        }
    }

    /// Block until input or timeout. The X11 backend polls its socket; a Wayland
    /// backend will dispatch its event loop here.
    pub fn wait(&mut self, timeout_ms: i32) {
        match &mut self.backend {
            Backend::X11(x) => crate::x11::wait_readable(x.fd(), timeout_ms),
            Backend::Wayland(w) => w.wait(timeout_ms),
            #[cfg(test)]
            Backend::Headless => {}
        }
    }

    pub fn flush(&mut self) {
        match &mut self.backend {
            Backend::X11(x) => x.flush(),
            Backend::Wayland(w) => w.flush(),
            #[cfg(test)]
            Backend::Headless => {}
        }
    }
    pub fn set_title(&self, title: &str) {
        match &self.backend {
            Backend::X11(x) => x.set_title(title),
            Backend::Wayland(w) => w.set_title(title),
            #[cfg(test)]
            Backend::Headless => {}
        }
    }
    pub fn set_physical_size(&mut self, width: u16, height: u16) {
        if let Backend::Wayland(w) = &mut self.backend {
            w.set_physical_size(width, height);
        }
    }

    /// Logical window size in App coordinates. Wayland derives it from the
    /// surface configure size and the display/UI scale; X11 already stores it
    /// in `w`/`h`, so there is no second opinion to report.
    pub fn app_logical_size(&self) -> Option<(u16, u16)> {
        match &self.backend {
            Backend::Wayland(w) => Some(w.app_logical_size()),
            Backend::X11(_) => None,
            #[cfg(test)]
            Backend::Headless => Some((self.w, self.h)),
        }
    }

    pub fn set_scale(&mut self, scale: f32) {
        match &mut self.backend {
            Backend::X11(x) => x.set_scale(scale),
            Backend::Wayland(w) => w.set_scale(scale),
            #[cfg(test)]
            Backend::Headless => {}
        }
    }
    /// Backend-suggested scale (Xft.dpi on X11, compositor output scale on
    /// Wayland). `None` means "no opinion/auto 1.0".
    pub fn recommended_scale(&self) -> Option<f32> {
        match &self.backend {
            Backend::X11(x) => x.xft_dpi().map(|dpi| dpi / 96.0),
            Backend::Wayland(w) => Some(w.scale),
            #[cfg(test)]
            Backend::Headless => None,
        }
    }
    pub fn window_geometry(&self) -> Option<(i32, i32, u16, u16)> {
        match &self.backend {
            Backend::X11(x) => x.window_geometry(),
            Backend::Wayland(w) => w.window_geometry(),
            #[cfg(test)]
            Backend::Headless => None,
        }
    }
    pub fn window_state(&self) -> WindowState {
        match &self.backend {
            Backend::X11(x) => x.window_state(),
            Backend::Wayland(w) => w.window_state(),
            #[cfg(test)]
            Backend::Headless => WindowState::Normal,
        }
    }
    pub fn put_image(&mut self, x: i32, y: i32, w: u32, h: u32, px: &[Px]) {
        match &mut self.backend {
            Backend::X11(b) => b.put_image(x, y, w, h, px),
            Backend::Wayland(b) => b.put_image(x, y, w, h, px),
            #[cfg(test)]
            Backend::Headless => {
                let _ = (x, y, w, h, px);
            }
        }
    }
    pub fn copy_area(&mut self, src_y: i32, dst_y: i32, x: i32, w: u32, h: u32) {
        match &mut self.backend {
            Backend::X11(b) => b.copy_area(src_y, dst_y, x, w, h),
            Backend::Wayland(b) => b.copy_area(src_y, dst_y, x, w, h),
            #[cfg(test)]
            #[allow(unused_variables)]
            Backend::Headless => {
                let _ = (src_y, dst_y, x, w, h);
            }
        }
    }
    pub fn is_wayland(&self) -> bool {
        matches!(self.backend, Backend::Wayland(_))
    }

    /// Start a compositor-managed Wayland drag of the selected files.
    pub fn start_file_drag(&mut self, paths: &[std::path::PathBuf]) {
        if let Backend::Wayland(w) = &mut self.backend {
            w.start_file_drag(paths);
        }
    }

    pub fn keysym(&self, keycode: u8, shift: bool) -> Option<u32> {
        match &self.backend {
            Backend::X11(x) => x.keys.lookup(keycode, shift),
            Backend::Wayland(_) => None,
            #[cfg(test)]
            Backend::Headless => None,
        }
    }

    // ------------------------------------------------------------- clipboard
    /// Advertise plain text and optional file URIs on the system clipboard.
    /// X11 serves the payload from `App` when a SelectionRequest arrives; the
    /// Wayland backend stores it in its data source immediately.
    pub fn set_clipboard(
        &mut self,
        text: Option<&str>,
        files: Option<&[std::path::PathBuf]>,
        cut: bool,
    ) {
        match &mut self.backend {
            Backend::X11(x) => x.own_clipboard(),
            Backend::Wayland(w) => w.set_clipboard(text, files, cut),
            #[cfg(test)]
            Backend::Headless => {
                let _ = (text, files, cut);
            }
        }
    }

    pub fn request_clipboard(&mut self) {
        match &mut self.backend {
            Backend::X11(x) => x.request_uri_list(),
            Backend::Wayland(w) => w.start_paste(),
            #[cfg(test)]
            Backend::Headless => {}
        }
    }

    /// Ask the current selection owner for plain text. Used by a `Ctrl+V` in a
    /// focused text field, where a file URI list is not a useful answer.
    pub fn request_clipboard_text(&mut self) {
        match &mut self.backend {
            Backend::X11(x) => x.request_text(),
            Backend::Wayland(w) => w.start_paste_text(),
            #[cfg(test)]
            Backend::Headless => {}
        }
    }
    pub fn read_paste_property(&self) -> Option<String> {
        match &self.backend {
            Backend::X11(x) => x.read_paste_property(),
            Backend::Wayland(_) => None,
            #[cfg(test)]
            Backend::Headless => None,
        }
    }
    pub fn respond_selection(
        &self,
        ev: &SelectionRequestEvent,
        text: Option<&str>,
        files: Option<&[std::path::PathBuf]>,
        cut: bool,
    ) {
        if let Backend::X11(x) = &self.backend {
            x.respond_selection(ev, text, files, cut);
        }
    }

    // ----------------------------------------------------------------- XDND
    pub fn grab_drag(&self) {
        if let Backend::X11(x) = &self.backend {
            x.grab_drag();
        }
    }
    pub fn ungrab_drag(&self) {
        if let Backend::X11(x) = &self.backend {
            x.ungrab_drag();
        }
    }
    pub fn pointer_root(&self) -> Option<(i16, i16)> {
        match &self.backend {
            Backend::X11(x) => x.pointer_root(),
            Backend::Wayland(_) => None,
            #[cfg(test)]
            Backend::Headless => None,
        }
    }
    pub fn find_xdnd_target(&self) -> Option<u32> {
        match &self.backend {
            Backend::X11(x) => x.find_xdnd_target(),
            Backend::Wayland(_) => None,
            #[cfg(test)]
            Backend::Headless => None,
        }
    }
    pub fn root_to_local(&self, x: i16, y: i16) -> Option<(i32, i32)> {
        match &self.backend {
            Backend::X11(b) => b.root_to_local(x, y),
            Backend::Wayland(_) => None,
            #[cfg(test)]
            Backend::Headless => None,
        }
    }
    pub fn xdnd_offers_uri_list(&self, source: u32, more: bool, types: [u32; 3]) -> bool {
        match &self.backend {
            Backend::X11(x) => x.xdnd_offers_uri_list(source, more, types),
            Backend::Wayland(_) => false,
            #[cfg(test)]
            Backend::Headless => false,
        }
    }
    pub fn own_xdnd_selection(&self) {
        if let Backend::X11(x) = &self.backend {
            x.own_xdnd_selection();
        }
    }
    pub fn xdnd_enter(&self, target: u32, types: &[Atom]) {
        if let Backend::X11(x) = &self.backend {
            x.xdnd_enter(target, types);
        }
    }
    pub fn xdnd_position(&self, target: u32, root_x: i16, root_y: i16, action: Atom, time: u32) {
        if let Backend::X11(x) = &self.backend {
            x.xdnd_position(target, root_x, root_y, action, time);
        }
    }
    pub fn xdnd_leave(&self, target: u32) {
        if let Backend::X11(x) = &self.backend {
            x.xdnd_leave(target);
        }
    }
    pub fn xdnd_drop(&self, target: u32, time: u32) {
        if let Backend::X11(x) = &self.backend {
            x.xdnd_drop(target, time);
        }
    }
    pub fn xdnd_status(&self, source: u32, accept: bool, action: Atom) {
        if let Backend::X11(x) = &self.backend {
            x.xdnd_status(source, accept, action);
        }
    }
    pub fn xdnd_finished(&self, source: u32, success: bool, action: Atom) {
        if let Backend::X11(x) = &self.backend {
            x.xdnd_finished(source, success, action);
        }
    }
    pub fn respond_xdnd_selection(&self, ev: &SelectionRequestEvent, uris: &[String]) {
        if let Backend::X11(x) = &self.backend {
            x.respond_xdnd_selection(ev, uris);
        }
    }
    pub fn xdnd_requestor_is_allowed(&self, requestor: u32, target: u32) -> bool {
        match &self.backend {
            Backend::X11(x) => x.is_drop_requestor(requestor, target),
            Backend::Wayland(_) => false,
            #[cfg(test)]
            Backend::Headless => false,
        }
    }
    pub fn refuse_selection(&self, ev: &SelectionRequestEvent) {
        if let Backend::X11(x) = &self.backend {
            x.refuse_selection(ev);
        }
    }
    pub fn request_xdnd_uris(&self, time: u32) {
        if let Backend::X11(x) = &self.backend {
            x.request_xdnd_uris(time);
        }
    }
    pub fn read_xdnd_property(&self) -> Option<String> {
        match &self.backend {
            Backend::X11(x) => x.read_xdnd_property(),
            Backend::Wayland(_) => None,
            #[cfg(test)]
            Backend::Headless => None,
        }
    }
}

fn zero_wm_atoms() -> WmAtoms {
    WmAtoms {
        wm_delete: 0,
        wm_protocols: 0,
        net_wm_state: 0,
        max_vert: 0,
        max_horz: 0,
        fullscreen: 0,
        net_wm_pid: 0,
        wm_client_machine: 0,
    }
}
fn zero_clipboard_atoms() -> ClipboardAtoms {
    ClipboardAtoms {
        clipboard: 0,
        targets: 0,
        utf8: 0,
        text_plain: 0,
        uri_list: 0,
        paste_prop: 0,
        gnome_copied: 0,
        kde_cut: 0,
    }
}
fn zero_xdnd_atoms() -> XdndAtoms {
    XdndAtoms {
        aware: 0,
        enter: 0,
        position: 0,
        status: 0,
        leave: 0,
        drop: 0,
        finished: 0,
        selection: 0,
        type_list: 0,
        action_copy: 0,
        action_move: 0,
        data_prop: 0,
    }
}
