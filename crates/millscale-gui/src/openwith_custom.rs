//! Millscale-local custom Open With items.
//!
//! A custom item is either a reference to an installed desktop application or
//! an argv template. It is deliberately not installed into the desktop
//! environment: this file owns a small, versioned catalogue under Millscale's
//! XDG configuration directory. Mutations are read-modify-write operations over
//! one record line and preserve comments and unrelated records.
//!
//! Commands are explicit program launches. There is no shell, no environment
//! or tilde expansion, and file paths are inserted only after the template has
//! been tokenised. A file name is therefore data in an argument, never a new
//! command or argument boundary.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::openwith::{DesktopApp, ExecError, file_uri, tokenize_exec};

pub const FILE_NAME: &str = "openwith";
pub const MAX_FILE_BYTES: u64 = 64 * 1024;
pub const MAX_ITEMS: usize = 32;
pub const NAME_MAX_CHARS: usize = 64;
pub const COMMAND_MAX_BYTES: usize = 4096;
pub const APP_ID_MAX_BYTES: usize = 512;
pub const MIME_MAX_BYTES: usize = 255;
pub const MAX_RECORD_BYTES: usize = 8 * 1024;
const VERSION: u32 = 1;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    Any,
    Mime(String),
}

impl Scope {
    pub fn applies_to(&self, mime: &str) -> bool {
        match self {
            Scope::Any => true,
            Scope::Mime(want) => want.eq_ignore_ascii_case(mime),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Scope::Any => "Any file".into(),
            Scope::Mime(m) => format!("{m} files"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Application { desktop_id: String },
    Command { name: String, command: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomItem {
    pub id: u64,
    pub source: Source,
    pub scope: Scope,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewItem {
    pub source: Source,
    pub scope: Scope,
}

impl CustomItem {
    /// The name shown for this item. A command owns its label; an application
    /// reference follows the current desktop entry and falls back to its ID
    /// while that entry is unavailable.
    pub fn label(&self, apps: &[DesktopApp]) -> String {
        match &self.source {
            Source::Application { desktop_id } => {
                application_name(apps, desktop_id).unwrap_or_else(|| desktop_id.clone())
            }
            Source::Command { name, .. } => name.clone(),
        }
    }

    pub fn unavailable_reason(&self, apps: &[DesktopApp]) -> Option<String> {
        match &self.source {
            Source::Application { desktop_id } if application_name(apps, desktop_id).is_none() => {
                Some(format!(
                    "Application {desktop_id} is no longer installed or its desktop entry is hidden"
                ))
            }
            _ => None,
        }
    }
}

fn application_name(apps: &[DesktopApp], id: &str) -> Option<String> {
    apps.iter().find(|a| a.id == id).map(|a| a.name.clone())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mutation {
    Add(NewItem),
    Update { id: u64, source: Source },
    Remove { id: u64 },
}

#[derive(Clone, Debug)]
pub struct Catalogue {
    pub items: Vec<CustomItem>,
    /// Diagnostics loaded from the file. Any diagnostic makes the catalogue
    /// read-only, so Millscale never rewrites a file it did not fully understand.
    pub diagnostics: Vec<String>,
    pub writable: bool,
    lines: Vec<String>,
    line_numbers: Vec<usize>,
    version_line: Option<usize>,
}

impl Default for Catalogue {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            diagnostics: Vec::new(),
            writable: true,
            lines: Vec::new(),
            line_numbers: Vec::new(),
            version_line: None,
        }
    }
}

fn unreadable(diagnostic: String) -> Catalogue {
    Catalogue {
        writable: false,
        diagnostics: vec![diagnostic],
        ..Catalogue::default()
    }
}

fn app_path(config_home: &Path) -> PathBuf {
    config_home.join("millscale").join(FILE_NAME)
}

/// Resolve the catalogue path from an explicit XDG configuration root.
pub fn path_in(config_home: &Path) -> PathBuf {
    app_path(config_home)
}

pub fn load_from(config_home: &Path) -> Catalogue {
    load_path(&path_in(config_home))
}

pub fn load_path(path: &Path) -> Catalogue {
    let meta = match fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Catalogue::default(),
        Err(e) => {
            return unreadable(format!("cannot inspect {}: {e}", path.display()));
        }
    };
    if !meta.is_file() {
        return unreadable(format!("{} is not a regular file", path.display()));
    }
    if meta.len() > MAX_FILE_BYTES {
        return unreadable(format!(
            "{} is larger than the {MAX_FILE_BYTES} byte custom Open With limit",
            path.display()
        ));
    }
    let mut bytes = Vec::new();
    let read = fs::File::open(path).and_then(|file| {
        file.take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map(|_| ())
    });
    if let Err(e) = read {
        return unreadable(format!("cannot read {}: {e}", path.display()));
    }
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return unreadable(format!(
            "{} is larger than the {MAX_FILE_BYTES} byte custom Open With limit",
            path.display()
        ));
    }
    let Ok(text) = String::from_utf8(bytes) else {
        return unreadable(format!("{} is not valid UTF-8", path.display()));
    };
    parse(&text)
}

pub fn parse(text: &str) -> Catalogue {
    let mut c = Catalogue {
        lines: text.lines().map(str::to_string).collect(),
        writable: true,
        ..Catalogue::default()
    };
    let mut ids = BTreeSet::new();
    let mut version_ok = true;
    for (line_no, line) in c.lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((key, value)) = trimmed.split_once('=') else {
            c.diagnostics
                .push(format!("line {}: ignored malformed line", line_no + 1));
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        match key {
            "version" => {
                if c.version_line.is_some() {
                    c.diagnostics
                        .push(format!("line {}: duplicate version line", line_no + 1));
                    continue;
                }
                c.version_line = Some(line_no);
                match value.parse::<u32>() {
                    Ok(VERSION) => {}
                    Ok(v) => {
                        version_ok = false;
                        c.diagnostics.push(format!(
                            "line {}: unsupported custom Open With version {v}",
                            line_no + 1
                        ));
                    }
                    Err(_) => {
                        version_ok = false;
                        c.diagnostics
                            .push(format!("line {}: invalid version", line_no + 1));
                    }
                }
            }
            "item" => {
                if c.version_line.is_none() {
                    c.diagnostics.push(format!(
                        "line {}: custom Open With item appears before the version line",
                        line_no + 1
                    ));
                }
                if value.len() > MAX_RECORD_BYTES {
                    c.diagnostics.push(format!(
                        "line {}: custom Open With record exceeds {MAX_RECORD_BYTES} bytes",
                        line_no + 1
                    ));
                    continue;
                }
                match parse_item(value) {
                    Ok(item) => {
                        if !ids.insert(item.id) {
                            c.diagnostics.push(format!(
                                "line {}: duplicate custom Open With item id {}",
                                line_no + 1,
                                item.id
                            ));
                            continue;
                        }
                        c.items.push(item);
                        c.line_numbers.push(line_no);
                    }
                    Err(e) => c.diagnostics.push(format!("line {}: {e}", line_no + 1)),
                }
            }
            _ => c.diagnostics.push(format!(
                "line {}: unsupported custom Open With property {key}",
                line_no + 1
            )),
        }
    }
    if c.version_line.is_none() && c.items.is_empty() && !c.lines.is_empty() {
        // A comment-only file is a valid empty catalogue; the version is added
        // on the first write.
        let only_comments = c
            .lines
            .iter()
            .all(|l| l.trim().is_empty() || l.trim_start().starts_with('#'));
        if !only_comments {
            c.diagnostics
                .push("missing custom Open With version line".into());
        }
    }
    if c.version_line.is_none() && !c.items.is_empty() {
        // Already diagnosed on the item lines.
    }
    if !c.diagnostics.is_empty() {
        c.writable = false;
    }
    if c.items.len() > MAX_ITEMS {
        c.diagnostics.push(format!(
            "more than {MAX_ITEMS} custom Open With items are configured"
        ));
        c.items.truncate(MAX_ITEMS);
        c.line_numbers.truncate(MAX_ITEMS);
        c.writable = false;
    }
    if !version_ok {
        // Records from a future format are not interpreted, even when their
        // field names happen to match version 1.
        c.items.clear();
        c.line_numbers.clear();
    }
    c
}

fn parse_item(value: &str) -> Result<CustomItem, String> {
    let mut id = None;
    let mut kind = None;
    let mut application = None;
    let mut name = None;
    let mut command = None;
    let mut applies = None;
    let mut seen = BTreeSet::new();
    for token in value.split_ascii_whitespace() {
        let Some((key, val)) = token.split_once('=') else {
            return Err(format!("malformed record field {token}"));
        };
        if !seen.insert(key) {
            return Err(format!("duplicate record field {key}"));
        }
        match key {
            "id" => {
                id = Some(
                    val.parse::<u64>()
                        .map_err(|_| "item id is not a positive integer".to_string())?,
                )
            }
            "kind" => kind = Some(val.to_string()),
            "application" => application = Some(unescape_required(val, "application")?),
            "name" => name = Some(unescape_required(val, "name")?),
            "command" => command = Some(unescape_required(val, "command")?),
            "applies" => applies = Some(parse_scope(val)?),
            _ => return Err(format!("unknown record field {key}")),
        }
    }
    let id = id.ok_or_else(|| "record has no id".to_string())?;
    if id == 0 {
        return Err("item id 0 is reserved".into());
    }
    if kind.as_deref() == Some("application") && (name.is_some() || command.is_some()) {
        return Err("application records carry only an application id".into());
    }
    if kind.as_deref() == Some("command") && application.is_some() {
        return Err("command records do not carry an application id".into());
    }
    let source = match kind.as_deref() {
        Some("application") => Source::Application {
            desktop_id: check_app_id(application.ok_or("application record has no application")?)?,
        },
        Some("command") => Source::Command {
            name: check_name(name.ok_or("command record has no name")?)?,
            command: check_command(command.ok_or("command record has no command")?)?,
        },
        Some(other) => return Err(format!("unknown item kind {other}")),
        None => return Err("record has no kind".into()),
    };
    let scope = applies.ok_or_else(|| "record has no applies field".to_string())?;
    Ok(CustomItem { id, source, scope })
}

fn unescape_required(value: &str, field: &str) -> Result<String, String> {
    crate::config::unescape_text(value)
        .ok_or_else(|| format!("{field} is not valid percent-escaped UTF-8"))
}

fn parse_scope(value: &str) -> Result<Scope, String> {
    if value == "any" {
        return Ok(Scope::Any);
    }
    let Some(mime) = value.strip_prefix("mime:") else {
        return Err("applies must be `any` or `mime:<type>`".into());
    };
    let mime = unescape_required(mime, "mime")?;
    Ok(Scope::Mime(check_mime(mime)?))
}

fn check_mime(mime: String) -> Result<String, String> {
    let mime = mime.trim().to_string();
    if mime.is_empty() {
        return Err("MIME type is empty".into());
    }
    if mime.len() > MIME_MAX_BYTES {
        return Err(format!("MIME type is longer than {MIME_MAX_BYTES} bytes"));
    }
    let mut parts = mime.split('/');
    let (Some(major), Some(minor), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err("MIME type must have the form type/subtype".into());
    };
    if major.is_empty() || minor.is_empty() {
        return Err("MIME type must have non-empty type and subtype".into());
    }
    if mime
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == ';')
    {
        return Err("MIME type contains whitespace, control characters or a parameter".into());
    }
    Ok(mime)
}

fn check_app_id(id: String) -> Result<String, String> {
    let id = id.trim().to_string();
    if id.is_empty() {
        return Err("application id is empty".into());
    }
    if id.len() > APP_ID_MAX_BYTES {
        return Err(format!(
            "application id is longer than {APP_ID_MAX_BYTES} bytes"
        ));
    }
    if id.chars().any(|c| c.is_control() || c == '/' || c == '\\') {
        return Err("application id contains a path separator or control character".into());
    }
    Ok(id)
}

pub fn check_name(name: String) -> Result<String, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("custom item name is empty".into());
    }
    if name.chars().count() > NAME_MAX_CHARS {
        return Err(format!(
            "custom item name is longer than {NAME_MAX_CHARS} characters"
        ));
    }
    if name.chars().any(char::is_control) {
        return Err("custom item name contains a control character".into());
    }
    Ok(name)
}

