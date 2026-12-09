//! Wire-level checks for the desktop service. Run under a private session bus:
//!
//! ```sh
//! dbus-run-session -- cargo test --locked -p millscale-gui-lib --test filemanager1 -- --ignored
//! ```
//!
//! The test is ignored by default because a developer or CI machine without a
//! session bus would otherwise fail on `Connection::session`.

use std::sync::Arc;
use std::time::Duration;

use millscale_gui::ipc::{self, Entry};
use zbus::Connection;

fn call(
    conn: &Connection,
    iface: &str,
    method: &str,
    body: &(impl zbus::export::serde::Serialize + zbus::zvariant::Type),
) -> zbus::Message {
    zbus::block_on(async {
        conn.call_method(
            Some(iface),
            "/org/freedesktop/FileManager1",
            Some(iface),
            method,
            body,
        )
        .await
    })
    .unwrap()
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
