//! MillScale graphical PoC.
//!
//! Some accessors and fields exist for the specified surface (telemetry, future
//! modes) and are not read yet; dead-code warnings are suppressed crate-wide for
//! this PoC rather than papering over them item by item.
#![allow(dead_code)]
//!
//! Read-only dual-pane browser. Two panes, virtualised detailed and thumbnail
//! listings, bounded background work, live telemetry. No file operations beyond
//! opening directories and reading file headers.

mod gfx;
mod model;
mod telemetry;
mod work;
mod x11;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::time::Instant;

use gfx::*;
use millscale_content::Request as ContentRequest;
use millscale_content::{DiskCache, Engine, Limits, Outcome, Quality};
use model::*;
use telemetry::Telemetry;
use work::*;
use x11::*;

const TOP_H: i32 = 28;
const BOT_H: i32 = 26;
const HDR_H: i32 = 24;
const COLHDR_H: i32 = 18;
const GAP: i32 = 2;

const FS_ROW: f32 = 12.5;
const FS_SMALL: f32 = 11.0;
const FS_TITLE: f32 = 13.5;

#[derive(Clone, Copy, Debug)]
struct Rect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

struct Args {
    left: PathBuf,
    right: PathBuf,
    w: u16,
    h: u16,
    dump: Option<String>,
    exit_after: Option<f64>,
    scroll_bench: Option<f64>,
    rescan_every: Option<u64>,
    cache_dir: Option<PathBuf>,
    cache_mb: usize,
    no_cache: bool,
    clear_cache: bool,
    content_workers: usize,
    content_queue: usize,
    content_mem_mb: usize,
    thumb_cache_mb: usize,
    thumb_workers: usize,
    meta_workers: usize,
    mode: Mode,
    right_mode: Option<Mode>,
    sort: SortKey,
}

fn parse_args() -> Args {
    let mut a = Args {
        left: std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")),
        right: std::env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("/")),
        w: 2400,
        h: 1400,
        dump: None,
        exit_after: None,
        scroll_bench: None,
        rescan_every: None,
        cache_dir: None,
        cache_mb: 256,
        no_cache: false,
        clear_cache: false,
        content_workers: 3,
        content_queue: 256,
        content_mem_mb: 320,
        thumb_cache_mb: 256,
        thumb_workers: 3,
        meta_workers: 4,
        mode: Mode::Detailed,
        right_mode: None,
        sort: SortKey::Name,
    };
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        match k.as_str() {
            "--left" => a.left = PathBuf::from(it.next().unwrap_or_default()),
            "--right" => a.right = PathBuf::from(it.next().unwrap_or_default()),
            "--w" => a.w = it.next().and_then(|v| v.parse().ok()).unwrap_or(a.w),
            "--h" => a.h = it.next().and_then(|v| v.parse().ok()).unwrap_or(a.h),
            "--dump" => a.dump = it.next(),
            "--exit-after" => a.exit_after = it.next().and_then(|v| v.parse().ok()),
            "--scroll-bench" => a.scroll_bench = it.next().and_then(|v| v.parse().ok()),
            "--rescan-every" => a.rescan_every = it.next().and_then(|v| v.parse().ok()),
            "--cache-dir" => a.cache_dir = it.next().map(PathBuf::from),
            "--cache-mb" => {
                a.cache_mb = it.next().and_then(|v| v.parse().ok()).unwrap_or(a.cache_mb)
            }
            "--no-cache" => a.no_cache = true,
            "--clear-cache" => a.clear_cache = true,
            "--content-workers" => {
                a.content_workers = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(a.content_workers)
            }
            "--content-queue" => {
                a.content_queue = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(a.content_queue)
            }
            "--content-mem-mb" => {
                a.content_mem_mb = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(a.content_mem_mb)
            }
            "--thumb-cache-mb" => {
                a.thumb_cache_mb = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(a.thumb_cache_mb)
            }
            "--thumb-workers" => {
                a.thumb_workers = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(a.thumb_workers)
            }
            "--meta-workers" => {
                a.meta_workers = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(a.meta_workers)
            }
            "--mode" => {
                a.mode = match it.next().as_deref() {
                    Some("thumbs") => Mode::Thumbs,
                    Some("preview") => Mode::Preview,
                    _ => Mode::Detailed,
                }
            }
            "--right-mode" => {
                a.right_mode = Some(match it.next().as_deref() {
                    Some("thumbs") => Mode::Thumbs,
                    Some("preview") => Mode::Preview,
                    _ => Mode::Detailed,
                })
            }
            "--sort" => {
                a.sort = match it.next().as_deref() {
                    Some("size") => SortKey::Size,
                    Some("date") | Some("mtime") => SortKey::Mtime,
                    _ => SortKey::Name,
                }
            }
            "-h" | "--help" => {
                println!(
                    "millscale-gui — read-only dual-pane performance PoC

  --left DIR --right DIR     initial directories
  --w N --h N                window size (default 2400x1400)
  --mode detailed|thumbs|preview   left pane mode
  --right-mode ...                right pane mode (default: same as --mode)
  --sort name|size|date      initial sort
  --thumb-workers N          decode workers (default 3)
  --meta-workers N           statx workers (default 4)
  --thumb-cache-mb N         thumbnail cache budget (default 256)
  --scroll-bench SECS        auto-scroll the left pane, then exit
  --rescan-every MS          re-scan the left pane periodically (repeatability)
  --cache-dir DIR            thumbnail cache (default $XDG_CACHE_HOME/millscale/thumbs)
  --cache-mb N               cache budget in MiB (default 256)
  --no-cache                 disable the persistent cache
  --clear-cache              wipe the cache at startup
  --content-workers N        decode workers (default 3)
  --content-queue N          max queued content requests (default 256)
  --content-mem-mb N         decoder memory budget (default 320)
  --exit-after SECS          exit automatically (for scripted runs)
  --dump FILE                write telemetry JSON on exit

keys: Tab pane  Up/Down/Home/End/PgUp/PgDn  Enter descend  Backspace up
      s cycle sort  S reverse  t detailed/thumbnails  r rescan  F1 metrics  q quit"
                );
                std::process::exit(0);
            }
            _ => {}
        }
    }
    a
}

// ---------------------------------------------------------------- pen

#[inline]
fn content_id(pane: usize, entry: u64, preview: bool) -> u64 {
    ((pane as u64 & 0xff) << 40)
        | (entry & ((1u64 << 40) - 1))
        | if preview { 1u64 << 60 } else { 0 }
}

struct Pen<'a> {
    cv: &'a mut Canvas,
    f: &'a mut Fonts,
    ox: i32,
    oy: i32,
}

impl<'a> Pen<'a> {
    #[inline]
    fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: Px) {
        self.cv.fill_rect(x - self.ox, y - self.oy, w, h, c);
    }
    #[inline]
    fn blend(&mut self, x: i32, y: i32, w: i32, h: i32, c: Px, a: u8) {
        self.cv.blend_rect(x - self.ox, y - self.oy, w, h, c, a);
    }
    #[inline]
    fn text(&mut self, size: f32, bold: bool, x: i32, base: i32, s: &str, c: Px) -> i32 {
        self.f
            .draw(self.cv, size, bold, x - self.ox, base - self.oy, s, c)
    }
    #[inline]
    fn text_fit(
        &mut self,
        size: f32,
        bold: bool,
        x: i32,
        base: i32,
        s: &str,
        maxw: i32,
        c: Px,
    ) -> i32 {
        self.f
            .draw_fit(self.cv, size, bold, x - self.ox, base - self.oy, s, maxw, c)
    }
    #[inline]
    fn width(&mut self, size: f32, bold: bool, s: &str) -> i32 {
        if bold {
            self.f.width_bold(size, s) as i32
        } else {
            self.f.width(size, s) as i32
        }
    }
    #[inline]
    fn blit(&mut self, x: i32, y: i32, px: &[Px], w: u32, h: u32) {
        self.cv.blit(x - self.ox, y - self.oy, px, w, h);
    }
}

// ---------------------------------------------------------------- app

struct App {
    x: X11,
    fonts: Option<Fonts>,
    canvas: Canvas,

    panes: [Pane; 2],
    active: usize,

    work: Work,
    rx: Receiver<Msg>,
    gens: std::sync::Arc<Vec<std::sync::atomic::AtomicU64>>,

    tel: Telemetry,
    tel_tick: Instant,
    args: Args,

    dirty: Vec<Rect>,
    dirty_all: bool,
    running: bool,
    show_metrics: bool,

