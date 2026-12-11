# About Millscale — identity, attribution and diagnostics

Status: implemented and verified 2026-11-30 on the working tree based on
`4a7efdf2bb61`. This document records the engineering contract; user-facing
behaviour is documented in [Getting started](../docs/getting-started.md) and
[Keyboard shortcuts](../docs/keyboard-shortcuts.md).

## Surface

`Help → About Millscale` is the application menu entry; the same command is in
the command palette (`Ctrl+K`, type “About Millscale”). It opens one centred
overlay in the existing dialog system. There is no separate OS window, toolkit
message box, webview or new GUI framework.

The dialog is a normal `Overlay::About` instance in `app.rs`, drawn by
`render.rs::draw_about`. It follows the shared scrim, `ELEVATED` card, 4 px
radius, header divider, buttons, focus ring and scrollbar conventions. Opening
the command again while the dialog is open is a no-op. Escape, the header close
control, the footer Close button and the command-palette route all close the same
instance.

## Identity sources

No branding string is invented in GUI code.

| Element | Source |
|---|---|
| Name `Millscale` | Root README wordmark and approved product name |
| Logo | `assets/icons/png/01-primary/millscale-512.png`, the approved primary logo (the icon pack designates `01 primary` for the About window) |
| Tagline `Engineered for speed. Designed to just work.` | Root README |
| Version | `env!("CARGO_PKG_VERSION")` of the root `millscale` package; also checked against generated metadata by `build.rs` |
| Repository | `https://github.com/sphildreth/millscale` (README clone/badge URL and RPM URL) |
| License `MIT` | Root package `license` and `LICENSE` |
| Copyright | `LICENSE` line `Copyright (c) 2026 Millscale contributors` |
| Build revision | `build.rs`: explicit `MILLSCALE_BUILD_REVISION`, else `git rev-parse --short=12 HEAD` with `-dirty` when the tracked tree is modified, else `unknown` |
| Build target | `build.rs` `TARGET` environment value |
| Build channel | Debug builds say `development build`; a semver prerelease suffix says `prerelease build`; a clean release says only `Version X.Y.Z` |

The version is never duplicated as a GUI literal. `about::tests` verifies the
static metadata, generated root version, tagline, repository, license and
copyright agreement.

The logo is decoded from embedded bytes only when About is first opened, and
reused for the session; the dialog does not read an asset path, walk the
filesystem or fetch anything. A deliberate dark `LOGO_PLATE` semantic token
keeps the silver outline of the approved mark legible on the Light theme as well
as the five dark themes.

## Layout

Preferred size is 560 × 640 logical pixels, clamped to the window minus a 12 px
margin. Internal tiers adapt rather than overflow:

| Tier | Height | Logo | Behaviour |
|---|---|---|---|
| Full | ≥ 560 | 84 px | Full identity, copyright, explanation and list |
| Compact | 460–559 | 56 px | Copyright retained; explanation hidden |
| Small | 380–459 | 36 px | Copyright retained; explanation hidden; list stays usable |
| Tiny | 376–379 | 32 px | Copyright in footer; one complete row |
| Ultra | < 376 | 24 px | Most compact identity; table header omitted; footer carries license/copyright; at least one row at 900 × 600 and 2× scale |

The identity section (logo, wordmark, tagline, version, copyright/license,
GitHub/License/Copy Info) is always above the independently scrolling crate
list. The toggle and footer Close button stay visible. At 900 × 600 with 1.5 or
2.0 scale the list keeps at least one complete row and remains wheel-scrollable;
the footer carries the established license/copyright statement when the identity
tier cannot.

Keyboard order is `List → GitHub → License → Copy Info → Show transitive
dependencies → Close`. Tab/Shift+Tab cycle; Enter activates; Space toggles the
checkbox or activates the focused button; Up/Down/PageUp/PageDown/Home/End move
and scroll the list; Ctrl+C copies the selected crate row; Escape closes.

Mouse input is confined to the overlay: row clicks select, the external-link
glyph opens the row link, the checkbox toggles, buttons activate, and the wheel
scrolls only the crate list. No click or wheel reaches the file panes or their
shortcuts. Closing restores the previous keyboard context without changing the
active pane, tab, navigation history or selection; a scripted run asserts
`AGENTS.md` remains selected before, during and after the dialog.

## “Built with Rust” dependency metadata

### What is attributed

The list is generated from authoritative resolved Cargo metadata, not a hand
written table:

- third-party runtime crates reachable from the `millscale` package through
  normal dependency edges;
- union of direct third-party dependencies of every reachable first-party crate
  (`millscale`, `millscale-sys`, `millscale-io`, `millscale-index`,
  `millscale-media`, `millscale-archive` and the content library);
- complete reachable third-party graph when **Show transitive dependencies** is
  enabled.

