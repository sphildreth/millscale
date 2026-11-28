//! Keyboard shortcut model.
//!
//! One chord type, one normaliser, one resolver. Built-in profiles are
//! immutable reference definitions; user overrides live beside them and are
//! stored by stable command id. The resolver builds an indexed map whenever the
//! profile or an override changes, so a key press is a single hash lookup.

use std::collections::{BTreeMap, HashMap};

use crate::commands::{self, Cmd};

// ---------------------------------------------------------------- profiles

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Builtin {
    Millscale,
    ClassicCommander,
    LinuxDesktop,
}

impl Builtin {
    pub fn index(self) -> usize {
        match self {
            Builtin::Millscale => 0,
            Builtin::ClassicCommander => 1,
            Builtin::LinuxDesktop => 2,
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Builtin::Millscale => "millscale",
            Builtin::ClassicCommander => "classic-commander",
            Builtin::LinuxDesktop => "linux-desktop",
        }
    }
    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "millscale" => Some(Builtin::Millscale),
            "classic-commander" | "classic" => Some(Builtin::ClassicCommander),
            "linux-desktop" | "linux" => Some(Builtin::LinuxDesktop),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Profile {
    Millscale,
    ClassicCommander,
    LinuxDesktop,
    Custom,
}

impl Profile {
    pub const ALL: [Profile; 4] = [
        Profile::Millscale,
        Profile::ClassicCommander,
        Profile::LinuxDesktop,
        Profile::Custom,
    ];
    pub fn builtin(self) -> Option<Builtin> {
        match self {
            Profile::Millscale => Some(Builtin::Millscale),
            Profile::ClassicCommander => Some(Builtin::ClassicCommander),
            Profile::LinuxDesktop => Some(Builtin::LinuxDesktop),
            Profile::Custom => None,
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Profile::Millscale => "millscale",
            Profile::ClassicCommander => "classic-commander",
            Profile::LinuxDesktop => "linux-desktop",
            Profile::Custom => "custom",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Profile::Millscale => "Millscale",
            Profile::ClassicCommander => "Classic Commander",
            Profile::LinuxDesktop => "Linux Desktop",
            Profile::Custom => "Custom",
        }
    }
    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "millscale" => Some(Profile::Millscale),
            "classic-commander" | "classic" => Some(Profile::ClassicCommander),
            "linux-desktop" | "linux" => Some(Profile::LinuxDesktop),
            "custom" => Some(Profile::Custom),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Context {
    FileListing,
    TextInput,
    Modal,
}

// ---------------------------------------------------------------- chords

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum Key {
    Char(char),
    F(u8),
    Tab,
    BackTab,
    Enter,
    Escape,
    Backspace,
    Delete,
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
    Menu,
    Space,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Default)]
pub struct Chord {
    pub key: Option<Key>,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub super_: bool,
}

impl Chord {
    pub fn new(key: Key) -> Self {
        Self {
            key: Some(key),
            ..Self::default()
        }
    }
    /// Ordered keycap tokens for the shortcut reference and settings table.
    pub fn tokens(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.ctrl {
            out.push("Ctrl".into());
        }
        if self.alt {
            out.push("Alt".into());
        }
        if self.shift {
            out.push("Shift".into());
        }
        if self.super_ {
            out.push("Super".into());
        }
        if let Some(k) = self.key {
            out.push(key_label(k));
        }
        out
    }

    pub fn display(&self) -> String {
        self.tokens().join("+")
    }

