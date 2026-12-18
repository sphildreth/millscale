//! Desktop launch and session-bus integration (ADR-0027).
//!
//! A desktop launch (`inode/directory`, `xdg-open`, a portal or
//! `org.freedesktop.FileManager1`) is forwarded to the one process that owns
//! `org.millscale.Millscale` for the user session. The service object only
//! posts a [`Launch`] onto a channel; it never touches the UI or the
//! filesystem underneath an open window unless it must classify an incoming
//! URI, which happens on the bus thread, not the UI thread.
//!
//! The service is deliberately namespaced in `millscale-gui` and has no
//! dependency on the window backend. Tests exercise the mapping directly and
//! the private-bus integration test exercises the real wire protocol.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::interface;

use crate::platform::Notify;
use crate::x11::{path_to_uri, uri_to_path};

/// Millscale's own activation service.
pub const SERVICE_NAME: &str = "org.millscale.Millscale";
pub const SERVICE_PATH: &str = "/org/millscale/Millscale";
/// The freedesktop file-manager service.
pub const FILE_MANAGER1_NAME: &str = "org.freedesktop.FileManager1";
pub const FILE_MANAGER1_PATH: &str = "/org/freedesktop/FileManager1";

/// A raw launch argument: a filesystem path or a URI. Parsing stays lossless
/// until the bus thread (or `main` before the window exists) classifies it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchArg {
    Path(PathBuf),
    Uri(String),
}

impl LaunchArg {
    pub fn from_text(text: &str) -> Self {
        if text.contains("://") || text.starts_with("trash:") {
            Self::Uri(text.to_string())
        } else {
            Self::Path(PathBuf::from(text))
        }
    }

    /// Classify an `open` argument as a directory or file.
    pub fn classify_open(&self) -> Result<Entry, String> {
        match self {
            Self::Uri(uri) => classify_uri(uri),
            Self::Path(path) => classify_path(path),
        }
    }

    /// Classify a `--select` argument: the caller has already decided this is
    /// a reveal request, so a missing file is not rejected before the parent
    /// can be scanned and the absence reported.
    pub fn classify_select(&self) -> Result<Entry, String> {
        if let Self::Uri(uri) = self {
            if uri == "trash://" || uri == "trash:" {
                return Ok(Entry::Trash);
            }
            // A virtual or remote `--select` target is a location request, not
            // a reveal inside a local parent.
            if let Some((scheme, _)) = uri.split_once(':')
                && !scheme.eq_ignore_ascii_case("file")
            {
                return classify_uri(uri);
            }
        }
        let path = match self {
            Self::Uri(uri) => uri_to_path_checked(uri)?,
            Self::Path(path) => path.clone(),
        };
        let path = std::path::absolute(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Entry::File(path))
    }
}

/// Build a launch from the parsed CLI surface. `startup_id` is the desktop's
/// activation token/startup id, if the caller provided one.
pub fn launch_from_args(
    open: &[LaunchArg],
    select: Option<&LaunchArg>,
    open_trash: bool,
    startup_id: String,
) -> Result<Option<Launch>, String> {
    let mut entries = Vec::new();
    for arg in open {
        entries.push(arg.classify_open()?);
    }
    if let Some(arg) = select {
        entries.push(arg.classify_select()?);
    }
    if open_trash {
        entries.push(Entry::Trash);
    }
    if entries.is_empty() {
        return Ok(None);
    }
    Ok(Some(Launch {
        entries,
        startup_id,
    }))
}

fn classify_path(path: &std::path::Path) -> Result<Entry, String> {
    let path = std::path::absolute(path).map_err(|e| format!("{}: {e}", path.display()))?;
    match std::fs::metadata(&path) {
        Ok(m) if m.is_dir() => Ok(Entry::Dir(path)),
        Ok(_) => Ok(Entry::File(path)),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// One item a desktop launch asked to display.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    /// Open this directory.
    Dir(PathBuf),
    /// Open the parent directory and select this item.
    File(PathBuf),
    /// Open the Trash location.
    Trash,
    /// Open the parent, select the item and show Properties.
    Properties(PathBuf),
    /// Open a non-local file-manager location (ADR-0032).
    Virtual(VirtualLocation),
}

/// A file-manager location that is not a local directory path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VirtualLocation {
    Recent,
    Computer,
    Network,
    Trash,
    /// A validated remote location; the URI never contains a password.
    Remote(String),
}

impl VirtualLocation {
    /// Canonical URI used when forwarding this location over D-Bus.
    pub fn uri(&self) -> String {
        match self {
            Self::Recent => "recent:///".into(),
            Self::Computer => "computer:///".into(),
            Self::Network => "network:///".into(),
            Self::Trash => "trash:///".into(),
            Self::Remote(uri) => uri.clone(),
        }
    }

