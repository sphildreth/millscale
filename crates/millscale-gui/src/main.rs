//! Millscale — a pure-Rust, X11- and Wayland-native multi-pane file manager.
//!
//! Pure-Rust, X11- and Wayland-native dual/multi-pane file manager with application-owned
//! thumbnails and previews. The default `cargo run --release` launches this
//! binary with the saved session.

mod about;
mod accessibility;
mod actions;
mod admin;
mod app;
mod brand;
mod commands;
mod config;
mod devices;
mod discover;
mod geom;
mod gfx;
mod gvfs;
mod i18n;
mod icons;
mod identity;
mod ipc;
mod keymap;
mod localtime;
mod model;
mod mounts;
mod notify;
mod openwith;
mod openwith_custom;
mod opjournal;
mod ops;
mod platform;
mod recents;
mod render;
mod search;
mod searches;
mod sha256;
mod telemetry;
mod terminal;
mod textview;
mod theme;
mod watch;
mod wayland;
mod window;
mod work;
mod workspaces;
mod x11;

fn main() {
    if std::env::args().any(|a| a == "--decoder-worker") {
        millscale_content::worker::run_worker_stdio();
    }
    // Containment boundary: decoder panics are caught and reported as decode
    // errors. Keep a short, rate-limited diagnostic instead of a panic dump per
    // malformed file, and never abort the process.
    let seen = std::sync::atomic::AtomicUsize::new(0);
    std::panic::set_hook(Box::new(move |info| {
        if seen.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 3 {
            eprintln!("millscale: internal panic: {info}");
        }
    }));
    let args = app::parse_args();
    if let Some(root) = args.search_bench.clone() {
        app::run_search_bench(&args, root);
        return;
    }
    if args.install_filemanager1 || args.uninstall_filemanager1 {
        let result = if args.install_filemanager1 {
            ipc::install_filemanager1()
        } else {
            ipc::uninstall_filemanager1()
        };
        match result {
            Ok(paths) => {
                for path in paths {
                    println!("{}", path.display());
                }
                return;
            }
            Err(e) => {
                eprintln!("millscale: {e}");
                std::process::exit(1);
            }
        }
    }
    if args.service {
        run_service(args);
        return;
    }
    // A desktop open is forwarded to the one running instance before a window
    // is created, so a second open does not flash a new window (ADR-0027).
    if !args.new_window
        && let Some(launch) = args.launch.as_ref()
        && ipc::forward(launch)
    {
        return;
    }
    match app::App::new(args) {
        Ok(app) => app.run(),
        Err(e) => {
            eprintln!("millscale: {e}");
            std::process::exit(1);
        }
    }
}

/// Run `--service` (ADR-0031). The process owns the bus name without a window
/// and waits for the first request; only the primary role may create the GUI.
fn run_service(mut args: app::Args) {
    let notify: crate::platform::Notify = std::sync::Arc::new(|| {});
    let ipc = match ipc::serve_service(notify) {
        Ok(ipc) => ipc,
        Err(e) => {
            eprintln!("millscale: {e}");
            std::process::exit(1);
        }
    };
    if ipc.role == ipc::ServiceRole::Forwarder {
        // Another Millscale owns the primary name. Serve this activation by
        // forwarding it, then leave so D-Bus can activate a fresh forwarder for
        // the next FileManager1 call.
        if let Ok(launch) = ipc.rx.recv()
            && !ipc::forward(&launch)
        {
            eprintln!(
                "millscale: could not forward the FileManager1 request to the running instance"
            );
        }
        // Let zbus flush the method reply before the process exits.
        std::thread::sleep(std::time::Duration::from_millis(25));
        return;
    }
    let launch = match ipc.rx.recv() {
        Ok(launch) => launch,
        Err(_) => {
            eprintln!("millscale: desktop service stopped before a request arrived");
            std::process::exit(1);
        }
    };
    args.launch = Some(launch);
    args.no_session = true;
    args.handler = true;
    match app::App::new_with_ipc(args, Some(ipc)) {
        Ok(app) => app.run(),
        Err(e) => {
            eprintln!("millscale: {e}");
            // The request has already been answered on the bus; give zbus a
            // moment to flush the method reply before the process exits.
            std::thread::sleep(std::time::Duration::from_millis(100));
            std::process::exit(1);
        }
    }
}
