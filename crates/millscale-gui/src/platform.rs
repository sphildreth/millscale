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

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::Arc;

use x11rb::protocol::xproto::{Atom, SelectionRequestEvent};

use crate::config::WindowPlacement;
use crate::gfx::Px;
use crate::window::{Monitor, WindowRecord, WindowState};
use crate::x11::{ClipboardAtoms, WmAtoms, X11, XdndAtoms};

/// Callback invoked by a background worker immediately after it sends to a
/// channel, so the event loop can be woken without polling.
pub type Notify = Arc<dyn Fn() + Send + Sync>;

/// Write end of the non-blocking self-pipe. Cloning is cheap and every clone
/// keeps the descriptor alive until the last user drops it.
#[derive(Clone)]
pub struct Waker {
    write: Arc<OwnedFd>,
}

impl Waker {
    /// Wake the event loop. A full pipe already makes `poll` readable, so
    /// `EAGAIN` is success and bursts coalesce for free.
    pub fn wake(&self) {
        let byte = [1u8];
        unsafe {
            let _ = millscale_sys::raw::syscall3(
                millscale_sys::SYS_write,
                self.write.as_raw_fd() as usize,
                byte.as_ptr() as usize,
                byte.len(),
            );
        }
    }
}

/// Read end of the self-pipe, registered with `poll`/calloop.
#[derive(Clone)]
pub struct WakeFd {
    read: Arc<OwnedFd>,
    _write: Arc<OwnedFd>,
}

impl WakeFd {
    pub fn new() -> std::io::Result<(Self, Waker)> {
        let (r, w) = millscale_sys::fs::pipe2(millscale_sys::O_CLOEXEC | millscale_sys::O_NONBLOCK)
            .map_err(|e| std::io::Error::from_raw_os_error(e.0))?;
        // OwnedFd closes the descriptors on the final Arc drop; no borrowed
        // 'static descriptors or manual close paths.
        let read = Arc::new(unsafe { OwnedFd::from_raw_fd(r) });
        let write = Arc::new(unsafe { OwnedFd::from_raw_fd(w) });
        Ok((
            Self {
                read: read.clone(),
                _write: write.clone(),
            },
            Waker { write },
        ))
    }

    pub fn raw(&self) -> i32 {
        self.read.as_raw_fd()
    }

    pub fn owned(&self) -> Arc<OwnedFd> {
        self.read.clone()
    }

