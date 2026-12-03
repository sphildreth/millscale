//! Scoped filesystem watches over one inotify descriptor.
//!
//! MillScale never watches the world: the GUI sends the watcher an explicit,
//! bounded set of directories (the tabs the user is actually browsing) at most
//! once per second, and the watcher diffs that set against the kernel watch
//! list. Events are coalesced per directory and delivered as batches on a
//! bounded channel — the UI thread is never interrupted mid-paint, and a
//! burst of writes cannot queue unbounded work.
//!
//! `IN_MODIFY` is deliberately excluded from the mask: partial writes of a
//! large file would rescan the listing continuously; `IN_CLOSE_WRITE` reports
//! the durable end of a write instead.

use std::collections::HashMap;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::Duration;

use millscale_sys::inotify;

/// Watch at most this many directories. The UI sends the first slice of the
/// visible tabs, so overflow degrades to "fewer tabs get live refresh".
pub const WATCH_CAP: usize = 32;

/// Coalescing window on the app side (milliseconds).
pub const REFRESH_DEBOUNCE_MS: u64 = 350;

pub enum Req {
    /// Replace the watched set. Paths beyond [`WATCH_CAP`] are ignored.
    Set(Vec<PathBuf>),
    /// Stop the worker.
    Stop,
}

fn path_bytes(p: &Path) -> Vec<u8> {
    let mut b = p.as_os_str().as_bytes().to_vec();
    b.push(0);
    b
}

/// Handle to one watcher thread. Dropping the handle stops watching
/// asynchronously; the thread exits on `Req::Stop` or channel close.
pub struct Watcher {
    tx: Option<Sender<Req>>,
}

impl Watcher {
    #[allow(dead_code)] // compatibility wrapper; the GUI uses start_with_waker
    pub fn start(out: Sender<crate::work::Msg>) -> Self {
        Self::start_with_waker(out, None)
    }

    pub fn start_with_waker(
        out: Sender<crate::work::Msg>,
        notify: Option<crate::platform::Notify>,
    ) -> Self {
        let (tx, rx) = mpsc::channel::<Req>();
        std::thread::Builder::new()
            .name("ms-watcher".into())
            .spawn(move || run(rx, out, notify))
            .expect("spawn fs watcher");
        Watcher { tx: Some(tx) }
    }

    /// Replace the watched set (asynchronous; at most once per second from
    /// the app).
    pub fn set(&self, dirs: Vec<PathBuf>) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Req::Set(dirs));
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(Req::Stop);
        }
    }
}

struct WatchState {
    fd: i32,
    /// wd -> watched directory.
    by_wd: HashMap<i32, PathBuf>,
    /// watched directory -> wd.
    by_path: HashMap<PathBuf, i32>,
}

impl WatchState {
    fn new() -> Result<Option<Self>, String> {
        let fd = inotify::init1(inotify::IN_NONBLOCK | inotify::IN_CLOEXEC)
            .map_err(|e| format!("inotify_init1: {e}"))?;
        Ok(Some(WatchState {
            fd,
            by_wd: HashMap::new(),
            by_path: HashMap::new(),
        }))
    }

    /// Drop every kernel watch (e.g. before a full set replacement when the
    /// descriptor hit errors).
    fn clear(&mut self) {
        for wd in self.by_wd.keys().copied().collect::<Vec<_>>() {
            let _ = inotify::rm_watch(self.fd, wd);
        }
        self.by_wd.clear();
        self.by_path.clear();
    }

    fn apply_set(&mut self, dirs: &[PathBuf]) {
        // Remove watches no longer requested.
        let want: std::collections::HashSet<&PathBuf> = dirs.iter().take(WATCH_CAP).collect();
        for (p, wd) in self.by_path.clone() {
            if !want.contains(&p) {
                let _ = inotify::rm_watch(self.fd, wd);
                self.by_path.remove(&p);
                self.by_wd.remove(&wd);
            }
        }
        // Add new watches.
        for dir in dirs.iter().take(WATCH_CAP) {
            if self.by_path.contains_key(dir) {
                continue;
            }
            let bytes = path_bytes(dir);
            let wd = unsafe { inotify::add_watch(self.fd, bytes.as_ptr(), inotify::WATCH_MASK) };
            match wd {
                Ok(wd) => {
                    self.by_path.insert(dir.clone(), wd);
                    self.by_wd.insert(wd, dir.clone());
                }
                Err(_) => {
                    // Unreadable or vanished directory: skip quietly. The next
                    // set request retries, and the browser already reports the
                    // listing error to the user.
                }
            }
        }
    }