pub fn check_command(command: String) -> Result<String, String> {
    let command = command.trim().to_string();
    if command.is_empty() {
        return Err("command is empty".into());
    }
    if command.len() > COMMAND_MAX_BYTES {
        return Err(format!("command is longer than {COMMAND_MAX_BYTES} bytes"));
    }
    if command.chars().any(char::is_control) {
        return Err("command contains a control character".into());
    }
    validate_command(&command)?;
    Ok(command)
}

fn validated_source(source: Source) -> Result<Source, String> {
    match source {
        Source::Application { desktop_id } => Ok(Source::Application {
            desktop_id: check_app_id(desktop_id)?,
        }),
        Source::Command { name, command } => Ok(Source::Command {
            name: check_name(name)?,
            command: check_command(command)?,
        }),
    }
}

fn validated_scope(scope: Scope) -> Result<Scope, String> {
    match scope {
        Scope::Any => Ok(Scope::Any),
        Scope::Mime(mime) => Ok(Scope::Mime(check_mime(mime)?)),
    }
}

/// Validate an editor draft without writing it. Application availability is a
/// separate, live check against the desktop catalogue.
pub fn validate_draft(source: &Source, scope: &Scope) -> Result<(), String> {
    validated_source(source.clone())?;
    validated_scope(scope.clone())?;
    Ok(())
}