    pub fn is_modifier_only(&self) -> bool {
        self.key.is_none()
    }
}

fn key_label(k: Key) -> String {
    match k {
        Key::Char(c) => match c {
            '+' => "Plus".into(),
            '-' => "Minus".into(),
            ',' => "Comma".into(),
            '?' => "Question".into(),
            '=' => "Equals".into(),
            '.' => "Period".into(),
            '/' => "Slash".into(),
            '\\' => "Backslash".into(),
            ';' => "Semicolon".into(),
            '\'' => "Quote".into(),
            '`' => "Backtick".into(),
            '[' => "BracketLeft".into(),
            ']' => "BracketRight".into(),
            ' ' => "Space".into(),
            other => other.to_uppercase().to_string(),
        },
        Key::F(n) => format!("F{n}"),
        Key::Tab => "Tab".into(),
        Key::BackTab => "BackTab".into(),
        Key::Enter => "Enter".into(),
        Key::Escape => "Escape".into(),
        Key::Backspace => "Backspace".into(),
        Key::Delete => "Delete".into(),
        Key::Insert => "Insert".into(),
        Key::Home => "Home".into(),
        Key::End => "End".into(),
        Key::PageUp => "PageUp".into(),
        Key::PageDown => "PageDown".into(),
        Key::Up => "Up".into(),
        Key::Down => "Down".into(),
        Key::Left => "Left".into(),
        Key::Right => "Right".into(),
        Key::Menu => "Menu".into(),
        Key::Space => "Space".into(),
    }
}

fn key_from_token(t: &str) -> Option<Key> {
    let lower = t.to_ascii_lowercase();
    match lower.as_str() {
        "tab" => return Some(Key::Tab),
        "backtab" => return Some(Key::BackTab),
        "enter" | "return" => return Some(Key::Enter),
        "escape" | "esc" => return Some(Key::Escape),
        "backspace" => return Some(Key::Backspace),
        "delete" | "del" => return Some(Key::Delete),
        "insert" | "ins" => return Some(Key::Insert),
        "home" => return Some(Key::Home),
        "end" => return Some(Key::End),
        "pageup" | "pgup" | "prior" => return Some(Key::PageUp),
        "pagedown" | "pgdn" | "next" => return Some(Key::PageDown),
        "up" => return Some(Key::Up),
        "down" => return Some(Key::Down),
        "left" => return Some(Key::Left),
        "right" => return Some(Key::Right),
        "menu" | "contextmenu" => return Some(Key::Menu),
        "space" => return Some(Key::Space),
        "plus" => return Some(Key::Char('+')),
        "minus" => return Some(Key::Char('-')),
        "comma" => return Some(Key::Char(',')),
        "question" | "questionmark" => return Some(Key::Char('?')),
        "equals" | "equal" => return Some(Key::Char('=')),
        "period" | "dot" => return Some(Key::Char('.')),
        "slash" => return Some(Key::Char('/')),
        "backslash" => return Some(Key::Char('\\')),
        "semicolon" => return Some(Key::Char(';')),
        "quote" | "apostrophe" => return Some(Key::Char('\'')),
        "backtick" | "grave" => return Some(Key::Char('`')),
        "bracketleft" => return Some(Key::Char('[')),
        "bracketright" => return Some(Key::Char(']')),
        _ => {}
    }
    if let Some(n) = lower.strip_prefix('f')
        && let Ok(n) = n.parse::<u8>()
        && (1..=24).contains(&n)
    {
        return Some(Key::F(n));
    }
    let mut chars = t.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    if c.is_ascii_alphanumeric() {
        return Some(Key::Char(c.to_ascii_lowercase()));
    }
    if "+-?=.,/\\;'`[]".contains(c) {
        return Some(Key::Char(c));
    }
    None
}

/// Parse a canonical chord such as `Ctrl+Shift+1`, `Alt+Enter` or `Ctrl+Plus`.
pub fn parse_chord(s: &str) -> Option<Chord> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let parts: Vec<&str> = s.split('+').collect();
    let mut chord = Chord::default();
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() {
            return None;
        }
        let last = i + 1 == parts.len();
        let lower = part.to_ascii_lowercase();
        match lower.as_str() {
            "ctrl" | "control" => chord.ctrl = true,
            "alt" | "mod1" => chord.alt = true,
            "shift" => chord.shift = true,
            "super" | "meta" | "win" => chord.super_ = true,
            _ if last => chord.key = key_from_token(part),
            _ => return None,
        }
    }
    if chord.key.is_some() {
        Some(chord)
    } else {
        None
    }
}