    meta_inflight: [usize; 2],
    content: Engine,
    content_rx: Receiver<millscale_content::Msg>,
    cache: Option<std::sync::Arc<DiskCache>>,
    nav_t0: Option<Instant>,
    first_thumb_ms: Option<f64>,
    viewport_done_ms: Option<f64>,
    pending_cells: [usize; 2],
    sel_changed: [Instant; 2],
    last_preview: [u64; 2],
    content_snap: millscale_content::StatsSnapshot,
    cache_snap: millscale_content::CacheStats,
    last_failure: Option<(String, Instant)>,
    reasons: Vec<String>,
    thumb_tick: Instant,
    last_present: Instant,
    last_click: Option<(Instant, i32, i32, usize)>,

    first_paint_pending: [Option<Instant>; 2],
    startup: Instant,
    startup_painted: bool,

    bench_start: Option<Instant>,
    scroll_start: Option<Instant>,
    scroll_tick: Instant,
    scroll_dir: bool,
    last_rescan: Instant,
}

impl App {
    fn new(args: Args) -> Result<Self, Box<dyn std::error::Error>> {
        let x = X11::open(args.w, args.h, "MillScale — performance PoC")?;
        let fonts = Fonts::load();

        // Directory scan and metadata stay on their own pools; all content work
        // goes through the content engine.
        let (work, rx) = Work::spawn(2, args.meta_workers, 0, 0, 0);

        let cache = if args.no_cache {
            None
        } else {
            let dir = args
                .cache_dir
                .clone()
                .unwrap_or_else(millscale_content::default_cache_dir);
            let c = std::sync::Arc::new(DiskCache::open(dir, args.cache_mb << 20));
            if args.clear_cache {
                c.clear();
            }
            Some(c)
        };
        let (content, content_rx) = Engine::new(
            Limits {
                workers: args.content_workers.max(1),
                queue_max: args.content_queue.max(8),
                mem_max: (args.content_mem_mb as u64) << 20,
                ..Default::default()
            },
            cache.clone(),
        );
        let gens = work.gens.clone();

        let mut app = App {
            x,
            fonts: Some(fonts),
            canvas: Canvas::new(),
            panes: [Pane::new(args.left.clone()), Pane::new(args.right.clone())],
            active: 0,
            work,
            rx,
            content,
            content_rx,
            cache,
            gens,
            tel: Telemetry::new(),
            tel_tick: Instant::now(),
            dirty: Vec::new(),
            dirty_all: true,
            running: true,
            show_metrics: false,
            meta_inflight: [0, 0],
            nav_t0: None,
            first_thumb_ms: None,
            viewport_done_ms: None,
            pending_cells: [0, 0],
            sel_changed: [Instant::now(); 2],
            last_preview: [0; 2],
            content_snap: millscale_content::StatsSnapshot::default(),
            cache_snap: millscale_content::CacheStats::default(),
            last_failure: None,
            reasons: vec![String::new()],
            thumb_tick: Instant::now(),
            last_present: Instant::now(),
            last_click: None,
            first_paint_pending: [None, None],
            startup: Instant::now(),
            startup_painted: false,
            bench_start: None,
            scroll_start: args.scroll_bench.map(|_| Instant::now()),
            scroll_tick: Instant::now(),
            scroll_dir: true,
            last_rescan: Instant::now(),
            args,
        };

        let l = app.args.left.clone();
        let r = app.args.right.clone();
        for i in 0..2 {
            app.panes[i].mode = if i == 1 {
                app.args.right_mode.unwrap_or(app.args.mode)
            } else {
                app.args.mode
            };
            app.panes[i].sort = app.args.sort;
        }
        app.navigate(0, l);
        app.navigate(1, r);
        Ok(app)
    }

    // ------------------------------------------------------------ layout

    fn pane_rect(&self, i: usize) -> Rect {
        let w = (self.x.w as i32 - GAP * 3) / 2;
        Rect {
            x: GAP + i as i32 * (w + GAP),
            y: TOP_H,
            w,
            h: self.x.h as i32 - TOP_H - BOT_H,
        }
    }

    fn header_rect(&self, i: usize) -> Rect {
        let p = self.pane_rect(i);
        Rect {
            x: p.x,
            y: p.y,
            w: p.w,
            h: HDR_H,
        }
    }

    fn list_rect(&self, i: usize) -> Rect {
        let p = self.pane_rect(i);
        let extra = if self.panes[i].mode == Mode::Detailed {
            COLHDR_H
        } else {
            0
        };
        Rect {
            x: p.x,
            y: p.y + HDR_H + extra,
            w: p.w,
            h: p.h - HDR_H - extra,
        }
    }

    fn top_rect(&self) -> Rect {
        Rect {
            x: 0,
            y: 0,
            w: self.x.w as i32,
            h: TOP_H,
        }
    }

    fn bot_rect(&self) -> Rect {
        Rect {
            x: 0,
            y: self.x.h as i32 - BOT_H,
            w: self.x.w as i32,
            h: BOT_H,
        }
    }

    fn row_h(&self, i: usize) -> i32 {
        row_h_for(self.panes[i].mode)
    }

    fn cols(&self, i: usize) -> i32 {
        cols_for(self.panes[i].mode, self.list_rect(i).w)
    }

    fn total_rows(&self, i: usize) -> i32 {
        let n = self.panes[i].len() as i32;
        let c = self.cols(i);
        (n + c - 1) / c
    }

    fn max_scroll(&self, i: usize) -> i64 {
        let content = self.total_rows(i) as i64 * self.row_h(i) as i64;
        (content - self.list_rect(i).h as i64).max(0)
    }

    fn vis_rows(&self, i: usize) -> i32 {
        (self.list_rect(i).h / self.row_h(i)).max(1)
    }

    fn scroll_by(&mut self, i: usize, d: i64) {
        let old = self.panes[i].scroll;
        let new = (old + d).clamp(0, self.max_scroll(i));
        let delta = (new - old) as i32;
        if delta == 0 {
            return;
        }
        // Abandon obsolete work when the viewport moves more than a row at a
        // time: the cells we were fetching are no longer on screen.
        if delta.abs() >= self.row_h(i) * 2 {
            self.bump_work_gen(i);
        }
        self.panes[i].scroll = new;
        let lr = self.list_rect(i);
        let shift = delta.abs().min(lr.h);
        if shift < lr.h {
            if delta > 0 {
                self.x
                    .copy_area(lr.y + delta, lr.y, lr.x, lr.w as u32, (lr.h - delta) as u32);
                self.dirty.push(Rect {
                    x: lr.x,
                    y: lr.y + lr.h - delta,
                    w: lr.w,
                    h: delta,
                });
            } else {
                self.x
                    .copy_area(lr.y, lr.y - delta, lr.x, lr.w as u32, (lr.h + delta) as u32);
                self.dirty.push(Rect {
                    x: lr.x,
                    y: lr.y,
                    w: lr.w,
                    h: -delta,
                });
            }
        } else {
            self.dirty.push(lr);
        }
    }

    fn bump_work_gen(&mut self, i: usize) {
        self.work.bump_gen(i);
        for s in self.panes[i].thumbs.iter_mut() {
            if *s == ThumbState::Queued {
                *s = ThumbState::None;
            }
        }
    }

    fn ensure_visible(&mut self, i: usize) {
        let sel = self.panes[i].sel as i32;
        if sel < 0 {
            return;
        }
        let row_h = self.row_h(i);
        let cols = self.cols(i);
        let item_row = sel / cols;
        let lh = self.list_rect(i).h;
        let top = (item_row * row_h) as i64;
        let bottom = top + row_h as i64;
        let cur = self.panes[i].scroll;
        let mut target = cur;
        if top < cur {
            target = top;
        } else if bottom > cur + lh as i64 {
            target = bottom - lh as i64;
        }
        if target != cur {
            let d = target - cur;
            self.scroll_by(i, d);
        }
    }

    // ------------------------------------------------------------ actions

    fn invalidate_all(&mut self) {
        self.dirty_all = true;
        self.dirty.clear();
    }

    fn navigate(&mut self, i: usize, path: PathBuf) {
        let generation = self.work.bump_gen(i);
        let p = &mut self.panes[i];
        p.cwd = path.clone();
        p.generation = generation;
        p.scanning = true;
        p.scroll = 0;
        p.sel = 0;
        p.err = None;
        p.thumbs.iter_mut().for_each(|s| *s = ThumbState::None);
        p.retry_at.iter_mut().for_each(|s| *s = None);
        p.attempts.iter_mut().for_each(|a| *a = 0);
        // Start a new content epoch: everything in flight for the old directory is
        // abandoned by the workers before they touch the filesystem.
        self.content.bump_generation();
        self.nav_t0 = Some(Instant::now());
        // The first preview should not wait out the selection debounce.
        self.sel_changed[i] = Instant::now() - std::time::Duration::from_millis(300);
        self.first_thumb_ms = None;
        self.viewport_done_ms = None;
        self.pending_cells = [0, 0];
        self.last_preview = [0, 0];
        p.preview_img = None;
        p.preview_entry = None;
        // thumb_img is resized by install(); clearing it here would leave the
        // array shorter than `order` while the old listing is still displayed.
        self.first_paint_pending[i] = Some(Instant::now());
        self.work.scan(i, generation, path);
        self.invalidate_all();
    }

