//! Millscale — Adaptive Commander.
//!
//! Pure-Rust, X11-native dual/multi-pane file manager with application-owned
//! thumbnails and previews. The default `cargo run --release` launches this
//! binary with the saved session.

mod app;
mod brand;
mod commands;
mod config;
mod geom;
mod gfx;
mod icons;
mod model;
mod render;
mod telemetry;
mod theme;
mod work;
mod x11;

fn main() {
    let args = app::parse_args();
    match app::App::new(args) {
        Ok(app) => app.run(),
        Err(e) => {
            eprintln!("millscale: {e}");
            std::process::exit(1);
        }
    }
}