/// Normalise an X11 key event. Shifted punctuation is folded back to the
/// physical key, so `Ctrl+Shift+1` works on every layout and `Ctrl+Plus` also
/// accepts the numeric keypad. Printable characters are never assumed to be
/// US-English beyond the ASCII punctuation X11 reports.
pub fn from_x11(sym: u32, shift: bool, ctrl: bool, alt: bool, super_: bool) -> Option<Chord> {
    let mut shift = shift;
    let key = match sym {
        0xffbe..=0xffc9 => Key::F((sym - 0xffbe + 1) as u8),
        0xff09 => Key::Tab,
        0xff08 => Key::Backspace,
        0xff0d | 0xff8d => Key::Enter,
        0xff1b => Key::Escape,
        0xffff => Key::Delete,
        0xff63 => Key::Insert,
        0xff50 => Key::Home,
        0xff57 => Key::End,
        0xff55 => Key::PageUp,
        0xff56 => Key::PageDown,
        0xff52 => Key::Up,
        0xff54 => Key::Down,
        0xff51 => Key::Left,
        0xff53 => Key::Right,
        0xff67 => Key::Menu,
        0x20 => Key::Space,
        0xffab => Key::Char('+'),
        0xffad => Key::Char('-'),
        0xffaa => Key::Char('*'),
        0xffaf => Key::Char('/'),
        0xffae => Key::Char('.'),
        0xffb0..=0xffb9 => Key::Char(char::from(b'0' + (sym - 0xffb0) as u8)),
        _ => {
            let c = char::from_u32(sym)?;
            if c.is_ascii_alphabetic() {
                Key::Char(c.to_ascii_lowercase())
            } else if c.is_ascii_digit() {
                Key::Char(c)
            } else {
                // Fold shifted punctuation to the unshifted key. `+` and `?`
                // are logical keys in their own right.
                let folded = match c {
                    '!' => Some(('1', true)),
                    '@' => Some(('2', true)),
                    '#' => Some(('3', true)),
                    '$' => Some(('4', true)),
                    '%' => Some(('5', true)),
                    '^' => Some(('6', true)),
                    '&' => Some(('7', true)),
                    '*' => Some(('8', true)),
                    '(' => Some(('9', true)),
                    ')' => Some(('0', true)),
                    '_' => Some(('-', true)),
                    '{' => Some(('[', true)),
                    '}' => Some((']', true)),
                    '|' => Some(('\\', true)),
                    ':' => Some((';', true)),
                    '"' => Some(('\'', true)),
                    '<' => Some((',', true)),
                    '>' => Some(('.', true)),
                    '~' => Some(('`', true)),
                    '+' => Some(('+', false)),
                    '?' => Some(('?', false)),
                    other => Some((other, shift)),
                };
                if let Some((c, s)) = folded {
                    // `+` and `?` are logical keys: the symbol itself already
                    // implies the shift, so a numeric-keypad `+` and a shifted
                    // `=` resolve to the same chord. For `!@#$...` the physical
                    // digit/punctuation key is kept and Shift remains part of
                    // the chord, so Ctrl+Shift+1 works on every layout.
                    if matches!(c, '+' | '?') {
                        shift = false;
                    } else if "!@#$%^&*()_{}|:\"<>~".contains(c) {
                        shift = s;
                    }
                    Key::Char(c)
                } else {
                    Key::Char(c)
                }
            }
        }
    };
    Some(Chord {
        key: Some(key),
        ctrl,
        alt,
        shift,
        super_,
    })
}

// ---------------------------------------------------------------- keymap

/// Stable command-id keyed overrides used by persistence, import and export.
pub type OverrideMap = BTreeMap<Cmd, Vec<Chord>>;

#[derive(Clone, Debug)]
pub struct Keymap {
    pub profile: Profile,
    pub custom_base: Builtin,
    /// Explicit user assignments. An entry with an empty vector means the
    /// command is deliberately unbound. Absence means "inherit".
    overrides: BTreeMap<Cmd, Vec<Chord>>,
    effective: BTreeMap<Cmd, Vec<Chord>>,
    index: HashMap<Chord, Cmd>,
}

impl Default for Keymap {
    fn default() -> Self {
        Self::new(Profile::Millscale, Builtin::Millscale, BTreeMap::new())
    }
}

impl Keymap {
    pub fn new(
        profile: Profile,
        custom_base: Builtin,
        overrides: BTreeMap<Cmd, Vec<Chord>>,
    ) -> Self {
        let mut k = Self {
            profile,
            custom_base,
            overrides,
            effective: BTreeMap::new(),
            index: HashMap::new(),
        };
        k.rebuild();
        k
    }

