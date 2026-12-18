//! Wire-level checks for the desktop service. Run under a private session bus:
//!
//! ```sh
//! dbus-run-session -- cargo test --locked -p millscale-gui-lib --test filemanager1 -- --ignored
//! ```
//!
//! The test is ignored by default because a developer or CI machine without a
//! session bus would otherwise fail on `Connection::session`.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use millscale_gui::ipc::{self, Entry};
use zbus::Connection;

type Opened = (Vec<String>, Vec<String>, Vec<String>, bool, String);

fn call_to(
    conn: &Connection,
    destination: &str,
    path: &str,
    iface: &str,
    method: &str,
    body: &(impl zbus::export::serde::Serialize + zbus::zvariant::Type),
) -> zbus::Message {
    zbus::block_on(async {
        conn.call_method(Some(destination), path, Some(iface), method, body)
            .await
    })
    .unwrap()
}

fn call(
    conn: &Connection,
    iface: &str,
    method: &str,
    body: &(impl zbus::export::serde::Serialize + zbus::zvariant::Type),
) -> zbus::Message {
    call_to(
        conn,
        iface,
        "/org/freedesktop/FileManager1",
        iface,
        method,
        body,
    )
}

#[test]
#[ignore = "requires a session bus; run under dbus-run-session"]
fn filemanager1_methods_publish_the_expected_launch() {
    let ipc = ipc::serve(Arc::new(|| {})).expect("service name");
    assert!(ipc.owns_file_manager1(), "a private bus has no other owner");

    let conn = zbus::block_on(Connection::session()).unwrap();
    let startup = "startup-42";

    call(
        &conn,
        "org.freedesktop.FileManager1",
        "ShowFolders",
        &(vec!["file:///tmp".to_string()], startup),
    );
    let launch = ipc.rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(launch.startup_id, startup);
    assert_eq!(launch.entries, vec![Entry::Dir("/tmp".into())]);

    call(
        &conn,
        "org.freedesktop.FileManager1",
        "ShowItems",
        &(vec!["file:///tmp/one%20two".to_string()], startup),
    );
    let launch = ipc.rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(launch.entries, vec![Entry::File("/tmp/one two".into())]);

    call(
        &conn,
        "org.freedesktop.FileManager1",
        "ShowItemProperties",
        &(vec!["file:///tmp/one%20two".to_string()], startup),
    );
    let launch = ipc.rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(
        launch.entries,
        vec![Entry::Properties("/tmp/one two".into())]
    );

    let reply = zbus::block_on(conn.call_method(
        Some(ipc::SERVICE_NAME),
        ipc::SERVICE_PATH,
        Some(ipc::SERVICE_NAME),
        "Open",
        &(
            Vec::<String>::new(),
            vec!["file:///tmp/one%20two".to_string()],
            Vec::<String>::new(),
            true,
            "startup-7".to_string(),
        ),
    ))
    .unwrap();
    assert_eq!(reply.body().deserialize::<u32>().unwrap(), 1);
    let launch = ipc.rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(launch.startup_id, "startup-7");
    assert_eq!(
        launch.entries,
        vec![Entry::File("/tmp/one two".into()), Entry::Trash]
    );
}

fn quote_exec(path: &Path) -> String {
    let text = path.to_string_lossy();
    if text
        .chars()
        .any(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '"' | '\\'))
        || text.is_empty()
    {
        format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        text.into_owned()
    }
}

fn temp_root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "millscale-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn millscale_binary() -> PathBuf {
    if let Ok(path) = std::env::var("MILLSCALE_BIN") {
        let path = PathBuf::from(path);
        assert!(
            path.is_file(),
            "MILLSCALE_BIN is not a file: {}",
            path.display()
        );
        return path;
    }
    for candidate in [
        PathBuf::from("target/debug/millscale"),
        PathBuf::from("target/release/millscale"),
    ] {
        if candidate.is_file() {
            return std::fs::canonicalize(candidate).unwrap();
        }
    }
    panic!("set MILLSCALE_BIN to a built millscale binary for cold-activation tests");
}