    /// Drain one non-blocking read; returns the changed parent directories.
    fn drain(&mut self) -> Vec<PathBuf> {
        let mut buf = vec![0u8; 64 * 1024];
        let mut changed: Vec<PathBuf> = Vec::new();
        loop {
            match inotify::read(self.fd, &mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    for ev in inotify::parse(&buf[..n]) {
                        if ev.mask & inotify::IN_Q_OVERFLOW != 0 {
                            // Watch queue overflowed: rescan everything rather
                            // than pretend nothing changed.
                            for p in self.by_wd.values() {
                                changed.push(p.clone());
                            }
                            continue;
                        }
                        let Some(dir) = self.by_wd.get(&ev.wd).cloned() else {
                            continue;
                        };
                        if ev.mask & inotify::IN_IGNORED != 0 {
                            // IN_IGNORED means the kernel dropped this watch;
                            // it does not itself mean the directory contents
                            // changed. Re-establish the watch in place, without
                            // scheduling a redundant rescan (which used to
                            // flash an already-sorted listing on load).
                            self.by_wd.remove(&ev.wd);
                            self.by_path.remove(&dir);
                            let bytes = path_bytes(&dir);
                            if let Ok(wd) = unsafe {
                                inotify::add_watch(self.fd, bytes.as_ptr(), inotify::WATCH_MASK)
                            } {
                                self.by_path.insert(dir.clone(), wd);
                                self.by_wd.insert(wd, dir);
                            }
                            continue;
                        }
                        if ev.mask & (inotify::IN_DELETE_SELF | inotify::IN_MOVE_SELF) != 0 {
                            // The watched directory itself changed identity.
                            self.by_wd.remove(&ev.wd);
                            self.by_path.remove(&dir);
                            changed.push(dir);
                            continue;
                        }
                        if !changed.contains(&dir) {
                            changed.push(dir);
                        }
                    }
                }
                Err(e) if e.raw() == millscale_sys::Errno::EAGAIN => break,
                Err(e) if e.raw() == millscale_sys::Errno::EINTR => continue,
                Err(_) => break,
            }
        }
        changed
    }
}