fn encode_item(item: &CustomItem) -> String {
    let (kind, source) = match &item.source {
        Source::Application { desktop_id } => (
            "application",
            format!("application={}", crate::config::escape_text(desktop_id)),
        ),
        Source::Command { name, command } => (
            "command",
            format!(
                "name={} command={}",
                crate::config::escape_text(name),
                crate::config::escape_text(command)
            ),
        ),
    };
    let applies = match &item.scope {
        Scope::Any => "any".to_string(),
        Scope::Mime(mime) => format!("mime:{}", crate::config::escape_text(mime)),
    };
    format!(
        "item = id={} kind={} {} applies={}",
        item.id, kind, source, applies
    )
}

fn check_bounds(item: &CustomItem) -> Result<(), String> {
    if item.id == 0 {
        return Err("item id 0 is reserved".into());
    }
    let validated_source = validated_source(item.source.clone())?;
    let validated_scope = validated_scope(item.scope.clone())?;
    if validated_source != item.source || validated_scope != item.scope {
        return Err("item contains unnormalised fields".into());
    }
    Ok(())
}

impl Catalogue {
    fn require_writable(&self) -> Result<(), String> {
        if self.writable {
            return Ok(());
        }
        if self.diagnostics.is_empty() {
            Err("custom Open With items are read-only".into())
        } else {
            Err(format!(
                "custom Open With items are read-only: {}",
                self.diagnostics.join("; ")
            ))
        }
    }