fn start_private_bus(root: &Path, service_exec: &str) -> (Child, String) {
    let services = root.join("services");
    std::fs::create_dir_all(&services).unwrap();

    // These are the two names a cold FileManager1 request can activate. Both
    // use the headless service mode. `--exit-after` is a test-harness guard so
    // a display-capable developer session cannot leave the window alive.
    let exec = format!("{service_exec} --service --exit-after 1");
    for (file, name) in [
        ("org.millscale.Millscale.service", "org.millscale.Millscale"),
        (
            "org.millscale.FileManager1.service",
            "org.freedesktop.FileManager1",
        ),
    ] {
        std::fs::write(
            services.join(file),
            format!("[D-BUS Service]\nName={name}\nExec={exec}\n"),
        )
        .unwrap();
    }

    let bus_path = root.join("bus");
    let address = format!("unix:path={}", bus_path.display());
    let config = format!(
        "<!DOCTYPE busconfig PUBLIC \"-//freedesktop//DTD D-BUS Bus Configuration 1.0//EN\"\n \"http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd\">\n<busconfig>\n  <type>session</type>\n  <listen>{address}</listen>\n  <auth>EXTERNAL</auth>\n  <policy context=\"default\">\n    <allow send_destination=\"*\" eavesdrop=\"true\"/>\n    <allow eavesdrop=\"true\"/>\n    <allow own=\"*\"/>\n  </policy>\n  <servicedir>{}</servicedir>\n</busconfig>\n",
        services.display()
    );
    let config_path = root.join("session.conf");
    std::fs::write(&config_path, config).unwrap();

    // The activated service inherits this environment. Remove the display so a
    // developer desktop does not get a Millscale window and the test exercises
    // the activation path is the same on the headless CI machine. All user
    // state is rooted in the temporary directory.
    let mut cmd = Command::new("dbus-daemon");
    cmd.args([
        "--nofork",
        "--config-file",
        config_path.to_str().unwrap(),
        "--print-address=1",
        "--print-pid=1",
    ]);
    cmd.env("DBUS_SESSION_BUS_ADDRESS", &address)
        .env("HOME", root)
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("MILLSCALE_NO_CONFIG", "1")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .stdout(Stdio::piped())
        .stderr(Stdio::from(
            std::fs::File::create(root.join("daemon.err")).unwrap(),
        ));
    let mut child = cmd.spawn().expect("dbus-daemon must be installed");
    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);
    let mut address_line = String::new();
    reader.read_line(&mut address_line).unwrap();
    let mut pid_line = String::new();
    reader.read_line(&mut pid_line).unwrap();
    let address = address_line.trim().to_string();
    assert!(
        address.starts_with("unix:path="),
        "unexpected bus address {address:?}"
    );
    (child, address)
}

#[test]
#[ignore = "requires a built millscale binary and dbus-daemon; run under dbus-run-session"]
fn cold_activation_serves_own_name_and_filemanager1() {
    let root = temp_root("activation");
    let target = root.join("target");
    std::fs::create_dir_all(&target).unwrap();
    let file = root.join("file.txt");
    std::fs::write(&file, b"fixture").unwrap();
    let bin = millscale_binary();
    let (mut bus, address) = start_private_bus(&root, &quote_exec(&bin));

    let conn = zbus::block_on(zbus::connection::Builder::address(address.as_str()).build())
        .expect("private bus connection");
    let has_owner = |name: &str| {
        let reply = call_to(
            &conn,
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameHasOwner",
            &(name,),
        );
        reply.body().deserialize::<bool>().unwrap()
    };
    assert!(!has_owner("org.millscale.Millscale"));
    assert!(!has_owner("org.freedesktop.FileManager1"));

    // FileManager1 activation without a running Millscale. The service process
    // may fail to create a GUI window in the headless environment after it has
    // answered the call; the D-Bus activation and method mapping are what this
    // test verifies.
    call(
        &conn,
        "org.freedesktop.FileManager1",
        "ShowFolders",
        &(
            vec![millscale_gui::x11::path_to_uri(&target)],
            "startup-cold".to_string(),
        ),
    );
    call(
        &conn,
        "org.freedesktop.FileManager1",
        "ShowItems",
        &(
            vec![millscale_gui::x11::path_to_uri(&file)],
            "startup-cold".to_string(),
        ),
    );
    call(
        &conn,
        "org.freedesktop.FileManager1",
        "ShowItemProperties",
        &(
            vec![millscale_gui::x11::path_to_uri(&file)],
            "startup-cold".to_string(),
        ),
    );

    // The same process or a fresh activation must also answer Millscale's own
    // name. Call Open with a real temporary directory so classification does
    // not happen against the operator's filesystem.
    let reply = call_to(
        &conn,
        "org.millscale.Millscale",
        "/org/millscale/Millscale",
        "org.millscale.Millscale",
        "Open",
        &(
            vec![millscale_gui::x11::path_to_uri(&target)],
            Vec::<String>::new(),
            Vec::<String>::new(),
            false,
            "startup-cold".to_string(),
        ),
    );
    assert_eq!(reply.body().deserialize::<u32>().unwrap(), 1);

    // Let any display-capable service hit its harness exit guard, then stop the
    // private bus. The temporary tree is never the operator's home or Trash.
    std::thread::sleep(Duration::from_millis(1100));
    let _ = bus.kill();
    let _ = bus.wait();
    let _ = std::fs::remove_dir_all(&root);
}