    /// Short label for a tab, pane breadcrumb and status message.
    pub fn label(&self) -> String {
        match self {
            Self::Recent => "Recent".into(),
            Self::Computer => "Computer".into(),
            Self::Network => "Network".into(),
            Self::Trash => "Trash".into(),
            Self::Remote(uri) => uri
                .split("://")
                .next()
                .map(|scheme| format!("{scheme}…"))
                .unwrap_or_else(|| "Remote".into()),
        }
    }
}

/// A decoded desktop launch. The service thread performs the metadata
/// classification, so the UI thread only applies paths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub entries: Vec<Entry>,
    pub startup_id: String,
}

impl Launch {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Decode the wire representation used by our own `Open` method and by
    /// `org.freedesktop.FileManager1`. `open` entries are classified with one
    /// bounded metadata call on the bus thread; `select` and `properties`
    /// entries are explicitly files, so `ShowItems`/`ShowItemProperties` do
    /// not need an extra stat.
    pub fn from_payload(
        open: Vec<String>,
        select: Vec<String>,
        properties: Vec<String>,
        trash: bool,
        startup_id: String,
    ) -> Result<Self, String> {
        let mut entries = Vec::new();
        for uri in open {
            entries.push(classify_uri(&uri)?);
        }
        for uri in select {
            entries.push(Entry::File(uri_to_path_checked(&uri)?));
        }
        for uri in properties {
            entries.push(Entry::Properties(uri_to_path_checked(&uri)?));
        }
        if trash {
            entries.push(Entry::Trash);
        }
        if entries.is_empty() {
            return Err("no path or URI to open".into());
        }
        Ok(Self {
            entries,
            startup_id,
        })
    }

    /// Encode a launch for forwarding to the owning process. Paths become
    /// RFC 3986 `file:` URIs, so spaces and non-UTF-8 names survive.
    fn to_payload(&self) -> (Vec<String>, Vec<String>, Vec<String>, bool, String) {
        let mut open = Vec::new();
        let select = Vec::new();
        let mut properties = Vec::new();
        let mut trash = false;
        for entry in &self.entries {
            match entry {
                Entry::Dir(p) | Entry::File(p) => open.push(path_to_uri(p)),
                Entry::Trash => trash = true,
                Entry::Properties(p) => properties.push(path_to_uri(p)),
                Entry::Virtual(location) => match location {
                    VirtualLocation::Trash => trash = true,
                    location => open.push(location.uri()),
                },
            }
        }
        (open, select, properties, trash, self.startup_id.clone())
    }
}

/// Forward `launch` to the running Millscale owner. Returns false when no
/// owner exists (or the session bus is unavailable); the caller then starts a
/// normal process.
pub fn forward(launch: &Launch) -> bool {
    if launch.is_empty() {
        return false;
    }
    // Do not autolaunch a bus in tests, SSH commands or a bare tty. Desktop
    // sessions always export this; the environment is the authoritative
    // availability signal.
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        return false;
    }
    let (open, select, properties, trash, startup_id) = launch.to_payload();
    let reply = zbus::block_on(async {
        let conn = zbus::Connection::session().await?;
        conn.call_method(
            Some(SERVICE_NAME),
            SERVICE_PATH,
            Some(SERVICE_NAME),
            "Open",
            &(open, select, properties, trash, startup_id),
        )
        .await
    });
    match reply {
        Ok(_) => true,
        Err(e) => {
            if is_service_unknown(&e) {
                return false;
            }
            eprintln!("millscale: could not forward the desktop open: {e}");
            false
        }
    }
}

fn is_service_unknown(e: &zbus::Error) -> bool {
    matches!(
        e,
        zbus::Error::MethodError(name, _, _)
            if name.as_str() == "org.freedesktop.DBus.Error.ServiceUnknown"
                || name.as_str() == "org.freedesktop.DBus.Error.NameHasNoOwner"
    )
}

/// Which role a `--service` process took at startup. A primary owns
/// `org.millscale.Millscale` and may create the GUI window. A forwarder was
/// activated only for FileManager1 while another Millscale owns the primary
/// name; it must not create a second window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceRole {
    Primary,
    Forwarder,
}

/// A notifier that can be installed after the window exists. The pre-window
/// service holds a slot with no waker; `App::new_with_ipc` installs the real
/// event-loop waker once its window is constructed.
struct NotifySlot {
    inner: Mutex<Option<Notify>>,
}