    /// Drain all pending wake bytes. Stops at `EAGAIN`.
    pub fn drain(&self) {
        let mut buf = [0u8; 256];
        loop {
            match millscale_sys::inotify::read(self.raw(), &mut buf) {
                Ok(0) => break,
                Ok(_) => {}
                Err(e)
                    if e.0 == millscale_sys::Errno::EAGAIN
                        || e.0 == millscale_sys::Errno::EINTR =>
                {
                    break;
                }
                Err(_) => break,
            }
        }
    }
}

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
    wake_fd: WakeFd,
    waker: Waker,
    backend: Backend,
    /// Test-only record of activation tokens handed to `raise`.
    #[cfg(test)]
    pub raised: Vec<Option<String>>,
    /// Test-only record of outbound XDND source actions, target answers and
    /// finished results for the headless backend.
    #[cfg(test)]
    pub xdnd_positions: std::cell::RefCell<Vec<u32>>,
    #[cfg(test)]
    pub xdnd_statuses: std::cell::RefCell<Vec<(bool, u32)>>,
    #[cfg(test)]
    pub xdnd_finisheds: std::cell::RefCell<Vec<(bool, u32)>>,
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
        let (wake_fd, waker) = WakeFd::new()?;
        let use_wayland = match kind {
            BackendKind::X11 => false,
            BackendKind::Wayland => true,
            // Prefer native Wayland whenever the session exposes one; XWayland
            // may also set DISPLAY, and that must not silently select X11.
            BackendKind::Auto => std::env::var_os("WAYLAND_DISPLAY").is_some(),
        };
        if use_wayland {
            return Self::open_wayland(width, height, title, placement, record, wake_fd, waker);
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
            wake_fd,
            waker,
            backend: Backend::X11(Box::new(x)),
            #[cfg(test)]
            raised: Vec::new(),
            #[cfg(test)]
            xdnd_positions: std::cell::RefCell::new(Vec::new()),
            #[cfg(test)]
            xdnd_statuses: std::cell::RefCell::new(Vec::new()),
            #[cfg(test)]
            xdnd_finisheds: std::cell::RefCell::new(Vec::new()),
        })
    }

    /// A display-free window used by headless unit tests. It has no socket,
    /// clipboard or input source; only geometry is meaningful.
    #[cfg(test)]
    pub fn headless(width: u16, height: u16) -> Self {
        let (wake_fd, waker) = WakeFd::new().expect("wake pipe");
        Self {
            w: width,
            h: height,
            atoms: zero_wm_atoms(),
            clipboard_atoms: zero_clipboard_atoms(),
            xdnd: zero_xdnd_atoms(),
            monitors: Vec::new(),
            initial_state: WindowState::Normal,
            wake_fd,
            waker,
            backend: Backend::Headless,
            #[cfg(test)]
            raised: Vec::new(),
            #[cfg(test)]
            xdnd_positions: std::cell::RefCell::new(Vec::new()),
            #[cfg(test)]
            xdnd_statuses: std::cell::RefCell::new(Vec::new()),
            #[cfg(test)]
            xdnd_finisheds: std::cell::RefCell::new(Vec::new()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn open_wayland(
        width: u16,
        height: u16,
        title: &str,
        placement: WindowPlacement,
        record: Option<&WindowRecord>,
        wake_fd: WakeFd,
        waker: Waker,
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
        let wl = crate::wayland::Wayland::open(
            width,
            height,
            title,
            Some(wake_fd.clone()),
            Some(waker.clone()),
        )?;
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
            wake_fd,
            waker,
            backend: Backend::Wayland(Box::new(wl)),
            #[cfg(test)]
            raised: Vec::new(),
            #[cfg(test)]
            xdnd_positions: std::cell::RefCell::new(Vec::new()),
            #[cfg(test)]
            xdnd_statuses: std::cell::RefCell::new(Vec::new()),
            #[cfg(test)]
            xdnd_finisheds: std::cell::RefCell::new(Vec::new()),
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

    /// A clone of the self-pipe writer for background workers.
    pub fn waker(&self) -> Waker {
        self.waker.clone()
    }

    /// Block until input, a worker wake or timeout. The X11 backend polls its
    /// socket and the wake pipe together; Wayland registers the pipe with
    /// calloop.
    pub fn wait(&mut self, timeout_ms: i32) {
        match &mut self.backend {
            Backend::X11(x) => {
                if crate::x11::wait_readable_pair(x.fd(), self.wake_fd.raw(), timeout_ms) {
                    self.wake_fd.drain();
                }
            }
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
    /// Raise and focus the window for a forwarded desktop open. The X11
    /// backend asks the window manager through `_NET_ACTIVE_WINDOW`; the
    /// Wayland backend submits the launcher's xdg-activation token when the
    /// compositor advertises xdg-activation-v1. Without a token or protocol it
    /// is a no-op and the compositor still decides focus.
    pub fn raise(&mut self, startup_id: Option<&str>) {
        #[cfg(test)]
        if matches!(self.backend, Backend::Headless) {
            self.raised.push(startup_id.map(str::to_string));
            return;
        }
        match &mut self.backend {
            Backend::X11(x) => x.raise(startup_id),
            Backend::Wayland(w) => w.raise(startup_id),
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
        #[cfg(test)]
        if matches!(&self.backend, Backend::Headless) {
            self.xdnd_positions.borrow_mut().push(action);
            return;
        }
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
        #[cfg(test)]
        if matches!(&self.backend, Backend::Headless) {
            self.xdnd_statuses.borrow_mut().push((accept, action));
            return;
        }
        if let Backend::X11(x) = &self.backend {
            x.xdnd_status(source, accept, action);
        }
    }
    pub fn xdnd_finished(&self, source: u32, success: bool, action: Atom) {
        #[cfg(test)]
        if matches!(&self.backend, Backend::Headless) {
            self.xdnd_finisheds.borrow_mut().push((success, action));
            return;
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use millscale_sys::inotify::{PollFd, poll};

    #[test]
    fn headless_window_raise_records_startup_tokens_for_backend_propagation() {
        let mut window = Window::headless(800, 600);
        window.raise(Some("xdg-token-42"));
        window.raise(None);
        window.raise(Some(""));
        assert_eq!(
            window.raised,
            vec![Some("xdg-token-42".to_string()), None, Some(String::new())]
        );
    }

    #[test]
    fn wake_pipe_wakes_poll_immediately_and_coalesces_bursts() {
        let (wake, waker) = WakeFd::new().unwrap();
        for _ in 0..500 {
            waker.wake();
        }
        let mut fds = [PollFd {
            fd: wake.raw(),
            events: 1,
            revents: 0,
        }];
        assert!(poll(&mut fds, 0).unwrap() > 0);
        assert_ne!(fds[0].revents & 1, 0, "wake pipe must be readable");
        wake.drain();
        fds[0].revents = 0;
        assert_eq!(poll(&mut fds, 0).unwrap(), 0, "drain empties the pipe");
    }
}