fn child_pids(pid: u32) -> Vec<u32> {
    let mut children = Vec::new();
    let task_dir = format!("/proc/{pid}/task");
    let entries = std::fs::read_dir(task_dir).expect("read /proc task directory");
    for entry in entries.flatten() {
        if let Ok(text) = std::fs::read_to_string(entry.path().join("children")) {
            children.extend(
                text.split_whitespace()
                    .filter_map(|token| token.parse::<u32>().ok()),
            );
        }
    }
    children.sort_unstable();
    children.dedup();
    children
}

#[test]
#[ignore = "requires a built millscale binary and dbus-daemon; run under dbus-run-session"]
fn idle_service_has_no_decoder_workers_before_a_request() {
    let root = temp_root("idle-service");
    let bin = millscale_binary();
    let (mut bus, address) = start_private_bus(&root, &quote_exec(&bin));

    let mut service = Command::new(&bin)
        .arg("--service")
        .env("DBUS_SESSION_BUS_ADDRESS", &address)
        .env("HOME", &root)
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("MILLSCALE_NO_CONFIG", "1")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start --service");
    let pid = service.id();

    let conn = zbus::block_on(zbus::connection::Builder::address(address.as_str()).build())
        .expect("private bus connection");
    let owned = |name: &str| {
        let reply = call_to(
            &conn,
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameHasOwner",
            &(name,),
        );
        reply.body().deserialize::<bool>().unwrap()
    };
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !owned("org.millscale.Millscale") {
        assert!(
            std::time::Instant::now() < deadline,
            "the idle service did not acquire org.millscale.Millscale"
        );
        std::thread::sleep(Duration::from_millis(20));
    }

    // A windowless --service must spawn no decoder/helper child processes while
    // it waits for its first request (ADR-0031-C01).
    assert_eq!(
        child_pids(pid),
        Vec::<u32>::new(),
        "idle service must not spawn decoder workers before a request"
    );

    let _ = service.kill();
    let _ = service.wait();
    let _ = bus.kill();
    let _ = bus.wait();
    let _ = std::fs::remove_dir_all(&root);
}

struct MockPrimary {
    tx: std::sync::mpsc::Sender<Opened>,
}

#[zbus::interface(name = "org.millscale.Millscale")]
impl MockPrimary {
    fn open(
        &self,
        uris: Vec<String>,
        select: Vec<String>,
        properties: Vec<String>,
        trash: bool,
        startup_id: String,
    ) -> u32 {
        let _ = self.tx.send((uris, select, properties, trash, startup_id));
        1
    }
}

