//! File associations and the "Open With" chooser (MS-202).
//!
//! Everything here is pure-`std` and testable against synthetic XDG trees: the
//! loader takes explicit [`XdgDirs`] rather than reading the environment, so a
//! test never depends on the host's installed desktop files.
//!
//! # What this implements
//!
//! * discovery of `*.desktop` entries under `$XDG_DATA_HOME/applications` and
//!   each `$XDG_DATA_DIRS/applications`, with desktop-file-ID precedence;
//! * MIME detection from the shared-mime-info `mime/globs` database;
//! * the recommended-application set (`MimeType=` contains the MIME type) and
//!   the current default from the standard `mimeapps.list` search order;
//! * explicit default changes written atomically to
//!   `$XDG_CONFIG_HOME/mimeapps.list`;
//! * `Exec=` tokenisation and field-code expansion with **no shell**: the file
//!   name is always one argv element and `$()`, backticks and quotes stay
//!   literal bytes.
//!
//! Everything that reads the filesystem is called from a background worker;
//! nothing in this module is invoked on the UI thread.

use std::fmt;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A desktop file larger than this is not a launcher we should trust.
pub const MAX_DESKTOP_BYTES: u64 = 256 * 1024;
/// Bounded application scan.
pub const MAX_APPLICATIONS: usize = 4096;
/// Bound on the MIME glob database (lines are small; this is generous).
pub const MAX_GLOB_ENTRIES: usize = 200_000;
/// Maximum `mimeapps.list` size we will read.
pub const MAX_MIMEAPPS_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XdgDirs {
    pub data_home: PathBuf,
    pub data_dirs: Vec<PathBuf>,
    pub config_home: PathBuf,
    pub config_dirs: Vec<PathBuf>,
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn home() -> PathBuf {
    env_path("HOME").unwrap_or_else(|| PathBuf::from("/"))
}

fn split_paths(value: std::ffi::OsString) -> Vec<PathBuf> {
    std::env::split_paths(&value)
        .filter(|p| !p.as_os_str().is_empty())
        .collect()
}

impl XdgDirs {
    /// Resolve the standard XDG variables, with their specified defaults.
    pub fn from_env() -> Self {
        let data_home = env_path("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local/share"));
        let data_dirs = std::env::var_os("XDG_DATA_DIRS")
            .filter(|v| !v.is_empty())
            .map(split_paths)
            .unwrap_or_else(|| {
                vec![
                    PathBuf::from("/usr/local/share"),
                    PathBuf::from("/usr/share"),
                ]
            });
        let config_home = env_path("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config"));
        let config_dirs = std::env::var_os("XDG_CONFIG_DIRS")
            .filter(|v| !v.is_empty())
            .map(split_paths)
            .unwrap_or_else(|| vec![PathBuf::from("/etc/xdg")]);
        Self {
            data_home,
            data_dirs,
            config_home,
            config_dirs,
        }
    }

    /// Explicit directories, used by tests and by the benchmark harness.
    #[allow(dead_code)]
    pub fn from_parts(data_home: PathBuf, data_dirs: Vec<PathBuf>, config_home: PathBuf) -> Self {
        Self {
            data_home,
            data_dirs,
            config_home,
            config_dirs: Vec::new(),
        }
    }

    fn application_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = vec![self.data_home.join("applications")];
        dirs.extend(self.data_dirs.iter().map(|d| d.join("applications")));
        dirs
    }

    fn mimeapps_files(&self) -> Vec<PathBuf> {
        let mut files = vec![self.config_home.join("mimeapps.list")];
        files.extend(self.config_dirs.iter().map(|d| d.join("mimeapps.list")));
        for dir in self.application_dirs() {
            files.push(dir.join("mimeapps.list"));
        }
        files
    }
}

// ------------------------------------------------------------ desktop entries

/// One usable `[Desktop Entry]` of `Type=Application`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopApp {
    /// Desktop file ID: the path relative to `applications/`, `/` -> `-`.
    pub id: String,
    pub name: String,
    pub generic_name: Option<String>,
    pub exec: String,
    pub mime_types: Vec<String>,
    pub terminal: bool,
    pub icon: Option<String>,
    pub path: PathBuf,
    /// `NoDisplay=true` keeps an application out of ordinary menus. Millscale's
    /// chooser still hides it by default, but an explicit application pick or a
    /// user-created association must be able to find it.
    pub no_display: bool,
}