    /// Insert an item in memory. The caller must persist successfully before
    /// treating the mutation as committed.
    pub fn insert(&mut self, draft: NewItem) -> Result<u64, String> {
        self.require_writable()?;
        if self.items.len() >= MAX_ITEMS {
            return Err(format!("custom Open With items are limited to {MAX_ITEMS}"));
        }
        let source = validated_source(draft.source)?;
        let scope = validated_scope(draft.scope)?;
        let max = self.items.iter().map(|i| i.id).max().unwrap_or(0);
        let id = max
            .checked_add(1)
            .ok_or_else(|| "custom Open With item id space is exhausted".to_string())?;
        let item = CustomItem { id, source, scope };
        let line = encode_item(&item);
        if line.len() > MAX_RECORD_BYTES {
            return Err(format!(
                "custom Open With record exceeds {MAX_RECORD_BYTES} bytes"
            ));
        }
        self.items.push(item);
        self.line_numbers.push(self.lines.len());
        self.lines.push(line);
        Ok(id)
    }

    /// Replace the source of one item. Scope and identity are immutable.
    pub fn update(&mut self, id: u64, source: Source) -> Result<(), String> {
        self.require_writable()?;
        let source = validated_source(source)?;
        let Some(pos) = self.items.iter().position(|i| i.id == id) else {
            return Err(format!("custom Open With item {id} no longer exists"));
        };
        let item = &mut self.items[pos];
        item.source = source;
        let line = encode_item(item);
        if line.len() > MAX_RECORD_BYTES {
            return Err(format!(
                "custom Open With record exceeds {MAX_RECORD_BYTES} bytes"
            ));
        }
        let Some(line_no) = self.line_numbers.get(pos).copied() else {
            return Err("custom Open With item has no file line".into());
        };
        self.lines[line_no] = line;
        Ok(())
    }