#[test]
#[ignore = "requires a built millscale binary and dbus-daemon; run under dbus-run-session"]
fn cli_forwarding_delivers_to_a_primary_millscale() {
    let root = temp_root("cli-forward");
    let target = root.join("target");
    std::fs::create_dir_all(&target).unwrap();
    let bin = millscale_binary();
    let (mut bus, address) = start_private_bus(&root, &quote_exec(&bin));

    let (tx, rx) = std::sync::mpsc::channel();
    let mock_conn = zbus::block_on(async {
        let conn = zbus::connection::Builder::address(address.as_str())
            .serve_at(ipc::SERVICE_PATH, MockPrimary { tx })
            .build()
            .await
            .expect("mock primary connection");
        conn.request_name_with_flags(ipc::SERVICE_NAME, zbus::fdo::RequestNameFlags::DO_NOT_QUEUE)
            .await
            .expect("claim the primary name");
        conn
    });

    let output = Command::new("timeout")
        .arg("5")
        .arg(&bin)
        .arg("--no-session")
        .arg(&target)
        .env("DBUS_SESSION_BUS_ADDRESS", &address)
        .env("HOME", &root)
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("MILLSCALE_NO_CONFIG", "1")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .expect("run a second millscale process");
    assert!(
        output.status.success(),
        "the second process must forward and exit 0; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let (uris, select, properties, trash, _startup) = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the second process must deliver its launch to the primary");
    assert_eq!(
        uris,
        vec![millscale_gui::x11::path_to_uri(&target)],
        "the forwarded target must be the requested directory"
    );
    assert!(select.is_empty());
    assert!(properties.is_empty());
    assert!(!trash);

    drop(mock_conn);
    let _ = bus.kill();
    let _ = bus.wait();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
#[ignore = "requires a built millscale binary and dbus-daemon; run under dbus-run-session"]
fn filemanager1_conflict_does_not_steal_the_name() {
    let root = temp_root("fm1-conflict");
    let bin = millscale_binary();
    let (mut bus, address) = start_private_bus(&root, &quote_exec(&bin));

    let mock_conn = zbus::block_on(async {
        let conn = zbus::connection::Builder::address(address.as_str())
            .build()
            .await
            .expect("mock FileManager1 connection");
        conn.request_name_with_flags(
            ipc::FILE_MANAGER1_NAME,
            zbus::fdo::RequestNameFlags::DO_NOT_QUEUE,
        )
        .await
        .expect("claim FileManager1");
        conn
    });
    let mock_owner = mock_conn.unique_name().expect("unique name").to_string();

    // Start a service process while the mock owns FileManager1. Millscale must
    // keep its own name, report the conflict, and leave the mock in place.
    let mut service = Command::new(&bin)
        .arg("--service")
        .env("DBUS_SESSION_BUS_ADDRESS", &address)
        .env("HOME", &root)
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("MILLSCALE_NO_CONFIG", "1")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start millscale --service");
    let stderr = service.stderr.take().expect("service stderr");
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if line.contains("org.freedesktop.FileManager1 is owned by another service") {
                let _ = tx.send(line);
                return;
            }
        }
    });
    let conflict = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the service must report the FileManager1 conflict");
    assert!(
        conflict.contains("DoNotQueue") || conflict.contains("Mask the other service file"),
        "unexpected conflict report: {conflict}"
    );

    let conn = zbus::block_on(zbus::connection::Builder::address(address.as_str()).build())
        .expect("test bus connection");
    let owner = call_to(
        &conn,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "GetNameOwner",
        &(ipc::FILE_MANAGER1_NAME,),
    )
    .body()
    .deserialize::<String>()
    .unwrap();
    assert_eq!(owner, mock_owner, "the mock owner must not be replaced");

    let _ = service.kill();
    let _ = service.wait();
    drop(mock_conn);
    let _ = bus.kill();
    let _ = bus.wait();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
#[ignore = "requires a built millscale binary and dbus-daemon; run under dbus-run-session"]
fn filemanager1_forwarder_does_not_replace_a_primary_millscale() {
    let root = temp_root("forwarder");
    let target = root.join("target");
    std::fs::create_dir_all(&target).unwrap();
    let bin = millscale_binary();
    let (mut bus, address) = start_private_bus(&root, &quote_exec(&bin));

    let (tx, rx) = std::sync::mpsc::channel();
    let mock_conn = zbus::block_on(async {
        let conn = zbus::connection::Builder::address(address.as_str())
            .serve_at(ipc::SERVICE_PATH, MockPrimary { tx })
            .build()
            .await
            .expect("mock primary connection");
        conn.request_name_with_flags(ipc::SERVICE_NAME, zbus::fdo::RequestNameFlags::DO_NOT_QUEUE)
            .await
            .expect("claim the primary name");
        conn
    });

    // FileManager1 activation starts a service process. It cannot take the
    // primary name (the mock owns it), so it must forward rather than opening a
    // window of its own.
    call(
        &mock_conn,
        "org.freedesktop.FileManager1",
        "ShowFolders",
        &(
            vec![millscale_gui::x11::path_to_uri(&target)],
            "startup-forward".to_string(),
        ),
    );
    let (uris, select, properties, trash, startup) = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the forwarder must deliver the request to the primary");
    assert_eq!(uris, vec![millscale_gui::x11::path_to_uri(&target)]);
    assert!(select.is_empty());
    assert!(properties.is_empty());
    assert!(!trash);
    assert_eq!(startup, "startup-forward");
    drop(mock_conn);

    std::thread::sleep(Duration::from_millis(150));
    let _ = bus.kill();
    let _ = bus.wait();
    let _ = std::fs::remove_dir_all(&root);
}
