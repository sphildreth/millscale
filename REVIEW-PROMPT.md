# Millscale — Performance & UI Remediation Prompt

> **Purpose**: Execute this specification end-to-end as an autonomous coding agent to resolve all identified UI, UX, Wayland/X11 backend, rendering, concurrency, memory, media-pipeline, test-determinism, and documentation defects in Millscale.
>
> **No open design decisions remain.** Every data structure, coordinate rule, threshold, state transition, cache/IPC invariant, unit test, and documentation edit is specified below. Implement the exact specification rather than inventing alternatives or changing scope.

---

## 0. Mandatory Contract & Operating Rules (`AGENTS.md`)

Before editing any file, read and honour the repository contract:

1. **Required reading**: `AGENTS.md`, `README.md`, `design/PRD.md`, `design/SPEC.md`, `design/IMPLEMENTATION.md`, `design/PERFORMANCE.md`, `design/ROADMAP.md`, `design/development/ACCEPTANCE-MATRIX.md`, the ADR policy and template (`design/adr/README.md`, `design/adr/0000-template.md`) and ADRs `0001`–`0018`. Treat `design/history/` as read-only historical evidence.
2. **Zero new dependencies**: Do **not** modify `[dependencies]` or `Cargo.lock`. Every work package below uses Rust `std`, `millscale-sys` inline syscalls, and crates already locked in `Cargo.lock` (`fast_image_resize`, `fontdue`, `jpeg-decoder`, `smithay-client-toolkit` / `calloop`, `wayland-client`, `x11rb`). No C/C++ libraries, FFI codec wrappers, external thumbnailers, or FFmpeg runtime.
3. **One work package per commit**: Execute `RV-01` through `RV-14` **strictly in order**, landing **one commit per `RV-XX` item**. Every commit must compile cleanly, pass `./scripts/check.sh` (`about-deps --check`, `cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets --release -- -D warnings`, `cargo test --locked --workspace --release`, `cargo build --locked --workspace --release --bins`), and update `design/development/ACCEPTANCE-MATRIX.md` in the **same commit** with exact commands run, test names added, and observed outputs.
4. **Safety & test hygiene**:
   - Never perform blocking filesystem, cache-sweep, or process-spawning I/O on the UI thread in steady state.
   - Never weaken deletion, archive, symlink (`O_NOFOLLOW` / `lstat`), or worker `RLIMIT_AS` containment policies (ADR 0006, 0009, 0010, 0013, 0014, 0015).
   - Never point any test at the operator's real `$HOME`, `$XDG_CONFIG_HOME`, `$XDG_CACHE_HOME`, or `~/.local/share/Trash`; always pass an explicit disposable temporary directory and clean it up.
   - Never use `std::thread::sleep` loops for synchronization where a `Condvar`, channel, or observable state predicate can make tests deterministic (`TEST-DET`).
   - Do **not** tag releases, sign artifacts, or push to external channels.
5. **Documentation tree separation**: `docs/` is exclusively user-facing documentation; `design/` is exclusively engineering specifications, ADRs, benchmarks, and acceptance records. Never duplicate authoritative files across the two trees.
6. **Evidence discipline**: Distinguish *measured* vs *estimated*, *supported* vs *untested*, and *cold OS page cache* vs *cold persistent thumbnail cache* vs *warm cache*. Never omit failed or unsupported candidates from denominators.

---

## Work Package Sequence Overview

| ID | Subsystem | Summary |
|---|---|---|
| `RV-01` | `millscale-io` tests | Fix rootless user-namespace `EINVAL` failure in POSIX ACL copy fidelity test |
| `RV-02` | GUI input & modals | Fix overlay/inline-edit click hijacking, `×` close buttons, modal backdrop cancel, and narrow `Ctrl+F` prompt |
| `RV-03` | Wayland backend | Fix incremental `copy_area` scrolling, partial `wl_shm` buffer damage, `--ui-scale` resize crop, touchpad axis accumulation, side mouse buttons, and bounded pipe reads |
| `RV-04` | Layout & responsive chrome | Fix <640 px pane split bleed, clip all pane chrome to `pr`, fix `"Commands"` button overflow, keep all `F1..F10` strip buttons reachable, progressive detail columns, and scrollable clipped sidebar |
| `RV-05` | Theme & alpha fidelity | Add toolbar `LOGO_PLATE`, preserve PNG/WebP/GIF alpha (`0xAARRGGBB`, cache v9), and snapshot `Palette` once per frame without double-mapping |
| `RV-06` | Viewer, monospace & text input | Load system monospace TTF for Mermaid/code, add 1/16 px bounded glyph cache, add viewer scrollbar + footer plate + truncation badge, fix UTF-8 escape lexing, sanitize pastes, and apply `ellipsize_around` to all editors |
| `RV-07` | 4K damage & scene culling | Remove unconditional `invalidate_all()` on thumbnail arrival and row hover, cull off-damage regions in `scene()` and AA primitives, make `dirty_tab_entry` `O(visible)`, and cache `selected_bytes` |
| `RV-08` | Thumbnail resize & slider UX | Fix `Ready -> None` resize re-queue bug and separate live `ThumbSlider` preview scaling from mouse-release decode submission |
| `RV-09` | Content scheduler & telemetry | Replace FIFO channel with 3-tier priority queue (`preview > visible > prefetch`), make unsupported/corrupt decode failures terminal (`ThumbState::Failed`), cap transient retries, and fix `from_exif`/`jpeg_scaled` counters |
| `RV-10` | DiskCache startup | Add `DiskCache::open_async` so startup shard sweeping runs on a background thread without blocking first window paint |
| `RV-11` | Large-directory scaling & RSS | Add `O(N)` `meta_cursor`, defer UI-thread `resort()` until `sort_pending` finishes, skip `Type` re-sorts on `Msg::Meta`, convert 9 per-entry media vectors to sparse `HashMap<u32, EntryMedia>`, and eliminate redundant `SortedIndex` clone/build |
| `RV-12` | Event loop & idle power | Add non-blocking `WakePipe` (`SYS_pipe2`) across all worker channels and poll/calloop so settled `Thumbs` and `Quick Look` sleep with `timeout = -1` (`0` idle wakeups/sec) |
| `RV-13` | `millscale-media` fast paths | Eliminate double `Mp4File::open` `moov` parsing on MP4/H.264 & MP4/HEVC and enable `jpeg_decoder` IDCT scaling on AVI/MJPEG |
| `RV-14` | Documentation & qualification | Reconcile all stale/contradictory claims across `README.md`, `Cargo.toml`, `docs/`, `design/`, re-run benchmarks, and finalize `ACCEPTANCE-MATRIX.md` |

---

## Detailed Implementation Specifications

### `RV-01` — Rootless / User-Namespace Determinism in `millscale-io` POSIX ACL Test

**Problem**
In `crates/millscale-io/tests/fidelity.rs:95-125`, `posix_acl_survives_a_copy_when_supported` constructs an `ACL_USER` entry with hardcoded UID `12345` (`(ACL_USER, 4, 12345)`) and panics unless `set_xattr` succeeds or fails with `Errno::EOPNOTSUPP` (`95`). Inside rootless user-namespaced sandboxes/containers where UID `12345` is unmapped in `/proc/self/uid_map`, the Linux kernel's `posix_acl_fix_xattr_from_user` fails `uid_valid(make_kuid(...))` and returns `Errno::EINVAL` (`22`), failing `./scripts/check.sh` even on filesystems that support POSIX ACLs.

**Exact Changes**
1. **File**: `crates/millscale-io/tests/fidelity.rs` (`posix_acl_survives_a_copy_when_supported`):
   - Obtain the current effective file owner UID via `let euid = fs::metadata(&src).unwrap().uid();` (`std::os::unix::fs::MetadataExt` is already imported on line 9 of `fidelity.rs`, requiring zero `unsafe`).
   - Replace `(ACL_USER, 4, 12345)` with `(ACL_USER, 4, euid)` so the named-user ACL entry always maps to a valid kernel `kuid_t` in both host and rootless user-namespace environments.
   - In the `Err(e)` branch of `set_xattr(&src, b"system.posix_acl_access", &blob)`:
     - Accept `Some(Errno::EOPNOTSUPP) | Some(Errno::ENOSYS) | Some(Errno::EPERM)` (and `Some(Errno::EINVAL)` **only** when `/proc/self/uid_map` maps a single UID range of length `1` and ACL xattrs are rejected by the backing FUSE/overlay mount), printing `"skipping ACL test: filesystem or user namespace disallows POSIX ACL setup ({e})"`, cleaning up `&root`, and returning cleanly. Any other errno still panics.

**Tests & Gate**
- Run `cargo test --locked -p millscale-io --test fidelity --release` and verify all 13 tests pass (`0 failed`).
- Record row `RV-01` in `design/development/ACCEPTANCE-MATRIX.md`.

---

### `RV-02` — Overlay, Inline-Edit & Modal Prompt Click Routing

**Problem**
1. In `crates/millscale-gui/src/app.rs:6285-6295`, `App::click` checks `if self.edit.is_some() { if !toolbar.contains(x, y) { self.commit_edit(); return; } }` **before** `if self.overlay != Overlay::None { self.overlay_click(x, y, ctrl); return; }`.
   - Opening `Overlay::Palette` (`EditTarget::Palette`), `Overlay::OpenWith` (`EditTarget::OpenWithSearch`), or `Overlay::Help` (`EditTarget::HelpSearch`) sets `self.edit = Some(...)`. Consequently:
     - Clicking `×` Close, clicking row `N`, or clicking outside `Palette` calls `commit_edit()` → `run_palette_selection()`, executing row `0` instead of closing or running row `N`.
     - Clicking `×` Close, clicking row `N`, or clicking outside `OpenWith` calls `commit_edit()` → `open_with_launch()`, launching row `0` instead of closing or launching row `N`.
     - Clicking `×` Close or `Customize` in `Help` is swallowed on the first click.
     - Clicking outside a modal prompt (`Rename`, `NewFolder`, `WorkspaceDelete`, `CompressZip`, etc.) commits and executes the operation instead of cancelling.
2. In `app.rs:8750-8857`, `overlay_click` for `Overlay::Trash`, `Overlay::ArchiveList`, `Overlay::ActionPick`, `Overlay::Discovery`, and `Overlay::OpenWith` omits `self.point_in_close(x, y)`, leaving the drawn `×` button in `dialog_head` dead.
3. When `self.x.w < 1080`, `toolbar_rects().filter` is `None` (`app.rs:9120-9130`), while `render::uses_modal_edit_prompt(EditTarget::Filter)` returns `false` (`render.rs:323-331`). Pressing `Ctrl+F` on any narrow or scaled window (`1.5×`–`2.5×` on 1600 px) traps keyboard input inside an invisible editor.

**Exact Changes**
1. **Shared modal prompt geometry & visibility** (`crates/millscale-gui/src/app.rs`, `crates/millscale-gui/src/render.rs`):
   - Add `pub fn edit_prompt_rect(&self) -> Rect` on `App`:
     ```rust
     pub fn edit_prompt_rect(&self) -> Rect {
         let w = 560.min((self.x.w as i32 - 48).max(200));
         let h = 168;
         Rect::new((self.x.w as i32 - w) / 2, (self.x.h as i32 - h) / 2, w, h)
     }
     pub fn edit_prompt_field_rect(&self) -> Rect {
         let r = self.edit_prompt_rect();
         Rect::new(r.x + 20, r.y + 78, r.w - 40, 38)
     }
     ```
   - Add `pub fn uses_modal_edit_prompt(&self, target: EditTarget) -> bool` on `App`:
     - Returns `false` for `EditTarget::Path`, `EditTarget::Palette`, `EditTarget::HelpSearch`, `EditTarget::KeyboardSearch`, `EditTarget::OpenWithSearch`.
     - For `EditTarget::Filter`: returns `self.toolbar_rects().filter.is_none_or(|r| r.w <= crate::theme::CONTROL_H)` (i.e. `false` when the full inline filter box is visible in the toolbar; `true` when the toolbar filter is absent or collapsed to an icon button).
     - Returns `true` for all other `EditTarget` variants.
   - In `render.rs`:
     - Replace `uses_modal_edit_prompt(edit.target)` with `app.uses_modal_edit_prompt(edit.target)`.
     - In `draw_edit_prompt`, use `let r = app.edit_prompt_rect();` and `let field = app.edit_prompt_field_rect();`.
     - Add the `(EditTarget::Filter, ...)` arm to `draw_edit_prompt`'s `(title, hint)` match: `("Filter this pane", "Case-insensitive substring over filenames. Leave empty to clear.")`.
     - Update the doc comment and footer text in `draw_edit_prompt` to `"Enter saves · Esc or outside click cancels"`.
