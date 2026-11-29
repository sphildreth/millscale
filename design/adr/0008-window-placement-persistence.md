# ADR 0008 — Persist window placement without trusting stale geometry

- Status: accepted for X11 (M2, Session 04); Wayland addendum remains MS-203
- Date: 2026-11-28
- Related: ADR 0005 (renderer/backend boundary), MS-113, MS-203, R20
- Supersedes: none

## Context

The X11 backend creates the window at a fixed `48,48` and takes its size from
command-line defaults. The read-only alpha therefore opens on the same monitor
every time, and a user with several displays cannot make Millscale reappear where
they left it. The session file already persists layout, tabs and view state, but
its parser currently rejects the entire file on an unknown line; window state is
also per-window, not per-tab layout, so mixing it into `session` would couple two
independent concerns and risk discarding a user's workspace on upgrade.

## Decision

1. **Separate, versioned `window` record.** Store it at
   `$XDG_CONFIG_HOME/millscale/window`, written atomically like `config` and
   `session`. Fields: format version, last normal `x/y/width/height`, state
   (`normal`, `maximized`, `fullscreen`), pre-maximise/pre-fullscreen normal
   geometry, and monitor identity (RandR output name plus its last geometry). The
   user's placement preference (`restore`, `primary`, `manager`) lives in `config`;
   the `window` record contains only observed state, so there is one source for
   each fact. No serial numbers, EDID blobs or user file paths.
2. **Window manager is authoritative.** On X11, request the saved position through
   `WM_NORMAL_HINTS` with `USPosition` and apply state through EWMH
   `_NET_WM_STATE_MAXIMIZED_*` / `_NET_WM_STATE_FULLSCREEN`. The application saves
   what it observes from `ConfigureNotify`/property changes; it does not assert that
   the compositor honoured a request.
3. **Validate before restore.** Compute the saved rectangle against the current
   monitor union. Restore only if a usable titlebar area (at least the drag area,
   not merely one pixel) is visible. Otherwise reposition on the primary/nearest
   display. A window must never restore entirely off-screen, including negative-
   coordinate layouts and monitor seams.
4. **State and geometry are tracked separately.** Maximising or entering fullscreen
   must not overwrite the normal geometry. Leaving either state restores the last
   normal geometry and state. Closing while maximised persists both the state and
   the underlying normal rectangle.
5. **Placement policy is explicit.** `restore` is the default. `primary` ignores the
   saved monitor/position and places a normal window on the primary display.
   `manager` stores nothing positional and lets the window manager place the window.
   The setting lives in `config` and is user-facing and documented.
6. **Minimal platform surface.** X11 monitor enumeration uses a RandR feature of the
   existing `x11rb` dependency (audit the feature graph; no new crate). If RandR is
   unavailable, fall back to the screen bounds. Wayland has no global positioning
   contract: MS-113 restores size and state only, and MS-203 records per-compositor
   behaviour. The default `restore` mode must not promise absolute placement on
   Wayland.
7. **Scope.** Only the primary window restores. `NewWindow` uses the window manager's
   default placement, avoiding invented window identity before MS-203 defines the
   backend model. A future multi-window policy can extend the record format with a
   version bump.

## Consequences

- A stale record cannot make the application unreachable; a corrupt or
  unknown-version record falls back to defaults with a visible message.
- No startup I/O beyond one small file and one bounded display query. Geometry is
  written on meaningful changes/exit, not on every configure event.
- Users on X11 get predictable multi-monitor behaviour. Wayland users get
  deterministic size/state but compositor-dependent position, which the docs state
  rather than hide.
- Tests are pure geometry tests over synthetic monitor layouts plus a reference-host
  X11 restart run; no test needs a second physical monitor.

## Alternatives rejected

- **Put geometry in the session file:** mixes per-window and per-tab state, and the
  current fail-closed parser makes every new field a migration hazard.
- **Trust the saved monitor ID and position unconditionally:** breaks when displays
  are unplugged, rearranged or scaled, and can produce an invisible window.
- **Force position on Wayland:** not permitted by the protocol; would produce false
  claims and flaky behaviour.
- **Add a window-management crate:** unnecessary for a small geometry validator and
  a few EWMH properties.

## Verification

- Unit tests: clamp for removed monitor, negative coordinates, oversized saved
  rectangle, seam placement, maximised→normal geometry, corrupt/unknown record.
- Reference host: `xrandr --query` before/after, saved `window` contents, restart
  under each placement mode, maximise/fullscreen round trip.
- MS-203: Wayland compositor evidence; no claim of absolute restore.