    pub fn remove(&mut self, id: u64) -> Result<(), String> {
        self.require_writable()?;
        let Some(pos) = self.items.iter().position(|i| i.id == id) else {
            return Err(format!("custom Open With item {id} no longer exists"));
        };
        let line_no = self.line_numbers.remove(pos);
        self.items.remove(pos);
        self.lines.remove(line_no);
        for n in &mut self.line_numbers {
            if *n > line_no {
                *n -= 1;
            }
        }
        if let Some(v) = &mut self.version_line
            && *v > line_no
        {
            *v -= 1;
        }
        Ok(())
    }

    fn render(&self) -> String {
        let mut lines = self.lines.clone();
        if self.version_line.is_none() {
            lines.insert(0, format!("version = {VERSION}"));
        }
        let mut out = String::new();
        for line in lines {
            out.push_str(&line);
            out.push('\n');
        }
        out
    }

    fn persist(&self, path: &Path) -> Result<(), String> {
        let bytes = self.render();
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(format!(
                "custom Open With file would exceed the {MAX_FILE_BYTES} byte limit"
            ));
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| FILE_NAME.into());
        let temp = path.with_file_name(format!(
            ".{name}.millscale-{}-{seq}.tmp",
            std::process::id()
        ));
        let result = (|| -> io::Result<()> {
            use std::io::Write;
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&temp)?;
            file.write_all(bytes.as_bytes())?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result.map_err(|e| format!("cannot write {}: {e}", path.display()))
    }
}

fn load_for_mutation(path: &Path) -> Result<Catalogue, String> {
    let c = load_path(path);
    if !c.diagnostics.is_empty() {
        return Err(format!(
            "custom Open With items are read-only until repaired: {}",
            c.diagnostics.join("; ")
        ));
    }
    if !c.writable {
        return Err("custom Open With items are read-only".into());
    }
    if c.items.len() > MAX_ITEMS {
        return Err(format!("custom Open With items are limited to {MAX_ITEMS}"));
    }
    Ok(c)
}

/// Apply one mutation to the latest file contents, then atomically replace the
/// catalogue. Neither validation nor persistence runs on the UI thread when
/// called through the chooser's worker.
pub fn mutate(path: &Path, mutation: Mutation) -> Result<(u64, Catalogue), String> {
    let mut c = load_for_mutation(path)?;
    let id = match mutation {
        Mutation::Add(draft) => c.insert(draft)?,
        Mutation::Update { id, source } => {
            c.update(id, source)?;
            id
        }
        Mutation::Remove { id } => {
            c.remove(id)?;
            id
        }
    };
    for item in &c.items {
        check_bounds(item)?;
    }
    c.persist(path)?;
    Ok((id, c))
}

// ------------------------------------------------------------------- commands

#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece {
    Literal(String),
    FirstPath,
    FirstUri,
    AllPaths,
    AllUris,
}