2. **Add `App::cancel_edit(&mut self)`** (`app.rs`):
   - Clears `self.text_paste_pending = false;`.
   - Takes `let Some(edit) = self.edit.take() else { return; };`.
   - Restores live-mutated state when cancelled:
     - `EditTarget::Filter`: restores `tab.filter = edit.saved; tab.rebuild_view();`.
     - `EditTarget::HelpSearch`: restores `self.help_query = edit.saved;`.
     - `EditTarget::KeyboardSearch`: restores `self.settings_ui.kb_search = edit.saved;`.
     - All other targets: discards `edit` without running any command or `ops::Plan`.
   - Calls `self.invalidate_all();`.
   - Ensure the Escape handler for active `self.edit` delegates to this same `cancel_edit` logic (keeping `Overlay::Palette` and `Overlay::OpenWith` closing the whole overlay on Escape as they do today).
3. **Rewrite top of `App::click(&mut self, x: i32, y: i32, ctrl: bool, shift: bool)`** (`app.rs:6285`):
   - **Step A — Modal edit prompt active** (`if let Some(edit) = &self.edit && self.uses_modal_edit_prompt(edit.target)`):
     - Let `mr = self.edit_prompt_rect();`.
     - If `!mr.contains(x, y)`: call `self.cancel_edit();` and `return;`.
     - If `mr.contains(x, y)`: keep `self.edit` open (clear `select_all = false`), `self.invalidate_all()`, and `return;`.
   - **Step B — Overlay active** (`if self.overlay != Overlay::None`):
     - Call `self.overlay_click(x, y, ctrl);` and `return;`. (Never call `commit_edit()` before `overlay_click`!)
   - **Step C — Toolbar inline edit active** (`if self.edit.is_some()` — guaranteed here to be inline `EditTarget::Path` or wide inline `EditTarget::Filter` with `self.overlay == Overlay::None`):
     - Let `toolbar = self.chrome().toolbar;`.
     - If `!toolbar.contains(x, y)`: call `self.commit_edit(); return;`.
     - If `toolbar.contains(x, y)`: check if click is inside the active inline input rect (`tr.crumb` for `Path`, `tr.filter` for `Filter`). If inside: for `Filter` when `!filter.is_empty()` and click hits the clear `×` (`Rect::new(fr.right() - 26, fr.y + 8, 18, fr.h - 16)`), clear filter and `self.edit = None`; otherwise keep editing (`e.select_all = false; self.invalidate_all(); return;`). If clicking a *different* toolbar button while editing, call `self.commit_edit();` and fall through to `toolbar_tool_at`.
4. **Complete `App::overlay_click` hit-testing** (`app.rs:8663-8877`):
   - `Overlay::Palette`:
     - If `self.point_in_close(x, y)` or `!r.contains(x, y)`: `self.overlay = Overlay::None; self.edit = None; self.invalidate_all(); return;`.
     - For `(i, rr)` in `self.palette_row_rects(r)`: if `rr.contains(x, y)`: `self.palette.sel = self.palette.scroll + i; self.edit = None; self.run_palette_selection(); self.invalidate_all(); return;`.
     - Clicking inside the query box `Rect::new(r.x + 16, r.y + 60, r.w - 32, 40)` ensures `EditTarget::Palette` remains focused (`select_all = false`).
   - `Overlay::OpenWith`:
     - Let `r = self.open_with_rect();`.
     - If `self.point_in_close(x, y)` or `!r.contains(x, y)`: `self.open_with = None; self.edit = None; self.overlay = Overlay::None; self.invalidate_all(); return;`.
     - For `(i, rr)` in `self.open_with_rows(r)`: if `rr.contains(x, y)`: update `st.sel = scroll + i;`, set `self.edit = None;`, call `self.open_with_launch();`, and `return;`.
   - `Overlay::Help`:
     - Let `r = self.help_rect();`.
     - If `self.point_in_close(x, y)` or `!r.contains(x, y)`: `self.overlay = Overlay::None; self.edit = None; self.invalidate_all(); return;`.
     - Let `search = Rect::new(r.x + 20, r.y + 58, r.w - 40, 34);`.
     - If `!self.help_query.is_empty()` and `Rect::new(search.right() - 32, search.y, 32, search.h).contains(x, y)`: clear `self.help_query`, `self.help_scroll = 0`, reset `self.edit` text/cursor to empty, `self.invalidate_all()`, `return`.
     - If `search.contains(x, y)`: ensure `self.edit` is `Some(Edit { target: EditTarget::HelpSearch, text: self.help_query.clone(), cursor: self.help_query.chars().count(), saved: self.help_query.clone(), select_all: false })`, `self.invalidate_all()`, `return`.
     - Check `customize = Rect::new(r.right() - 224, r.bottom() - 46, 204, 32)`: open `Overlay::Settings` on `KEYBOARD_CAT`, set `self.edit = None`, `self.invalidate_all()`, `return`.
   - `Overlay::Settings` (`settings_click`):
     - If `self.edit.as_ref().is_some_and(|e| e.target == EditTarget::KeyboardSearch)`: if the click is NOT inside `self.keyboard_search_rect(body)`, commit `self.settings_ui.kb_search = edit.text` and set `self.edit = None`, then **continue** executing `settings_click` so category switches, profile buttons, action buttons, and `Close`/`×` act on the very first click.
   - `Overlay::Trash`, `Overlay::ArchiveList`, `Overlay::ActionPick`, `Overlay::Discovery`, `Overlay::Props`, `Overlay::Diagnostics`:
     - Check `if self.point_in_close(x, y)` at the top of each arm (and `!r.contains(x, y)` on `Props` and `Diagnostics` too):
       - `Trash`: `self.overlay = Overlay::None; self.trash = None; self.invalidate_all(); return;`
       - `ArchiveList`: if `let Some(h) = self.archive_list_handle.take() { h.cancel.store(true, Ordering::Relaxed); } self.archive_list = None; self.overlay = Overlay::None; self.invalidate_all(); return;`
       - `ActionPick`: `self.action_pick = None; self.overlay = Overlay::None; self.invalidate_all(); return;`
       - `Discovery`: `self.close_discovery(); return;`
       - `Props | Diagnostics`: `self.overlay = Overlay::None; self.props = None; self.show_metrics = false; self.invalidate_all(); return;`

**Required Unit Tests** (`crates/millscale-gui/src/app.rs` `mod tests`)
Add headless unit tests (constructing minimal state or helper methods without requiring an X11 display):
1. `palette_row_click_executes_clicked_row_and_backdrop_dismisses`: verify clicking row 2 selects and runs row 2 (not row 0), and clicking `point_in_close` or outside `palette_rect` closes `Overlay::Palette` with `edit == None` without running any command.
2. `open_with_close_and_backdrop_cancel_without_launching`: verify clicking `point_in_close` and clicking `(4, 4)` outside `open_with_rect` clear `open_with`, `edit`, and `overlay` without sending a launch request.
3. `help_close_and_customize_act_on_first_click_while_search_focused`: verify opening `Help` (`edit == Some(HelpSearch)`) and clicking `customize` switches to `Overlay::Settings` on click #1.
4. `modal_prompt_outside_click_cancels_instead_of_committing`: verify `EditTarget::NewFolder` with `"unwanted-dir"` is cancelled (no plan/confirmation) when clicking `(8, 8)` outside `edit_prompt_rect`.
5. `narrow_window_filter_uses_modal_prompt`: verify `uses_modal_edit_prompt(EditTarget::Filter)` is `false` at `w = 1400` and `true` at `w = 800`.

---

### `RV-03` — Native Wayland Scrolling, Partial Buffer Damage, Scale Sync & Input Parity

**Problem**
1. **Broken incremental scroll (`wayland.rs:512-516`)**: `App::scroll_by` calls `self.x.copy_area(...)` and only marks the newly exposed `delta` strip + scrollbar dirty. `Wayland::copy_area` is a no-op, leaving `self.state.fb` unshifted so ~90% of the pane freezes during scroll.
2. **Unconditional full-surface copy & `SlotPool` churn (`wayland.rs:631-691`)**: Every `flush()` copies all `w * h * 4` bytes (33 MiB at 4K) from `self.fb` into `SlotPool` and calls `damage_buffer(0, 0, w, h)` even when nothing was painted or only a small rect changed; `present()` also calls `SlotPool::new` whenever `self.buffer.is_none()` (every `configure` resize event) despite `sync_framebuffer` having already resized `self.pool`.
3. **Scale/resize desync (`wayland.rs:434-445, 704-715, 780-784`, `app.rs:5427-5436, 5555-5566, 12205`)**: `configure()` sets `physical_w = width * output_scale` (ignoring `--ui-scale` / Settings `ui_scale`), cropping `put_image` when `ui_scale > output_scale`; `ScaleChanged` resets window dimensions back to `self.args.w/h` instead of current surface size; live scale changes in Settings fail to update Wayland surface/logical size.
4. **Touchpad/axis scroll & side mouse buttons (`wayland.rs:947-978`, `app.rs:5445-5457`)**:
   - `if vertical.absolute > 0.0 { 1 } else { -1 }` maps `0.0` (touchpad stop / horizontal scroll) to `-1` (upward jump!) and turns every 120 Hz sub-pixel touchpad delta into a full `2 * row_h` jump.
   - Linux button codes `0x113` (`BTN_SIDE`) and `0x114` (`BTN_EXTRA`) are dropped with `_ => continue`, breaking mouse Back/Forward navigation and Settings button capture on Wayland.
5. **Unbounded Wayland clipboard/DnD pipe reads (`wayland.rs:385, 602`)**: `pipe.read_to_end(&mut data)` has no byte cap, unlike X11's `1 MiB` cap.

**Exact Changes**
1. **Implement `Wayland::copy_area` & damage rectangle tracking** (`crates/millscale-gui/src/wayland.rs`, `crates/millscale-gui/src/platform.rs`):
   - Change `platform::Window::copy_area(&mut self, ...)` (and `X11::copy_area(&self, ...)` stays compatible).
   - Add `damage: Option<(i32, i32, i32, i32)>` `(x0, y0, x1, y1)` (inclusive-exclusive physical bounds) to `wayland::State`, with helper:
     ```rust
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
     ```
   - Implement `Wayland::copy_area(&mut self, src_y: i32, dst_y: i32, x: i32, w: u32, h: u32)` (extract core logic into pure testable `fn copy_fb_area(fb: &mut [u32], fb_w: u32, fb_h: u32, src_y: i32, dst_y: i32, x: i32, w: i32, h: i32) -> Option<(i32, i32, i32, i32)>`):
     - Convert `src_y`, `dst_y`, `x`, `w`, `h` to physical pixels via `((v as f32) * self.state.scale.max(1.0)).round() as i32`.
     - Clamp against `(0..fb_w, 0..fb_h)` so both source and destination rows lie strictly within `fb`.
     - If `dst_y < src_y`, iterate `r in 0..ph`: `fb.copy_within(src_row..src_row + pw, dst_row)`.
     - If `dst_y > src_y`, iterate `r in (0..ph).rev()`: `fb.copy_within(src_row..src_row + pw, dst_row)`.
     - Call `self.state.add_damage(px, pdst_y, pw, ph)`.
   - In `Wayland::put_image`: write `0xff00_0000 | (px[...] & 0x00ff_ffff)` into `self.state.fb` and call `self.state.add_damage(fx, fy, fw, fh)`.
   - In `Wayland::flush`: only call `self.state.present(&self.qh)` when `self.state.configured && self.state.damage.is_some()`, then `self.conn.flush().ok()`.
   - In `State::present`:
     - Take `let Some((x0, y0, x1, y1)) = self.damage.take() else { return; };`.
     - **Delete** the `SlotPool::new` call inside `present()`. Instead, ensure `self.pool` size is at least `(w as usize * h as usize * 8).max(4096)` via `let _ = self.pool.resize(needed);`.
     - Track `buffer_initialized: bool` on `State` (set to `false` whenever `self.buffer` is replaced or reallocated). When `self.pool.canvas(buffer)` returns `Some(canvas)` and `self.buffer_initialized` is `true`, copy **only** rows `y0..y1`, columns `x0..x1` from `self.fb` into `canvas` (`u32::to_le_bytes()` directly produces `[B, G, R, A]` for `wl_shm::Format::Argb8888` on x86_64 little-endian!). When allocating a fresh buffer (`None` or `!self.buffer_initialized`), copy the full `self.fb` once and set `self.buffer_initialized = true`.
     - Call `self.window.wl_surface().damage_buffer(x0, y0, x1 - x0, y1 - y0);`, attach buffer, and commit.