impl DesktopApp {
    pub fn supports(&self, mime: &str) -> bool {
        self.mime_types.iter().any(|m| m == mime)
    }
}

fn unescape_value(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// Parse a desktop file. Returns `None` for entries a chooser must not show:
/// non-applications, hidden entries, `NoDisplay=true`, or entries missing a
/// name or an `Exec` line.
pub fn parse_desktop_entry(id: &str, path: &Path, text: &str) -> Option<DesktopApp> {
    let mut section = String::new();
    let mut fields: Vec<(String, String)> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed[1..trimmed.len() - 1].to_string();
            continue;
        }
        if section != "Desktop Entry" {
            continue;
        }
        if let Some(eq) = line.find('=') {
            let mut key = line[..eq].trim().to_string();
            // Localised variants (Name[de]) are ignored; the unlocalised key
            // is the portable fallback.
            if let Some(bracket) = key.find('[') {
                key.truncate(bracket);
            }
            fields.push((key, unescape_value(line[eq + 1..].trim())));
        }
    }

    let get = |name: &str| {
        fields
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    };
    if get("Type").as_deref() != Some("Application") {
        return None;
    }
    if get("Hidden").as_deref() == Some("true") {
        return None;
    }
    let name = get("Name")?;
    let exec = get("Exec")?;
    if name.trim().is_empty() || exec.trim().is_empty() {
        return None;
    }
    let mime_types = get("MimeType")
        .map(|v| {
            v.split(';')
                .map(str::trim)
                .filter(|m| !m.is_empty() && m.contains('/'))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    Some(DesktopApp {
        id: id.to_string(),
        name,
        generic_name: get("GenericName"),
        exec,
        mime_types,
        terminal: get("Terminal").as_deref() == Some("true"),
        icon: get("Icon"),
        path: path.to_path_buf(),
        no_display: get("NoDisplay").as_deref() == Some("true"),
    })
}

fn walk_desktop_files(base: &Path, dir: &Path, depth: u32, out: &mut Vec<(String, PathBuf)>) {
    if depth > 4 || out.len() >= MAX_APPLICATIONS * 2 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        if out.len() >= MAX_APPLICATIONS * 2 {
            break;
        }
        let Ok(ft) = entry.file_type() else { continue };
        let p = entry.path();
        if ft.is_dir() {
            walk_desktop_files(base, &p, depth + 1, out);
        } else if ft.is_file() && p.extension().map(|e| e == "desktop").unwrap_or(false) {
            let rel = p.strip_prefix(base).unwrap_or(&p);
            let id = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("-");
            out.push((id, p));
        }
    }
}

/// Load every visible application from the given XDG tree.
///
/// Earlier data directories win for a duplicate desktop-file ID, which is the
/// XDG rule (user overrides system). The scan is bounded in count, depth and
/// file size.
#[allow(dead_code)] // ordinary chooser filtering now uses the all-entries scan
pub fn load_applications(dirs: &XdgDirs) -> Vec<DesktopApp> {
    load_entries(dirs, false)
}

/// Load every selectable application, including `NoDisplay=true` entries.
/// `Hidden=true` entries remain excluded: the user explicitly deleted those.
/// The explicit application picker uses this set; the ordinary chooser keeps
/// using [`load_applications`].
pub fn load_all_applications(dirs: &XdgDirs) -> Vec<DesktopApp> {
    load_entries(dirs, true)
}