    fn rescan(&mut self, i: usize) {
        let p = self.panes[i].cwd.clone();
        self.navigate(i, p);
    }

    fn activate(&mut self, i: usize) {
        let item = self.panes[i].sel;
        if item >= self.panes[i].len() {
            return;
        }
        if !self.panes[i].is_dir(item) {
            return;
        }
        let name = self.panes[i].name(item).to_string();
        let mut p = self.panes[i].cwd.clone();
        p.push(name);
        // Canonicalise only the directory we are entering, never per entry.
        if let Ok(c) = p.canonicalize() {
            self.navigate(i, c);
        }
    }

    fn up(&mut self, i: usize) {
        let mut p = self.panes[i].cwd.clone();
        if !p.pop() {
            return;
        }
        if let Ok(c) = p.canonicalize() {
            self.navigate(i, c);
        }
    }

    fn move_sel(&mut self, i: usize, delta: i32) {
        let n = self.panes[i].len() as i32;
        if n == 0 {
            return;
        }
        let old = self.panes[i].sel as i32;
        let new = (old + delta).clamp(0, n - 1);
        if new != old {
            self.panes[i].sel = new as usize;
            self.sel_changed[i] = Instant::now();
            self.ensure_visible(i);
            self.dirty_rows(i, old);
            self.dirty_rows(i, new);
        }
    }

    fn set_sel(&mut self, i: usize, item: usize) {
        let n = self.panes[i].len();
        if n == 0 {
            return;
        }
        let item = item.min(n - 1);
        let old = self.panes[i].sel;
        if old == item {
            return;
        }
        self.panes[i].sel = item;
        self.sel_changed[i] = Instant::now();
        self.ensure_visible(i);
        self.dirty_rows(i, old as i32);
        self.dirty_rows(i, item as i32);
    }

    fn dirty_rows(&mut self, i: usize, item: i32) {
        if item < 0 {
            return;
        }
        let lr = self.list_rect(i);
        let row_h = self.row_h(i);
        let cols = self.cols(i);
        let row = item / cols;
        let y = lr.y + row * row_h - self.panes[i].scroll as i32;
        if y + row_h < lr.y || y >= lr.y + lr.h {
            return;
        }
        self.dirty.push(Rect {
            x: lr.x,
            y: y.max(lr.y),
            w: lr.w,
            h: (row_h - (lr.y - y).max(0)).min(lr.y + lr.h - y.max(lr.y)),
        });
    }

    fn toggle_mode(&mut self, i: usize) {
        self.panes[i].mode = self.panes[i].mode.cycle();
        self.panes[i].scroll = 0;
        self.bump_work_gen(i);
        self.ensure_visible(i);
        self.invalidate_all();
    }

    fn cycle_sort(&mut self, i: usize, reverse: bool) {
        if reverse {
            self.panes[i].desc = !self.panes[i].desc;
        } else {
            self.panes[i].sort = self.panes[i].sort.next();
        }
        self.panes[i].resort();
        self.panes[i].sel = 0;
        self.panes[i].scroll = 0;
        self.panes[i].full_meta = false;
        self.bump_work_gen(i);
        self.invalidate_all();
    }

    // ------------------------------------------------------------ events

