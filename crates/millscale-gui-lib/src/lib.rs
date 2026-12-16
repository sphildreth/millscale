// The mirrored production modules are internal to the binary crate, where
// these API-shape lints do not fire. Keep the shadow library's lint surface
// focused on correctness rather than public-API conventions.
#![allow(
    clippy::len_without_is_empty,
    clippy::new_without_default,
    clippy::too_many_arguments,
    clippy::type_complexity
)]

//! Testable library view of the GUI.
//!
//! The shipped binary still compiles `crates/millscale-gui/src/main.rs`. This
//! crate includes the same module sources through `#[path]` so integration
//! tests can drive the event/paint surface without a display. It is a
//! transitional harness for ADR-0025; the source files remain authoritative.

#[path = "../../millscale-gui/src/about.rs"]
pub mod about;
#[path = "../../millscale-gui/src/accessibility.rs"]
pub mod accessibility;
#[path = "../../millscale-gui/src/actions.rs"]
pub mod actions;
#[path = "../../millscale-gui/src/admin.rs"]
pub mod admin;
#[path = "../../millscale-gui/src/app.rs"]
pub mod app;
#[path = "../../millscale-gui/src/brand.rs"]
pub mod brand;
#[path = "../../millscale-gui/src/commands.rs"]
pub mod commands;
#[path = "../../millscale-gui/src/config.rs"]
pub mod config;
#[path = "../../millscale-gui/src/devices.rs"]
pub mod devices;
#[path = "../../millscale-gui/src/discover.rs"]
pub mod discover;
#[path = "../../millscale-gui/src/geom.rs"]
pub mod geom;
#[path = "../../millscale-gui/src/gfx.rs"]
pub mod gfx;
#[path = "../../millscale-gui/src/gvfs.rs"]
pub mod gvfs;
#[path = "../../millscale-gui/src/i18n.rs"]
pub mod i18n;
#[path = "../../millscale-gui/src/icons.rs"]
pub mod icons;
#[path = "../../millscale-gui/src/identity.rs"]
pub mod identity;
#[path = "../../millscale-gui/src/ipc.rs"]
pub mod ipc;
#[path = "../../millscale-gui/src/keymap.rs"]
pub mod keymap;
#[path = "../../millscale-gui/src/localtime.rs"]
pub mod localtime;
#[path = "../../millscale-gui/src/model.rs"]
pub mod model;
#[path = "../../millscale-gui/src/mounts.rs"]
pub mod mounts;
#[path = "../../millscale-gui/src/notify.rs"]
pub mod notify;
#[path = "../../millscale-gui/src/openwith.rs"]
pub mod openwith;
#[path = "../../millscale-gui/src/openwith_custom.rs"]
pub mod openwith_custom;
#[path = "../../millscale-gui/src/opjournal.rs"]
pub mod opjournal;
#[path = "../../millscale-gui/src/ops.rs"]
pub mod ops;
#[path = "../../millscale-gui/src/platform.rs"]
pub mod platform;
#[path = "../../millscale-gui/src/recents.rs"]
pub mod recents;
#[path = "../../millscale-gui/src/render.rs"]
pub mod render;
#[path = "../../millscale-gui/src/search.rs"]
pub mod search;
#[path = "../../millscale-gui/src/searches.rs"]
pub mod searches;
#[path = "../../millscale-gui/src/sha256.rs"]
pub mod sha256;
#[path = "../../millscale-gui/src/telemetry.rs"]
pub mod telemetry;
#[path = "../../millscale-gui/src/terminal.rs"]
pub mod terminal;
#[path = "../../millscale-gui/src/textview.rs"]
pub mod textview;
#[path = "../../millscale-gui/src/theme.rs"]
pub mod theme;
#[path = "../../millscale-gui/src/watch.rs"]
pub mod watch;
#[path = "../../millscale-gui/src/wayland.rs"]
pub mod wayland;
#[path = "../../millscale-gui/src/window.rs"]
pub mod window;
#[path = "../../millscale-gui/src/work.rs"]
pub mod work;
#[path = "../../millscale-gui/src/workspaces.rs"]
pub mod workspaces;
#[path = "../../millscale-gui/src/x11.rs"]
pub mod x11;