2. **Unify Wayland scale & physical buffer sizing** (`wayland.rs`, `platform.rs`, `app.rs`):
   - Maintain on `wayland::State`:
     - `width: u16, height: u16`: surface-logical size from `xdg_toplevel::configure` (or initial `(width, height)` before first configure).
     - `output_scale: f32`: compositor `wl_surface::preferred_buffer_scale` / `scale_factor_changed` (`>= 1.0`).
     - `scale: f32`: effective application `ui_scale` (`1.0..=2.5`).
   - Add helper `State::recompute_buffer_dims(&mut self)`:
     - Let `app_w = (((self.width as f32) * self.output_scale) / self.scale.max(1.0)).round().max(1.0) as u32;`
     - Let `app_h = (((self.height as f32) * self.output_scale) / self.scale.max(1.0)).round().max(1.0) as u32;`
     - `self.physical_w = ((app_w as f32) * self.scale.max(1.0)).round().max(1.0) as u32;`
     - `self.physical_h = ((app_h as f32) * self.scale.max(1.0)).round().max(1.0) as u32;`
     - Expose `pub fn app_logical_size(&self) -> (u16, u16)` returning `(app_w.min(u16::MAX as u32) as u16, app_h.min(u16::MAX as u32) as u16)` on `Wayland` and `platform::Window`.
   - Call `recompute_buffer_dims()` + `sync_framebuffer()` inside `Wayland::set_scale`, `State::configure`, and `State::scale_factor_changed` (removing the broken `physical_w / factor` overwrite of `self.width` in `scale_factor_changed`!). Also mark full damage `(0, 0, fb_w, fb_h)` when `fb` is resized.
   - In `App`:
     - On `W::Configure`: set `(self.x.w, self.x.h) = self.x.app_logical_size().unwrap_or((width, height));`.
     - On `W::ScaleChanged(scale)`: when `self.cfg.ui_scale.is_none()`, set `self.ui_scale = (scale as f32).clamp(1.0, 2.5); self.x.set_scale(self.ui_scale);` and `(self.x.w, self.x.h) = self.x.app_logical_size()...` (do **not** reset to `self.args.w / self.args.h`!).
     - In `Settings → Appearance` display-scale change (`app.rs:12205`): after updating `self.ui_scale` and `self.x.set_scale(self.ui_scale)`, update `(self.x.w, self.x.h)`: on Wayland via `self.x.app_logical_size()`, and on X11 via `self.x.window_geometry().map(|(_, _, pw, ph)| (((pw as f32) / self.ui_scale).round().max(1.0) as u16, ((ph as f32) / self.ui_scale).round().max(1.0) as u16))`, reload `self.brand = BrandMark::load((28.0 * self.ui_scale).round() as u32)`, `self.content.bump_generation()`, and `self.invalidate_all()`.
   - Also translate Wayland pointer coordinates `(event.position.0, event.position.1)` in `PointerHandler::pointer_frame` and `DataDeviceHandler::{enter, motion}` from Wayland surface-local space to `App` logical space: multiply by `(self.output_scale / self.scale.max(1.0))` before `.round() as i32`! (At `output_scale == scale` the factor is `1.0`; with `--ui-scale 1.75` on a `1.0` output, surface `(0..1600)` maps accurately to `App` logical `(0..914)` so clicks hit the exact rendered buttons!)
3. **Fix Wayland axis accumulation & side mouse buttons** (`wayland.rs:940-980`, `app.rs:5445-5466`):
   - Extract testable `struct AxisAccumulator { v120: i32, px: f64 }` with `const AXIS_STEP_PX: f64 = 24.0;` and `fn feed(&mut self, absolute: f64, discrete: i32, value120: i32, stop: bool) -> i32`:
     - If `stop`: reset `self.v120 = 0; self.px = 0.0; return 0;`.
     - If `value120 != 0`: `self.v120 += value120; let steps = self.v120 / 120; self.v120 %= 120; return steps;`.
     - If `discrete != 0`: `return discrete;`.
     - If `absolute.abs() < f64::EPSILON`: `return 0;`.
     - Otherwise: `self.px += absolute; let steps = (self.px / AXIS_STEP_PX).trunc() as i32; self.px -= (steps as f64) * AXIS_STEP_PX; steps`.
   - Only push `Event::Axis { x, y, vertical: steps, ctrl: self.mods.ctrl }` when `steps != 0`. In `App::wheel`, when `ctrl` is `true`, pass `dir.signum()` to `self.zoom_thumbs(dir.signum())`.
   - Extract `pub fn map_linux_button(button: u32) -> Option<u8>`:
     - `0x110 => Some(1)` (left), `0x111 => Some(3)` (right), `0x112 => Some(2)` (middle), `0x113 => Some(8)` (side/back), `0x114 => Some(9)` (extra/forward), `b @ 0x115..=0x11f => Some(((b - 0x113) + 8).min(255) as u8)`, `_ => None`.
   - In `App::handle_wayland_event(W::PointerPress { x, y, button, ctrl, shift })`:
     - Check `if let Some(action) = self.settings_ui.mouse_capture { self.capture_mouse_button(action, button); return; }`.
     - Check `if self.overlay == Overlay::None && self.edit.is_none() && let Some(action) = mouse_navigation(button, self.cfg.mouse_back_button, self.cfg.mouse_forward_button) { match action { MouseNav::Back => self.run_command(Cmd::Back), MouseNav::Forward => self.run_command(Cmd::Forward) } return; }`.
     - Then match `1 => click`, `2 => middle_click`, `3 => context_click`.