Excluded:

- `dev` and `build` dependency edges;
- benchmark/test-only crates from unrelated workspace utilities
  (`millscale-bench` is a workspace member but is not reachable from the
  application);
- first-party workspace/path crates;
- proc-macro crates and dependencies reachable only through them, because they
  execute on the build host and contribute no runtime code;
- optional dependencies that feature resolution did not enable;
- target-specific dependencies that do not apply to the selected target.

The vendored `wmv-decoder` is a third-party path crate under `vendor/`, not a
workspace crate, so it remains attributed (MPL-2.0) even though its
`source` is `null`.

Entries are deduplicated by Cargo package id and sorted alphabetically by name,
then numerically by version. Duplicate names are preserved: the current graph
contains two `hashbrown` and two `miniz_oxide` and two `thiserror` versions; the
transitive screenshot shows both `hashbrown` rows. SPDX expressions are copied
verbatim (for example `MIT OR Apache-2.0 OR Zlib`); a missing license is shown as
“not declared”, never fabricated. Registry packages without a repository get a
crates.io link; path packages with no link get none. Links are selected in the
order repository → homepage → crates.io.

### Generation pipeline

`scripts/generate-about-deps.sh` is the only metadata generator:

1. runs `cargo metadata --locked --format-version 1 --filter-platform <target>`
   for `x86_64-unknown-linux-gnu` and `aarch64-unknown-linux-gnu` into
   `target/about-deps/`;
2. builds the build-time-only `millscale-about-deps` tool
   (`tools/about-deps`);
3. filters the resolve graph, writes a temporary Rust module, formats it with
   `rustfmt`, and either installs it at
   `crates/millscale-gui/src/about/deps_generated.rs` or compares it with the
   committed file (`--check`).

The generated module contains only static `&str`/`Option<&str>` rows and two
static slices. The application does not parse JSON, a manifest or `Cargo.lock`,
does not invoke Cargo and does not require Rust tooling or network access at
runtime.

The generator enforces that both target graphs are identical; if they diverge it
fails and asks for a schema extension instead of silently claiming
target-specific data. For the verified build both targets produce the same
38 direct and 251 resolved crates.

### Staleness contract

`build.rs` never invokes Cargo. It:

- hashes `Cargo.lock` (FNV-1a, 16 hex digits) and requires the generated
  `LOCK_DIGEST` to match;
- requires generated `ROOT_VERSION` to equal `CARGO_PKG_VERSION`;
- requires `TARGETS` to contain the actual build `TARGET`;
- exports the resolved target and build revision for Copy Info.

A dependency upgrade changes `Cargo.lock`, so the build fails with
“About dependency metadata is stale” until the generator is rerun. A feature or
manifest change that does not alter the lock is caught by the generator check,
which is part of `scripts/check.sh` and both release workflows. The generated
output has no timestamps or machine paths, so regeneration is deterministic.

## Copy Info

The Copy Info button and `Ctrl+C` on a crate row reuse the existing clipboard
abstraction (`Window::set_clipboard`, X11 selection owner and Wayland data
source). The diagnostic summary contains:

```text
Millscale
Version: 2026.12.11
Build revision: <commit>[-dirty]
Build channel: release|development|prerelease
Target: x86_64-unknown-linux-gnu
Architecture: x86_64
Operating system: Linux
Display backend: X11|Wayland
UI scale: 1.25
Theme: Graphite
License: MIT
Rust crates: 38 direct, 251 resolved
```

It deliberately contains no username, home path, hostname, address, environment
variable, credential or browsed path. The footer shows a short-lived “Diagnostic
information copied” confirmation and the button/footer state remains keyboard
reachable. Verified text was read back with `xclip` on X11; a row copy produced
the crate name/version/license and preferred link.

## External links

GitHub, License and crate-row links call the established `xdg-open` integration
with the URL as one argv element, never through a shell. `about::safe_url`
allows only `http(s)`. A fake `xdg-open` verified one literal argv element
(`https://github.com/…`) for both the GitHub button and the first crate row.

## Themes, scaling and accessibility

Metadata and controls use semantic tokens only: `ELEVATED`, `PANE`, `HOVER`,
`BORDER`, `TEXT`, `TEXT_DIM`, `TEXT_FAINT`, `SEL_ROW`, `SEL_TEXT`, `ORANGE`,
`FOCUS`, `SEL_*` and the new `LOGO_PLATE`. There are no theme-name branches or
dialog-local colours. All six shipped themes were captured:
Graphite, Light, Midnight Commander Classic, Breeze-inspired Dark, Commander
Classic and Nordic. The automated contrast suite covers text/selection/focus
tokens and the logo silver against every theme's plate.