impl NotifySlot {
    fn new(notify: Notify) -> Self {
        Self {
            inner: Mutex::new(Some(notify)),
        }
    }

    fn call(&self) {
        let notify = self
            .inner
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().cloned());
        if let Some(notify) = notify {
            notify();
        }
    }

    fn set(&self, notify: Notify) {
        if let Ok(mut guard) = self.inner.lock() {
            *guard = Some(notify);
        }
    }
}

/// A running service. Dropping it releases the well-known names and stops the
/// bus executor thread.
pub struct Ipc {
    pub rx: Receiver<Launch>,
    _thread: std::thread::JoinHandle<()>,
    pub file_manager1: bool,
    pub role: ServiceRole,
    notify: Arc<NotifySlot>,
}

impl Ipc {
    /// The FD of the service is not exposed: the UI is woken through the
    /// existing self-pipe, never by polling the bus.
    pub fn owns_file_manager1(&self) -> bool {
        self.file_manager1
    }

    /// Install the event-loop waker after a service was acquired before the
    /// window existed. The service objects call this slot for every launch.
    pub fn set_notify(&self, notify: Notify) {
        self.notify.set(notify);
    }
}

struct Ready {
    file_manager1: bool,
    role: ServiceRole,
}

/// Create the service and claim the names when they are free. Returns `None`
/// when the session bus is unavailable or another Millscale process owns the
/// activation name; the caller then runs as a normal (secondary) process.
pub fn serve(notify: Notify) -> Option<Ipc> {
    match serve_inner(notify, false) {
        Ok(Some(ipc)) => Some(ipc),
        _ => None,
    }
}

/// Acquire a service role for `millscale --service`. A primary owns the
/// Millscale activation name and may create the window; a forwarder owns only
/// FileManager1 while another Millscale owns that name and must forward
/// requests instead of opening a window.
pub fn serve_service(notify: Notify) -> Result<Ipc, String> {
    serve_inner(notify, true)?.ok_or_else(|| "no D-Bus service role is available".to_string())
}

fn serve_inner(notify: Notify, activation: bool) -> Result<Option<Ipc>, String> {
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        return if activation {
            Err("the session bus is unavailable (DBUS_SESSION_BUS_ADDRESS is unset)".into())
        } else {
            Ok(None)
        };
    }
    let slot = Arc::new(NotifySlot::new(notify));
    let service_notify: Notify = {
        let slot = slot.clone();
        Arc::new(move || slot.call())
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(1);
    let thread = std::thread::Builder::new()
        .name("millscale-dbus".into())
        .spawn(move || {
            zbus::block_on(async move {
                let service = Service {
                    tx: tx.clone(),
                    notify: service_notify.clone(),
                };
                let fm1 = FileManager1 {
                    tx,
                    notify: service_notify,
                };
                let conn = match zbus::connection::Builder::session()
                    .serve_at(SERVICE_PATH, service)
                    .serve_at(FILE_MANAGER1_PATH, fm1)
                    .build()
                    .await
                {
                    Ok(c) => c,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e.to_string()));
                        return;
                    }
                };
                let flags = RequestNameFlags::DO_NOT_QUEUE;
                let own_name = match conn.request_name_with_flags(SERVICE_NAME, flags).await {
                    Ok(RequestNameReply::PrimaryOwner) | Ok(RequestNameReply::AlreadyOwner) => true,
                    Ok(_) | Err(zbus::Error::NameTaken) => false,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e.to_string()));
                        return;
                    }
                };
                if !own_name && !activation {
                    let _ = ready_tx.send(Ok(None));
                    return;
                }
                let file_manager1 = match conn
                    .request_name_with_flags(FILE_MANAGER1_NAME, flags)
                    .await
                {
                    Ok(RequestNameReply::PrimaryOwner) | Ok(RequestNameReply::AlreadyOwner) => true,
                    Ok(_) | Err(zbus::Error::NameTaken) => {
                        if own_name {
                            eprintln!(
                                "millscale: {FILE_MANAGER1_NAME} is owned by another service; \
                                 Millscale serves its own activation name. Mask the other service file to let \
                                 Millscale own it (see docs/desktop-integration.md)."
                            );
                        }
                        false
                    }
                    Err(e) => {
                        eprintln!("millscale: {FILE_MANAGER1_NAME} unavailable: {e}");
                        false
                    }
                };
                let role = if own_name {
                    ServiceRole::Primary
                } else if file_manager1 {
                    ServiceRole::Forwarder
                } else {
                    let _ = ready_tx.send(Err(format!(
                        "{SERVICE_NAME} is owned by another process and {FILE_MANAGER1_NAME} is unavailable"
                    )));
                    return;
                };
                if role == ServiceRole::Forwarder {
                    eprintln!(
                        "millscale: {SERVICE_NAME} is owned by another Millscale; \
                         forwarding {FILE_MANAGER1_NAME} requests without opening a window"
                    );
                }
                let _ = ready_tx.send(Ok(Some(Ready {
                    file_manager1,
                    role,
                })));
                // The object server runs on this runtime; keep the thread in
                // `block_on` for the life of the process so calls are served.
                std::future::pending::<()>().await;
            });
        })
        .map_err(|e| format!("could not start the D-Bus service thread: {e}"))?;
    match ready_rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(Some(ready))) => Ok(Some(Ipc {
            rx,
            _thread: thread,
            file_manager1: ready.file_manager1,
            role: ready.role,
            notify: slot,
        })),
        Ok(Ok(None)) => Ok(None),
        Ok(Err(e)) => Err(e),
        Err(_) => Err("desktop activation timed out".into()),
    }
}

