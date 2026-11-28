//! Window placement state that is independent of the X11 backend.
//!
//! The record stores only observed state (geometry, EWMH state, monitor name).
//! The user's placement preference lives in `config`. Keeping the geometry
//! validator pure makes monitor removal, negative coordinates and seam layouts
//! testable without a display server. Wayland can reuse the record while the
//! compositor remains free to ignore position.

use std::path::{Path, PathBuf};

use crate::config::{WindowPlacement, atomic_write, config_dir};
use crate::geom::Rect;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum WindowState {
    #[default]
    Normal,
    Maximized,
    Fullscreen,
}

impl WindowState {
    pub fn key(self) -> &'static str {
        match self {
            WindowState::Normal => "normal",
            WindowState::Maximized => "maximized",
            WindowState::Fullscreen => "fullscreen",
        }
    }
    pub fn from_key(v: &str) -> Option<Self> {
        match v {
            "normal" => Some(WindowState::Normal),
            "maximized" => Some(WindowState::Maximized),
            "fullscreen" => Some(WindowState::Fullscreen),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub primary: bool,
}

impl Monitor {
    pub fn rect(&self) -> Rect {
        Rect::new(self.x, self.y, self.w, self.h)
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowStart {
    pub x: i32,
    pub y: i32,
    pub w: u16,
    pub h: u16,
    pub state: WindowState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowRecord {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub state: WindowState,
    /// Normal geometry before maximising/fullscreen.
    pub normal: Option<Rect>,
    pub monitor: Option<String>,
}

impl WindowRecord {
    pub fn new(
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        state: WindowState,
        normal: Option<Rect>,
        monitor: Option<String>,
    ) -> Self {
        Self {
            x,
            y,
            w,
            h,
            state,
            normal,
            monitor,
        }
    }

    pub fn load() -> Option<Self> {
        let text = std::fs::read_to_string(window_path()).ok()?;
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Option<Self> {
        let mut rec = WindowRecord {
            x: 48,
            y: 48,
            w: 1600,
            h: 1000,
            state: WindowState::Normal,
            normal: None,
            monitor: None,
        };
        let mut saw_version = false;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once(' ') else {
                continue;
            };
            match k {
                "version" => {
                    let Ok(ver) = v.trim().parse::<u32>() else {
                        continue;
                    };
                    if ver > 1 {
                        return None;
                    }
                    saw_version = true;
                }
                "x" => {
                    if let Ok(n) = v.trim().parse() {
                        rec.x = n;
                    }
                }
                "y" => {
                    if let Ok(n) = v.trim().parse() {
                        rec.y = n;
                    }
                }
                "w" => {
                    if let Ok(n) = v.trim().parse() {
                        rec.w = n;
                    }
                }
                "h" => {
                    if let Ok(n) = v.trim().parse() {
                        rec.h = n;
                    }
                }
                "state" => {
                    if let Some(s) = WindowState::from_key(v.trim()) {
                        rec.state = s;
                    }
                }
                "normal" => {
                    let mut it = v.split_whitespace();
                    let parsed = (|| {
                        Some(Rect::new(
                            it.next()?.parse().ok()?,
                            it.next()?.parse().ok()?,
                            it.next()?.parse().ok()?,
                            it.next()?.parse().ok()?,
                        ))
                    })();
                    if let Some(r) = parsed {
                        rec.normal = Some(r);
                    }
                }
                "monitor" => {
                    let name = v.trim();
                    if !name.is_empty() {
                        rec.monitor = Some(name.to_string());
                    }
                }
                _ => {}
            }
        }
        if !saw_version && rec.normal.is_none() && rec.monitor.is_none() {
            return None;
        }
        rec.w = rec.w.max(320);
        rec.h = rec.h.max(240);
        Some(rec)
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_to(&window_path())
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        let mut s = String::new();
        s.push_str("version 1\n");
        s.push_str(&format!("x {}\n", self.x));
        s.push_str(&format!("y {}\n", self.y));
        s.push_str(&format!("w {}\n", self.w));
        s.push_str(&format!("h {}\n", self.h));
        s.push_str(&format!("state {}\n", self.state.key()));
        if let Some(n) = self.normal {
            s.push_str(&format!(
                "normal {} {} {} {}\n",
                n.x,
                n.y,
                n.w.max(1),
                n.h.max(1)
            ));
        }
        if let Some(m) = &self.monitor {
            s.push_str(&format!("monitor {m}\n"));
        }
        atomic_write(path, s.as_bytes())
    }
}

pub fn window_path() -> PathBuf {
    config_dir().join("window")
}

/// Choose a restore rectangle. `fallback` is the CLI/default window size.
/// The result always has a usable titlebar area on an available monitor.
pub fn compute_start(
    placement: WindowPlacement,
    record: Option<&WindowRecord>,
    monitors: &[Monitor],
    fallback: (u16, u16),
) -> WindowStart {
    let synthetic;
    let monitors = if monitors.is_empty() {
        synthetic = vec![Monitor {
            name: String::new(),
            x: 0,
            y: 0,
            w: fallback.0.max(900) as i32,
            h: fallback.1.max(600) as i32,
            primary: true,
        }];
        synthetic.as_slice()
    } else {
        monitors
    };
    let primary = monitors.iter().find(|m| m.primary).unwrap_or(&monitors[0]);
    let state = record.map(|r| r.state).unwrap_or(WindowState::Normal);
    let saved_normal = record
        .and_then(|r| r.normal)
        .or_else(|| record.map(|r| Rect::new(r.x, r.y, r.w, r.h)));
    let mut normal = saved_normal.unwrap_or_else(|| {
        let w = (fallback.0 as i32).min(primary.w);
        let h = (fallback.1 as i32).min(primary.h);
        Rect::new(
            primary.x + (primary.w - w) / 2,
            primary.y + (primary.h - h) / 2,
            w,
            h,
        )
    });
    normal.w = normal.w.clamp(900.min(primary.w), primary.w);
    normal.h = normal.h.clamp(600.min(primary.h), primary.h);

    if placement == WindowPlacement::Manager {
        // Size is still useful; the compositor decides position and may ignore
        // the state request.
        let w = normal.w.min(primary.w) as u16;
        let h = normal.h.min(primary.h) as u16;
        return WindowStart {
            x: primary.x + (primary.w - w as i32) / 2,
            y: primary.y + (primary.h - h as i32) / 2,
            w,
            h,
            state,
        };
    }

    let target = if placement == WindowPlacement::Primary {
        primary
    } else if let Some(name) = record.and_then(|r| r.monitor.as_ref()) {
        monitors.iter().find(|m| &m.name == name).unwrap_or(primary)
    } else {
        let cx = normal.x + normal.w / 2;
        let cy = normal.y + normal.h / 2;
        monitors
            .iter()
            .find(|m| m.contains(cx, cy))
            .unwrap_or(primary)
    };

    // Clamp the size to the selected monitor, then keep at least a draggable
    // titlebar area visible. A completely off-screen saved rectangle is
    // re-centred instead of being restored at stale coordinates.
    normal.w = normal.w.clamp(900.min(target.w), target.w);
    normal.h = normal.h.clamp(600.min(target.h), target.h);
    let visible = monitors.iter().any(|m| {
        let i = intersect(normal, m.rect());
        i.w >= 120 && i.h >= 40
    });
    if !visible {
        normal.x = target.x + (target.w - normal.w) / 2;
        normal.y = target.y + (target.h - normal.h) / 2;
    } else if placement != WindowPlacement::Manager {
        // Keep the window inside the chosen monitor when it is fully
        // identifiable, otherwise leave a deliberately spanning window alone.
        if monitors
            .iter()
            .any(|m| m.contains(normal.x + normal.w / 2, normal.y + 10))
        {
            normal.x = normal
                .x
                .clamp(target.x, (target.x + target.w - normal.w).max(target.x));
            normal.y = normal
                .y
                .clamp(target.y, (target.y + target.h - normal.h).max(target.y));
        }
    }
    WindowStart {
        x: normal.x,
        y: normal.y,
        w: normal.w as u16,
        h: normal.h as u16,
        state,
    }
}

fn intersect(a: Rect, b: Rect) -> Rect {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let right = (a.x + a.w).min(b.x + b.w);
    let bottom = (a.y + a.h).min(b.y + b.h);
    Rect::new(x, y, (right - x).max(0), (bottom - y).max(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(name: &str, x: i32, y: i32, w: i32, h: i32, primary: bool) -> Monitor {
        Monitor {
            name: name.into(),
            x,
            y,
            w,
            h,
            primary,
        }
    }

    fn record(x: i32, y: i32, w: i32, h: i32, monitor: &str) -> WindowRecord {
        WindowRecord::new(
            x,
            y,
            w,
            h,
            WindowState::Normal,
            Some(Rect::new(x, y, w, h)),
            Some(monitor.into()),
        )
    }

    #[test]
    fn restore_keeps_a_visible_window_on_its_monitor() {
        let mons = [
            mon("eDP-1", 0, 0, 1920, 1080, true),
            mon("HDMI-1", 1920, 0, 2560, 1440, false),
        ];
        let rec = record(2200, 100, 1400, 900, "HDMI-1");
        let s = compute_start(WindowPlacement::Restore, Some(&rec), &mons, (1600, 1000));
        assert_eq!((s.x, s.y, s.w, s.h), (2200, 100, 1400, 900));
    }

    #[test]
    fn disconnected_monitor_recentres_on_primary() {
        let mons = [mon("eDP-1", 0, 0, 1920, 1080, true)];
        let rec = record(3000, 200, 1400, 900, "HDMI-1");
        let s = compute_start(WindowPlacement::Restore, Some(&rec), &mons, (1600, 1000));
        assert_eq!((s.x, s.y), (260, 90));
        assert_eq!((s.w, s.h), (1400, 900));
    }

    #[test]
    fn negative_coordinates_are_valid_when_they_are_on_a_monitor() {
        let mons = [
            mon("left", -1920, 0, 1920, 1080, true),
            mon("right", 0, 0, 1920, 1080, false),
        ];
        let rec = record(-1800, 50, 1200, 800, "left");
        let s = compute_start(WindowPlacement::Restore, Some(&rec), &mons, (1600, 1000));
        assert_eq!((s.x, s.y), (-1800, 50));
    }

    #[test]
    fn saved_size_larger_than_display_is_clamped() {
        let mons = [mon("small", 0, 0, 1366, 768, true)];
        let rec = record(0, 0, 3000, 2000, "small");
        let s = compute_start(WindowPlacement::Restore, Some(&rec), &mons, (1600, 1000));
        assert!(s.w as i32 <= 1366);
        assert!(s.h as i32 <= 768);
        assert!(s.x >= 0 && s.y >= 0);
    }

    #[test]
    fn seam_and_offscreen_records_are_made_visible() {
        let mons = [
            mon("a", 0, 0, 1000, 800, true),
            mon("b", 1000, 0, 1000, 800, false),
        ];
        let rec = record(5000, -500, 900, 600, "gone");
        let s = compute_start(WindowPlacement::Restore, Some(&rec), &mons, (1600, 1000));
        assert!(mons.iter().any(|m| {
            let i = intersect(Rect::new(s.x, s.y, s.w as i32, s.h as i32), m.rect());
            i.w >= 120 && i.h >= 40
        }));
    }

    #[test]
    fn primary_policy_ignores_saved_position() {
        let mons = [
            mon("a", 0, 0, 1920, 1080, false),
            mon("b", 1920, 0, 1920, 1080, true),
        ];
        let rec = record(0, 0, 1200, 800, "a");
        let s = compute_start(WindowPlacement::Primary, Some(&rec), &mons, (1600, 1000));
        assert!(s.x >= 1920);
    }

    #[test]
    fn maximized_state_and_normal_geometry_round_trip() {
        let rec = WindowRecord::new(
            100,
            80,
            1600,
            1000,
            WindowState::Maximized,
            Some(Rect::new(100, 80, 1600, 1000)),
            Some("eDP-1".into()),
        );
        let text = {
            let dir = std::env::temp_dir().join(format!("ms-window-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let p = dir.join("window");
            rec.save_to(&p).unwrap();
            std::fs::read_to_string(&p).unwrap()
        };
        let got = WindowRecord::parse(&text).unwrap();
        assert_eq!(got.state, WindowState::Maximized);
        assert_eq!(got.normal, Some(Rect::new(100, 80, 1600, 1000)));
    }

    #[test]
    fn corrupt_and_newer_records_do_not_crash() {
        assert!(WindowRecord::parse("version 9\nx 10\n").is_none());
        let rec = WindowRecord::parse("version 1\nx nope\ny 4\n").unwrap();
        assert!(rec.w >= 320);
        let s = compute_start(WindowPlacement::Restore, Some(&rec), &[], (1600, 1000));
        assert!(s.w >= 900);
    }
}