fn load_entries(dirs: &XdgDirs, include_no_display: bool) -> Vec<DesktopApp> {
    let mut seen = std::collections::HashSet::new();
    let mut apps = Vec::new();
    for base in dirs.application_dirs() {
        let mut files = Vec::new();
        walk_desktop_files(&base, &base, 0, &mut files);
        for (id, path) in files {
            if !seen.insert(id.clone()) {
                continue;
            }
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            if !meta.is_file() || meta.len() > MAX_DESKTOP_BYTES {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            if let Some(app) = parse_desktop_entry(&id, &path, &text)
                && (include_no_display || !app.no_display)
            {
                apps.push(app);
                if apps.len() >= MAX_APPLICATIONS {
                    return apps;
                }
            }
        }
    }
    apps
}

// -------------------------------------------------------------------- MIME

/// Wildcard match for XDG globs: `*` and `?`.
pub fn glob_match(pattern: &str, name: &str) -> bool {
    let p = pattern.to_lowercase();
    let n = name.to_lowercase();
    let p: Vec<char> = p.chars().collect();
    let n: Vec<char> = n.chars().collect();
    // Iterative wildcard matcher: O(p*n) worst case, but patterns are tiny.
    let (mut pi, mut ni) = (0usize, 0usize);
    let (mut star, mut mark) = (None, 0usize);
    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ni;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Parse `mime/globs` content into `(mime, glob)` pairs.
pub fn parse_globs(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        if out.len() >= MAX_GLOB_ENTRIES {
            break;
        }
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // `mime/type:glob`. The glob itself may contain ':' on some systems,
        // so split at the first one only.
        if let Some(colon) = line.find(':') {
            let mime = line[..colon].trim();
            let glob = line[colon + 1..].trim();
            if !mime.is_empty() && !glob.is_empty() {
                out.push((mime.to_string(), glob.to_string()));
            }
        }
    }
    out
}

/// Load the glob database from the XDG data directories, earlier directories
/// taking precedence for an identical glob.
pub fn load_globs(dirs: &XdgDirs) -> Vec<(String, String)> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let mut files = vec![dirs.data_home.join("mime/globs")];
    files.extend(dirs.data_dirs.iter().map(|d| d.join("mime/globs")));
    for path in files {
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if meta.len() > 8 * 1024 * 1024 {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        for (mime, glob) in parse_globs(&text) {
            if seen.insert(glob.clone()) {
                out.push((mime, glob));
            }
        }
    }
    out
}

/// Detect a MIME type from the file name using the glob database. The most
/// specific matching glob (longest literal part) wins, matching the intent of
/// shared-mime-info's weights.
pub fn mime_for_name(name: &str, globs: &[(String, String)]) -> String {
    let mut best: Option<(&str, usize)> = None;
    for (mime, glob) in globs {
        if glob_match(glob, name) {
            let specificity = glob.chars().filter(|c| *c != '*').count();
            if best.map(|(_, b)| specificity > b).unwrap_or(true) {
                best = Some((mime, specificity));
            }
        }
    }
    best.map(|(m, _)| m.to_string())
        .unwrap_or_else(|| "application/octet-stream".to_string())
}

pub fn mime_for_path(path: &Path, globs: &[(String, String)]) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    mime_for_name(&name, globs)
}

/// Parse one `mimeapps.list` body into `(section, key, values)`.
fn parse_mimeapps(text: &str) -> Vec<(String, String, Vec<String>)> {
    let mut section = String::new();
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed[1..trimmed.len() - 1].to_string();
            continue;
        }
        if let Some(eq) = line.find('=') {
            let key = line[..eq].trim().to_string();
            let values = line[eq + 1..]
                .split(';')
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_string)
                .collect();
            out.push((section.clone(), key, values));
        }
    }
    out
}