fn pieces(token: &str, program: bool) -> Result<Vec<Piece>, String> {
    let mut out = Vec::new();
    let mut literal = String::new();
    let mut chars = token.chars().peekable();
    let mut had_code = false;
    while let Some(c) = chars.next() {
        if c != '%' {
            literal.push(c);
            continue;
        }
        let Some(code) = chars.next() else {
            return Err("command ends with an unescaped %; write %% for a literal percent".into());
        };
        match code {
            '%' => literal.push('%'),
            'f' | 'u' | 'F' | 'U' => {
                had_code = true;
                if program {
                    return Err("the program argument must not contain a file placeholder".into());
                }
                let all = matches!(code, 'F' | 'U');
                if all && !token.chars().all(|c| c == '%' || c == code) {
                    return Err(format!(
                        "%{code} must occupy a whole argument; use %{} for one file",
                        code.to_ascii_lowercase()
                    ));
                }
                if all && token.len() != 2 {
                    return Err(format!(
                        "%{code} must occupy a whole argument, not a larger token"
                    ));
                }
                if !literal.is_empty() {
                    out.push(Piece::Literal(std::mem::take(&mut literal)));
                }
                out.push(match code {
                    'f' => Piece::FirstPath,
                    'u' => Piece::FirstUri,
                    'F' => Piece::AllPaths,
                    'U' => Piece::AllUris,
                    _ => unreachable!(),
                });
            }
            other => {
                return Err(format!(
                    "unsupported field code %{other}; use %f, %F, %u, %U or %%"
                ));
            }
        }
    }
    if !literal.is_empty() {
        out.push(Piece::Literal(literal));
    }
    if program && had_code {
        return Err("the program argument must not contain a file placeholder".into());
    }
    Ok(out)
}

fn expand_tokens(tokens: &[String], paths: &[PathBuf]) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        let pieces = pieces(token, index == 0)?;
        match pieces.as_slice() {
            [Piece::AllPaths] => {
                if paths.is_empty() {
                    return Err("nothing is selected".into());
                }
                out.extend(paths.iter().map(|p| p.to_string_lossy().into_owned()));
            }
            [Piece::AllUris] => {
                if paths.is_empty() {
                    return Err("nothing is selected".into());
                }
                out.extend(paths.iter().map(|p| file_uri(p)));
            }
            _ => {
                let mut s = String::new();
                for piece in pieces {
                    match piece {
                        Piece::Literal(text) => s.push_str(&text),
                        Piece::FirstPath => {
                            let first = paths.first().ok_or("nothing is selected")?;
                            s.push_str(&first.to_string_lossy());
                        }
                        Piece::FirstUri => {
                            let first = paths.first().ok_or("nothing is selected")?;
                            s.push_str(&file_uri(first));
                        }
                        Piece::AllPaths | Piece::AllUris => {
                            return Err("%F and %U must occupy a whole argument".into());
                        }
                    }
                }
                out.push(s);
            }
        }
    }
    Ok(out)
}

fn validate_command(command: &str) -> Result<(), String> {
    let tokens = tokenize_exec(command).map_err(|e| match e {
        ExecError::Empty => "command has no program".to_string(),
        ExecError::UnterminatedQuote => "command has an unterminated quote".to_string(),
    })?;
    if tokens.is_empty() {
        return Err("command has no program".into());
    }
    if tokens[0].is_empty() {
        return Err("command program is empty".into());
    }
    let mut has_file = false;
    for (index, token) in tokens.iter().enumerate() {
        let parsed = pieces(token, index == 0)?;
        if index > 0 && parsed.iter().any(|p| !matches!(p, Piece::Literal(_))) {
            has_file = true;
        }
    }
    if !has_file {
        return Err("command needs %f, %F, %u or %U so it receives the selected files".into());
    }
    Ok(())
}

#[allow(dead_code)] // kept as the pure command validator for model tests
pub fn validate_template(command: &str) -> Result<(), String> {
    validate_command(command)
}