    fn base(&self) -> Builtin {
        self.profile.builtin().unwrap_or(self.custom_base)
    }

    fn rebuild(&mut self) {
        let base = self.base();
        let mut effective = BTreeMap::new();
        let mut index = HashMap::new();
        for c in commands::COMMANDS {
            let chords: Vec<Chord> = if self.profile == Profile::Custom {
                match self.overrides.get(&c.id) {
                    Some(list) => list.clone(),
                    None => parse_list(c.shortcuts[base.index()]),
                }
            } else {
                // Built-in profiles are immutable reference definitions.
                parse_list(c.shortcuts[base.index()])
            };
            for chord in &chords {
                // First definition wins; `validate` reports duplicates.
                index.entry(*chord).or_insert(c.id);
            }
            effective.insert(c.id, chords);
        }
        self.effective = effective;
        self.index = index;
    }

    pub fn effective(&self, cmd: Cmd) -> &[Chord] {
        self.effective
            .get(&cmd)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    pub fn is_customized(&self, cmd: Cmd) -> bool {
        self.overrides.contains_key(&cmd)
    }

    pub fn resolve(&self, chord: Chord) -> Option<Cmd> {
        self.index.get(&chord).copied()
    }

    /// Context-aware resolution. Text controls and modal dialogs only accept
    /// the commands explicitly registered for those contexts (dismissal).
    pub fn resolve_in(&self, ctx: Context, chord: Chord) -> Option<Cmd> {
        let cmd = self.resolve(chord)?;
        let meta = commands::command(cmd);
        if meta.contexts.contains(&ctx) {
            Some(cmd)
        } else {
            None
        }
    }

    pub fn set_profile(&mut self, profile: Profile) {
        self.profile = profile;
        self.rebuild();
    }

    /// Set an explicit assignment. An empty list deliberately unbinds a
    /// command. Customising while a built-in profile is active switches to the
    /// Custom profile seeded from that built-in, so built-in definitions stay
    /// immutable.
    pub fn set_override(&mut self, cmd: Cmd, chords: Vec<Chord>) {
        if self.profile != Profile::Custom {
            self.custom_base = self.profile.builtin().unwrap_or(self.custom_base);
            self.profile = Profile::Custom;
        }
        self.overrides.insert(cmd, chords);
        self.rebuild();
    }

    pub fn clear_override(&mut self, cmd: Cmd) {
        self.overrides.remove(&cmd);
        self.rebuild();
    }

    pub fn reset_all(&mut self) {
        self.overrides.clear();
        self.rebuild();
    }

    pub fn overrides(&self) -> &BTreeMap<Cmd, Vec<Chord>> {
        &self.overrides
    }

    /// Find a command that already owns `chord` in an overlapping context.
    pub fn conflict(&self, cmd: Cmd, chord: Chord) -> Option<Cmd> {
        let other = self.resolve(chord)?;
        if other == cmd {
            return None;
        }
        let a = commands::command(cmd);
        let b = commands::command(other);
        if a.contexts.iter().any(|c| b.contexts.contains(c)) {
            Some(other)
        } else {
            None
        }
    }

    /// Return every ambiguous default in the active profile. Used by tests and
    /// by the settings screen after an import.
    pub fn ambiguities(&self) -> Vec<(Chord, Cmd, Cmd)> {
        let mut seen: HashMap<Chord, Cmd> = HashMap::new();
        let mut out = Vec::new();
        for c in commands::COMMANDS {
            for chord in self.effective(c.id) {
                if let Some(prev) = seen.get(chord).copied()
                    && prev != c.id
                {
                    out.push((*chord, prev, c.id));
                } else {
                    seen.insert(*chord, c.id);
                }
            }
        }
        out
    }

    /// Serialise user overrides for the config file / export document.
    pub fn export(&self) -> String {
        let mut s = String::new();
        s.push_str("# Millscale keyboard shortcuts\n");
        s.push_str("version = 1\n");
        s.push_str(&format!("profile = {}\n", self.profile.key()));
        s.push_str(&format!("base = {}\n", self.custom_base.key()));
        for (cmd, chords) in &self.overrides {
            let value = chords
                .iter()
                .map(Chord::display)
                .collect::<Vec<_>>()
                .join(", ");
            s.push_str(&format!(
                "bind.{} = {}\n",
                commands::command(*cmd).key,
                value
            ));
        }
        s
    }

    /// Parse an export/import document atomically. On any error nothing is
    /// applied; the caller keeps the working configuration.
    pub fn import(text: &str) -> Result<(Profile, Builtin, OverrideMap), String> {
        let mut profile = Profile::Millscale;
        let mut base = Builtin::Millscale;
        let mut overrides = BTreeMap::new();
        let mut version_seen = false;
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                return Err(format!("line {}: expected key = value", n + 1));
            };
            let (k, v) = (k.trim(), v.trim());
            match k {
                "version" => {
                    if v != "1" {
                        return Err(format!("unsupported shortcut schema version {v}"));
                    }
                    version_seen = true;
                }
                "profile" => {
                    profile = Profile::from_key(v)
                        .ok_or_else(|| format!("line {}: unknown profile {v}", n + 1))?;
                }
                "base" => {
                    base = Builtin::from_key(v)
                        .ok_or_else(|| format!("line {}: unknown base profile {v}", n + 1))?;
                }
                _ if k.starts_with("bind.") => {
                    let id = &k["bind.".len()..];
                    let cmd = commands::by_key(id)
                        .ok_or_else(|| format!("line {}: unknown command {id}", n + 1))?
                        .id;
                    let mut chords = Vec::new();
                    if !v.is_empty() {
                        for part in v.split(',') {
                            let chord = parse_chord(part.trim())
                                .ok_or_else(|| format!("line {}: invalid shortcut", n + 1))?;
                            chords.push(chord);
                        }
                    }
                    overrides.insert(cmd, chords);
                }
                _ => return Err(format!("line {}: unknown field {k}", n + 1)),
            }
        }
        if !version_seen {
            return Err("missing version field".into());
        }
        Ok((profile, base, overrides))
    }
}