const FILE_MANAGER1_USER_SERVICE: &str = "org.millscale.FileManager1.service";
const NEMO_FILE_MANAGER1_SERVICE: &str = "nemo.FileManager1.service";
const FILE_MANAGER1_MARKER: &str = "filemanager1-install";
const FILE_MANAGER1_COMMENT: &str =
    "# Created by millscale --install-filemanager1; remove with --uninstall-filemanager1";

/// Install the per-user FileManager1 activation files. This is only called by
/// an explicit `--install-filemanager1`; nothing in a package installs it.
pub fn install_filemanager1() -> Result<Vec<PathBuf>, String> {
    let data = user_data_home()?;
    let exe = std::env::current_exe()
        .map_err(|e| format!("cannot locate the millscale executable: {e}"))?;
    let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
    install_filemanager1_in(&data, &exe)
}

/// Remove only the files recorded as created by `install_filemanager1_in`.
pub fn uninstall_filemanager1() -> Result<Vec<PathBuf>, String> {
    let data = user_data_home()?;
    uninstall_filemanager1_in(&data)
}

fn user_data_home() -> Result<PathBuf, String> {
    if let Some(data) = std::env::var_os("XDG_DATA_HOME")
        && !data.is_empty()
    {
        return Ok(PathBuf::from(data));
    }
    let home = std::env::var_os("HOME")
        .ok_or_else(|| "HOME is not set and XDG_DATA_HOME is unset".to_string())?;
    Ok(PathBuf::from(home).join(".local").join("share"))
}

fn filemanager1_paths(data_home: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let dir = data_home.join("dbus-1").join("services");
    (
        dir.join(FILE_MANAGER1_USER_SERVICE),
        dir.join(NEMO_FILE_MANAGER1_SERVICE),
        data_home.join("millscale").join(FILE_MANAGER1_MARKER),
    )
}

fn exec_path(path: &Path) -> Result<String, String> {
    let text = path
        .to_str()
        .ok_or_else(|| "the millscale executable path is not valid UTF-8".to_string())?;
    if text
        .chars()
        .any(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '"' | '\\'))
        || text.is_empty()
    {
        Ok(format!(
            "\"{}\"",
            text.replace('\\', "\\\\").replace('"', "\\\"")
        ))
    } else {
        Ok(text.to_string())
    }
}

fn user_service_content(exe: &Path) -> Result<String, String> {
    Ok(format!(
        "{FILE_MANAGER1_COMMENT}\n[D-BUS Service]\nName=org.freedesktop.FileManager1\nExec={} --service\n",
        exec_path(exe)?
    ))
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct InstallMarker {
    service: bool,
    mask: bool,
}

fn read_marker(path: &Path) -> Result<Option<InstallMarker>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
    };
    let mut marker = InstallMarker::default();
    for line in text.lines() {
        match line.trim() {
            "service" => marker.service = true,
            "mask" => marker.mask = true,
            "" => {}
            other => {
                return Err(format!(
                    "unrecognized marker entry in {}: {other}",
                    path.display()
                ));
            }
        }
    }
    Ok(Some(marker))
}

fn write_marker(path: &Path, marker: InstallMarker) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    let mut text = String::new();
    if marker.service {
        text.push_str("service\n");
    }
    if marker.mask {
        text.push_str("mask\n");
    }
    std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

fn is_dev_null_mask(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
        && std::fs::read_link(path)
            .map(|p| p == Path::new("/dev/null"))
            .unwrap_or(false)
}