    fn handle_event(&mut self, ev: x11rb::protocol::Event) {
        use x11rb::protocol::Event;
        use x11rb::protocol::xproto::*;
        match ev {
            Event::Expose(_) => self.invalidate_all(),
            Event::ConfigureNotify(c) => {
                if c.width as u16 != self.x.w || c.height as u16 != self.x.h {
                    self.x.w = c.width as u16;
                    self.x.h = c.height as u16;
                    self.invalidate_all();
                }
            }
            Event::ClientMessage(c) => {
                if c.type_ == self.x.atoms.wm_protocols
                    && c.data.as_data32()[0] == self.x.atoms.wm_delete
                {
                    self.running = false;
                }
            }
            Event::KeyPress(k) => {
                let shift = k.state.contains(KeyButMask::SHIFT);
                let ctrl = k.state.contains(KeyButMask::CONTROL);
                if let Some(sym) = self.x.keys.lookup(k.detail, shift) {
                    self.key(sym, shift, ctrl);
                }
            }
            Event::ButtonPress(b) => {
                let (x, y) = (b.event_x as i32, b.event_y as i32);
                match b.detail {
                    4 => {
                        let i = self.pane_at(x);
                        self.scroll_by(i, -(self.row_h(i) as i64) * 2);
                    }
                    5 => {
                        let i = self.pane_at(x);
                        self.scroll_by(i, self.row_h(i) as i64 * 2);
                    }
                    1 => self.click(x, y),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn pane_at(&self, x: i32) -> usize {
        let p0 = self.pane_rect(0);
        if x < p0.x + p0.w + GAP / 2 { 0 } else { 1 }
    }

    fn click(&mut self, x: i32, y: i32) {
        let i = self.pane_at(x);
        self.active = i;
        let lr = self.list_rect(i);
        if y < lr.y || y >= lr.y + lr.h {
            self.invalidate_all();
            return;
        }
        let row_h = self.row_h(i);
        let cols = self.cols(i);
        let row = (y - lr.y + self.panes[i].scroll as i32) / row_h;
        let col = ((x - lr.x) / (lr.w / cols.max(1)).max(1)).clamp(0, cols - 1);
        let item = (row * cols + col) as usize;
        if item >= self.panes[i].len() {
            return;
        }
        let dbl = matches!(self.last_click, Some((t, lx, ly, li))
            if li == i && lx == x && ly == y && t.elapsed().as_millis() < 400);
        self.last_click = Some((Instant::now(), x, y, i));
        self.set_sel(i, item);
        if dbl {
            self.activate(i);
        }
        self.invalidate_all();
    }

    fn key(&mut self, sym: u32, shift: bool, ctrl: bool) {
        let i = self.active;
        let _ = ctrl;
        match sym {
            0xff09 => {
                self.active ^= 1;
                self.invalidate_all();
            }
            KEY_UP => self.move_sel(i, -1),
            KEY_DOWN => self.move_sel(i, 1),
            KEY_LEFT => self.move_sel(i, -1),
            KEY_RIGHT => self.move_sel(i, 1),
            KEY_PRIOR => self.move_sel(i, -(self.vis_rows(i) - 1)),
            KEY_NEXT => self.move_sel(i, self.vis_rows(i) - 1),
            KEY_HOME => self.move_sel(i, -(self.panes[i].len() as i32)),
            KEY_END => self.move_sel(i, self.panes[i].len() as i32),
            KEY_RETURN => self.activate(i),
            KEY_BACKSPACE => self.up(i),
            KEY_F1 => {
                self.show_metrics = !self.show_metrics;
                self.invalidate_all();
            }
            KEY_ESCAPE => self.running = false,
            _ => {
                // printable keysyms
                let ch = sym as u8;
                match (sym, shift) {
                    (0x74, _) => self.toggle_mode(i),           // t
                    (0x73, false) => self.cycle_sort(i, false), // s
                    (0x53, true) => self.cycle_sort(i, true),   // S
                    (0x72, _) => self.rescan(i),                // r
                    (0x71, _) => self.running = false,          // q
                    (0x67, false) => self.move_sel(i, -(self.panes[i].len() as i32)), // g
                    (0x47, true) => self.move_sel(i, self.panes[i].len() as i32), // G
                    _ => {
                        let _ = ch;
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------ messages

    fn handle_msg(&mut self, m: Msg) {
        match m {
            Msg::Scanned {
                pane,
                generation,
                table,
                order,
                enum_ms,
                err,
            } => {
                if generation != self.gens[pane].load(Ordering::Relaxed) {
                    return;
                }
                self.tel.enum_ms.push(enum_ms);
                self.tel.enum_last_ms = enum_ms;
                let p = &mut self.panes[pane];
                p.install(table, order);
                // The scan worker already produced a name-sorted permutation, so
                // only re-sort here when the user asked for a different order.
                // For a 1M-entry directory that saves a full comparator pass on
                // the UI thread.
                if p.sort != SortKey::Name || p.desc {
                    p.resort();
                }
                p.err = err;
                p.sel = p.sel.min(p.len().saturating_sub(1));
                self.meta_inflight[pane] = 0;
                self.dirty_all = true;
            }
            Msg::Meta {
                pane,
                generation,
                items,
                meta_ms,
            } => {
                if generation != self.gens[pane].load(Ordering::Relaxed) {
                    return;
                }
                self.meta_inflight[pane] = self.meta_inflight[pane].saturating_sub(1);
                if !items.is_empty() {
                    self.tel.meta_ms.push(meta_ms);
                    self.tel
                        .meta_per_entry_us
                        .push(meta_ms * 1000.0 / items.len() as f64);
                }
                for (idx, size, mtime) in items {
                    if let Some(m) = self.panes[pane].meta.get_mut(idx as usize) {
                        m.size = size;
                        m.mtime = mtime;
                        m.loaded = true;
                    }
                }
                if self.panes[pane].sort != SortKey::Name {
                    self.panes[pane].resort();
                    self.dirty_all = true;
                } else {
                    self.dirty_list(pane);
                }
            }
            Msg::Thumb {
                pane,
                generation,
                idx,
                w,
                h,
                px,
                decode_ms,
                probe_ms,
            } => {
                if generation != self.gens[pane].load(Ordering::Relaxed) {
                    return;
                }
                self.tel.probe_ms.push(probe_ms);
                self.tel.decode_ms.push(decode_ms);
                let p = &mut self.panes[pane];
                let ei = idx as usize;
                if ei < p.thumb_img.len() {
                    p.thumb_img[ei] = Some((px, w, h));
                    p.thumbs[ei] = ThumbState::Ready;
                }
                self.dirty_item_by_entry(pane, ei);
            }
            Msg::ThumbFail {
                pane,
                generation,
                idx,
            } => {
                if generation != self.gens[pane].load(Ordering::Relaxed) {
                    return;
                }
                let p = &mut self.panes[pane];
                if (idx as usize) < p.thumbs.len() {
                    p.thumbs[idx as usize] = ThumbState::Failed;
                }
            }
        }
    }

    fn handle_content(&mut self, m: millscale_content::Msg) {
        if m.generation != self.content.generation() {
            return;
        }
        let pane = ((m.id >> 40) & 0xff) as usize;
        let is_preview = (m.id & (1u64 << 60)) != 0;
        let e = (m.id & ((1u64 << 40) - 1)) as usize;
        if pane > 1 {
            return;
        }
        match m.outcome {
            Outcome::Ready {
                w,
                h,
                px,
                path,
                from_cache,
                decode_ms,
                total_ms,
                src_w,
                src_h,
                kind,
                duration_ms,
                ..
            } => {
                self.tel.decode_ms.push(decode_ms);
                if !from_cache {
                    self.tel.probe_ms.push(total_ms - decode_ms);
                }
                let first = self.first_thumb_ms.is_none();
                {
                    let p = &mut self.panes[pane];
                    if is_preview {
                        p.preview_img = Some((px, w, h));
                        p.preview_entry = Some(e);
                        p.src_dims[e] = (src_w, src_h);
                        p.decode_path[e] = path.label();
                        p.kind[e] = kind;
                        p.duration_ms[e] = duration_ms;
                        p.reason[e] = 0;
                    } else if e < p.thumb_img.len() {
                        p.thumb_img[e] = Some((px, w, h));
                        p.thumbs[e] = ThumbState::Ready;
                        p.decode_path[e] = path.label();
                        p.src_dims[e] = (src_w, src_h);
                        p.attempts[e] = 0;
                        p.retry_at[e] = None;
                        p.kind[e] = kind;
                        p.duration_ms[e] = duration_ms;
                        p.reason[e] = 0;
                    }
                }
                if first {
                    if let Some(t) = self.nav_t0 {
                        self.first_thumb_ms = Some(t.elapsed().as_secs_f64() * 1e3);
                    }
                }
                self.dirty_item_by_entry(pane, e);
                if is_preview {
                    self.dirty_list(pane);
                }
                self.check_viewport_filled(pane);
            }
            Outcome::Retry {
                reason,
                after,
                attempts_hint,
            } => {
                let mut delay = after;
                let rid = self.intern_reason(&reason);
                {
                    let p = &mut self.panes[pane];
                    if e < p.thumbs.len() {
                        p.reason[e] = rid;
                        // Never terminal: the entry is retried with exponential
                        // backoff, from a state that the renderer treats as "no
                        // thumbnail yet".
                        p.thumbs[e] = ThumbState::None;
                        p.attempts[e] = p.attempts[e].saturating_add(attempts_hint.max(1));
                        let mult = 1u32 << (p.attempts[e].min(4) as u32);
                        delay = after.mul_f32(mult as f32);
                        // Still retried, never suppressed: a file may be replaced,
                        // a mount may come back, a decoder may gain support.
                        if p.attempts[e] >= 6 {
                            delay = delay.max(std::time::Duration::from_secs(120));
                        }
                        p.retry_at[e] = Some(Instant::now() + delay);
                    }
                }
                self.last_failure = Some((reason, Instant::now() + delay));
                self.dirty_item_by_entry(pane, e);
            }
        }
    }

    fn check_viewport_filled(&mut self, pane: usize) {
        if self.panes[pane].mode != Mode::Thumbs {
            return;
        }
        let mut vis: Vec<usize> = Vec::new();
        self.visible_items(pane, &mut vis);
        let p = &self.panes[pane];
        let mut needed = 0usize;
        let mut ready = 0usize;
        for &item in &vis {
            if p.dtype(item) == millscale_io::DT_DIR {
                continue; // directories have no thumbnail by definition
            }
            let e = p.order[item] as usize;
            needed += 1;
            if p.thumbs.get(e) == Some(&ThumbState::Ready) {
                ready += 1;
            }
        }
        if needed > 0 && ready >= needed && self.viewport_done_ms.is_none() {
            if let Some(t) = self.nav_t0 {
                self.viewport_done_ms = Some(t.elapsed().as_secs_f64() * 1e3);
            }
        }
    }

    fn intern_reason(&mut self, s: &str) -> u16 {
        let key: String = s.chars().take(72).collect();
        if let Some(i) = self.reasons.iter().position(|r| *r == key) {
            return i as u16;
        }
        self.reasons.push(key);
        (self.reasons.len() - 1) as u16
    }

    fn reason_text(&self, idx: u16) -> &str {
        self.reasons
            .get(idx as usize)
            .map(|s| s.as_str())
            .unwrap_or("")
    }

    fn dirty_list(&mut self, i: usize) {
        self.dirty.push(self.list_rect(i));
    }

    fn dirty_item_by_entry(&mut self, pane: usize, entry: usize) {
        // Display position of this entry, if it is currently visible.
        let item = self.panes[pane]
            .order
            .iter()
            .position(|&e| e as usize == entry);
        if let Some(item) = item {
            self.dirty_rows(pane, item as i32);
        }
    }

    // ------------------------------------------------------------ scheduling

    fn visible_items(&self, i: usize, out: &mut Vec<usize>) {
        out.clear();
        let n = self.panes[i].len();
        if n == 0 {
            return;
        }
        let cols = self.cols(i) as usize;
        let row_h = self.row_h(i) as i64;
        let _lr = self.list_rect(i);
        let first_row = (self.panes[i].scroll / row_h).max(0) as usize;
        let rows = self.vis_rows(i) as usize + 2;
        let start = first_row * cols;
        let end = ((first_row + rows) * cols).min(n);
        for item in start..end {
            out.push(item);
        }
    }

    /// Items in the viewport plus a bounded prefetch window ahead and behind.
    fn window_items(&self, i: usize, extra_rows: usize, out: &mut Vec<usize>) {
        out.clear();
        let n = self.panes[i].len();
        if n == 0 {
            return;
        }
        let cols = self.cols(i) as usize;
        let row_h = self.row_h(i) as i64;
        let rows = self.vis_rows(i) as usize + extra_rows;
        let first_row = (self.panes[i].scroll / row_h).max(0) as usize;
        let start = first_row.saturating_sub(1) * cols;
        let end = ((first_row + rows) * cols).min(n);
        for item in start..end {
            out.push(item);
        }
    }

    fn schedule_work(&mut self) -> bool {
        let mut did = false;
        let cgen = self.content.generation();
        let now = Instant::now();
        let mut vis: Vec<usize> = Vec::with_capacity(256);

        // ---- Phase 1: metadata for the visible rows (unchanged path)
        for i in 0..2 {
            if self.panes[i].scanning {
                continue;
            }
            if self.meta_inflight[i] == 0 && self.panes[i].sort == SortKey::Name {
                // In content modes, metadata is needed for the prefetch window too,
                // because a thumbnail request carries the source size+mtime as its
                // cache key.
                if self.panes[i].mode == Mode::Detailed {
                    self.visible_items(i, &mut vis);
                } else {
                    self.window_items(i, self.vis_rows(i) as usize, &mut vis);
                }
                let mut batch: Vec<(u32, Box<[u8]>)> = Vec::new();
                for &item in &vis {
                    let e = self.panes[i].order[item] as usize;
                    if !self.panes[i].meta[e].loaded {
                        let name = self.panes[i].table.ents[e].name(&self.panes[i].table);
                        let mut b = name.to_vec();
                        b.push(0);
                        batch.push((e as u32, b.into_boxed_slice()));
                        if batch.len() >= 128 {
                            break;
                        }
                    }
                }
                if !batch.is_empty() {
                    self.meta_inflight[i] += 1;
                    self.work.meta(MetaReq {
                        pane: i,
                        generation: self.gens[i].load(Ordering::Relaxed),
                        dir: std::sync::Arc::new(self.panes[i].cwd.clone()),
                        items: batch,
                    });
                    did = true;
                }
            }
            if self.panes[i].sort != SortKey::Name
                && !self.panes[i].full_meta
                && self.meta_inflight[i] < 3
            {
                let n = self.panes[i].len();
                if n > 400_000 {
                    self.panes[i].full_meta = true;
                } else if n > 0 {
                    let mut batch: Vec<(u32, Box<[u8]>)> = Vec::new();
                    for e in 0..n {
                        if !self.panes[i].meta[e].loaded {
                            let name = self.panes[i].table.ents[e].name(&self.panes[i].table);
                            let mut b = name.to_vec();
                            b.push(0);
                            batch.push((e as u32, b.into_boxed_slice()));
                            if batch.len() >= 4096 {
                                break;
                            }
                        }
                    }
                    if batch.is_empty() {
                        self.panes[i].full_meta = true;
                    } else {
                        self.meta_inflight[i] += 1;
                        self.work.meta(MetaReq {
                            pane: i,
                            generation: self.gens[i].load(Ordering::Relaxed),
                            dir: std::sync::Arc::new(self.panes[i].cwd.clone()),
                            items: batch,
                        });
                        did = true;
                    }
                }
            }
        }

        // ---- Phase 2: declare what is worth computing.
        //
        // This must happen *before* submitting: workers consult the wanted set and
        // drop anything not in it, so a submission that arrives first would be
        // discarded. Getting this order wrong is why the first version rendered
        // placeholders forever.
        let mut wanted: Vec<u64> = Vec::with_capacity(1024);
        let mut wins: [Vec<usize>; 2] = [Vec::new(), Vec::new()];
        for i in 0..2 {
            if self.panes[i].scanning || self.panes[i].len() == 0 {
                continue;
            }
            match self.panes[i].mode {
                Mode::Thumbs => {
                    self.window_items(i, self.vis_rows(i) as usize, &mut wins[i]);
                    for &item in &wins[i] {
                        let e = self.panes[i].order[item] as usize;
                        wanted.push(content_id(i, e as u64, false));
                        // "Queued" is a display hint, not a promise: a worker may
                        // drop the request (stale or unwanted) without replying, so
                        // it must not survive into the next tick.
                        if self.panes[i].thumbs[e] == ThumbState::Queued {
                            self.panes[i].thumbs[e] = ThumbState::None;
                        }
                    }
                }
                Mode::Preview => {
                    let item = self.panes[i].sel;
                    if item < self.panes[i].len() {
                        wins[i].push(item);
                        let e = self.panes[i].order[item] as usize;
                        wanted.push(content_id(i, e as u64, true));
                    }
                }
                Mode::Detailed => {}
            }
        }
        self.content.set_wanted(wanted);

        // ---- Phase 3: submit.
        for i in 0..2 {
            let mode = self.panes[i].mode;
            if mode == Mode::Detailed || wins[i].is_empty() {
                continue;
            }
            let pane_w = self.list_rect(i);
            let cols = self.cols(i).max(1) as usize;
            let (tw, th, quality, preview) = match mode {
                Mode::Thumbs => {
                    let cw = (pane_w.w / cols as i32).max(1) as u32;
                    (
                        cw.saturating_sub(8).max(16),
                        THUMB_H as u32,
                        Quality::Thumb,
                        false,
                    )
                }
                Mode::Preview => (
                    pane_w.w as u32,
                    (pane_w.h - 96).max(32) as u32,
                    Quality::Preview,
                    true,
                ),
                Mode::Detailed => continue,
            };

            let items: Vec<usize> = wins[i].clone();
            let n_visible = self.visible_items_len(i);
            let mut budget = if mode == Mode::Thumbs { 48 } else { 1 };

            for (pos, &item) in items.iter().enumerate() {
                let e = self.panes[i].order[item] as usize;
                let id = content_id(i, e as u64, preview);

                if self.panes[i].dtype(item) == millscale_io::DT_DIR {
                    continue; // nothing to decode: a directory has no thumbnail
                }
                // The source size+mtime are the cache key. Requesting before
                // metadata has arrived would key the entry on 0/0 and force a
                // stale-detect on the next visit.
                if !self.panes[i].meta[e].loaded {
                    continue;
                }
                if preview {
                    if self.last_preview[i] == id || self.sel_changed[i].elapsed().as_millis() < 120
                    {
                        continue;
                    }
                } else {
                    if budget == 0 || self.content.queue_len() > 128 {
                        break;
                    }
                    if self.panes[i].thumbs[e] != ThumbState::None {
                        continue;
                    }
                    if let Some(t) = self.panes[i].retry_at[e] {
                        if t > now {
                            continue;
                        }
                    }
                }

                let name =
                    std::str::from_utf8(self.panes[i].table.ents[e].name(&self.panes[i].table))
                        .unwrap_or("?")
                        .to_string();
                let path = self.panes[i].cwd.join(&name);
                let size = self.panes[i].meta[e].size;
                let mtime = self.panes[i].meta[e].mtime;

                if !preview {
                    self.panes[i].thumbs[e] = ThumbState::Queued;
                }
                let ok = self.content.submit(ContentRequest {
                    id,
                    generation: cgen,
                    path,
                    src_size: size,
                    src_mtime: mtime,
                    tw,
                    th,
                    quality,
                    priority: if pos < n_visible { 0 } else { 1 },
                });
                if !ok {
                    if !preview {
                        self.panes[i].thumbs[e] = ThumbState::None;
                    }
                    break;
                }
                if preview {
                    self.last_preview[i] = id;
                } else {
                    budget -= 1;
                }
                did = true;
            }
        }
        did
    }

    fn visible_items_len(&self, i: usize) -> usize {
        let lr = self.list_rect(i);
        let rows = (lr.h / self.row_h(i)).max(1) as usize;
        rows * self.cols(i).max(1) as usize
    }

    fn has_work(&self) -> bool {
        self.content.queue_len() > 0
            || self.work.pending() > 0
            || self.meta_inflight[0] > 0
            || self.meta_inflight[1] > 0
            || self.panes[0].scanning
            || self.panes[1].scanning
    }

    // ------------------------------------------------------------ present

    fn present_pending(&mut self) {
        let t0 = Instant::now();
        let mut rects: VecDeque<Rect> = VecDeque::new();
        if self.dirty_all || self.dirty.len() > 12 {
            rects.push_back(Rect {
                x: 0,
                y: 0,
                w: self.x.w as i32,
                h: self.x.h as i32,
            });
        } else {
            for r in self.dirty.drain(..) {
                if r.w > 0 && r.h > 0 {
                    rects.push_back(r);
                }
            }
        }
        self.dirty.clear();
        self.dirty_all = false;

        if rects.is_empty() {
            return;
        }

        for r in rects {
            self.canvas.resize(r.w as u32, r.h as u32);
            self.canvas.fill(BG);
            self.draw_at(r.x, r.y);
            let px = std::mem::take(&mut self.canvas.px);
            self.x.put_image(r.x, r.y, r.w as u32, r.h as u32, &px);
            self.canvas.px = px;
        }
        self.x.flush();

        let app_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let interval = self.last_present.elapsed().as_secs_f64() * 1000.0;
        self.last_present = Instant::now();
        self.tel.frame(app_ms, interval);
        self.tel.paints += 1;
        if self.scroll_start.is_some() {
            self.tel.scroll_frames += 1;
            self.tel.scroll_frame_ms_sum += app_ms;
        }

        if !self.startup_painted {
            self.startup_painted = true;
            self.tel.first_paint_ms = Some(self.startup.elapsed().as_secs_f64() * 1000.0);
        }
        for i in 0..2 {
            if let Some(t) = self.first_paint_pending[i] {
                if self.panes[i].len() > 0 || self.panes[i].err.is_some() {
                    // Scan start → the frame that actually shows the listing.
                    let ms = t.elapsed().as_secs_f64() * 1000.0;
                    if self.tel.content_paint_ms[i].is_none() {
                        self.tel.content_paint_ms[i] = Some(ms);
                    }
                    self.first_paint_pending[i] = None;
                }
            }
        }
    }

    fn draw_at(&mut self, ox: i32, oy: i32) {
        let mut fonts = self.fonts.take().expect("fonts");
        let mut cv = std::mem::take(&mut self.canvas);
        {
            let mut pen = Pen {
                cv: &mut cv,
                f: &mut fonts,
                ox,
                oy,
            };
            self.draw(&mut pen);
        }
        self.canvas = cv;
        self.fonts = Some(fonts);
    }

    fn draw(&self, pen: &mut Pen) {
        let w = self.x.w as i32;
        let h = self.x.h as i32;

        // top bar
        pen.fill(0, 0, w, TOP_H, HEADER_BG);
        pen.text(FS_TITLE, true, 10, 19, "MillScale", ACCENT);
        let hint = format!(
            "read-only PoC · {} items · sort {} · {}{}",
            self.panes[self.active].len(),
            self.panes[self.active].sort.label(),
            if self.panes[self.active].desc {
                "desc"
            } else {
                "asc"
            },
            if self.panes[self.active].mode == Mode::Thumbs {
                " · thumbnails"
            } else {
                " · detailed"
            }
        );
        pen.text(FS_SMALL, false, 92, 19, &hint, FG_DIM);
        let keys = "F1 metrics · q quit";
        let kw = pen.width(FS_SMALL, false, keys);
        pen.text(FS_SMALL, false, w - kw - 10, 19, keys, FG_DIM);

        // panes
        for i in 0..2 {
            self.draw_pane(pen, i);
        }

        // bottom telemetry
        self.draw_bottom(pen);

        if self.show_metrics {
            self.draw_metrics(pen, w, h);
        }
    }

    fn draw_pane(&self, pen: &mut Pen, i: usize) {
        let pr = self.pane_rect(i);
        let hr = self.header_rect(i);
        let lr = self.list_rect(i);
        let active = i == self.active;
        let p = &self.panes[i];

        pen.fill(pr.x, pr.y, pr.w, pr.h, PANE_BG);

        // header
        pen.fill(
            hr.x,
            hr.y,
            hr.w,
            hr.h,
            if active { HEADER_BG_ACTIVE } else { HEADER_BG },
        );
        let path = p.cwd.display().to_string();
        let info = format!("{} · {} · {}", p.len(), p.sort.label(), p.mode.label());
        let iw = pen.width(FS_SMALL, false, &info);
        pen.text_fit(
            FS_ROW,
            true,
            hr.x + 8,
            hr.y + 17,
            &path,
            hr.w - iw - 24,
            if active { FG } else { FG_DIM },
        );
        pen.text(
            FS_SMALL,
            false,
            hr.x + hr.w - iw - 8,
            hr.y + 16,
            &info,
            FG_DIM,
        );
        if active {
            pen.fill(hr.x, hr.y, hr.w, 2, ACCENT);
        } else {
            pen.fill(hr.x, hr.y, hr.w, 2, rgb(0x3a, 0x3a, 0x42));
        }

        if let Some(e) = &p.err {
            pen.text_fit(FS_SMALL, false, lr.x + 8, lr.y + 16, e, lr.w - 16, ERR);
            return;
        }

        match p.mode {
            Mode::Detailed => self.draw_detailed(pen, i, lr),
            Mode::Thumbs => self.draw_thumbs(pen, i, lr),
            Mode::Preview => self.draw_preview(pen, i, lr),
        }

        // scrollbar
        let content = self.total_rows(i) as i64 * self.row_h(i) as i64;
        if content > lr.h as i64 {
            let track_h = lr.h;
            let thumb_h = ((lr.h as i64 * lr.h as i64) / content).max(16) as i32;
            let maxs = self.max_scroll(i).max(1);
            let pos = ((lr.h as i64 - thumb_h as i64) * p.scroll / maxs) as i32;
            pen.blend(lr.x + lr.w - 6, lr.y, 6, track_h, BG, 90);
            pen.fill(
                lr.x + lr.w - 6,
                lr.y + pos,
                6,
                thumb_h,
                rgb(0x55, 0x55, 0x60),
            );
        }
    }

    fn draw_detailed(&self, pen: &mut Pen, i: usize, lr: Rect) {
        let p = &self.panes[i];
        // column header
        let ch_y = lr.y - COLHDR_H;
        pen.fill(lr.x, ch_y, lr.w, COLHDR_H, COL_HEAD_BG);
        pen.text(FS_SMALL, false, lr.x + 8, ch_y + 13, "name", FG_DIM);
        let sized = |pen: &mut Pen, s: &str, right: i32| {
            let w = pen.width(FS_SMALL, false, s);
            pen.text(FS_SMALL, false, right - w, ch_y + 13, s, FG_DIM);
        };
        sized(pen, "type", lr.x + lr.w - 330);
        sized(pen, "size", lr.x + lr.w - 130);
        sized(pen, "modified", lr.x + lr.w - 8);

        let row_h = ROW_H;
        let first_row = (p.scroll / row_h as i64).max(0) as i32;
        let last_row = first_row + lr.h / row_h + 1;
        let n = p.len() as i32;

        for row in first_row..=last_row {
            let y = lr.y + row * row_h - p.scroll as i32;
            if y + row_h <= lr.y || y >= lr.y + lr.h {
                continue;
            }
            let item = row as usize;
            if item >= n as usize {
                break;
            }
            let e = p.order[item] as usize;
            let m = p.meta[e];
            let is_cur = item == p.sel;

            if is_cur {
                pen.fill(
                    lr.x,
                    y,
                    lr.w,
                    row_h,
                    if i == self.active { CUR_BG } else { SEL_BG },
                );
            } else if row % 2 == 1 {
                pen.fill(lr.x, y, lr.w, row_h, PANE_BG_ALT);
            }

            let name = p.name(item);
            let color = if p.dtype(item) == millscale_io::DT_DIR {
                FG_DIR
            } else if p.dtype(item) == millscale_io::DT_LNK {
                FG_LINK
            } else {
                FG
            };
            let name_w = lr.w - 8 - 340;
            pen.text_fit(FS_ROW, false, lr.x + 8, y + 15, name, name_w, color);

            let tl = type_label(p.dtype(item), p.ext(item));
            pen.text(FS_SMALL, false, lr.x + lr.w - 330, y + 15, &tl, FG_DIM);

            if m.loaded {
                let s = if p.dtype(item) == millscale_io::DT_DIR {
                    "-".to_string()
                } else {
                    fmt_size(m.size)
                };
                let sw = pen.width(FS_SMALL, false, &s);
                pen.text(FS_SMALL, false, lr.x + lr.w - 130 - sw, y + 15, &s, FG_DIM);
                let ts = fmt_time(m.mtime);
                pen.text(FS_SMALL, false, lr.x + lr.w - 118, y + 15, &ts, FG_DIM);
            } else {
                let sw = pen.width(FS_SMALL, false, "…");
                pen.text(FS_SMALL, false, lr.x + lr.w - 130 - sw, y + 15, "…", FG_DIM);
            }
        }
    }

    fn draw_thumbs(&self, pen: &mut Pen, i: usize, lr: Rect) {
        let p = &self.panes[i];
        let cols = cols_for(Mode::Thumbs, lr.w) as usize;
        let cell_w = (lr.w / cols.max(1) as i32).max(1);
        let row_h = CELL_H;
        let first_row = (p.scroll / row_h as i64).max(0) as i32;
        let last_row = first_row + lr.h / row_h + 1;
        let n = p.len() as i32;

        for row in first_row..=last_row {
            let y = lr.y + row * row_h - p.scroll as i32;
            if y + row_h <= lr.y || y >= lr.y + lr.h {
                continue;
            }
            for col in 0..cols {
                let item = row as usize * cols + col;
                if item >= n as usize {
                    break;
                }
                let e = p.order[item] as usize;
                let x = lr.x + col as i32 * cell_w;
                let is_cur = item == p.sel;
                if is_cur {
                    pen.fill(
                        x + 1,
                        y + 1,
                        cell_w - 2,
                        row_h - 2,
                        if i == self.active { CUR_BG } else { SEL_BG },
                    );
                }
                let inner_w = cell_w - 8;
                let inner_h = THUMB_H;
                pen.fill(x + 4, y + 4, inner_w, inner_h, rgb(0x14, 0x14, 0x17));
                match p.thumb_img.get(e).and_then(|o| o.as_ref()) {
                    Some((px, w, h)) => {
                        let bx = x + 4 + (inner_w - *w as i32) / 2;
                        let by = y + 4 + (inner_h - *h as i32) / 2;
                        pen.blit(bx, by, px, *w, *h);
                    }
                    None => {
                        let reason = p.reason.get(e).copied().unwrap_or(0);
                        let lbl = if reason != 0 {
                            "UNAVAILABLE".to_string()
                        } else {
                            type_label(p.dtype(item), p.ext(item)).to_uppercase()
                        };
                        let lw = pen.width(FS_SMALL, true, &lbl);
                        pen.text(
                            FS_SMALL,
                            true,
                            x + 4 + (inner_w - lw) / 2,
                            y + 4 + inner_h / 2 + 4,
                            &lbl,
                            rgb(0x44, 0x44, 0x4c),
                        );
                    }
                }
                // Duration badge, bottom-right of the image area.
                let dur = p.duration_ms.get(e).copied().unwrap_or(0);
                if dur > 0 {
                    let label = fmt_duration(dur);
                    let tw_ = pen.width(FS_SMALL, true, &label);
                    let bx = x + 4 + inner_w - tw_ - 6;
                    let by = y + 4 + inner_h - 15;
                    pen.fill(bx - 3, by - 11, tw_ + 6, 15, rgb(0, 0, 0));
                    pen.text(FS_SMALL, true, bx, by, &label, rgb(0xe8, 0xe8, 0xec));
                }
                let name = p.name(item);
                let m = p.meta[e];
                let size = if m.loaded && p.dtype(item) != millscale_io::DT_DIR {
                    fmt_size(m.size)
                } else {
                    String::new()
                };
                let sw = if size.is_empty() {
                    0
                } else {
                    pen.width(FS_SMALL, false, &size) + 6
                };
                pen.text_fit(
                    FS_SMALL,
                    false,
                    x + 6,
                    y + THUMB_H + 15,
                    name,
                    cell_w - 12 - sw,
                    if p.dtype(item) == millscale_io::DT_DIR {
                        FG_DIR
                    } else {
                        FG
                    },
                );
                if !size.is_empty() {
                    pen.text(
                        FS_SMALL,
                        false,
                        x + cell_w - 6 - sw + 6,
                        y + THUMB_H + 15,
                        &size,
                        FG_DIM,
                    );
                }
            }
        }
    }

    fn draw_preview(&self, pen: &mut Pen, i: usize, lr: Rect) {
        let p = &self.panes[i];
        if p.len() == 0 {
            return;
        }
        let item = p.sel.min(p.len() - 1);
        let e = p.order[item] as usize;
        let meta_h = 112;
        let img_h = (lr.h - meta_h).max(16);
        let pv = if p.preview_entry == Some(e) {
            p.preview_img.as_ref()
        } else {
            None
        };
        match pv {
            Some((px, w, h)) => {
                let bx = lr.x + (lr.w - *w as i32) / 2;
                let by = lr.y + (img_h - *h as i32) / 2;
                pen.blit(bx.max(lr.x), by.max(lr.y), px, *w, *h);
            }
            None => {
                let msg = if p.dtype(item) == millscale_io::DT_DIR {
                    ""
                } else {
                    match p.thumbs.get(e) {
                        Some(ThumbState::Queued) => "decoding…",
                        Some(ThumbState::Ready) => "",
                        _ => "no preview",
                    }
                };
                if !msg.is_empty() {
                    let w = pen.width(FS_TITLE, false, msg);
                    pen.text(
                        FS_TITLE,
                        false,
                        lr.x + (lr.w - w) / 2,
                        lr.y + img_h / 2,
                        msg,
                        FG_DIM,
                    );
                }
            }
        }

        let y = lr.y + img_h;
        pen.fill(lr.x, y, lr.w, meta_h, COL_HEAD_BG);
        pen.fill(lr.x, y, lr.w, 1, rgb(0x38, 0x38, 0x42));
        let m = p.meta[e];
        pen.text_fit(
            FS_TITLE,
            true,
            lr.x + 10,
            y + 20,
            p.name(item),
            lr.w - 20,
            FG,
        );
        let dims = p.src_dims[e];
        let d = if m.loaded {
            if p.dtype(item) == millscale_io::DT_DIR {
                format!("directory · {}", fmt_time(m.mtime))
            } else {
                format!(
                    "{} · {} × {} · {} · modified {}",
                    fmt_size(m.size),
                    dims.0,
                    dims.1,
                    type_label(p.dtype(item), p.ext(item)),
                    fmt_time(m.mtime)
                )
            }
        } else {
            "reading metadata…".to_string()
        };
        pen.text_fit(FS_SMALL, false, lr.x + 10, y + 40, &d, lr.w - 20, FG_DIM);
        let dur = p.duration_ms.get(e).copied().unwrap_or(0);
        let kind = p.kind.get(e).copied().unwrap_or(0);
        if kind == 1 {
            let s = format!(
                "video · {} · representative frame at 15%{}",
                fmt_duration(dur),
                if p.reason.get(e).copied().unwrap_or(0) != 0 {
                    " · last attempt failed"
                } else {
                    ""
                }
            );
            pen.text_fit(FS_SMALL, false, lr.x + 10, y + 58, &s, lr.w - 20, ACCENT);
        }
        let dp = p.decode_path.get(e).copied().unwrap_or("");
        if !dp.is_empty() {
            let s = format!(
                "decoded via {} · cache {}",
                dp,
                if self.cache.is_some() { "on" } else { "off" }
            );
            pen.text(FS_SMALL, false, lr.x + 10, y + 76, &s, FG_DIM);
        }
        let per_entry = p.reason.get(e).copied().unwrap_or(0);
        if per_entry != 0 {
            let txt = format!("no thumbnail: {}", self.reason_text(per_entry));
            pen.text_fit(FS_SMALL, false, lr.x + 10, y + 94, &txt, lr.w - 20, WARN);
        } else if let Some((reason, _)) = &self.last_failure {
            if p.dtype(item) != millscale_io::DT_DIR
                && !reason.is_empty()
                && p.thumbs.get(e) != Some(&ThumbState::Ready)
            {
                pen.text_fit(
                    FS_SMALL,
                    false,
                    lr.x + 10,
                    y + 94,
                    &format!("retrying: {reason}"),
                    lr.w - 20,
                    WARN,
                );
            }
        }
    }

    fn draw_bottom(&self, pen: &mut Pen) {
        let w = self.x.w as i32;
        let y = self.x.h as i32 - BOT_H;
        pen.fill(0, y, w, BOT_H, HEADER_BG);
        let t = &self.tel;
        let line = format!(
            "enum {:.1}ms · meta {:.0}µs/ent · dec p50 {:.2}ms · 1st thumb {:.0}ms · paint {:.2}ms · frame p50 {:.1} · rss {:.0}MB · cpu {:.0}% · cache {}/{} ({:.0}MB) {:.0}% hit · exif {}/scaled {}/full {} · q {}",
            t.enum_ms.last(),
            t.meta_per_entry_us.last(),
            t.decode_ms.p50(),
            t.first_thumb_ms.unwrap_or(0.0),
            t.frame_ms.last(),
            t.frame_interval_ms.p50(),
            t.rss_kb as f64 / 1024.0,
            t.cpu_pct,
            t.cache_hits,
            t.cache_misses,
            t.cache_bytes as f64 / (1024.0 * 1024.0),
            if t.cache_hits + t.cache_misses > 0 {
                t.cache_hits as f64 / (t.cache_hits + t.cache_misses) as f64 * 100.0
            } else {
                0.0
            },
            t.c_exif,
            t.c_scaled,
            t.c_full,
            t.pending,
        );
        pen.text_fit(FS_SMALL, false, 8, y + 17, &line, w - 16, FG_DIM);
    }

    fn draw_metrics(&self, pen: &mut Pen, w: i32, h: i32) {
        let t = &self.tel;
        let lines: Vec<(String, Px)> = vec![
            ("MillScale — measured, not estimated".into(), ACCENT),
            (String::new(), FG),
            (
                format!(
                    "enumeration      last {:.2} ms   p50 {:.2}   p95 {:.2}   p99 {:.2}",
                    t.enum_ms.last(),
                    t.enum_ms.p50(),
                    t.enum_ms.p95(),
                    t.enum_ms.p99()
                ),
                FG,
            ),
            (
                format!(
                    "metadata         {:.1} µs/entry   batch p50 {:.2} ms   p99 {:.2} ms",
                    t.meta_per_entry_us.last(),
                    t.meta_ms.p50(),
                    t.meta_ms.p99()
                ),
                FG,
            ),
            (
                format!(
                    "header probe     p50 {:.3} ms   p95 {:.3} ms   ({} probes)",
                    t.probe_ms.p50(),
                    t.probe_ms.p95(),
                    t.probe_ms.v.len()
                ),
                FG,
            ),
            (
                format!(
                    "thumb decode     p50 {:.1} ms   p95 {:.1} ms   max {:.1} ms",
                    t.decode_ms.p50(),
                    t.decode_ms.p95(),
                    t.decode_ms.max()
                ),
                FG,
            ),
            (
                format!(
                    "first paint      {}",
                    match t.first_paint_ms {
                        Some(v) => format!("{v:.2} ms"),
                        None => "-".into(),
                    }
                ),
                FG,
            ),
            (
                format!(
                    "frame app time   p50 {:.2} ms   p95 {:.2}   p99 {:.2}   max {:.2}",
                    t.frame_ms.p50(),
                    t.frame_ms.p95(),
                    t.frame_ms.p99(),
                    t.frame_ms.max()
                ),
                FG,
            ),
            (
                format!(
                    "frame interval   p50 {:.2} ms   p95 {:.2}   p99 {:.2}",
                    t.frame_interval_ms.p50(),
                    t.frame_interval_ms.p95(),
                    t.frame_interval_ms.p99()
                ),
                FG,
            ),
            (
                format!(
                    "memory           rss {:.1} MB   peak {:.1} MB",
                    t.rss_kb as f64 / 1024.0,
                    t.rss_peak_kb as f64 / 1024.0
                ),
                FG,
            ),
            (
                format!(
                    "cpu              {:.1} %   (process, since last sample)",
                    t.cpu_pct
                ),
                FG,
            ),
            (
                format!(
                    "thumb cache      {} images   {:.1} MB   {:.1} % hit",
                    t.thumb_count,
                    t.thumb_bytes as f64 / (1024.0 * 1024.0),
                    t.thumb_hit_rate * 100.0
                ),
                FG,
            ),
            (
                format!("pending work     {} content requests", t.pending),
                FG,
            ),
            (
                format!(
                    "first thumbnail  {}   viewport complete {}",
                    match t.first_thumb_ms {
                        Some(v) => format!("{v:.1} ms"),
                        None => "-".into(),
                    },
                    match t.viewport_done_ms {
                        Some(v) => format!("{v:.1} ms"),
                        None => "-".into(),
                    }
                ),
                FG,
            ),
            (
                format!(
                    "decode paths     exif {}   jpeg-scaled {}   full {}   cache hits {}",
                    t.c_exif, t.c_scaled, t.c_full, t.c_cache_hits
                ),
                FG,
            ),
            (
                format!(
                    "thumb cache      {} entries  {:.1}/{:.0} MiB  {} hit {} miss  {} corrupt {} stale {} written",
                    t.cache_entries,
                    t.cache_bytes as f64 / 1048576.0,
                    t.cache_budget as f64 / 1048576.0,
                    t.cache_hits,
                    t.cache_misses,
                    t.cache_corrupt,
                    t.cache_stale,
                    t.cache_writes
                ),
                FG,
            ),
            (
                format!(
                    "abandonment      stale {}   unwanted {}   queue-refused {}",
                    t.c_stale, t.c_unwanted, t.c_refused
                ),
                FG,
            ),
            (String::new(), FG),
            (
                "Tab pane · ↑↓ move · PgUp/PgDn · Home/End · Enter descend · ⌫ up".into(),
                FG_DIM,
            ),
            (
                "s cycle sort · S reverse · t thumbs/detailed · r rescan · F1 close · q quit"
                    .into(),
                FG_DIM,
            ),
        ];

        let bw = 760;
        let bh = 30 + lines.len() as i32 * 20;
        let bx = (w - bw) / 2;
        let by = (h - bh) / 2;
        pen.blend(bx - 6, by - 6, bw + 12, bh + 12, rgb(0, 0, 0), 140);
        pen.fill(bx, by, bw, bh, rgb(0x22, 0x22, 0x28));
        pen.fill(bx, by, bw, 2, ACCENT);
        for (k, (s, c)) in lines.iter().enumerate() {
            if s.is_empty() {
                continue;
            }
            pen.text(FS_SMALL, k == 0, bx + 16, by + 26 + k as i32 * 20, s, *c);
        }
    }

    // ------------------------------------------------------------ autopilot

    fn autopilot(&mut self) {
        if let Some(t0) = self.scroll_start {
            if let Some(d) = self.args.scroll_bench {
                if t0.elapsed().as_secs_f64() >= d {
                    self.running = false;
                    return;
                }
            }
            if self.scroll_tick.elapsed().as_millis() >= 10 {
                self.scroll_tick = Instant::now();
                let step = self.row_h(0) as i64;
                let maxs = self.max_scroll(0);
                if self.panes[0].scroll >= maxs {
                    self.scroll_dir = false;
                }
                if self.panes[0].scroll <= 0 {
                    self.scroll_dir = true;
                }
                let d = if self.scroll_dir { step } else { -step };
                self.scroll_by(0, d);
            }
        }
        if let Some(ms) = self.args.rescan_every {
            if self.last_rescan.elapsed().as_millis() as u64 >= ms {
                self.last_rescan = Instant::now();
                let p = self.panes[0].cwd.clone();
                self.navigate(0, p);
            }
        }
        if let Some(d) = self.args.exit_after {
            if self.startup.elapsed().as_secs_f64() >= d {
                self.running = false;
            }
        }
    }

    fn run(mut self) {
        while self.running {
            let mut busy = false;

            while let Some(ev) = self.x.poll_event() {
                self.handle_event(ev);
                busy = true;
            }

            let mut cdrained = 0;
            while let Ok(m) = self.content_rx.try_recv() {
                self.handle_content(m);
                busy = true;
                cdrained += 1;
                if cdrained > 4000 {
                    break;
                }
            }

            let mut drained = 0;
            while let Ok(m) = self.rx.try_recv() {
                self.handle_msg(m);
                busy = true;
                drained += 1;
                if drained > 4000 {
                    break;
                }
            }

            if self.schedule_work() {
                busy = true;
            }

            if self.tel_tick.elapsed().as_millis() >= 250 {
                self.tel.sample_system();
                if let Some(c) = &self.cache {
                    let st = c.stats();
                    self.cache_snap = st;
                    self.tel.thumb_count = st.entries;
                    self.tel.thumb_bytes = st.bytes;
                    let t = st.hits + st.misses;
                    self.tel.thumb_hit_rate = if t > 0 {
                        st.hits as f64 / t as f64
                    } else {
                        0.0
                    };
                }
                self.content_snap = self.content.snapshot();
                self.tel.pending = self.content.queue_len();
                self.tel.set_content(
                    self.content_snap,
                    self.cache_snap,
                    self.first_thumb_ms,
                    self.viewport_done_ms,
                );
                self.dirty.push(self.bot_rect());
                self.tel_tick = Instant::now();
                busy = true;
            }

            if self.dirty_all || !self.dirty.is_empty() {
                self.present_pending();
                busy = true;
            }

            self.autopilot();
            if !self.running {
                break;
            }

            if !busy {
                // Content results arrive on an mpsc channel, which cannot wake a
                // poll(2) on the X11 fd. Rather than add a pipe purely to save a
                // few milliseconds, poll tightly while a pane is in a content mode:
                // a 3 ms poll costs ~0.3 % CPU and bounds thumbnail latency.
                let content_mode = self.panes.iter().any(|p| p.mode != Mode::Detailed);
                let timeout = if content_mode {
                    3
                } else if self.has_work() {
                    5
                } else {
                    30
                };
                x11::wait_readable(self.x.fd(), timeout);
            }
        }

        self.tel.sample_system();
        self.content_snap = self.content.snapshot();
        if let Some(c) = &self.cache {
            self.cache_snap = c.stats();
        }
        self.tel.set_content(
            self.content_snap,
            self.cache_snap,
            self.first_thumb_ms,
            self.viewport_done_ms,
        );
        if let Some(path) = &self.args.dump {
            let _ = self.tel.dump_json(path);
            eprintln!("telemetry written to {path}");
        }
    }
}

fn main() {
    let args = parse_args();
    match App::new(args) {
        Ok(app) => app.run(),
        Err(e) => {
            eprintln!("millscale-gui: {e}");
            std::process::exit(1);
        }
    }
}