fn parse_list(list: &[&str]) -> Vec<Chord> {
    list.iter()
        .filter_map(|s| parse_chord(s))
        .collect::<Vec<_>>()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(s: &str) -> Chord {
        parse_chord(s).unwrap_or_else(|| panic!("parse {s}"))
    }

    #[test]
    fn parses_and_round_trips_modifiers() {
        for s in [
            "Ctrl+C",
            "Ctrl+Shift+1",
            "Alt+Enter",
            "Shift+F10",
            "Ctrl+Plus",
            "Ctrl+Minus",
            "Ctrl+Comma",
            "Ctrl+Question",
            "Ctrl+Shift+Tab",
            "F5",
            "Menu",
        ] {
            let c = chord(s);
            assert_eq!(parse_chord(&c.display()), Some(c), "round trip {s}");
        }
        assert!(parse_chord("Ctrl+").is_none());
        assert!(parse_chord("Hyper+X").is_none());
        assert!(parse_chord("").is_none());
    }

    #[test]
    fn normalises_shifted_punctuation_and_letters() {
        // Ctrl+Shift+1 arrives as `!` with shift held.
        let c = from_x11(0x21, true, true, false, false).unwrap();
        assert_eq!(c, chord("Ctrl+Shift+1"));
        // Ctrl+Plus via shifted equals or the keypad.
        assert_eq!(
            from_x11('+' as u32, true, true, false, false).unwrap(),
            chord("Ctrl+Plus")
        );
        assert_eq!(
            from_x11(0xffab, false, true, false, false).unwrap(),
            chord("Ctrl+Plus")
        );
        // Ctrl+Shift+C arrives as uppercase `C`.
        assert_eq!(
            from_x11('C' as u32, true, true, false, false).unwrap(),
            chord("Ctrl+Shift+C")
        );
        assert_eq!(
            from_x11(0x2c, false, true, false, false).unwrap(),
            chord("Ctrl+Comma")
        );
    }

    #[test]
    fn millscale_defaults_resolve_expected_commands() {
        let k = Keymap::default();
        for (s, cmd) in [
            ("F1", Cmd::Help),
            ("F5", Cmd::Copy),
            ("F8", Cmd::Trash),
            ("Delete", Cmd::Trash),
            ("Shift+Delete", Cmd::PermanentDelete),
            ("Ctrl+1", Cmd::ViewGrid),
            ("Ctrl+2", Cmd::ViewList),
            ("Ctrl+Comma", Cmd::Settings),
            ("Ctrl+Shift+1", Cmd::LayoutSingle),
            ("Ctrl+Shift+2", Cmd::LayoutDualH),
            ("Ctrl+Shift+3", Cmd::LayoutTriple),
            ("Ctrl+Shift+4", Cmd::LayoutQuad),
            ("Ctrl+Shift+5", Cmd::LayoutDualV),
            ("Ctrl+U", Cmd::SwapPanes),
            ("Ctrl+Shift+L", Cmd::SyncDir),
            ("Ctrl+Shift+T", Cmd::ReopenTab),
            ("Ctrl+Tab", Cmd::NextTab),
            ("Ctrl+Shift+Tab", Cmd::PrevTab),
            ("Ctrl+N", Cmd::NewWindow),
            ("Alt+Enter", Cmd::Properties),
            ("Ctrl+I", Cmd::Properties),
            ("Ctrl+Shift+C", Cmd::CopyPath),
            ("Space", Cmd::QuickLook),
            ("Ctrl+Space", Cmd::ToggleSelection),
            ("Ctrl+Shift+A", Cmd::InvertSelection),
            ("Ctrl+Plus", Cmd::ZoomIn),
            ("Ctrl+Minus", Cmd::ZoomOut),
            ("Ctrl+0", Cmd::ZoomReset),
            ("Ctrl+Question", Cmd::Help),
            ("Shift+F10", Cmd::ContextMenu),
        ] {
            assert_eq!(k.resolve(chord(s)), Some(cmd), "{s}");
        }
    }

    #[test]
    fn built_in_profiles_have_no_ambiguous_defaults() {
        for b in [
            Builtin::Millscale,
            Builtin::ClassicCommander,
            Builtin::LinuxDesktop,
        ] {
            let k = Keymap::new(Profile::Millscale, b, BTreeMap::new());
            let mut k = k;
            k.set_profile(match b {
                Builtin::Millscale => Profile::Millscale,
                Builtin::ClassicCommander => Profile::ClassicCommander,
                Builtin::LinuxDesktop => Profile::LinuxDesktop,
            });
            assert!(
                k.ambiguities().is_empty(),
                "{b:?} has conflicts: {:?}",
                k.ambiguities()
            );
        }
    }

    #[test]
    fn linux_desktop_moves_f5_to_refresh_and_keeps_copy_available() {
        let mut k = Keymap::default();
        k.set_profile(Profile::LinuxDesktop);
        assert_eq!(k.resolve(chord("F5")), Some(Cmd::Refresh));
        assert!(!k.effective(Cmd::Copy).contains(&chord("F5")));
        assert!(commands::command(Cmd::Copy).palette);
    }

    #[test]
    fn classic_uses_space_for_selection_and_shift_space_for_preview() {
        let mut k = Keymap::default();
        k.set_profile(Profile::ClassicCommander);
        assert_eq!(k.resolve(chord("Space")), Some(Cmd::ToggleSelection));
        assert_eq!(k.resolve(chord("Insert")), Some(Cmd::ToggleSelection));
        assert_eq!(k.resolve(chord("Shift+Space")), Some(Cmd::QuickLook));
    }

    #[test]
    fn custom_overrides_add_remove_and_unbind() {
        let mut k = Keymap::default();
        k.set_override(Cmd::Rename, vec![chord("Ctrl+Shift+R")]);
        assert_eq!(k.resolve(chord("Ctrl+Shift+R")), Some(Cmd::Rename));
        assert_eq!(k.resolve(chord("F2")), None);
        k.set_override(Cmd::Rename, vec![chord("F2"), chord("Ctrl+R")]);
        // Adding a shortcut that another command already owns is reported, not
        // silently resolved. The settings UI asks the user before replacing.
        assert_eq!(k.conflict(Cmd::Rename, chord("Ctrl+R")), Some(Cmd::Refresh));
        assert!(
            k.ambiguities()
                .iter()
                .any(|(c, _, _)| *c == chord("Ctrl+R"))
        );
        k.clear_override(Cmd::Rename);
        assert_eq!(k.resolve(chord("Ctrl+R")), Some(Cmd::Refresh));
        k.set_override(Cmd::ToggleDiagnostics, vec![]);
        assert!(k.effective(Cmd::ToggleDiagnostics).is_empty());
    }

    #[test]
    fn customising_a_builtin_switches_to_custom_and_keeps_base() {
        let mut k = Keymap::default();
        assert_eq!(k.profile, Profile::Millscale);
        k.set_override(Cmd::Rename, vec![chord("Ctrl+Shift+R")]);
        assert_eq!(k.profile, Profile::Custom);
        assert_eq!(k.custom_base, Builtin::Millscale);
        assert_eq!(k.resolve(chord("Ctrl+Shift+R")), Some(Cmd::Rename));
    }

    #[test]
    fn conflict_detection_reports_owner() {
        let k = Keymap::default();
        assert_eq!(k.conflict(Cmd::Rename, chord("Ctrl+R")), Some(Cmd::Refresh));
        assert_eq!(k.conflict(Cmd::Rename, chord("F2")), None);
    }

    #[test]
    fn text_and_modal_contexts_protect_editing_keys() {
        let k = Keymap::default();
        for s in [
            "Ctrl+C", "Ctrl+X", "Ctrl+V", "Ctrl+A", "Space", "Delete", "F8",
        ] {
            assert_eq!(
                k.resolve_in(Context::TextInput, chord(s)),
                None,
                "{s} leaked into a text field"
            );
        }
        assert_eq!(
            k.resolve_in(Context::Modal, chord("F8")),
            None,
            "destructive command leaked through a modal"
        );
        assert_eq!(
            k.resolve_in(Context::Modal, chord("Escape")),
            Some(Cmd::Dismiss)
        );
        assert_eq!(
            k.resolve_in(Context::FileListing, chord("Ctrl+C")),
            Some(Cmd::CopyFiles)
        );
    }

    #[test]
    fn export_import_round_trip_is_atomic() {
        let mut k = Keymap::default();
        k.set_override(Cmd::Rename, vec![chord("Ctrl+Shift+R")]);
        k.set_override(Cmd::ToggleDiagnostics, vec![]);
        k.custom_base = Builtin::ClassicCommander;
        let text = k.export();
        let (p, b, o) = Keymap::import(&text).unwrap();
        assert_eq!(p, Profile::Custom);
        assert_eq!(b, Builtin::ClassicCommander);
        assert_eq!(o.get(&Cmd::Rename), Some(&vec![chord("Ctrl+Shift+R")]));
        assert_eq!(o.get(&Cmd::ToggleDiagnostics), Some(&Vec::new()));
        assert!(Keymap::import("version = 1\nprofile = nope\n").is_err());
        assert!(Keymap::import("version = 1\nbind.not.a.command = F2\n").is_err());
        assert!(Keymap::import("version = 1\nbind.file.rename = Bogus\n").is_err());
        assert!(Keymap::import("bind.file.rename = F2\n").is_err());
    }

    #[test]
    fn migration_from_legacy_config_keeps_old_view_shortcuts() {
        // Legacy versions had Ctrl+1 = detailed and Ctrl+2 = thumbnails.
        let text = "version = 1\nbind.view.details = Ctrl+1\nbind.view.thumbnails = Ctrl+2\n";
        let (_, _, overrides) = Keymap::import(&format!("version = 1\n{text}")).unwrap();
        let mut k = Keymap::new(Profile::Custom, Builtin::Millscale, overrides);
        assert_eq!(k.resolve(chord("Ctrl+1")), Some(Cmd::ViewList));
        assert_eq!(k.resolve(chord("Ctrl+2")), Some(Cmd::ViewGrid));
        k.set_profile(Profile::Millscale);
        assert_eq!(k.resolve(chord("Ctrl+1")), Some(Cmd::ViewGrid));
    }
}