The dialog has one logical coordinate space through `Pen`; integer and
fractional `--ui-scale` values were captured at 1.25, 1.5 and 2.0, with 1200 × 800
and 900 × 600 physical windows. The theme cannot change while About
is open because Settings is an exclusive overlay; reopening after a theme change
uses the new palette. Forced-colours/high-contrast integration remains an
application-wide untested limitation.

## Performance evidence

No dependency enumeration, filesystem walk, network request, worker or
background task is used to populate the dialog. The generated slices are
compiled into the binary.

Release-build telemetry (`--dump`, 1600 × 1000, `--no-cache`, 3 runs each):

| Start state | First paint (median) | Frame p50 (median) | RSS |
|---|---|---|---|
| Normal browsing | 11.87 ms | 11.66 ms | 59,720 KiB |
| About opened at startup | 15.63 ms | 13.25 ms | 59,668 KiB |

The ~3.8 ms difference is the one-time embedded-logo decode and dialog draw;
ordinary startup never loads the About asset. `strace -f -e openat,connect`
over an About run showed no `Cargo.toml`, `Cargo.lock` or crate-manifest reads and
no network `connect(2)` calls; only the X11/Wayland socket, fonts, runtime system
libraries and the explicitly browsed fixture directories were opened.

## Licensing and distribution

The crate list is attribution and transparency, not a substitute for required
third-party license notices. This change:

- adds `THIRD_PARTY.md` to the DEB documentation directory and the release
  tarballs;
- adds `THIRD_PARTY.md` and the vendored `wmv-decoder` MPL-2.0 text to the RPM
  (`%doc`) and DEB (`/usr/share/doc/millscale/`) payloads; a rebuilt DEB was
  inspected to confirm all three documentation files, and the expanded RPM spec
  was checked with `rpmspec -P`;
- leaves Millscale's own MIT license and versioning policy unchanged.

A complete per-crate license-text bundle for every registry dependency is still
a release/owner decision; the application list must not be presented as that
bundle.

## Verification

Commands run from the working tree (see the completion report for exact output):

```bash
./scripts/generate-about-deps.sh --check
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets --release -- -D warnings
cargo test --locked --workspace --release
cargo build --locked --release --bins
```

Automated coverage includes:

- generator unit tests for direct union, transitive graph, dev/build filtering,
  proc-macro exclusion, workspace exclusion, path-vendored attribution,
  duplicate versions, sorting, license preservation, missing metadata and
  deterministic rendering;
- About tests for identity agreement, generated root version, target coverage,
  layout tiers, duplicate-version rendering data, diagnostics text/privacy,
  link safety, focus order, selection/page/scroll bounds;
- theme tests for the logo plate;
- scripted UI event paths for palette → About, repeated open, Escape/footer/title
  close, selection preservation, Ctrl+C row copy, GitHub/crate links, Copy Info
  text and wheel isolation.

Screenshots and reproduction commands: [`design/ui/implementation/about/`](ui/implementation/about/README.md).

X11 was verified on the reference X.Org host. Native Wayland was verified under
nested Weston 15.0.1 (`--backend wayland`, xdg-shell/wl_shm, no XWayland) with
the same dialog rendering and scripted keyboard lifecycle. External Wayland
clipboard read-back could not be exercised because the nested Weston seat did
not give the app keyboard focus; the Copy Info path uses the already verified
shared `Window::set_clipboard` abstraction. Native Wayland pointer clicks inside
About were not independently injected; keyboard and render paths were.

## Decisions and limitations

- **Generated static Rust, not runtime Cargo parsing.** It keeps startup and
  dialog opening free of filesystem/JSON work, Cargo and network. The trade-off
  is a generated file that must be regenerated when dependencies change; the
  build and CI gates enforce that.
- **Proc-macro exclusion.** The resolved graph includes host-only proc macros in
  Cargo's normal-edge model; the generator removes them because they are not
  linked into the running application.
- **Two-target graph equality is enforced, not generalised.** Both Linux targets
  currently resolve to the same graph. If a future target-specific difference
  appears, the generator fails rather than publishing an inaccurate shared list.
- **Tiny-tier copyright/license placement.** At very short windows the identity
  copyright moves to the footer so the crate list remains usable. The statement
  is never omitted.
- **No live theme switch inside About.** Existing behavior only allows theme
  changes from Settings, which is a mutually exclusive overlay.
- **Extreme logical heights.** At 900 × 600 and 2.0 scale the Ultra tier keeps a
  complete crate row. A 900 × 600 window at 2.5 scale leaves less than the
  minimum logical height for identity + attribution + footer, so non-overlap is
  not guaranteed; that combination is below the application's practical minimum
  and matches the existing dialogs' constraint.
- **Third-party legal bundle.** Existing notices are packaged; a full per-crate
  license text bundle remains an owner decision, as above.