/// The current default application for `mime`, from the standard
/// `mimeapps.list` search order.
pub fn default_for_mime(dirs: &XdgDirs, mime: &str) -> Option<String> {
    for path in dirs.mimeapps_files() {
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if meta.len() > MAX_MIMEAPPS_BYTES {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        for (section, key, values) in parse_mimeapps(&text) {
            if section == "Default Applications"
                && key == mime
                && let Some(first) = values.first()
            {
                return Some(first.clone());
            }
        }
    }
    None
}

/// Order the chooser: the current default first, then applications that
/// declare the MIME type, then the rest alphabetically. `filter` is matched
/// case-insensitively against name, generic name, ID and exec.
#[allow(dead_code)] // row construction also accounts for custom pins
pub fn candidates(
    apps: &[DesktopApp],
    mime: &str,
    default_id: Option<&str>,
    filter: &str,
) -> Vec<usize> {
    let needle = filter.to_lowercase();
    let mut idx: Vec<usize> = apps
        .iter()
        .enumerate()
        .filter(|(_, a)| {
            if a.no_display {
                return false;
            }
            if needle.is_empty() {
                return true;
            }
            let hay = format!(
                "{} {} {} {}",
                a.name,
                a.generic_name.as_deref().unwrap_or(""),
                a.id,
                a.exec
            )
            .to_lowercase();
            hay.contains(&needle)
        })
        .map(|(i, _)| i)
        .collect();
    idx.sort_by_key(|&i| {
        let a = &apps[i];
        let rank = if Some(a.id.as_str()) == default_id {
            0
        } else if a.supports(mime) {
            1
        } else {
            2
        };
        (rank, a.name.to_lowercase(), a.id.clone())
    });
    idx
}

/// Atomically record `app_id` as the user's default for `mime` in
/// `$XDG_CONFIG_HOME/mimeapps.list`, preserving every unrelated line.
pub fn set_default(dirs: &XdgDirs, mime: &str, app_id: &str) -> io::Result<()> {
    let path = dirs.config_home.join("mimeapps.list");
    let existing = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let mut lines: Vec<String> = existing.lines().map(str::to_string).collect();
    let mut in_defaults = false;
    let mut found_section = false;
    let mut replaced = false;
    for line in &mut lines {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_defaults = &trimmed[1..trimmed.len() - 1] == "Default Applications";
            found_section |= in_defaults;
            continue;
        }
        if in_defaults
            && !replaced
            && let Some(eq) = line.find('=')
            && line[..eq].trim() == mime
        {
            *line = format!("{mime}={app_id};");
            replaced = true;
        }
    }
    if !replaced {
        if !found_section {
            if !lines.is_empty() && lines.last().map(|l| !l.trim().is_empty()).unwrap_or(false) {
                lines.push(String::new());
            }
            lines.push("[Default Applications]".to_string());
        }
        let anchor = if found_section {
            lines
                .iter()
                .position(|l| l.trim() == "[Default Applications]")
                .map(|i| i + 1)
                .unwrap_or(lines.len())
        } else {
            lines.len()
        };
        lines.insert(anchor, format!("{mime}={app_id};"));
    }
    let body = lines.join("\n") + "\n";
    write_atomic(&path, body.as_bytes())
}

fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let pid = std::process::id();
    let temp = parent.join(format!(
        ".{}.millscale-{pid}.tmp",
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "mimeapps.list".into())
    ));
    let result = (|| -> io::Result<()> {
        fs::write(&temp, bytes)?;
        fs::rename(&temp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

// ------------------------------------------------------------------- Exec

/// `Exec=` tokeniser. Double and single quotes group; backslash escapes the
/// next character. No shell is involved at any point.
pub fn tokenize_exec(exec: &str) -> Result<Vec<String>, ExecError> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut has_token = false;
    let mut quote: Option<char> = None;
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                } else if c == '\\' && q == '"' {
                    match chars.next() {
                        Some(n) => cur.push(n),
                        None => return Err(ExecError::UnterminatedQuote),
                    }
                } else {
                    cur.push(c);
                }
            }
            None => match c {
                '"' | '\'' => {
                    quote = Some(c);
                    has_token = true;
                }
                '\\' => match chars.next() {
                    Some(n) => {
                        cur.push(n);
                        has_token = true;
                    }
                    None => return Err(ExecError::UnterminatedQuote),
                },
                c if c.is_whitespace() => {
                    if has_token {
                        args.push(std::mem::take(&mut cur));
                        has_token = false;
                    }
                }
                c => {
                    cur.push(c);
                    has_token = true;
                }
            },
        }
    }
    if quote.is_some() {
        return Err(ExecError::UnterminatedQuote);
    }
    if has_token {
        args.push(cur);
    }
    Ok(args)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecError {
    Empty,
    UnterminatedQuote,
}

impl fmt::Display for ExecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExecError::Empty => write!(f, "desktop entry has no executable command"),
            ExecError::UnterminatedQuote => {
                write!(f, "desktop entry Exec value has an unterminated quote")
            }
        }
    }
}