4. **Bound Wayland clipboard & DnD pipe reads** (`wayland.rs:385, 602`):
   - Define `const MAX_PIPE_BYTES: u64 = 1 << 20;` (1 MiB, matching X11's `1 << 20` property read limit).
   - Replace `let _ = pipe.read_to_end(&mut data);` in both `ms-wl-paste` and `ms-wl-drop` with `let _ = (&mut pipe).take(MAX_PIPE_BYTES).read_to_end(&mut data);`.

**Required Unit Tests** (`crates/millscale-gui/src/wayland.rs` `mod tests`)
1. `copy_fb_area_shifts_up_and_down_without_aliasing`: verify scrolling down (`src_y > dst_y`) and scrolling up (`dst_y > src_y`) on a synthetic `10×10` framebuffer produce exact shifted rows and exact damage bounds.
2. `axis_accumulator_ignores_zero_stop_and_accumulates_touchpad_deltas`: verify `feed(0.0, 0, 0, true)` and `feed(0.0, 0, 0, false)` return `0` (never `-1`), six `4.0` px events emit `0, 0, 0, 0, 0, 1`, and `value120 = -60` twice emits `0, -1`.
3. `linux_mouse_buttons_map_side_buttons_to_x11_back_and_forward`: verify `0x110..=0x114` map to `1, 3, 2, 8, 9`.
4. `recompute_buffer_dims_matches_put_image_at_fractional_ui_scale`: verify at `width = 1600, height = 1000, output_scale = 1.0, scale = 1.75` and `scale = 2.5`, `((app_w as f32) * scale).round() as u32 == physical_w` so `put_image` never crops.

---

### `RV-04` — Responsive Multi-Pane Layout Clamping, Pane Chrome Clipping & Narrow Chrome

**Problem**
1. In `crates/millscale-gui/src/model.rs:723-804`, `LayoutNode::arrange` clamps `split` upward to `MIN_PANE_W` (`320`), leaving `area.w - split` starved (`108 px` at `2.5×` scale on 1600 px, or negative if `area.w < 320`). Because `draw_pane` (`render.rs:1231-1398`) only clips `lr`, right-anchored controls in the right pane (`TARGET →`, breadcrumb buttons, `"sort: name ↑"`) draw at `x < pr.x` directly over the left pane.
2. In `app.rs:9107` & `render.rs:955-965`, `palette_w = 96` is narrower than `32 + width("Commands")`, causing `"Commands"` to overflow its button border at `1.0×` scale.
3. In `app.rs:5240`, `fkey_rects()` drops `F9` and `F10` (`n = 8`) whenever `r.w < 1220`, and `toolbar_rects()` drops the Filter button completely below `w < 1080`.
4. In `app.rs:11148-11178`, `fit_detail_columns()` shrinks `Size`, `Type`, and `Modified` into unreadable `35 px` slivers (`"15...."`, `"Ty..."`) instead of progressively hiding optional columns.
5. `draw_sidebar()` neither clips to `c.sidebar` nor scrolls when Places + Bookmarks + Devices + Network exceed window height.

**Exact Changes**
1. **Proportional floor in `LayoutNode::arrange` and `LayoutNode::drag`** (`crates/millscale-gui/src/model.rs:714-908`):
   - In `LayoutNode::H`: compute `let eff_min_w = crate::theme::MIN_PANE_W.min(area.w / 2).max(1);` and clamp `split` to `[eff_min_w, (area.w - eff_min_w).max(eff_min_w)]`. Use the same `eff_min_w` in `LayoutNode::drag` so `eff_min_w as f32 / area.w.max(1) as f32 <= 0.5` never inverts `clamp(lo, hi)`!
   - In `LayoutNode::V`: compute `let eff_min_h = crate::theme::MIN_PANE_H.min(area.h / 2).max(1);` and clamp `split` to `[eff_min_h, (area.h - eff_min_h).max(eff_min_h)]` in both `arrange` and `drag`.
2. **Clip all of `draw_pane` to `pr` & guard narrow pane controls** (`crates/millscale-gui/src/render.rs:1231-1398`, `app.rs:5267-5300, 9142-9238`):
   - In `draw_pane`: call `p.clip(pr);` immediately after `p.stroke(pr, ...)` (line 1240). Before drawing the list body, call `p.unclip(); p.clip(pr.intersect(lr));`, and after the list body call `p.unclip(); p.clip(pr);` for `draw_scrollbar` and `draw_pane_footer`, ending `draw_pane` with `p.unclip();`.
   - In `App::pane_role`: if `pr.w < 176`, return `None`. If `pr.w < 260`, use width `80` (`Rect::new(pr.right() - 86, strip.y + (strip.h - 20) / 2, 80, 20)`) and short role `"TARGET"` instead of `"SET TARGET"` when `pr.w < 220`; otherwise keep `104`.
   - In `App::tab_layout_with`: compute `let right_limit = self.pane_role(id, pr).map(|(_, r)| r.x - 8).unwrap_or(strip.right() - 8);` and bound total tab + `+` button space to `(right_limit - (strip.x + 6) - 34).max(40)`, clamping per-tab width so tabs and `plus` never overlap the `ACTIVE` / `TARGET →` / `SET TARGET` badge.
   - In `draw_crumbs` & `crumb_hit_rects` / `pane_view_buttons` / `crumb_buttons`:
     - When `crumb.w < 220`, omit `list`/`grid` and `sort` label in the crumb bar (showing breadcrumbs + `refresh` + `dir`), and in `pane_click`/`crumb_click` skip hit-testing omitted buttons when `crumb.w < 220`.
     - When `220 <= crumb.w < 300`, omit `list`/`grid` in the crumb bar (keeping `refresh`, `sort`, `dir`).
   - In `draw_pane_footer` & `thumb_slider_rect`:
     - In `Detailed` mode, omit the right-side `"sort: ..."` text when `f.w < 240`.
     - In `Thumbs` mode, clamp `thumb_slider_rect` width to `(f.w - 64).clamp(44, 108)` and omit the slider when `f.w < 120`.
3. **Fix toolbar `"Commands"` width & compact Filter icon button** (`app.rs:9081-9133`, `render.rs:835-965`):
   - In `toolbar_rects`: change `let palette_w = if w >= 1180 { 114 } else { bs };`.
   - In `draw_toolbar`: when `r.w > 70`, draw `"Commands"` using `p.text_fit(p.m.type_.small, false, r.x + 32, p.base(r, p.m.type_.small), "Commands", r.w - 40, th::TEXT_DIM)`.
   - In `toolbar_rects`: when `w < 1080 && w >= 560`, set `r.filter = Some(Rect::new(rx - bs, y, bs, h)); rx -= bs + 4;` (an icon-sized `32×32` filter button).
   - In `draw_toolbar`: when `let Some(r) = tr.filter` has `r.w <= th::CONTROL_H`:
     - Let `active = !app.active_tab().map(|t| t.filter.as_str()).unwrap_or("").is_empty();` and `hot = app.hover == Hover::Tool(Tool::Filter);`.
     - Draw rounded background (`th::ORANGE_SOFT` if `active`, `th::HOVER` if `hot`, `th::PANE` otherwise), border (`th::ORANGE` if `active` else `th::BORDER`), and centered `Icon::Filter` (`th::ORANGE_TEXT` if `active` else `th::TEXT_DIM`). Clicking it triggers `Tool::Filter` → `Cmd::Filter` (which opens the modal filter prompt per `RV-02`!).
4. **Keep all 10 F-key buttons (`F1..F10`) in `fkey_rects()`** (`app.rs:5234-5251`, `render.rs:2025-2089`):
   - Set `let n = 10;` unconditionally in `fkey_rects()` (with `gap = if r.w >= 900 { 4 } else { 2 }`, `bw = ((r.w - 16 - gap * 9) / 10).max(24)`).
   - In `draw_fkeys`:
     - If `br.w >= 112`: draw icon + `"F{num}"` + `meta.short_label()` (`max_w = br.w - 52 - key_w`).
     - Else if `br.w >= 68`: omit icon, draw `"F{num}"` at `br.x + 8`, and `meta.short_label()` at `br.x + 8 + key_w + 6` with `max_w = br.w - 18 - key_w`.
     - Else (`br.w < 68`): draw `"F{num}"` centered in `br` via `p.text_center(...)`.
5. **Progressive column hiding in `fit_detail_columns`** (`app.rs:11148-11178`, `render.rs:1508-1616`):
   - Update `fit_detail_columns(lr_w, requested_name, size_req, type_req, date_req) -> (i32, i32, i32, i32)`:
     - Keep existing exact behavior whenever `lr_w - requested >= size_req + type_req + date_req` (wide panes untouched!).
     - Otherwise, with `name_floor = 160.min(lr_w * 55 / 100).max(1)` and `avail = (lr_w - name_floor).max(0)`:
       - If `avail >= 72 + 72 + 116` (`260`): allocate `size_w = 76`, `type_w = 72`, `date_w = (avail - 148).min(date_req)`, remainder to `name`.
       - Else if `avail >= 72 + 116` (`188`): drop `Type` (`type_w = 0`), allocate `size_w = 72`, `date_w = (avail - 72).min(date_req)`, remainder to `name`.
       - Else if `avail >= 72`: drop `Type` and `Modified` (`type_w = 0, date_w = 0`), allocate `size_w = avail.min(size_req)`, remainder to `name`.
       - Else: `(lr_w, 0, 0, 0)` (Name-only column).
   - In `draw_detailed` and `draw_detailed_header` (and `detail_boundaries` / `detail_col_at` hit-testing): skip drawing or hit-testing any column `i` (`1..=3`) where `cols[i].w == 0`!
6. **Scrollable, clipped sidebar** (`app.rs`, `render.rs:1152-1227`):
   - Add `pub sidebar_scroll: i32` to `App` (initialized to `0`).
   - Add `pub fn sidebar_content_height(&self) -> i32` and clamp `self.sidebar_scroll` to `0..=(content_h - c.sidebar.h).max(0)`.
   - Offset item `y` in `sidebar_layout()` by `- self.sidebar_scroll` so hit-testing, tooltips, drag-and-drop bookmark targets, and rendering automatically share one coordinate space.
   - In `draw_sidebar`: wrap item loop in `p.clip(s); ... p.unclip();` and draw a subtle `4 px` scrollbar thumb at `s.right() - 6` when `content_h > c.sidebar.h`.
   - In `App::wheel`: before checking `pane_rects()`, if `c.sidebar.w > 0 && c.sidebar.contains(x, y)`: adjust `self.sidebar_scroll = (self.sidebar_scroll + dir * 30).clamp(0, max_scroll)`, push `c.sidebar` to `self.dirty`, and `return`.

**Required Unit Tests**
1. `model::tests::layout_arrange_never_produces_negative_or_overlapping_panes_on_tiny_areas`: test `DualH`, `DualV`, `Triple`, and `Quad` at `area = 428×300`, `200×150`, and `64×64`; assert all leaf widths/heights `>= 1`, non-overlapping, and summing to `area`.
2. `app::tests::fkey_strip_keeps_all_ten_slots_at_narrow_widths`: test `fkey_rects()` at `w = 1600`, `914` (`1.75×`), and `640` (`2.5×`); assert `len() == 10` and `F10` is present and non-overlapping.
3. `app::tests::detail_columns_hide_cleanly_instead_of_truncating_below_minimums`: assert across `lr_w in 80..=1600` that `size_w == 0 || size_w >= 72`, `type_w == 0 || type_w >= 72`, `date_w == 0 || date_w >= 110`, and `name_w + size_w + type_w + date_w == lr_w`.

---

### `RV-05` — Theme Fidelity: Toolbar `LOGO_PLATE`, Alpha-Preserving Thumbnails & Zero-Lock Palette

**Problem**
1. `draw_toolbar()` (`render.rs:691-694`) draws `app.brand` directly onto `th::WINDOW` without `th::LOGO_PLATE`, making the silver outline mark vanish on `Light` theme (`#f3f5f7`).
2. `decode::full_decode()` (`crates/millscale-content/src/decode.rs:270-278`) composites RGBA alpha over hardcoded `#141417` inside the decoder worker and stores the baked dark background into `DiskCache`, leaving black rectangles behind transparent PNG/WebP/GIF thumbnails on `Light`, `MidnightCommander`, and `Nordic` themes.
3. `theme::map()` acquires `ACTIVE.read()` on every primitive call, and `Canvas::line`, `stroke_rect`, `fill_round_rect`, `stroke_round_rect`, and `fill_tri` call `theme::map(c)` and then pass the already-mapped `Px` into `fill_rect()`, which calls `theme::map(c)` a **second** time (per pixel in `line()`, and a double-remap bug if any palette value matches a Graphite token).

**Exact Changes**
1. **Draw `LOGO_PLATE` behind the toolbar brand mark** (`crates/millscale-gui/src/render.rs:691-695`):
   ```rust
   if let Some(b) = &app.brand {
       let plate = Rect::new(9, r.y + (r.h - 34) / 2, 34, 34);
       p.round(plate, th::RADIUS_SMALL, th::LOGO_PLATE);
       p.stroke_round(plate, th::RADIUS_SMALL, th::BORDER, 1);
       let (bw, bh) = p.image_size(b.w, b.h);
       let bx = plate.x + (plate.w - bw).max(0) / 2;
       let by = plate.y + (plate.h - bh).max(0) / 2;
       p.blit_rgba(bx, by, &b.px, b.w, b.h);
   }
   ```
   (Note: using `p.image_size(b.w, b.h)` also fixes centering of `app.brand` at `ui_scale > 1.0`, since `b.w`/`b.h` are physical `(28.0 * ui_scale).round()` while `blit_rgba` takes logical `(x, y)`!)
2. **Preserve straight alpha (`0xAARRGGBB`) through `decode.rs`, `worker.rs`, `DiskCache` (`VERSION = 9`), and `Canvas::blit_scaled`**:
   - **Pixel contract for `ThumbPx` / `Decoded::px` / `worker::Outcome::px` / `DiskCache`**:
     - Bits `24..32` store straight alpha `A` (`0x00` = transparent, `0xFF` = opaque); bits `0..24` store `0x00RRGGBB`.
   - In `crates/millscale-content/src/decode.rs`:
     - Introduce `enum RawPixels { Rgb(Vec<u8>), Rgba(Vec<u8>) }`.
     - `exif_thumb` and `jpeg_scaled` return `RawPixels::Rgb(...)`.
     - `full_decode` checks `img.color().has_alpha()`: if `false`, `RawPixels::Rgb(img.to_rgb8().into_raw())`; if `true`, `RawPixels::Rgba(img.to_rgba8().into_raw())` (**remove** the `(0x14, 0x14, 0x17)` compositing loop).
     - Update `resize(src: RawPixels, sw: u32, sh: u32, tw: u32, th: u32, q: Quality) -> Result<Vec<u32>, DecodeError>`:
       - For `RawPixels::Rgb(rgb)`: resize with `PixelType::U8x3` as today, and pack each pixel as `0xFF00_0000 | ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | (c[2] as u32)`.
       - For `RawPixels::Rgba(rgba)`: if `(sw, sh) != (tw, th)`, construct `let mut s = Image::from_vec_u8(sw, sh, rgba, PixelType::U8x4)...`, premultiply alpha via `let mul_div = fast_image_resize::MulDiv::default(); mul_div.multiply_alpha_inplace(&mut s)...`, resize into `let mut d = Image::new(tw, th, PixelType::U8x4)` with `q.alg()`, un-premultiply via `mul_div.divide_alpha_inplace(&mut d)...`, and pack each 4-byte chunk as `((c[3] as u32) << 24) | ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | (c[2] as u32)`.
   - In `crates/millscale-content/src/worker.rs` (video thumbnail RGB packing in `run_job`): pack each 3-byte RGB pixel with `0xFF00_0000 | ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | (c[2] as u32)`.
   - In `crates/millscale-content/src/cache.rs`: bump `const VERSION: u16 = 9;` (from `8`) so any legacy cached entries lacking alpha (`0x00RRGGBB` or baked `#141417`) automatically fail version check, self-heal, and regenerate cleanly.
   - In `crates/millscale-gui/src/gfx.rs` (`Canvas::blit_scaled`):
     ```rust
     let sp = src[srow + sx];
     let a = (sp >> 24) as u8;
     if a == 255 {
         self.px[drow + xx as usize] = sp & 0x00ff_ffff;
     } else if a != 0 {
         let dst = self.px[drow + xx as usize];
         self.px[drow + xx as usize] = blend(dst, sp & 0x00ff_ffff, a);
     }
     ```
3. **Frame-snapshotted `Palette` & single-mapping in `Canvas` / `Fonts`** (`theme.rs`, `gfx.rs`, `app.rs`):
   - Add `pub fn map(&self, c: Px) -> Px` directly on `theme::Palette` (containing the `match c { WINDOW => self.window, ... }` table), and make `theme::map(c)` delegate to `current().map(c)`.
   - Add `pub palette: theme::Palette` field to `gfx::Canvas` (initialized to `theme::current()` in `Canvas::new()`, and updated via `self.canvas.palette = theme::current();` once at the top of `App::present_pending()`).
   - In `Canvas`:
     - Add private `fn fill_rect_raw(&mut self, x: i32, y: i32, w: i32, h: i32, mapped: Px)` and `fn stroke_rect_raw(&mut self, x: i32, y: i32, w: i32, h: i32, t: i32, mapped: Px)` that do **not** call `self.palette.map(...)`.
     - Public `fill`, `fill_rect`, `blend_rect`, `line`, `stroke_rect`, `fill_circle`, `ring`, `fill_round_rect`, `stroke_round_rect`, and `fill_tri` each call `let c = self.palette.map(c);` **once** at entry and call `fill_rect_raw` / `stroke_rect_raw` / `blend_at` internally.
     - In `Fonts::draw`: map `let color = cv.palette.map(color);` once at entry instead of calling `theme::map(color)`.

**Required Unit Tests**
1. `millscale_content` (`decode.rs` / `cache.rs`): create a synthetic `16×16` RGBA PNG in a temp dir (left half `(255, 0, 0, 255)`, right half `(0, 0, 0, 0)`), decode via `decode::decode(..., 8, 8, Quality::Thumb)`, assert left pixels have `px >> 24 == 0xff` and right pixels have `px >> 24 == 0x00`, and verify round-trip through `DiskCache` at `VERSION == 9` preserves `0x00` and `0xff` alpha bytes.
2. `gfx::tests`: verify `Canvas::blit_scaled` onto a white `0x00ffffff` canvas leaves `a == 0` pixels `0x00ffffff`, sets `a == 255` red pixels to `0x00ff0000`, and blends `a == 128` pixels accurately; verify `Canvas::stroke_rect` and `Canvas::line` map semantic tokens **once** even if a custom `Palette` maps `BORDER` to `PANE` (no chained `BORDER -> PANE -> p.pane` double translation).

---

### `RV-06` — Viewer Polish, Monospace Font, Bounded 1/16 px Glyph Cache & Input Sanitization

**Problem**
1. `Fonts` (`gfx.rs:601-626`) loads only proportional sans faces, so `Style::Diagram` (Unicode box-drawing output from `mermaid-text`) and `Style::Code` misalign horizontally in Quick Look / `F3` Viewer.
2. `Fonts::glyph` (`gfx.rs:629`) keys `cache` by `(size_px as u16, ...)` — truncating fractional scaled font sizes (e.g. `13.20` and `13.75` both collide on `13`) — has no capacity bound on `cache`, and passes literal `\t` to `fontdue::Font::rasterize` (producing missing-glyph boxes/advances).
3. `draw_quick` (`render.rs:2946-3057`) uses fixed `line_h = 16` regardless of `TextScale`, ignores the `truncated: bool` flag on 512 KiB previews, draws no scrollbar, and paints the mode hint directly over the bottom line of text.
4. `textview::highlight_line` (`textview.rs:408`) advances `i += 2` after `b'\\'`, landing mid-codepoint if `\` precedes a multi-byte UTF-8 char.
5. `paste_into_edit` (`app.rs:7710`) inserts raw multiline/control/megabyte strings into single-line `Edit`, and `Filter`, `Palette`, `KeyboardSearch`, `HelpSearch`, `OpenWithSearch`, and `draw_edit_prompt` do not scroll/ellipsize around `edit.cursor` (`ellipsize_around`).

**Exact Changes**
1. **Monospace font + 1/16 px quantized bounded glyph cache + tab expansion** (`crates/millscale-gui/src/gfx.rs`, `render.rs`):
   - Add `#[derive(Clone, Copy, PartialEq, Eq, Hash)] pub enum Face { Regular = 0, Bold = 1, Mono = 2 }`.
   - Add `pub mono: fontdue::Font` to `Fonts`. Extend `KNOWN` with `"/usr/share/fonts/dejavu-sans-mono-fonts/"`, `"/usr/share/fonts/liberation-mono-fonts/"`, `"/usr/share/fonts/truetype/liberation2/"`. Load `find_font(&["DejaVuSansMono.ttf", "LiberationMono-Regular.ttf", "NotoSansMono-Regular.ttf", "FreeMono.ttf"])`, falling back cleanly to a clone of `regular` bytes if none is found.
   - Change `Fonts::cache` key to `(u16, u8, u32)` where key `.0 = (size_px.clamp(1.0, 2048.0) * 16.0).round() as u16`, `.1 = face as u8`, `.2 = ch as u32`.
   - Enforce `const MAX_GLYPH_CACHE: usize = 8192;`: in `Fonts::glyph`, before inserting a miss, `if self.cache.len() >= MAX_GLYPH_CACHE { self.cache.clear(); }`.
   - Expand `'\t'` to 4 `' '` spaces in `Fonts::width_face`, `Fonts::draw_face`, and `Fonts::draw_fit_face` without heap allocation when no `'\t'` is present (`if !s.contains('\t')` fast path!).
   - Expose `Pen::mono_text`, `Pen::mono_text_fit`, `Pen::mono_width` alongside existing `text`/`text_fit`/`width`.
2. **Viewer (`draw_quick` in `render.rs:2946-3057` & `quick_text_line_at` / `quick_scroll` in `app.rs`)**:
   - Add `pub fn quick_line_h(&self) -> i32` on `App`: `((self.metrics.type_.small * 1.42).round() as i32).max(16)`. Use `app.quick_line_h()` in both `draw_quick` and `App::quick_text_line_at` so drag-selection hitboxes match rendered lines at every `TextScale`.
   - Reserve `const FOOTER_BAR_H: i32 = 22;` at the bottom of `img_area`: set `let text_area = Rect::new(img_area.x + 1, img_area.y + 1, img_area.w - 2, (img_area.h - FOOTER_BAR_H - 2).max(16));`, compute `max_lines = ((text_area.h - 8) / line_h).max(1) as usize`, and clip text drawing to `text_area`.
   - Render `Style::Diagram` and `Style::Code` lines (and JSON tree/formatted lines) with `Face::Mono` (`Pen::mono_width` / `Pen::mono_text_fit`, leaving `14 px` right margin for scrollbar when `lines.len() > max_lines`), and `Heading`/`Body`/`Bullet`/`Quote`/`Error` with proportional `Regular`/`Bold` (`Heading` using `p.m.type_.body` bold).
   - Draw a vertical scrollbar track + thumb (`w = 8`, `x = text_area.right() - 10`) inside `text_area` whenever `lines.len() > max_lines`.
   - Read `Some(Ok((text, truncated)))` (stop discarding `truncated`!). Draw a `FOOTER_BAR_H` bar at the bottom of `img_area` (`p.fill(img_area.x + 1, img_area.bottom() - FOOTER_BAR_H, img_area.w - 2, FOOTER_BAR_H - 1, th::PANE_ALT)` + top `1 px` `th::BORDER` line), appending `" · truncated at 512 KiB"` to `label` when `truncated` is `true`!
   - Also fix `App::quick_scroll`, `wheel` on `Overlay::Quick`, and `quick_copy`: resolve the active line slice (`raw_lines` vs `doc.tree` vs `doc.lines`) via a shared helper `fn quick_active_line_count(&self) -> usize` instead of hardcoding `doc.lines.len()`, which was wrong when viewing `doc.tree` (JSON tree can have more or fewer lines than pretty JSON!).
3. **UTF-8 safe string escape lexing in `textview::highlight_line`** (`crates/millscale-gui/src/textview.rs:408-411`):
   - Replace `if bytes[i] == b'\\' { i += 2; continue; }` with:
     ```rust
     if bytes[i] == b'\\' {
         i += 1;
         if i < text.len() {
             i += text[i..].chars().next().map(char::len_utf8).unwrap_or(1);
         }
         continue;
     }
     ```
4. **Single-line `Edit` paste sanitization, cap & `ellipsize_around` caret scrolling** (`app.rs:7710`, `render.rs`):
   - Add `pub const MAX_EDIT_CHARS: usize = 4096;` and pure function `pub fn sanitize_edit_input(raw: &str) -> String`:
     - Trim trailing `\r` and `\n` (`raw.trim_end_matches(['\r', '\n'])`), replace any remaining `\r`, `\n`, or `\t` with `' '`, and filter out any remaining `c.is_control()`.
   - In `paste_into_edit` (and `edit_key` character insertion): sanitize with `sanitize_edit_input`, and cap inserted chars to `MAX_EDIT_CHARS.saturating_sub(edit.text.chars().count())`.
   - Apply `ellipsize_around(p, size, text, cursor, max_w)` + visible `th::FOCUS` 1px caret consistently in `draw_edit_prompt`, `draw_toolbar` (`Filter`), `draw_palette`, `draw_help` (`HelpSearch`), `draw_keyboard_settings` (`KeyboardSearch`), and `draw_open_with` (`OpenWithSearch`).

**Required Unit Tests**
1. `gfx::tests::glyph_cache_distinguishes_fractional_scaled_sizes_and_bounds_capacity`: rasterize `'M'` at `13.125` (`10.5 * 1.25`) and `13.75` (`11.0 * 1.25`); assert distinct cache entries, verify tab `'a\tb'` width equals `'a    b'`, and verify inserting >8192 distinct `(size, char)` pairs keeps `cache.len() <= 8192`.
2. `gfx::tests::monospace_face_gives_equal_advance_to_box_drawing_and_ascii`: assert `mono` advances of `'─'`, `'│'`, `'┌'`, `'A'`, and `' '` are equal (when a system mono TTF is loaded).
3. `textview::tests::highlight_line_handles_escaped_multibyte_utf8_safely`: test `"let s = \"\\é\\😀\\\"\"; // ok"` without panicking on slice boundaries and classifying the full string token accurately.
4. `app::tests::sanitize_edit_input_strips_newlines_tabs_and_control_bytes`: verify `"foo\nbar\r\nbaz\x07\n"` becomes `"foo bar baz"` and caps length at `MAX_EDIT_CHARS`.

---

### `RV-07` — 4K Partial Damage, Scene Culling & `O(1)` Selection Byte Accounting

**Problem**
1. `handle_content()` (`app.rs:10328-10330, 10358-10360`) calls `self.dirty_tab_entry(key, entry)` and then **immediately** `self.invalidate_all()`, forcing full-window software repaints + ~33 MiB `XPutImage` uploads on every completed thumbnail (causing the ~80 ms p50 4K gallery frame-time miss in `design/PERFORMANCE.md`).
2. `dirty_tab_entry()` (`app.rs:10368`) scans all `N` elements of `tab.view` linearly instead of only the visible viewport items, and `hover_change()` (`app.rs:5774-5778`) calls `self.invalidate_all()` on every row-to-row mouse motion.
3. During partial repaints (e.g. 2 dirty rects per scroll frame), `present_pending()` runs `render::scene()` per rect without culling off-damage regions; `fill_round_rect`, `stroke_round_rect`, `fill_circle`, and `ring` run 64-sample float loops before checking `self.clip`; and `draw_pane_footer()` calls `tab.selected_bytes()` (iterating up to 1M `BTreeSet` entries) on every rect even when the footer is outside the damage rect.

**Exact Changes**
1. **Fix `handle_content()` damage granularity & `dirty_tab_entry` complexity** (`crates/millscale-gui/src/app.rs:10325-10374`):
   - Remove the unconditional `self.invalidate_all();` in both `Outcome::Ready` and `Outcome::Retry` / `Outcome::Failed`.
   - Instead:
     ```rust
     if is_preview
         || matches!(
             self.overlay,
             Overlay::Quick | Overlay::Props | Overlay::Diagnostics | Overlay::Settings
         )
     {
         self.invalidate_all();
     } else {
         self.dirty_tab_entry(key, entry);
         if let Some(p) = self.pane_of_tab(key) {
             self.dirty.push(self.pane_footer_rect(p));
         }
         self.dirty.push(self.chrome().status);
     }
     ```
   - Rewrite `dirty_tab_entry(key, entry)` to inspect **only** visible items (`O(visible)` instead of `O(N)`):
     ```rust
     fn dirty_tab_entry(&mut self, key: TabId, entry: usize) {
         let Some(pane_id) = self.pane_of_tab(key) else { return };
         if self.pane(pane_id).map(|p| p.tab().key) != Some(key) {
             return;
         }
         let mut vis = Vec::new();
         self.visible_items(pane_id, &mut vis);
         let found = self
             .pane(pane_id)
             .map(|p| p.tab())
             .and_then(|tab| vis.into_iter().find(|&item| tab.entry(item) as usize == entry));
         if let Some(item) = found {
             self.dirty_rows(pane_id, item);
         }
     }
     ```
2. **Row/Cell hover partial invalidation** (`app.rs:5774-5779`):
   - Add `fn hover_uses_tooltip(h: Hover) -> bool` returning `true` for the exact variants matched in `render::draw_tooltip` (`Tool`, `Fkey`, `PaneView`, `ThumbSlider`, `Refresh`, `SortLabel`, `SortDir`, `Diagnostics`, `Sidebar`, `Scrollbar`, `TabClose`, `NewTab`).
   - Add `fn dirty_hover_item(&mut self, h: Hover)` that calls `dirty_rows(pane_id, item)` when `h` is `Hover::Row(tab_key, item)` or `Hover::Cell(tab_key, item)`.
   - In `hover_change(&mut self, h: Hover)`: when `self.hover != h`, if `self.overlay == Overlay::None && self.edit.is_none() && !hover_uses_tooltip(self.hover) && !hover_uses_tooltip(h)` and both `self.hover` and `h` match `Hover::None | Hover::Row(_, _) | Hover::Cell(_, _)`: call `let old = self.hover; self.hover = h; self.dirty_hover_item(old); self.dirty_hover_item(h);` instead of `self.invalidate_all()`!
3. **Early clip rejection in `gfx::Canvas` & region culling in `render::scene`** (`gfx.rs`, `render.rs`, `app.rs`):
   - In `gfx.rs`: add early bounding-box clip guards at the top of:
     - `fill_circle(cx, cy, r, c)`: `if cx + r < self.clip.0 || cy + r < self.clip.1 || cx - r >= self.clip.2 || cy - r >= self.clip.3 { return; }`
     - `ring(cx, cy, r, t, c)`: `if cx + r + 1 < self.clip.0 || cy + r + 1 < self.clip.1 || cx - r - 1 >= self.clip.2 || cy - r - 1 >= self.clip.3 { return; }`
     - `fill_round_rect(x, y, w, h, r, c)` and `stroke_round_rect(x, y, w, h, r, t, c)`: `if x + w <= self.clip.0 || y + h <= self.clip.1 || x >= self.clip.2 || y >= self.clip.3 { return; }`, plus per-corner clip guard `if ox + r > self.clip.0 && oy + r > self.clip.1 && ox < self.clip.2 && oy < self.clip.3` before the `AA` loop!
   - Add `pub fn intersects(&self, r: Rect) -> bool` on `render::Pen`:
     ```rust
     #[inline]
     pub fn intersects(&self, r: Rect) -> bool {
         if r.w <= 0 || r.h <= 0 {
             return false;
         }
         let x0 = self.px(r.x) - self.ox;
         let y0 = self.px(r.y) - self.oy;
         let x1 = x0 + self.px(r.w);
         let y1 = y0 + self.px(r.h);
         x1 > self.cv.clip.0 && y1 > self.cv.clip.1 && x0 < self.cv.clip.2 && y0 < self.cv.clip.3
     }
     ```
   - In `render::scene` (when `app.overlay == Overlay::None && app.edit.as_ref().is_none_or(|e| !app.uses_modal_edit_prompt(e.target)) && app.settings_ui.mouse_capture.is_none()`):
     - Guard `draw_toolbar` with `if p.intersects(chrome.toolbar)`.
     - Guard `draw_sidebar` with `if chrome.sidebar.w > 0 && p.intersects(chrome.sidebar)`.
     - Guard each `draw_pane(app, p, *id, *r)` with `if p.intersects(*r)`, and inside `draw_pane` guard `strip`, `crumb`, `lr`, `draw_scrollbar`, and `draw_pane_footer` with `p.intersects(...)`.
     - Guard each divider, `draw_fkeys`, and `draw_status` with `p.intersects(...)`.
   - Coalesce overlapping or touching rects in `App::present_pending` (`rects` deduplication/merge when `r1.intersect(r2)` is non-empty) before rendering.
4. **Cache `selected_bytes` on `Tab`** (`crates/millscale-gui/src/model.rs`, `app.rs`):
   - Add `selected_bytes_cached: std::cell::Cell<Option<u64>>` to `Tab` (initialized to `Cell::new(Some(0))`).
   - Add `pub fn invalidate_selected_bytes(&self) { self.selected_bytes_cached.set(None); }`, called whenever `self.selected` or `self.meta` mutates (`install`, `rebuild_view`, `select_cursor`, `set_cursor`, `select_all`, `toggle_selection`, `invert_selection`, `click` ctrl/shift selection changes, and `Msg::Meta` when an updated `idx` is in `tab.selected`).
   - In `Tab::selected_bytes(&self) -> u64`: return cached `Some(v)` in `O(1)`, otherwise compute the sum once, store `Some(sum)`, and return it.

**Required Unit Tests**
1. `app::tests::thumbnail_completion_dirties_cell_without_full_window_invalidation`: simulate `handle_content(Msg { outcome: Outcome::Ready { ... } })` in browse mode (`Overlay::None`, `!is_preview`); assert `!app.dirty_all` and `!app.dirty.is_empty()`.
2. `app::tests::row_hover_motion_dirties_only_affected_rows`: move hover from `Hover::Row(k, 0)` to `Hover::Row(k, 1)` with `Overlay::None`; assert `!app.dirty_all` and `app.dirty.len() == 2`.
3. `model::tests::selected_bytes_cache_stays_exact_across_selection_and_meta_updates`: verify `select_all`, `toggle_selection`, `invert_selection`, and `Meta` updates always return exact byte sums while caching repeated reads.

---

### `RV-08` — Thumbnail Resize Re-Queue & Drag-Slider Debouncing

**Problem**
1. In `app.rs:9737-9744`, when `cell_w` changes (window resize or divider drag), `schedule_work()` changes `ThumbState::Ready` to `ThumbState::Queued`, but line `9827` skips all entries where `t.thumbs[e] != ThumbState::None` — leaving resized thumbnails stranded at stale resolution until a large scroll occurs.
2. In `app.rs:5872-5885` and `model.rs:590-603`, dragging `Drag::ThumbSlider` calls `tab.set_thumb_box()` on every 1 px motion event, wiping `thumb_img` to `None` (flashing `"Decoding…"` placeholders) and submitting intermediate decode sizes (`151×113`, `152×114`, …) into workers and `DiskCache` without bumping `generation`.

**Exact Changes**
1. **Separate live slider preview from decode invalidation on `Tab`** (`crates/millscale-gui/src/model.rs:590-603`):
   - Add `pub fn set_thumb_box_preview(&mut self, w: i32, h: i32, preset: ThumbSize)`: clamps and updates `self.thumb_w`, `self.thumb_h`, and `self.thumb` **without** clearing `self.thumb_img` or changing `self.thumbs`, so existing decoded thumbnails scale smoothly during an interactive drag.
   - Update `pub fn set_thumb_box(&mut self, w: i32, h: i32, preset: ThumbSize)`: when `(w, h)` changes, update `self.thumb_w`, `self.thumb_h`, `self.last_thumb_w = 0`, reset `self.thumbs.fill(ThumbState::None)`, `self.retry_at.fill(None)`, `self.attempts.fill(0)`, **and keep `self.thumb_img` intact** (instead of setting `*i = None`!) so old thumbnails remain visible in-slot until each new native-size `Outcome::Ready` overwrites `thumb_img[entry]`! (Still clear `thumb_img` on `invalidate_video_thumbs` when `frame_pct` changes so stale video timestamps aren't shown.)
2. **Fix `Drag::ThumbSlider`, `Drag::Divider`, and `schedule_work` resize re-queue** (`app.rs:5872-5894`, `app.rs` `end_drag`, `app.rs:9729-9745`):
   - In `App::motion` (`Drag::ThumbSlider`): call `tab.set_thumb_box_preview(w, h, preset)` and dirty only that pane (`if let Some(pr) = self.pane_rect(pane) { self.dirty.push(pr); }`) — zero decode submissions during drag!
   - In `App::end_drag`: if ending `Drag::ThumbSlider { pane, .. }` or `Drag::Divider { .. }`: reset `t.last_thumb_w = 0` on affected `Mode::Thumbs` tabs so the next `schedule_work()` pass re-queues native-size decodes once at the settled geometry.
   - In `App::schedule_work()` (`app.rs:9729-9745`):
     - Skip the `t.last_thumb_w != tw` re-queue loop while `matches!(self.drag, Some(Drag::ThumbSlider { .. } | Drag::Divider { .. }))`.
     - Otherwise, when `t.mode == Mode::Thumbs && t.last_thumb_w != tw`: set `t.last_thumb_w = tw`, reset every `ThumbState::Ready | ThumbState::Queued | ThumbState::Failed` entry in `t.thumbs` to **`ThumbState::None`** (keeping `t.thumb_img` visible!), reset `t.attempts.fill(0)` and `t.retry_at.fill(None)`, and call `self.content.bump_generation()` once after the loop if any tab changed width!
   - Also in `zoom_thumbs()` (`Ctrl+wheel` / `Ctrl+Plus` / `Ctrl+Minus` / `Ctrl+0`): call `self.content.bump_generation()` whenever `(w, h)` changes so superseded zoom-step jobs in the content queue are abandoned immediately before touching disk.

**Required Unit Tests**
1. `model::tests::set_thumb_box_keeps_existing_pixels_until_replacement_and_resets_state_to_none`: populate `thumb_img[0] = Some(...)` and `thumbs[0] = ThumbState::Ready`, call `set_thumb_box(240, 180, ThumbSize::Xxl)`, assert `thumbs[0] == ThumbState::None` and `thumb_img[0].is_some()`.
2. `model::tests::set_thumb_box_preview_leaves_thumb_states_untouched_during_drag`: assert `set_thumb_box_preview` updates `(thumb_w, thumb_h)` while keeping `thumbs[0] == ThumbState::Ready`.

---

### `RV-09` — Priority Content Scheduler, Terminal Failures & Decode-Path Telemetry

**Problem**
1. `millscale_content::Engine` (`crates/millscale-content/src/engine.rs:107, 269-270`) never reads `Request::priority` (`0` visible, `1` prefetch, `2` preview); all requests enter a FIFO `mpsc::channel`, violating `SPEC.md:68` ("Visible requests precede bounded directional prefetch; explicit preview priority must not starve other panes").
2. `app.rs:9758, 9790` completely halts gallery thumbnail scheduling across all panes for as long as `Overlay::Quick` is open, even after the preview image has finished decoding.
3. `engine.rs:630-648` emits `Outcome::Retry` for permanently unsupported/oversized/malformed media and `app.rs:10341-10350` retries them forever at idle with no attempt ceiling, violating `SPEC.md:80`.
4. `engine.rs:594` unconditionally increments `stats.full` on every worker decode instead of matching `v.decode_path`, leaving `stats.from_exif` and `stats.jpeg_scaled` permanently `0`.

**Exact Changes**
1. **3-tier `PriorityQueue` in `millscale_content::Engine`** (`crates/millscale-content/src/engine.rs`):
   - Replace `mpsc::channel::<Request>()` with `Arc<(Mutex<PriorityQueue>, Condvar)>`:
     ```rust
     #[derive(Default)]
     struct PriorityQueue {
         preview: std::collections::VecDeque<Request>, // priority >= 2
         visible: std::collections::VecDeque<Request>, // priority == 0
         prefetch: std::collections::VecDeque<Request>, // priority == 1
         closed: bool,
     }
     ```
   - `PriorityQueue::push(&mut self, req: Request)` routes `2.. => preview`, `0 => visible`, `1 => prefetch`.
   - `PriorityQueue::pop(&mut self) -> Option<Request>` pops `preview.pop_front().or_else(|| visible.pop_front()).or_else(|| prefetch.pop_front())`.
   - Workers wait on `Condvar` while `!q.closed && q.is_empty()`, exiting cleanly when `q.closed && q.is_empty()`. `Engine::shutdown` and `Drop for Engine` set `q.closed = true` and `cv.notify_all()`.
2. **Allow non-starving background gallery work once Quick Look preview is ready** (`app.rs:9758, 9790`):
   - Define `let preview_busy = self.overlay == Overlay::Quick && self.quick.as_ref().is_some_and(|q| self.pending_preview.contains_key(&q.tab_key));`.
   - Replace `self.overlay == Overlay::Quick` in `schedule_work` lines `9758` and `9790` with `preview_busy`. While Quick Look is actively decoding its preview, gallery submissions pause; as soon as the preview finishes (or for text Quick Look), visible panes resume normal thumbnailing, and if the user presses Left/Right in Quick Look, the `priority = 2` preview jumps to the front of `PriorityQueue` ahead of any `visible`/`prefetch` jobs!
3. **Distinguish terminal `Outcome::Failed` from transient `Outcome::Retry` & cap attempts** (`engine.rs`, `model.rs`, `app.rs`):
   - Add `ThumbState::Failed` to `model::ThumbState` (`None`, `Queued`, `Ready`, `Failed`).
   - Add `Outcome::Failed { reason: String }` to `millscale_content::Outcome`.
   - In `engine.rs` (`Err(WorkerError::Decode(e))` arm, lines `630-648`):
     - Check transient I/O / race cases: `let transient = e.starts_with("io:") || e.contains("source changed before decode");`.
     - If `transient`: emit `Outcome::Retry { reason: e, after: Duration::from_secs(5), attempts_hint: 1 }`.
     - Otherwise (`unsupported`, `too large`, `malformed`, `decode:`, `budget:`, `symlink`, `not a regular file`): emit **`Outcome::Failed { reason: e }`**!
   - In `app.rs` (`handle_content`):
     - Define `pub const MAX_THUMB_ATTEMPTS: u8 = 4;`.
     - On `Outcome::Failed { reason }`: intern `reason`, set `tab.thumbs[entry] = ThumbState::Failed`, `tab.retry_at[entry] = None`, update `last_failure`, and dirty the cell (renders `"Unavailable"` with the exact reason in caption/Properties/Quick Look, and **never** re-submits at idle!).
     - On `Outcome::Retry { reason, after, attempts_hint }`: increment `tab.attempts[entry]`. If `tab.attempts[entry] >= MAX_THUMB_ATTEMPTS`, transition `tab.thumbs[entry] = ThumbState::Failed` and `tab.retry_at[entry] = None` instead of scheduling an infinite retry loop!
   - Ensure `all_visible_thumbs_ready()` (`app.rs:10481`) treats `ThumbState::Ready | ThumbState::Failed` as settled (`matches!(t.thumbs.get(e), Some(ThumbState::Ready | ThumbState::Failed))`) so `viewport_done_ms` completes honestly when a directory contains an unsupported file!
4. **Fix decode-path telemetry counters** (`engine.rs:594`):
   - Replace `stats.full.fetch_add(1, Ordering::Relaxed);` with:
     ```rust
     match v.decode_path {
         DecodePath::ExifThumb => stats.from_exif.fetch_add(1, Ordering::Relaxed),
         DecodePath::JpegScaled => stats.jpeg_scaled.fetch_add(1, Ordering::Relaxed),
         DecodePath::Full | DecodePath::Cache => stats.full.fetch_add(1, Ordering::Relaxed),
     };
     ```

**Required Unit Tests**
1. `engine::tests::priority_queue_orders_preview_then_visible_then_prefetch`: push prefetch (`1`), visible (`0`), and preview (`2`) items into `PriorityQueue`; assert pop order is strictly `preview`, then `visible`, then `prefetch` (FIFO within each tier).
2. `engine::tests::unsupported_file_reports_terminal_failed_not_retry`: submit a `.bin` / unsupported file to `Engine`; assert `Outcome::Failed` is returned (not `Outcome::Retry`).
3. `engine::tests::scaled_jpeg_increments_jpeg_scaled_counter`: decode a synthetic `1024×768` JPEG into `128×96`; assert `snapshot().jpeg_scaled == 1` and `snapshot().full == 0`.

---

### `RV-10` — Asynchronous `DiskCache` Startup Sweep

**Problem**
`App::new()` (`app.rs:1283`) calls `DiskCache::open()`, which runs `cache.sweep()` (`cache.rs:235-305`) **synchronously on the UI thread** before creating panes or painting the first frame. On a populated 256–512 MiB cache (`10k–25k` `.mst` files across 256 shard directories), startup stalls on tens of thousands of `symlink_metadata` calls.

**Exact Changes**
1. **File**: `crates/millscale-content/src/cache.rs`:
   - Add `sweep_done: (Mutex<bool>, Condvar)` to `DiskCache` (`true` after `sweep()` completes).
   - Keep `DiskCache::open(dir: PathBuf, budget: usize) -> Self` synchronous (sets `sweep_done = true` after `self.sweep()`, preserving all 13 existing `cache::tests` and `thumbbench` CLI behavior unchanged).
   - Add `pub fn open_async(dir: PathBuf, budget: usize) -> Arc<Self>`:
     - Runs `let trusted = prepare_owned_dir(&dir);` (only inspects root `.millscale-cache` marker — `O(1)` syscalls).
     - Wraps `Self` in `Arc` with `sweep_done = (!trusted)` and, if `trusted`, spawns background thread `"ms-cache-sweep"` that executes `cache.sweep_merging()`, notifies `sweep_done`, and exits.
   - Implement `sweep_merging(&self)` (shared by `sweep()` and `open_async`):
     - Scans shards outside `self.idx.lock()` (so `get()` and `put()` never block on directory traversal!).
     - Acquires `self.idx.lock()` once at the end and merges scanned entries using `entry(id).or_insert(scanned_ent)` so any fresher entry written concurrently by `put()` during startup is preserved, recomputes `idx.bytes = idx.map.values().map(|e| e.bytes as usize).sum()`, drops the lock, and calls `self.enforce()`.
   - Add `pub fn wait_for_sweep(&self)` (waits on `sweep_done` `Condvar`) for deterministic testing.
2. **File**: `crates/millscale-gui/src/app.rs:1279-1288`:
   - If `args.clear_cache` is `true`, keep synchronous `let c = Arc::new(DiskCache::open(...)); c.clear();` (explicit CLI maintenance action).
   - Otherwise, call `DiskCache::open_async(dir, (cfg.cache_mb as usize) << 20)`!

**Required Unit Tests**
1. `cache::tests::open_async_serves_hits_immediately_and_enforces_budget_in_background`: pre-populate a disposable cache dir with 4 valid `.mst` entries exceeding a reduced `budget`, reopen with `DiskCache::open_async(dir, small_budget)`, verify `get()` works immediately, call `wait_for_sweep()`, and assert `stats().bytes <= small_budget` and stale `.tmp` files were cleaned.

---

### `RV-11` — Large-Directory Sort Batching, Sparse Media Storage & Zero-Clone Scan Index

**Problem**
1. **Quadratic UI-thread sort storm (`app.rs:9673-9685, 10107-10113`)**:
   - On a 1M-entry directory with `sort=size` or `sort=date`, `schedule_work` scans `0..t.table.ents.len()` from `0` every 12 ms (`~122M` redundant checks), and `handle_msg(Msg::Meta)` calls `tab.resort()` + `rebuild_view()` (1M `O(N log N)` comparisons + 1M-entry `HashSet` allocation) **on every 4,096-item batch (245 times!) on the UI thread** while `tab.sort_pending == true` hides all rows behind `"Sorting by size…"` anyway!
   - `handle_msg(Msg::Meta)` also checks `if tab.sort != SortKey::Name`, triggering full re-sorts on every metadata batch when `tab.sort == SortKey::Type`, even though `Type` sorts purely by filename extension and never uses `statx`!
2. **Per-entry sparse media memory bloat (`model.rs:162-175, 377-398`)**: `Tab::install` eagerly allocates 9 media-only vectors (`thumb_img`, `retry_at`, `attempts`, `decode_path`, `kind`, `duration_ms`, `codec: Vec<String>`, `reason`, `src_dims`) across all `N` entries (~87 bytes/entry = ~174 MiB across two 1M-entry panes even in `Detailed` mode with zero media files).
3. **Redundant `SortedIndex` work (`work.rs:196`)**: `SortedIndex::build(&table).order.clone()` clones `order` instead of moving it, and folds/sorts all names on the scan worker even when the tab is sorted by `Size`, `Mtime`, or `Type`.

**Exact Changes**
1. **Sparse `EntryMedia` map on `Tab`** (`crates/millscale-gui/src/model.rs`, `app.rs`, `render.rs`):
   - Define in `model.rs`:
     ```rust
     #[derive(Clone, Default)]
     pub struct EntryMedia {
         pub thumb: Option<ThumbPx>,
         pub retry_at: Option<Instant>,
         pub attempts: u8,
         pub decode_path: &'static str,
         pub kind: u8,
         pub duration_ms: u32,
         pub codec: String,
         pub reason: u16,
         pub src_dims: (u32, u32),
     }
     ```
   - On `Tab`, keep dense `meta: Vec<Meta>` and `thumbs: Vec<ThumbState>` (1 byte/entry), and replace the 9 vectors (`thumb_img`, `retry_at`, `attempts`, `decode_path`, `kind`, `duration_ms`, `codec`, `reason`, `src_dims`) with `pub media: std::collections::HashMap<u32, EntryMedia>` plus clean accessors (`tab.media(e: usize) -> Option<&EntryMedia>`, `tab.media_mut(e: usize) -> &mut EntryMedia`, `tab.thumb_px(e: usize) -> Option<&ThumbPx>`).
   - Clear `self.media.clear()` in `Tab::install` (zero per-entry media heap allocation during directory enumeration!).
2. **`O(N)` `meta_cursor`, `loaded_meta_count`, and deferred `sort_pending` resort** (`model.rs`, `app.rs`):
   - Add `pub meta_cursor: usize`, `pub loaded_meta_count: usize`, `pub resort_count: u64`, and `pub last_meta_resort: Instant` to `Tab` (reset in `install()`).
   - Increment `self.resort_count += 1` inside `Tab::resort()` (observable in tests!).
   - In `schedule_work()` (`app.rs:9672-9691`): change `t.sort != SortKey::Name` to `matches!(t.sort, SortKey::Size | SortKey::Mtime)` (`SortKey::Type` does not need a full-directory `statx` sweep!), and iterate `while t.meta_cursor < t.table.ents.len() && batch.len() < 4096`, incrementing `t.meta_cursor` in `O(1)` per entry; set `t.full_meta = true` when `t.meta_cursor >= t.table.ents.len() && batch.is_empty()`. Reset `t.meta_cursor = 0` if user switches `sort` to `Size`/`Mtime` while `!t.full_meta`.
   - In `handle_msg(Msg::Meta)` (`app.rs:10094-10116`):
     - For each row, if `!m.loaded`, increment `tab.loaded_meta_count += 1` before setting `m.loaded = true`.
     - Check completion in `O(1)`: `let all_loaded = tab.loaded_meta_count >= tab.meta.len();`.
     - If `tab.sort_pending`:
       - If `all_loaded`: `tab.sort_pending = false; tab.full_meta = true; tab.resort(); self.invalidate_all();`
       - Else: do **not** call `tab.resort()`! Dirty only `pane_footer_rect` at most every `200 ms` so `"Sorting by size…"` stays responsive without sorting 1M items 245 times!
     - Else if `matches!(tab.sort, SortKey::Size | SortKey::Mtime)`:
       - Throttle incremental re-sorts to `all_loaded || tab.last_meta_resort.elapsed() >= Duration::from_millis(250)`; when due, update `tab.last_meta_resort = Instant::now(); tab.resort(); self.invalidate_all();`.
     - Else (`SortKey::Name` or `SortKey::Type`): call `self.dirty_list_for(key);` (never re-sort on `Msg::Meta`!).
   - In `render.rs:1350`: show progress percentage on `sort_pending`: e.g. `"Sorting by size… (42%)"` computed from `tab.loaded_meta_count * 100 / tab.meta.len().max(1)`.
3. **Zero-clone `SortedIndex` & conditional worker name-sort** (`crates/millscale-gui/src/work.rs:84-88, 196, 360`):
   - Add `pub sort_by_name: bool` to `ScanReq`.
   - In `work.rs:196`:
     ```rust
     let order: Vec<u32> = if req.sort_by_name {
         SortedIndex::build(&table).order
     } else {
         (0..table.len() as u32).collect()
     };
     ```
     (Moves `.order` with zero `.clone()`, and skips building `key_arena` when `Tab::apply_scan_sort` will sort by `Size`/`Mtime`/`Type`!)

**Required Unit Tests**
1. `model::tests::install_leaves_sparse_media_map_empty`: install 10,000 synthetic entries; assert `tab.media.is_empty()` and `tab.media.capacity() == 0`.
2. `app::tests::streaming_meta_batches_under_sort_pending_resort_exactly_once`: install 10,000 entries with `tab.sort = SortKey::Size`, set `tab.sort_pending = true`, deliver 3 `Msg::Meta` batches (`4096 + 4096 + 1808`); assert `tab.resort_count` did not increment on batches 1 and 2, incremented **once** on batch 3, `tab.sort_pending == false`, and final `tab.view` is globally sorted by size.
3. `app::tests::type_sort_never_resorts_on_metadata_arrival`: set `tab.sort = SortKey::Type`, deliver `Msg::Meta`, assert `tab.resort_count` is unchanged.

---

### `RV-12` — Event-Driven Worker Wakeup Pipe (Zero Idle CPU / Wakeups)

**Problem**
In `crates/millscale-gui/src/app.rs:11060-11075`, because `mpsc` worker channels cannot wake X11 `poll(2)` or Wayland `calloop`, `App::run()` polls every `15 ms` (`66.7 Hz`) forever at idle whenever any tab is in `Mode::Thumbs` or `Overlay::Quick` is open, every `100 ms` (`10 Hz`) in `Mode::Detailed`, and every `4 ms` (`250 Hz`) during background work.

**Exact Changes**
1. **Non-blocking `WakePipe` in `millscale-sys`** (`crates/millscale-sys/src/consts.rs`, `crates/millscale-sys/src/fs.rs`):
   - Add `pub const O_NONBLOCK: u32 = 0o4000;` to `consts.rs` (`SYS_pipe2 = 293` is already present).
   - Add `pub fn pipe2(flags: u32) -> SysResult<(i32, i32)>` in `fs.rs` wrapping `SYS_pipe2`.
   - Build a thread-safe `Waker` + `WakeFd` wrapper in `crates/millscale-gui/src/platform.rs` wrapping `Arc<std::os::fd::OwnedFd>` (constructed once from `pipe2(O_CLOEXEC | O_NONBLOCK)` via `OwnedFd::from_raw_fd`, so OS descriptors close automatically on final `Arc` drop with no `BorrowedFd<'static>` lifetime hacks):
     - `Waker::wake(&self)`: writes `[1u8]` to `write_fd.as_raw_fd()` via `SYS_write` (ignoring `EAGAIN` / `EINTR` — if the pipe buffer already holds a byte, `poll` is already level-triggered readable, coalescing bursts for free!).
     - `WakeFd::drain(&self)`: reads into `[0u8; 256]` via `millscale_sys::inotify::read(read_fd.as_raw_fd(), ...)` until `Err(Errno::EAGAIN)`.
2. **Integrate `WakeFd` into X11 and Wayland backends** (`x11.rs`, `wayland.rs`, `platform.rs`):
   - `platform::Window::open` creates `(wake_fd, waker)` and exposes `pub fn waker(&self) -> Waker`.
   - **X11**: replace `wait_readable(x.fd(), timeout_ms)` with `wait_readable_pair(x.fd(), wake_fd.raw(), timeout_ms)` using `millscale_sys::inotify::poll(&mut [PollFd { fd: x_fd, events: POLLIN, revents: 0 }, PollFd { fd: wake_fd, events: POLLIN, revents: 0 }], timeout_ms)`, then call `wake_fd.drain()` when `fds[1].revents & POLLIN != 0`.
   - **Wayland**: register `wake_fd.owned()` (`Arc<OwnedFd>`, which implements `std::os::fd::AsFd`) on `event_loop.handle()` in `Wayland::open` via `smithay_client_toolkit::reexports::calloop::generic::Generic::new(wake_fd.owned(), Interest::READ, Mode::Level)` whose callback calls `wake_fd.drain()` and returns `Ok(PostAction::Continue)`. Also call `waker.wake()` from `ms-wl-paste` and `ms-wl-drop` threads right after `tx.send(...)`!
3. **Notify `Waker` from all background worker senders** (`work.rs`, `watch.rs`, `ops.rs`, `app.rs`, `millscale-content/src/engine.rs`):
   - Add optional notify callback `Option<Arc<dyn Fn() + Send + Sync>>` to `Engine::new_with_waker` (keep `Engine::new(limits, cache)` delegating with `None` so existing tests/bins compile untouched!) and `Work::spawn_with_waker` (keep `Work::spawn` delegating with `None`), plus `Watcher::start`, `ops::start_with_waker`, `open_open_with`, and `open_discovery`. Invoke `(notify)()` immediately after every `out.send(...)` / `tx.send(...)`.
4. **Compute exact timer deadlines in `App::run()` (`timeout = -1` when settled)** (`app.rs:11060-11075`):
   - Add `pub fn next_wait_ms(&self, now: Instant) -> i32`:
     - Compute `min_deadline: Option<Duration>` across ONLY genuinely armed timers:
       1. Harness modes (`scroll_start` -> `10 ms`, `endurance` -> `35 ms`, `rescan_every`, `!args.script.is_empty()` -> `script_wait_until`, `exit_after`).
       2. `self.has_unsent_schedule_work(now)` (e.g. `meta` 12 ms tick while `!full_meta` or `quick` 60 ms preview debounce while `fresh && !debounce`, or `queue_len >= 160` backpressure retry -> `16 ms`).
       3. `fs_dirty` earliest `t + 350 ms`; `window_dirty` `window_last_save + 1000 ms`; `xdnd_out` `deadline`; `msg` `at + 8 s`; `about.flash` `at + 1.8 s`.
       4. `show_metrics || overlay == Overlay::Diagnostics` -> `tel_tick + 400 ms`.
       5. Earliest `retry_at` across visible `ThumbState::None` items in visible `Mode::Thumbs` panes.
     - Return `match min_deadline { Some(d) => d.as_millis().clamp(1, i32::MAX as u128) as i32, None => -1 }`!
   - When settled with no transient banner or active timer, `next_wait_ms` returns **`-1`** (infinite sleep in `poll()` / `calloop::dispatch(None, ...)` — note: in `Wayland::dispatch(timeout_ms)`, map `timeout_ms < 0` to `None: Option<Duration>` so `calloop` blocks until an event arrives instead of converting `-1.max(0)` to `0 ms` busy-spin!!).

**Required Unit Tests**
1. `platform::tests::wake_pipe_wakes_poll_immediately_and_coalesces_bursts`: call `waker.wake()` 500 times before reading, assert `poll(..., 0)` returns ready, call `drain()`, and assert subsequent `poll(..., 0)` returns `0`.
2. `app::tests::settled_thumbs_and_quick_look_compute_infinite_wait_timeout`: verify `next_wait_ms` returns `-1` when all visible thumbnails are `Ready`/`Failed`, `msg == None`, `fs_dirty.is_empty()`, and `!show_metrics` in both `Mode::Thumbs` and `Overlay::Quick`.

---

### `RV-13` — Media Pipeline Fast Paths: Single-Open MP4 Dispatch & Scaled AVI/MJPEG

**Problem**
1. In `crates/millscale-media/src/lib.rs:150-152` and `mp4_h264.rs:72, 88`: every MP4/H.264 thumbnail opens the file **4 times** and parses the entire `moov` sample table **twice** (`Mp4File::open(path)` in `lib.rs` only to check `m.track.codec == "h264"`, dropping `m`, then `Mp4File::open(path)` again inside `mp4_h264::decode_keyframe`). And for MP4/HEVC, `Mp4File::open` parses and allocates all sample vectors (`sizes`, `chunk_offsets`, `stts`, `sync`) before discovering `codec != "h264"` and re-parsing the file via `oxideav_mp4`.
2. In `crates/millscale-media/src/generic.rs:372-386`, `mjpeg_inner` decodes AVI/MJPEG packets at full resolution (e.g. 1080p/4K) before downscaling in `fast_image_resize` instead of calling `jpeg_decoder::Decoder::scale()` for 1/2, 1/4, or 1/8 IDCT decode, and rejects `PixelFormat::L8` grayscale MJPEG frames.

**Exact Changes**
1. **Single-open MP4 demux & early non-H.264 exit** (`crates/millscale-media/src/mp4_demux.rs`, `mp4_h264.rs`, `lib.rs`):
   - Store the open `File` inside `Mp4File` (`pub file: std::fs::File`) so `mp4_h264` reuses the already-opened descriptor for `read_sample(&mut mp4.file, off, len)` instead of reopening `path`!
   - Add `Mp4File::open_h264_only(path: &Path) -> Result<Option<(Self, f64)>>`:
     - Measures `open_ms` from entry.
     - In `parse_trak` / `parse_stbl`: parse `stsd` **before** allocating `stsz`/`stco`/`co64`/`stts`/`stss` vectors (or if `stsd` appears later in `stbl`, inspect child box headers of `stbl` by seeking to `stsd` first — `stbl` child boxes are positionally seekable!). If the video track's `codec != "h264"`, immediately return `Ok(None)` **without** reading or allocating `sizes`, `chunk_offsets`, `chunk_first`, `stts`, or `sync`!
   - Add `mp4_h264::decode_keyframe_from_mp4(mp4: Mp4File, open_ms: f64, pct: u32) -> Result<(DecodedYuv, String, Phases)>` (keep public `mp4_h264::decode_keyframe(path, pct)` calling `Mp4File::open` + `decode_keyframe_from_mp4` so external callers/tests remain source-compatible!).
   - In `millscale_media::thumbnail` (`lib.rs:150-153`):
     ```rust
     Container::Mp4 => match mp4_demux::Mp4File::open_h264_only(path) {
         Ok(Some((mp4, open_ms))) => {
             mp4_h264::decode_keyframe_from_mp4(mp4, open_ms, p.position_pct)?
         }
         Ok(None) => generic::decode_keyframe(path, container, p.position_pct)?,
         Err(e @ MediaError::Unsupported(_)) => return Err(e), // preserves fragmented MP4 error!
         Err(_) => generic::decode_keyframe(path, container, p.position_pct)?,
     },
     ```
2. **IDCT-scaled AVI/MJPEG decode** (`crates/millscale-media/src/generic.rs:372-387`):
   - Call `dec.read_info()` first to capture true native `(src_w, src_h)` (`info.width as u32, info.height as u32`) and validate `src_w > 0 && src_h > 0 && (src_w as u64) * (src_h as u64) <= 64_000_000`.
   - Compute `(tw, th) = crate::resize::fit(src_w, src_h, p.width, p.height)`.
   - Request IDCT scaling via `let _ = dec.scale(tw.min(u16::MAX as u32) as u16, th.min(u16::MAX as u32) as u16);`.
   - Call `let pixels = dec.decode()...;` and read post-scale `(sw, sh)` and `pixel_format` from `dec.info()`.
   - Convert `PixelFormat::RGB24 => pixels`, `PixelFormat::L8 => expand_l8_to_rgb(pixels)`, other formats => `Err(MediaError::Unsupported(...))`.
   - Resize `(sw, sh)` → `(tw, th)` (skipping `Resizer` copy when `(sw, sh) == (tw, th)`) and report `src_width: src_w, src_height: src_h` on the returned `Thumb`!

**Required Unit Tests** (`crates/millscale-media/tests/correctness.rs`)
1. Verify all 22 existing `correctness` tests and 2 unit tests pass.
2. Add `mp4_hevc_open_h264_only_skips_sample_tables_and_fragmented_errors`: assert `Mp4File::open_h264_only` on `fixtures/mp4_hevc_320x180_1s.mp4` returns `Ok(None)` and on `fixtures/mp4_h264_320x180_4s.mp4` returns `Ok(Some(_))`.
3. Add `avi_mjpeg_scaled_preserves_source_dimensions_and_psnr`: extract `64×36` thumbnail from `fixtures/avi_mjpeg_320x180_1s.avi`; assert `thumb.src_width == 320 && thumb.src_height == 180 && thumb.width == 64 && thumb.height == 36`.

---

### `RV-14` — Documentation Reconciliation, Re-Measurement & Final Acceptance Matrix

**Problem**
`AGENTS.md` mandates: *"If this file, the README and the acceptance matrix disagree, the acceptance matrix wins and the disagreement is a defect to fix in the same change."* Several user-facing and engineering docs contain stale pre-M3/pre-Wayland/pre-theme statements or conflicting constants.

**Exact Documentation Edits**
1. **`Cargo.toml` (line 5), `README.md` (lines 18, 245), `crates/millscale-gui/src/main.rs` (lines 1–4) & `wayland.rs` (line 7)**:
   - Update `Cargo.toml` description from `"(X11)"` to `"(X11 and Wayland)"`.
   - Update `README.md` line 18 platform badge from `Linux%20X11` to `Linux%20X11%20%7C%20Wayland` (`alt="Platform: Linux X11 and Wayland"`), and line 245 `millscale-gui` table role from `"X11 shell, ..."` to `"X11 and Wayland shell, ..."`.
   - Update `crates/millscale-gui/src/main.rs` lines 1–4 from `"X11-native"` to `"X11- and Wayland-native"`, and update `crates/millscale-gui/src/wayland.rs` line 7 to reflect implemented Wayland `wl_data_device` clipboard and drag-and-drop instead of `"follow-up phases"`.
2. **`docs/getting-started.md`**:
   - Lines 5–6: remove the stale sentence *"The target concept is visible now but transfer commands remain disabled until M3."* and state that `F5`/`F6` copy or move to the `TARGET →` pane.
   - Line 18: update F-key strip description from *"(eight on narrow windows, ten when width allows)"* to *"Ten clickable profile slots (`F1`–`F10`), compacting automatically on narrow windows"*.
   - Lines 23–24: delete the dangling sentence fragment *"files are never launched implicitly."* on line 24.
   - Line 26: update *"X11 side buttons 8/9"* to *"Mouse side buttons (8/9 on X11 and `BTN_SIDE`/`BTN_EXTRA` on Wayland)"*.
   - Line 81: change *"64 KiB"* to *"512 KiB"* to match `app.rs` (`max_bytes: 512 * 1024`) and `docs/supported-formats.md:112`.
3. **`docs/supported-formats.md`**:
   - Line 11–16: note that PNG, WebP, GIF, and TIFF preserve straight alpha (`0xAARRGGBB`, cache v9) and composite live over the active theme surface.
   - Line 32: note that AVI + MJPEG uses reduced-resolution JPEG IDCT scaling before final bilinear resize.
   - Line 82: fix *"Regular text files get a bounded 64 KiB head preview"* to *"512 KiB"* so lines 82 and 112 agree.
   - Line 106–109: note that Mermaid diagrams, JSON, and source code render in a system monospace font when available.
4. **`docs/themes.md`**:
   - Lines 30–32: update to note that both the main window toolbar and About dialog render `LOGO_PLATE` behind the primary silver mark, and transparent image thumbnails composite dynamically over the active theme palette.
5. **`docs/configuration.md`**:
   - Lines 88–89: fix `ui_scale` range from *"0.5–4.0"* to *"1.0–2.5 (`100%`–`250%`)"* to match the actual `clamp(1.0, 2.5)` in `config.rs` / `app.rs` and `docs/accessibility.md:24`!
   - Line 102: note Wayland side-button parity alongside X11 button numbers.
6. **`design/ACCESSIBILITY.md`**:
   - Lines 69–72: remove the stale claim *"The palette is the approved dark theme only. There is no light/high-contrast variant"* and replace with the accurate statement matching `docs/accessibility.md:38-41` (six semantic palettes including `Light`, all verified by automated WCAG-AA semantic-pair tests; desktop forced-colours / `prefers-contrast` portal integration remains untested).
7. **`design/ui/UX-SPEC.md`**:
   - Line 172: update *"64 KiB"* to *"512 KiB"*.
   - Update §14/§15 historical status notes where appropriate or add a dated header note pointing to `design/development/ACCEPTANCE-MATRIX.md` as current state (matching `design/ROADMAP.md` lines 16–23).
8. **`design/WAYLAND.md`**:
   - Append a dated verification section recording `RV-03` fixes: in-buffer `copy_area` scroll + partial `damage_buffer`, unified `(surface_w * output_scale / ui_scale)` physical buffer sizing, touchpad/high-res `AxisAccumulator`, Linux side-button `0x113`/`0x114` mapping, bounded `1 MiB` pipe reads, and `calloop` `WakeFd` integration.
9. **Performance & Qualification Evidence (`design/PERFORMANCE.md` & `design/development/ACCEPTANCE-MATRIX.md`)**:
   - Run synthetic microbenchmarks and headless/display measurements available in the environment (`./scripts/check.sh`, `thumbbench` / `millscale-bench` on synthetic fixtures in a disposable `/tmp` directory, never touching personal files or real caches).
   - Record exact commands, toolchain, host/display environment, cold vs warm cache state, before vs after timings/RSS (clearly labelling any environment without a physical 4K X11/Wayland display as headless/unit-verified rather than fabricating display measurements!), and confirm every `RV-01`..`RV-14` row in `design/development/ACCEPTANCE-MATRIX.md` has complete evidence.

---

## Final Completion Checklist (Must All Pass Before Reporting Done)

- [ ] `git diff Cargo.lock` is empty (zero dependency changes).
- [ ] Every `RV-01`..`RV-14` item was committed as its own atomic, reviewable commit with `design/development/ACCEPTANCE-MATRIX.md` updated in the same commit.
- [ ] `./scripts/check.sh` exits `0` cleanly (`about-deps --check`, `cargo fmt --check`, `cargo clippy --release -- -D warnings`, all workspace unit + integration tests in `--release`, and release binary build).
- [ ] Repeat `cargo test --locked --workspace --release` at least 3 consecutive times (`0` flakes).
- [ ] No temporary directories, benchmark logs, or generated images outside tracked documentation paths remain in `git status`.
- [ ] Final report lists: every commit hash + `RV-XX` ID, exact commands and outputs observed, all new unit tests added, measured vs estimated metrics, and any remaining environment-blocked verification items (such as live physical compositor/4K display re-captures if run in a headless environment).