/// Expand a validated template. Tokenisation happens before any path is
/// inserted; no path bytes are re-parsed as command syntax.
pub fn expand_command(command: &str, paths: &[PathBuf]) -> Result<Vec<String>, String> {
    validate_command(command)?;
    let tokens = tokenize_exec(command).map_err(|e| match e {
        ExecError::Empty => "command has no program".to_string(),
        ExecError::UnterminatedQuote => "command has an unterminated quote".to_string(),
    })?;
    if tokens.is_empty() {
        return Err("command has no program".into());
    }
    if tokens[0].is_empty() {
        return Err("command program is empty".into());
    }
    expand_tokens(&tokens, paths)
}

/// Launch a command template on a detached, reaped worker. The active pane
/// directory is the working directory, matching Millscale's custom actions.
pub fn launch_command(command: &str, paths: &[PathBuf], cwd: &Path) -> io::Result<u32> {
    let argv = expand_command(command, paths)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..])
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = cmd.spawn()?;
    let pid = child.id();
    std::thread::Builder::new()
        .name("ms-openwith-command-reap".into())
        .spawn(move || {
            let _ = child.wait();
        })
        .map_err(|e| io::Error::other(format!("cannot reap launched command {pid}: {e}")))?;
    Ok(pid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;

    static SEQ: AtomicU32 = AtomicU32::new(0);

    fn temp(name: &str) -> PathBuf {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!(
            "ms-openwith-custom-{}-{n}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn draft(source: Source, scope: Scope) -> NewItem {
        NewItem { source, scope }
    }

    fn command(name: &str, command: &str) -> Source {
        Source::Command {
            name: name.into(),
            command: command.into(),
        }
    }

    #[test]
    fn catalogue_roundtrip_preserves_comments_and_updates_by_id() {
        let root = temp("roundtrip");
        let path = root.join("millscale/openwith");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            "# my openers\nversion = 1\nitem = id=1 kind=application application=viewer.desktop applies=mime:image%2Fpng\n# keep me\n",
        )
        .unwrap();
        let (id, c) = mutate(
            &path,
            Mutation::Add(draft(command("Slideshow", "viewer --slide %F"), Scope::Any)),
        )
        .unwrap();
        assert_eq!(id, 2);
        assert_eq!(c.items.len(), 2);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("# my openers"));
        assert!(text.contains("# keep me"));
        assert!(text.contains("command=viewer%20--slide%20%25F"));
        let c = load_path(&path);
        assert!(c.diagnostics.is_empty(), "{:?}", c.diagnostics);
        assert_eq!(c.items.len(), 2);
        let (_, c2) = mutate(
            &path,
            Mutation::Update {
                id: 1,
                source: Source::Application {
                    desktop_id: "new.desktop".into(),
                },
            },
        )
        .unwrap();
        assert_eq!(c2.items[0].id, 1);
        assert_eq!(
            c2.items[0].source,
            Source::Application {
                desktop_id: "new.desktop".into()
            }
        );
        assert_eq!(c2.items[0].scope, Scope::Mime("image/png".into()));
        let (_, c3) = mutate(&path, Mutation::Remove { id: 2 }).unwrap();
        assert_eq!(c3.items.len(), 1);
        assert!(fs::read_to_string(&path).unwrap().contains("# keep me"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn malformed_or_future_files_are_never_rewritten() {
        let root = temp("readonly");
        let path = root.join("millscale/openwith");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        for (date, body) in [
            (
                "future",
                "version = 99\nitem = id=1 kind=application application=a.desktop applies=any\n",
            ),
            (
                "bad",
                "version = 1\nitem = id=1 kind=command name=x command=viewer applies=any\n",
            ),
            ("unknown", "version = 1\nmystery = 1\n"),
        ] {
            fs::write(&path, body).unwrap();
            let c = load_path(&path);
            assert!(!c.writable, "{date}");
            assert!(!c.diagnostics.is_empty(), "{date}");
            if date == "future" {
                assert!(
                    c.items.is_empty(),
                    "records from a future version must not be interpreted"
                );
            }
            let before = fs::read(&path).unwrap();
            let err = mutate(
                &path,
                Mutation::Add(draft(command("New", "viewer %f"), Scope::Any)),
            )
            .unwrap_err();
            assert!(!err.is_empty());
            assert_eq!(fs::read(&path).unwrap(), before, "{date}");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn command_validation_rejects_shell_style_or_missing_file_arguments() {
        assert!(validate_template("viewer %f").is_ok());
        assert!(validate_template("viewer --file=%f").is_ok());
        assert!(validate_template("viewer %F").is_ok());
        assert!(validate_template("viewer %F %u").is_ok());
        assert!(validate_template("viewer").is_err());
        assert!(validate_template("viewer --file=%F").is_err());
        assert!(validate_template("viewer %x").is_err());
        assert!(validate_template("viewer %").is_err());
        assert!(validate_template("viewer %f").is_ok());
        assert!(validate_template("\"viewer name\" %f").is_ok());
        assert!(validate_template("\"viewer name %f").is_err());
    }

    #[test]
    fn expansion_keeps_paths_as_data_and_expands_uris() {
        let root = temp("expand");
        let nasty = root.join("a $(touch pwned) `x`.txt");
        let second = root.join("two files.txt");
        let argv = expand_command(
            "viewer --one=%f --all %F --uri=%u",
            &[nasty.clone(), second.clone()],
        )
        .unwrap();
        assert_eq!(
            argv,
            vec![
                "viewer".to_string(),
                format!("--one={}", nasty.to_string_lossy()),
                "--all".into(),
                nasty.to_string_lossy().into_owned(),
                second.to_string_lossy().into_owned(),
                format!("--uri={}", file_uri(&nasty)),
            ]
        );
        assert!(expand_command("viewer", &[nasty]).is_err());
    }

    #[test]
    fn literal_percent_and_quotes_are_not_shell_syntax() {
        let argv =
            expand_command("\"my viewer\" --rate=100%% %f", &[PathBuf::from("/tmp/x")]).unwrap();
        assert_eq!(argv[0], "my viewer");
        assert_eq!(argv[1], "--rate=100%");
        assert_eq!(argv[2], "/tmp/x");
        let argv = expand_command("viewer 'a b' %f", &[PathBuf::from("/tmp/x")]).unwrap();
        assert_eq!(argv[1], "a b");
    }

    #[test]
    fn command_launch_records_literal_arguments_and_uses_the_pane_cwd() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp("launch");
        let script = root.join("record.sh");
        let out = root.join("argv.txt");
        let pwd = root.join("pwd.txt");
        let done = root.join(".done");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\npwd > '{}'\n: > '{}'\n",
                out.display(),
                pwd.display(),
                done.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        let target = root.join("x $(touch pwned) `x`.txt");
        fs::write(&target, b"x").unwrap();
        let cwd = root.join("cwd");
        fs::create_dir_all(&cwd).unwrap();
        let command = format!("{} --file=%f", script.display());
        let _ = launch_command(&command, std::slice::from_ref(&target), &cwd).unwrap();
        let mut waited = false;
        for _ in 0..3000 {
            if done.exists() {
                waited = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(waited, "fake command did not finish");
        assert_eq!(
            fs::read_to_string(&out).unwrap().trim_end(),
            format!("--file={}", target.display())
        );
        assert_eq!(
            fs::read_to_string(&pwd).unwrap().trim(),
            cwd.display().to_string()
        );
        assert!(!root.join("pwned").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn item_count_and_name_limits_are_enforced() {
        let mut c = Catalogue::default();
        for i in 0..MAX_ITEMS {
            c.insert(draft(command(&format!("x{i}"), "viewer %f"), Scope::Any))
                .unwrap();
        }
        assert!(
            c.insert(draft(command("one too many", "viewer %f"), Scope::Any))
                .is_err()
        );
        assert!(check_name("x".repeat(NAME_MAX_CHARS + 1)).is_err());
        assert!(check_command("viewer\n%f".into()).is_err());
    }
}