fn install_filemanager1_in(data_home: &Path, exe: &Path) -> Result<Vec<PathBuf>, String> {
    let (service_path, mask_path, marker_path) = filemanager1_paths(data_home);
    let content = user_service_content(exe)?;
    let mut marker = read_marker(&marker_path)?.unwrap_or_default();
    let mut created = Vec::new();

    let service_exists = match std::fs::symlink_metadata(&service_path) {
        Ok(meta) => {
            if !meta.file_type().is_file() {
                return Err(format!(
                    "{} exists and is not a regular service file; refusing to replace it",
                    service_path.display()
                ));
            }
            let existing = std::fs::read_to_string(&service_path)
                .map_err(|e| format!("cannot read {}: {e}", service_path.display()))?;
            if existing != content {
                return Err(format!(
                    "{} already exists with different contents; refusing to replace it",
                    service_path.display()
                ));
            }
            true
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(format!("cannot inspect {}: {e}", service_path.display())),
    };
    if !service_exists {
        if let Some(parent) = service_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
        std::fs::write(&service_path, &content)
            .map_err(|e| format!("cannot write {}: {e}", service_path.display()))?;
        marker.service = true;
        created.push(service_path.clone());
    }

    match std::fs::symlink_metadata(&mask_path) {
        Ok(_) => {
            if !is_dev_null_mask(&mask_path) {
                let _ = remove_created(&created);
                return Err(format!(
                    "{} exists and is not a /dev/null mask; refusing to replace it",
                    mask_path.display()
                ));
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            let _ = remove_created(&created);
            return Err(format!("cannot inspect {}: {e}", mask_path.display()));
        }
    }
    if !is_dev_null_mask(&mask_path) {
        if let Some(parent) = mask_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
        std::os::unix::fs::symlink("/dev/null", &mask_path)
            .map_err(|e| format!("cannot write {}: {e}", mask_path.display()))?;
        marker.mask = true;
        created.push(mask_path.clone());
    }

    if !created.is_empty() {
        if let Err(e) = write_marker(&marker_path, marker) {
            let _ = remove_created(&created);
            return Err(e);
        }
        created.push(marker_path);
    }
    Ok(created)
}

fn remove_created(created: &[PathBuf]) -> Result<(), String> {
    for path in created {
        match std::fs::symlink_metadata(path) {
            Ok(meta) if meta.file_type().is_symlink() || meta.file_type().is_file() => {
                std::fs::remove_file(path)
                    .map_err(|e| format!("cannot remove {}: {e}", path.display()))?;
            }
            Ok(_) => {
                return Err(format!(
                    "{} is not a file or symlink; refusing to remove it",
                    path.display()
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("cannot inspect {}: {e}", path.display())),
        }
    }
    Ok(())
}

fn uninstall_filemanager1_in(data_home: &Path) -> Result<Vec<PathBuf>, String> {
    let (service_path, mask_path, marker_path) = filemanager1_paths(data_home);
    let Some(marker) = read_marker(&marker_path)? else {
        return Err(format!(
            "{} does not record a Millscale FileManager1 installation",
            marker_path.display()
        ));
    };
    let mut removed = Vec::new();
    if marker.service {
        match std::fs::read_to_string(&service_path) {
            Ok(text)
                if text.contains(FILE_MANAGER1_COMMENT)
                    && text.contains("Name=org.freedesktop.FileManager1") =>
            {
                std::fs::remove_file(&service_path)
                    .map_err(|e| format!("cannot remove {}: {e}", service_path.display()))?;
                removed.push(service_path.clone());
            }
            Ok(_) => {
                return Err(format!(
                    "{} was changed after installation; refusing to remove it",
                    service_path.display()
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("cannot inspect {}: {e}", service_path.display())),
        }
    }
    if marker.mask {
        match std::fs::symlink_metadata(&mask_path) {
            Ok(_) if is_dev_null_mask(&mask_path) => {
                std::fs::remove_file(&mask_path)
                    .map_err(|e| format!("cannot remove {}: {e}", mask_path.display()))?;
                removed.push(mask_path.clone());
            }
            Ok(_) => {
                return Err(format!(
                    "{} was changed after installation; refusing to remove it",
                    mask_path.display()
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("cannot inspect {}: {e}", mask_path.display())),
        }
    }
    std::fs::remove_file(&marker_path)
        .map_err(|e| format!("cannot remove {}: {e}", marker_path.display()))?;
    removed.push(marker_path);
    Ok(removed)
}

fn post(tx: &Sender<Launch>, notify: &Notify, launch: Launch) {
    if tx.send(launch).is_ok() {
        notify();
    }
}

struct Service {
    tx: Sender<Launch>,
    notify: Notify,
}

#[interface(name = "org.millscale.Millscale")]
impl Service {
    /// Forward a desktop open. `select`, `properties` and `trash` are the
    /// explicit `--select`, FileManager1 properties and Trash cases; `uris`
    /// are classified as a directory or file on this bus thread.
    fn open(
        &self,
        uris: Vec<String>,
        select: Vec<String>,
        properties: Vec<String>,
        trash: bool,
        startup_id: String,
    ) -> zbus::fdo::Result<u32> {
        let launch = Launch::from_payload(uris, select, properties, trash, startup_id)
            .map_err(zbus::fdo::Error::InvalidArgs)?;
        post(&self.tx, &self.notify, launch);
        Ok(1)
    }
}

struct FileManager1 {
    tx: Sender<Launch>,
    notify: Notify,
}

#[interface(name = "org.freedesktop.FileManager1")]
impl FileManager1 {
    fn show_folders(&self, uris: Vec<String>, startup_id: String) {
        let entries = uris
            .iter()
            .filter_map(|uri| classify_uri(uri).ok())
            .collect::<Vec<_>>();
        if !entries.is_empty() {
            post(
                &self.tx,
                &self.notify,
                Launch {
                    entries,
                    startup_id,
                },
            );
        }
    }

    fn show_items(&self, uris: Vec<String>, startup_id: String) {
        let entries = uris
            .iter()
            .filter_map(|uri| classify_item_uri(uri))
            .collect::<Vec<_>>();
        if !entries.is_empty() {
            post(
                &self.tx,
                &self.notify,
                Launch {
                    entries,
                    startup_id,
                },
            );
        }
    }

    fn show_item_properties(&self, uris: Vec<String>, startup_id: String) {
        let entries = uris
            .iter()
            .filter_map(|uri| classify_property_uri(uri))
            .collect::<Vec<_>>();
        if !entries.is_empty() {
            post(
                &self.tx,
                &self.notify,
                Launch {
                    entries,
                    startup_id,
                },
            );
        }
    }
}

fn uri_to_path_checked(uri: &str) -> Result<PathBuf, String> {
    if uri == "trash://" || uri == "trash:" {
        return Err("trash is a separate request".into());
    }
    if let Some((scheme, _rest)) = uri.split_once("://") {
        if scheme.eq_ignore_ascii_case("file") {
            return uri_to_path(uri)
                .ok_or_else(|| "unsupported or malformed local file URI".to_string());
        }
        return Err(format!(
            "unsupported URI scheme “{scheme}”; only local file:// paths are valid here"
        ));
    }
    if uri.contains(':') {
        return Err("unsupported or malformed URI".into());
    }
    Ok(PathBuf::from(uri))
}

/// Classify one `open` argument. This is the only metadata read in the launch
/// path for local paths; virtual and remote locations are validated without
/// filesystem or network I/O. The caller is the bus thread or `main` before the
/// window exists.
fn classify_uri(uri: &str) -> Result<Entry, String> {
    if uri == "trash://" || uri == "trash:" {
        return Ok(Entry::Trash);
    }
    let Some((scheme, rest)) = uri.split_once(':') else {
        return classify_local_path(PathBuf::from(uri));
    };
    let scheme = scheme.to_ascii_lowercase();
    match scheme.as_str() {
        "file" => {
            let normalized = format!("file:{rest}");
            let path = uri_to_path(&normalized)
                .ok_or_else(|| "unsupported or malformed local file URI".to_string())?;
            classify_local_path(path)
        }
        "trash" => {
            let root_only = rest.is_empty()
                || rest
                    .strip_prefix("//")
                    .is_some_and(|tail| tail.is_empty() || tail.starts_with('/'));
            if root_only {
                Ok(Entry::Trash)
            } else {
                Err("unsupported or malformed trash URI".into())
            }
        }
        "recent" | "computer" | "network" => {
            if !(rest.is_empty() || rest == "//" || rest == "///") {
                return Err(format!(
                    "the {scheme} location takes no authority or subpath"
                ));
            }
            Ok(Entry::Virtual(match scheme.as_str() {
                "recent" => VirtualLocation::Recent,
                "computer" => VirtualLocation::Computer,
                _ => VirtualLocation::Network,
            }))
        }
        "smb" | "sftp" | "dav" | "davs" | "ftp" | "mtp" | "gphoto2" => {
            let target = format!("{scheme}:{rest}");
            let uri = crate::gvfs::validate_remote(&target)?;
            Ok(Entry::Virtual(VirtualLocation::Remote(uri)))
        }
        _ => Err(format!(
            "unsupported URI scheme “{scheme}”; local file://, trash://, recent://, computer://, network:// and GVFS remote locations are accepted"
        )),
    }
}

fn classify_local_path(path: PathBuf) -> Result<Entry, String> {
    let path = std::path::absolute(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    match std::fs::metadata(&path) {
        Ok(m) if m.is_dir() => Ok(Entry::Dir(path)),
        Ok(_) => Ok(Entry::File(path)),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn classify_item_uri(uri: &str) -> Option<Entry> {
    match uri_to_path_checked(uri) {
        Ok(path) => Some(Entry::File(path)),
        Err(_) => classify_uri(uri).ok(),
    }
}

fn classify_property_uri(uri: &str) -> Option<Entry> {
    match uri_to_path_checked(uri) {
        Ok(path) => Some(Entry::Properties(path)),
        Err(_) => classify_uri(uri).ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path_entry(entries: &[Entry], i: usize) -> &PathBuf {
        match &entries[i] {
            Entry::Dir(p) | Entry::File(p) | Entry::Properties(p) => p,
            Entry::Trash | Entry::Virtual(_) => panic!("expected a path"),
        }
    }

    #[test]
    fn payload_classifies_directories_files_and_trash() {
        let dir = tempfile_dir();
        let file = dir.join("a file.txt");
        std::fs::write(&file, b"x").unwrap();
        let launch = Launch::from_payload(
            vec![path_to_uri(&dir), path_to_uri(&file)],
            vec![],
            vec![],
            true,
            "startup-1".into(),
        )
        .unwrap();
        assert!(matches!(launch.entries[0], Entry::Dir(_)));
        assert!(matches!(launch.entries[1], Entry::File(_)));
        assert_eq!(launch.entries[2], Entry::Trash);
        assert_eq!(launch.startup_id, "startup-1");
        assert_eq!(path_entry(&launch.entries, 1), &file);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn supported_virtual_and_remote_schemes_classify() {
        assert_eq!(
            classify_uri("recent://").unwrap(),
            Entry::Virtual(VirtualLocation::Recent)
        );
        assert_eq!(
            classify_uri("recent:///").unwrap(),
            Entry::Virtual(VirtualLocation::Recent)
        );
        assert_eq!(
            classify_uri("computer://").unwrap(),
            Entry::Virtual(VirtualLocation::Computer)
        );
        assert_eq!(
            classify_uri("network:///").unwrap(),
            Entry::Virtual(VirtualLocation::Network)
        );
        assert_eq!(classify_uri("trash://").unwrap(), Entry::Trash);
        assert_eq!(classify_uri("trash:///").unwrap(), Entry::Trash);
        for uri in [
            "smb://server/share",
            "sftp://user@host/",
            "dav://host/",
            "davs://host/",
            "ftp://host/",
            "mtp://[usb:001,002]/",
            "gphoto2://camera/",
        ] {
            assert!(
                matches!(
                    classify_uri(uri),
                    Ok(Entry::Virtual(VirtualLocation::Remote(_)))
                ),
                "{uri}"
            );
        }
        let launch = Launch {
            entries: vec![
                Entry::Virtual(VirtualLocation::Recent),
                Entry::Virtual(VirtualLocation::Remote("sftp://host/".into())),
                Entry::Trash,
            ],
            startup_id: "startup-9".into(),
        };
        let (open, select, properties, trash, startup) = launch.to_payload();
        assert_eq!(open, vec!["recent:///", "sftp://host/"]);
        assert!(select.is_empty() && properties.is_empty());
        assert!(trash);
        assert_eq!(startup, "startup-9");
        assert_eq!(
            Launch::from_payload(open, select, properties, trash, startup).unwrap(),
            launch
        );
    }

    #[test]
    fn malformed_virtual_and_unsafe_uris_are_rejected() {
        for uri in [
            "file://host/a",
            "http://example.invalid/a",
            "https://example.invalid/a",
            "javascript:alert(1)",
            "data:text/plain,x",
            "recent://host/x",
            "computer:///x",
            "network:///x",
            "trash://host/x",
            "smb://",
            "smb:///share",
            "mtp:///",
            "gphoto2:///",
        ] {
            assert!(classify_uri(uri).is_err(), "{uri}");
        }
        for uri in [
            "smb://user:secret@server/share",
            "mtp://user:secret@device/",
            "gphoto2://user:secret@camera/",
        ] {
            let err = classify_uri(uri).unwrap_err();
            assert!(!err.contains("secret"), "secret leaked for {uri}: {err}");
        }
        assert!(Launch::from_payload(vec![], vec![], vec![], false, String::new()).is_err());
    }

    #[test]
    fn file_manager1_show_items_preselects_without_a_stat() {
        let launch = Launch::from_payload(
            vec![],
            vec!["file:///tmp/one%20two".into()],
            vec![],
            false,
            String::new(),
        )
        .unwrap();
        assert_eq!(
            launch.entries,
            vec![Entry::File(PathBuf::from("/tmp/one two"))]
        );
    }

    #[test]
    fn selecting_a_missing_file_is_still_a_reveal_request() {
        // FileManager1 may ask to reveal a path that vanished; the UI reports
        // it after the parent scan instead of dropping the request silently.
        let launch = Launch::from_payload(
            vec![],
            vec!["file:///tmp/does-not-exist-xyz".into()],
            vec![],
            false,
            String::new(),
        )
        .unwrap();
        assert!(matches!(launch.entries[0], Entry::File(_)));
    }

    #[test]
    fn payload_round_trips_non_utf8_and_spaces() {
        use std::os::unix::ffi::OsStringExt;
        let path = PathBuf::from(std::ffi::OsString::from_vec(
            b"/tmp/ms-ipc-\xff space".to_vec(),
        ));
        let launch = Launch {
            entries: vec![Entry::File(path.clone())],
            startup_id: String::new(),
        };
        let (open, _, _, _, _) = launch.to_payload();
        let decoded = uri_to_path_checked(&open[0]).unwrap();
        assert_eq!(decoded, path);
    }

    #[test]
    fn filemanager1_helper_installs_and_uninstalls_only_its_files() {
        let data = tempfile_dir();
        let exe = PathBuf::from("/usr/bin/millscale");
        let created = install_filemanager1_in(&data, &exe).unwrap();
        assert_eq!(created.len(), 3, "service, mask and marker are recorded");
        let service = data.join("dbus-1/services/org.millscale.FileManager1.service");
        let mask = data.join("dbus-1/services/nemo.FileManager1.service");
        let marker = data.join("millscale/filemanager1-install");
        let text = std::fs::read_to_string(&service).unwrap();
        assert!(text.contains("Name=org.freedesktop.FileManager1"));
        assert!(text.contains("Exec=/usr/bin/millscale --service"));
        assert!(is_dev_null_mask(&mask));
        assert!(marker.is_file());

        // A second install is idempotent and creates nothing new.
        assert!(install_filemanager1_in(&data, &exe).unwrap().is_empty());
        let removed = uninstall_filemanager1_in(&data).unwrap();
        assert_eq!(removed.len(), 3);
        assert!(!service.exists());
        assert!(std::fs::symlink_metadata(&mask).is_err());
        assert!(!marker.exists());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn filemanager1_helper_refuses_conflicts_and_rolls_back() {
        let data = tempfile_dir();
        let exe = PathBuf::from("/usr/bin/millscale");
        let service = data.join("dbus-1/services/org.millscale.FileManager1.service");
        std::fs::create_dir_all(service.parent().unwrap()).unwrap();
        std::fs::write(&service, "someone else's service\n").unwrap();
        assert!(install_filemanager1_in(&data, &exe).is_err());
        assert_eq!(
            std::fs::read_to_string(&service).unwrap(),
            "someone else's service\n"
        );

        let data2 = tempfile_dir();
        let mask = data2.join("dbus-1/services/nemo.FileManager1.service");
        std::fs::create_dir_all(mask.parent().unwrap()).unwrap();
        std::fs::write(&mask, "not a mask").unwrap();
        assert!(install_filemanager1_in(&data2, &exe).is_err());
        assert!(
            !data2
                .join("dbus-1/services/org.millscale.FileManager1.service")
                .exists(),
            "the service created before the mask conflict is rolled back"
        );
        assert!(!data2.join("millscale/filemanager1-install").exists());
        let _ = std::fs::remove_dir_all(&data);
        let _ = std::fs::remove_dir_all(&data2);
    }

    #[test]
    fn filemanager1_helper_leaves_a_preexisting_user_mask_alone() {
        let data = tempfile_dir();
        let exe = PathBuf::from("/usr/bin/millscale");
        let mask = data.join("dbus-1/services/nemo.FileManager1.service");
        std::fs::create_dir_all(mask.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink("/dev/null", &mask).unwrap();
        install_filemanager1_in(&data, &exe).unwrap();
        uninstall_filemanager1_in(&data).unwrap();
        assert!(
            is_dev_null_mask(&mask),
            "a pre-existing mask is not ours to remove"
        );
        let _ = std::fs::remove_dir_all(&data);
    }

    fn tempfile_dir() -> PathBuf {
        let base = std::env::temp_dir().join(format!(
            "millscale-ipc-{}",
            std::process::id() as u64
                + std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(0)
        ));
        std::fs::create_dir_all(&base).unwrap();
        base
    }
}