impl std::error::Error for ExecError {}

fn percent_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for b in bytes {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                out.push(*b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn file_uri(path: &Path) -> String {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|c| c.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    format!("file://{}", percent_encode(absolute.as_os_str().as_bytes()))
}

/// Expand a parsed `Exec` argv against the selected paths.
///
/// Field codes are expanded by the desktop-entry rules: `%f`/`%u` take the
/// first file, `%F`/`%U` take the whole selection, `%c` is the application
/// name, `%k` is the desktop file path and `%%` is a literal percent. Unknown
/// or deprecated codes are removed. `%i` expands to the `--icon` pair only when
/// the entry declares an icon.
pub fn expand_argv(
    app: &DesktopApp,
    paths: &[PathBuf],
    _mime: &str,
) -> Result<Vec<String>, ExecError> {
    let tokens = tokenize_exec(&app.exec)?;
    if tokens.is_empty() {
        return Err(ExecError::Empty);
    }
    let mut out = Vec::with_capacity(tokens.len() + paths.len());
    for token in tokens {
        match token.as_str() {
            "%f" | "%u" => {
                if let Some(p) = paths.first() {
                    out.push(if token == "%u" {
                        file_uri(p)
                    } else {
                        p.to_string_lossy().into_owned()
                    });
                }
            }
            "%F" | "%U" => {
                for p in paths {
                    out.push(if token == "%U" {
                        file_uri(p)
                    } else {
                        p.to_string_lossy().into_owned()
                    });
                }
            }
            "%c" => out.push(app.name.clone()),
            "%k" => out.push(app.path.to_string_lossy().into_owned()),
            "%i" => {
                if let Some(icon) = &app.icon {
                    out.push("--icon".into());
                    out.push(icon.clone());
                }
            }
            "%d" | "%D" | "%n" | "%N" | "%v" | "%m" => {}
            _ => {
                if token.contains('%') {
                    // Field codes must be standalone; embedded ones are
                    // stripped rather than interpreted as a shell.
                    let mut s = String::new();
                    let mut chars = token.chars().peekable();
                    while let Some(c) = chars.next() {
                        if c == '%' {
                            match chars.peek() {
                                Some('%') => {
                                    chars.next();
                                    s.push('%');
                                }
                                Some(_) => {
                                    chars.next();
                                }
                                None => {}
                            }
                        } else {
                            s.push(c);
                        }
                    }
                    if !s.is_empty() {
                        out.push(s);
                    }
                } else {
                    out.push(token);
                }
            }
        }
    }
    if out.is_empty() {
        return Err(ExecError::Empty);
    }
    Ok(out)
}

/// Launch `app` for `paths`, returning its pid and reaping it on a detached
/// thread so the UI never blocks and no zombie accumulates.
pub fn launch(app: &DesktopApp, paths: &[PathBuf], mime: &str) -> io::Result<u32> {
    let argv = expand_argv(app, paths, mime)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, format!("{}: {e}", app.id)))?;
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = cmd.spawn()?;
    let pid = child.id();
    std::thread::Builder::new()
        .name("ms-openwith-reap".into())
        .spawn(move || {
            let _ = child.wait();
        })
        .map_err(|e| io::Error::other(format!("cannot reap launched application {pid}: {e}")))?;
    Ok(pid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    fn temp(name: &str) -> PathBuf {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("ms-openwith-{}-{n}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn app(id: &str, name: &str, exec: &str, mimes: &[&str]) -> DesktopApp {
        DesktopApp {
            id: id.into(),
            name: name.into(),
            generic_name: None,
            exec: exec.into(),
            mime_types: mimes.iter().map(|m| m.to_string()).collect(),
            terminal: false,
            icon: None,
            path: PathBuf::from(format!("/apps/{id}")),
            no_display: false,
        }
    }

    #[test]
    fn desktop_entry_parsing_filters_and_unescapes() {
        let text = "# comment\n[Desktop Entry]\nType=Application\nName=Image Viewer\n\
                    GenericName=Viewer\nExec=viewer %f\nMimeType=image/png;image/jpeg;\n\
                    Terminal=false\nNoDisplay=false\nName[de]=Bildbetrachter\n";
        let app = parse_desktop_entry("viewer.desktop", Path::new("/x"), text).unwrap();
        assert_eq!(app.name, "Image Viewer");
        assert_eq!(app.exec, "viewer %f");
        assert_eq!(app.mime_types, ["image/png", "image/jpeg"]);
        assert!(!app.terminal);

        let hidden = text.replace("NoDisplay=false", "NoDisplay=true");
        assert!(
            parse_desktop_entry("v.desktop", Path::new("/x"), &hidden)
                .unwrap()
                .no_display
        );
        let link = "[Desktop Entry]\nType=Link\nName=x\nURL=https://example\n";
        assert!(parse_desktop_entry("l.desktop", Path::new("/x"), link).is_none());
        let no_exec = "[Desktop Entry]\nType=Application\nName=x\n";
        assert!(parse_desktop_entry("n.desktop", Path::new("/x"), no_exec).is_none());
    }

    #[test]
    fn application_discovery_respects_data_home_precedence() {
        let root = temp("discovery");
        let user = root.join("user");
        let system = root.join("system");
        fs::create_dir_all(user.join("applications/sub")).unwrap();
        fs::create_dir_all(system.join("applications")).unwrap();
        fs::write(
            user.join("applications/dup.desktop"),
            "[Desktop Entry]\nType=Application\nName=User\nExec=user %f\n",
        )
        .unwrap();
        fs::write(
            system.join("applications/dup.desktop"),
            "[Desktop Entry]\nType=Application\nName=System\nExec=system %f\n",
        )
        .unwrap();
        fs::write(
            user.join("applications/sub/nested.desktop"),
            "[Desktop Entry]\nType=Application\nName=Nested\nExec=nested %f\n",
        )
        .unwrap();
        let dirs = XdgDirs::from_parts(user, vec![system], root.join("config"));
        let apps = load_applications(&dirs);
        assert_eq!(apps.len(), 2, "{apps:?}");
        let dup = apps.iter().find(|a| a.id == "dup.desktop").unwrap();
        assert_eq!(dup.name, "User", "the user data dir must win");
        let nested = apps.iter().find(|a| a.id == "sub-nested.desktop").unwrap();
        assert_eq!(nested.name, "Nested");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn glob_matching_and_mime_detection_prefer_specific_globs() {
        assert!(glob_match("*.png", "PHOTO.PNG"));
        assert!(glob_match("*.tar.gz", "a.tar.gz"));
        assert!(glob_match("file?.txt", "file1.txt"));
        assert!(!glob_match("*.png", "photo.jpg"));
        let globs = vec![
            ("application/gzip".to_string(), "*.gz".to_string()),
            (
                "application/x-compressed-tar".to_string(),
                "*.tar.gz".to_string(),
            ),
            ("image/png".to_string(), "*.png".to_string()),
        ];
        assert_eq!(
            mime_for_name("bundle.tar.gz", &globs),
            "application/x-compressed-tar"
        );
        assert_eq!(mime_for_name("bundle.gz", &globs), "application/gzip");
        assert_eq!(mime_for_name("x.png", &globs), "image/png");
        assert_eq!(
            mime_for_name("x.unknown", &globs),
            "application/octet-stream"
        );
    }

    #[test]
    fn default_association_uses_config_home_first() {
        let root = temp("defaults");
        let config = root.join("config");
        let data = root.join("data");
        fs::create_dir_all(&config).unwrap();
        fs::create_dir_all(&data).unwrap();
        fs::write(
            data.join("mimeapps.list"),
            "[Default Applications]\nimage/png=system.desktop;\n",
        )
        .unwrap();
        fs::write(
            config.join("mimeapps.list"),
            "[Default Applications]\nimage/png=user.desktop;\ntext/plain=editor.desktop;\n",
        )
        .unwrap();
        let dirs = XdgDirs::from_parts(data, vec![], config);
        assert_eq!(
            default_for_mime(&dirs, "image/png").as_deref(),
            Some("user.desktop")
        );
        assert_eq!(
            default_for_mime(&dirs, "text/plain").as_deref(),
            Some("editor.desktop")
        );
        assert_eq!(default_for_mime(&dirs, "video/mp4"), None);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn set_default_is_atomic_and_preserves_unrelated_content() {
        let root = temp("setdefault");
        let config = root.join("config");
        let dirs = XdgDirs::from_parts(root.join("data"), vec![], config.clone());
        set_default(&dirs, "image/png", "viewer.desktop").unwrap();
        let path = config.join("mimeapps.list");
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("[Default Applications]"));
        assert!(text.contains("image/png=viewer.desktop;"));

        fs::write(
            &path,
            "# keep me\n[Added Associations]\nimage/png=other.desktop;\n\n\
             [Default Applications]\nimage/png=old.desktop;\ntext/plain=editor.desktop;\n",
        )
        .unwrap();
        set_default(&dirs, "image/png", "viewer.desktop").unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("# keep me"));
        assert!(text.contains("[Added Associations]"));
        assert!(text.contains("image/png=other.desktop;"));
        assert!(text.contains("text/plain=editor.desktop;"));
        assert!(text.contains("image/png=viewer.desktop;"));
        assert!(!text.contains("old.desktop"));
        // Idempotent.
        set_default(&dirs, "image/png", "viewer.desktop").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        // No temporary file is left behind.
        let temps: Vec<_> = fs::read_dir(&config)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp"))
            .collect();
        assert!(temps.is_empty(), "{temps:?}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn exec_tokenizer_handles_quotes_and_escapes_without_a_shell() {
        assert_eq!(
            tokenize_exec("app --flag \"two words\" 'three words'").unwrap(),
            ["app", "--flag", "two words", "three words"]
        );
        assert_eq!(tokenize_exec(r#"app a\ b"#).unwrap(), ["app", "a b"]);
        assert_eq!(tokenize_exec(r#"app "a\"b""#).unwrap(), ["app", "a\"b"]);
        assert_eq!(tokenize_exec("app  ").unwrap(), ["app"]);
        assert_eq!(tokenize_exec("").unwrap(), Vec::<String>::new());
        assert_eq!(
            tokenize_exec("app \"unterminated").unwrap_err(),
            ExecError::UnterminatedQuote
        );
    }

    #[test]
    fn field_codes_expand_to_one_argv_element_per_path() {
        let a = app(
            "viewer.desktop",
            "Viewer",
            "viewer --new %F %c %k %%",
            &["image/png"],
        );
        let paths = vec![
            PathBuf::from("/data/a b.png"),
            PathBuf::from("/data/x $(touch pwned).png"),
        ];
        let argv = expand_argv(&a, &paths, "image/png").unwrap();
        assert_eq!(argv[0], "viewer");
        assert_eq!(argv[1], "--new");
        assert_eq!(argv[2], "/data/a b.png");
        assert_eq!(argv[3], "/data/x $(touch pwned).png");
        assert_eq!(argv[4], "Viewer");
        assert_eq!(argv[5], "/apps/viewer.desktop");
        assert_eq!(argv[6], "%");
        // The metacharacters are literal bytes inside one argument; no shell
        // would ever see them.
        assert!(!argv.iter().any(|a| a == "touch"));

        let single = app("v.desktop", "V", "v %f", &[]);
        let argv = expand_argv(&single, &paths, "image/png").unwrap();
        assert_eq!(argv, ["v", "/data/a b.png"]);
    }

    #[test]
    fn uri_expansion_percent_encodes_safely() {
        let a = app("v.desktop", "V", "v %U", &[]);
        let uri = file_uri(Path::new("/data/a b#c%d.png"));
        assert_eq!(uri, "file:///data/a%20b%23c%25d.png");
        let argv = expand_argv(&a, &[PathBuf::from("/data/a b.png")], "image/png").unwrap();
        assert_eq!(argv, ["v", "file:///data/a%20b.png"]);
    }

    #[test]
    fn candidates_order_default_recommended_then_alpha() {
        let apps = vec![
            app("z.desktop", "Zebra", "z", &["image/png"]),
            app("a.desktop", "Alpha", "a", &[]),
            app("d.desktop", "Default", "d", &["image/png"]),
            app("r.desktop", "Recommended", "r", &["image/png"]),
        ];
        let order = candidates(&apps, "image/png", Some("d.desktop"), "");
        let names: Vec<_> = order.iter().map(|&i| apps[i].name.as_str()).collect();
        assert_eq!(names, ["Default", "Recommended", "Zebra", "Alpha"]);

        let filtered = candidates(&apps, "image/png", Some("d.desktop"), "zeb");
        let names: Vec<_> = filtered.iter().map(|&i| apps[i].name.as_str()).collect();
        assert_eq!(names, ["Zebra"]);
    }

    #[test]
    fn application_scan_is_bounded_and_skips_oversized_files() {
        let root = temp("bounded");
        let apps_dir = root.join("applications");
        fs::create_dir_all(&apps_dir).unwrap();
        // An oversized desktop file must be ignored rather than read.
        let big = "x".repeat((MAX_DESKTOP_BYTES as usize) + 1);
        fs::write(
            apps_dir.join("big.desktop"),
            format!("[Desktop Entry]\nType=Application\nName=Big\nExec=big\n# {big}\n"),
        )
        .unwrap();
        fs::write(
            apps_dir.join("ok.desktop"),
            "[Desktop Entry]\nType=Application\nName=Ok\nExec=ok %f\n",
        )
        .unwrap();
        let dirs = XdgDirs::from_parts(root.join("data-unused"), vec![], root.join("config"));
        // Put the applications tree under data_home for this fixture.
        let dirs = XdgDirs {
            data_home: root.clone(),
            ..dirs
        };
        let apps = load_applications(&dirs);
        assert!(apps.iter().any(|a| a.id == "ok.desktop"));
        assert!(!apps.iter().any(|a| a.name == "Big"));
        let _ = fs::remove_dir_all(&root);
    }

    /// A real spawn: the fake application records argv. Nothing is interpreted
    /// by a shell, even when the file name contains command substitution.
    #[test]
    fn launch_passes_literal_argv_to_the_program() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp("launch");
        let script = root.join("record.sh");
        let out = root.join("argv.txt");
        // The script writes its last act as a sentinel. Waiting for the argv
        // file alone cannot prove the child finished writing it, and would let
        // the "no shell substitution" assertion below pass vacuously simply
        // because the child had not run yet.
        let done = root.join(".done");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n: > '{}'\n",
                out.display(),
                done.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

        let mut a = app("fake.desktop", "Fake App", "", &["text/plain"]);
        a.exec = format!("{} %F", script.display());
        let pwned = root.join("pwned");
        let target = root.join("x $(touch pwned) `touch pwned`.txt");
        fs::write(&target, b"x").unwrap();
        launch(&a, std::slice::from_ref(&target), "text/plain").expect("spawn fake application");

        // This test spawns a real child, so it cannot be synchronous: `launch`
        // returns the pid and drops the `Child`. The old budget was 200 x 10 ms
        // and failed roughly one run in six under a full parallel `cargo test`
        // on the reference host, because the scheduler had not started /bin/sh
        // in time. The child is now awaited on its completion sentinel with a
        // budget that survives contention, and a timeout reports the wait
        // explicitly instead of surfacing as a confusing empty-argv diff.
        let mut recorded = String::new();
        let mut waited = false;
        for i in 0..3_000 {
            if done.exists() {
                recorded = fs::read_to_string(&out).unwrap_or_default();
                waited = true;
                break;
            }
            if i % 100 == 99 {
                eprintln!(
                    "launch_passes_literal_argv: still waiting for the fake application \
                     after {} ms",
                    (i + 1) * 10
                );
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            waited,
            "the fake application never completed within 30 s of spawning it; the test host \
             was too loaded to judge argv passing"
        );
        assert_eq!(
            recorded.lines().collect::<Vec<_>>(),
            [target.to_string_lossy().as_ref()],
            "the file name must arrive as one literal argv element"
        );
        assert!(!pwned.exists(), "no shell substitution may execute");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn failed_launch_reports_an_error_instead_of_panicking() {
        let a = app("missing.desktop", "Missing", "/definitely/not/here %f", &[]);
        let err = launch(&a, &[PathBuf::from("/tmp/x")], "text/plain").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }
}