fn run(
    rx: mpsc::Receiver<Req>,
    out: Sender<crate::work::Msg>,
    notify: Option<crate::platform::Notify>,
) {
    let send = |msg: crate::work::Msg| -> bool {
        let ok = out.send(msg).is_ok();
        if ok && let Some(n) = &notify {
            n();
        }
        ok
    };
    let mut state = match WatchState::new() {
        Ok(Some(s)) => s,
        Ok(None) => return,
        Err(e) => {
            // inotify unavailable (ancient kernel): report once, keep polling
            // the control channel so the app can rely on manual refresh.
            let _ = send(crate::work::Msg::FsEvents {
                paths: Vec::new(),
                error: Some(e),
            });
            loop {
                match rx.recv_timeout(Duration::from_secs(1)) {
                    Ok(Req::Set(_)) => {}
                    Ok(Req::Stop) | Err(_) => return,
                }
            }
        }
    };
    loop {
        // Bounded wait: control requests are serviced within one poll period.
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(Req::Set(dirs)) => state.apply_set(&dirs),
            Ok(Req::Stop) | Err(RecvTimeoutError::Disconnected) => {
                state.clear();
                let _ = millscale_sys::inotify::close(state.fd);
                return;
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        let changed = state.drain();
        if !changed.is_empty() {
            // The channel is the app's own bounded poll loop; a send failure
            // means the app is gone — exit.
            if !send(crate::work::Msg::FsEvents {
                paths: changed,
                error: None,
            }) {
                state.clear();
                let _ = millscale_sys::inotify::close(state.fd);
                return;
            }
        }
    }
}

// Watch queue overflow falls back to a full rescan; unwatchable directories
// are skipped quietly and retried on the next set request.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parser_extracts_watch_descriptor_mask_and_name() {
        // One fixed part (16 bytes) + name "abc\0" (len 4).
        let mut buf = Vec::new();
        buf.extend_from_slice(&7i32.to_ne_bytes()); // wd
        buf.extend_from_slice(&inotify::IN_CREATE.to_ne_bytes()); // mask
        buf.extend_from_slice(&0u32.to_ne_bytes()); // cookie
        buf.extend_from_slice(&4u32.to_ne_bytes()); // len
        buf.extend_from_slice(b"abc\0");
        let evs = inotify::parse(&buf);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].wd, 7);
        assert_eq!(evs[0].mask, inotify::IN_CREATE);
        assert_eq!(evs[0].name, Some(&b"abc"[..]));

        // A nameless event (len 0) parses cleanly.
        let mut buf = Vec::new();
        buf.extend_from_slice(&1i32.to_ne_bytes());
        buf.extend_from_slice(&inotify::IN_IGNORED.to_ne_bytes());
        buf.extend_from_slice(&0u32.to_ne_bytes()); // cookie
        buf.extend_from_slice(&0u32.to_ne_bytes()); // len
        let evs = inotify::parse(&buf);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].name, None);
    }

    #[test]
    fn ignored_watch_is_reestablished_without_a_false_change() {
        let root = std::env::temp_dir().join(format!("ms-watch-ign-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("watched");
        std::fs::create_dir_all(&dir).unwrap();
        let fd = inotify::init1(inotify::IN_NONBLOCK | inotify::IN_CLOEXEC)
            .expect("inotify available on Linux");
        let mut st = WatchState {
            fd,
            by_wd: HashMap::new(),
            by_path: HashMap::new(),
        };
        st.apply_set(std::slice::from_ref(&dir));
        let wd = st.by_path[&dir];
        inotify::rm_watch(fd, wd).expect("remove watch");

        // A single fixed sleep plus a single drain is not a test: if the
        // IN_IGNORED event has not arrived yet the negative assertion below
        // passes vacuously and the re-establishment assertion fails spuriously.
        // Wait for the observable consequence of IN_IGNORED having been
        // processed — a fresh watch descriptor for the same path.
        let mut reported: Vec<_> = Vec::new();
        let mut reestablished = false;
        for _ in 0..200 {
            for d in st.drain() {
                if !reported.contains(&d) {
                    reported.push(d);
                }
            }
            if st.by_path.get(&dir).is_some_and(|&now| now != wd) {
                reestablished = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            reestablished,
            "IN_IGNORED was never observed for the removed watch descriptor {wd}"
        );
        assert!(
            !reported.contains(&dir),
            "IN_IGNORED alone must not schedule a redundant rescan, got {reported:?}"
        );

        std::fs::write(dir.join("after.txt"), b"x").unwrap();
        let mut live = false;
        for _ in 0..200 {
            for d in st.drain() {
                if d == dir {
                    live = true;
                    break;
                }
            }
            if live {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            live,
            "live changes must still be reported after re-establishment"
        );
        let _ = inotify::close(fd);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn watcher_reports_changed_directories_and_applies_the_requested_set() {
        let root = std::env::temp_dir().join(format!("ms-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("watched");
        std::fs::create_dir_all(&dir).unwrap();
        let other = root.join("other");
        std::fs::create_dir_all(&other).unwrap();

        let fd = inotify::init1(inotify::IN_NONBLOCK | inotify::IN_CLOEXEC)
            .expect("inotify available on Linux");
        let mut st = WatchState {
            fd,
            by_wd: HashMap::new(),
            by_path: HashMap::new(),
        };
        let set = vec![dir.clone(), other.clone(), root.join("missing")];
        st.apply_set(&set);
        assert_eq!(st.by_path.len(), 2, "missing dir is skipped quietly");
        assert!(st.by_path.contains_key(&dir));
        assert!(st.by_path.contains_key(&other));

        std::fs::write(dir.join("f.txt"), b"x").unwrap();
        let changed = st.drain();
        assert!(changed.contains(&dir), "write in watched dir reported");
        assert!(!changed.contains(&other), "empty dir not reported");

        // Replacing the set removes the dropped watch.
        st.apply_set(std::slice::from_ref(&other));
        assert!(!st.by_path.contains_key(&dir));
        st.clear();
        assert!(st.by_path.is_empty());
        let _ = inotify::close(fd);
        let _ = std::fs::remove_dir_all(&root);
    }
}
