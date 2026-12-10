//! Explicit user-defined actions: argv templates, never a shell.
//!
//! An action is a `config` line whose decoded value is a name plus an argv
//! vector. Placeholders are `%f` (first selected path), `%F` (every selected
//! path, in selection order) and `%d` (the active pane directory). A
//! placeholder must stand alone as a whole argv element — never embedded in a
//! larger argument — because paths can contain spaces and `%` and must never
//! be re-parsed. Execution is `Command::new(program).args(...)` with no shell
//! and no interpolation; anything the user writes is passed through as
//! literal bytes (MS-210).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Actions are user-initiated and explicit; a practical cap keeps the pick
/// list and config readable.
pub const ACTIONS_MAX: usize = 16;

pub const NAME_MAX: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomAction {
    pub name: String,
    pub argv: Vec<String>,
}

/// Validate the decoded argv of one action. Returns the reason the action is
/// rejected, used verbatim as a load warning.
pub fn check_action(name: &str, argv: &[String]) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("action has an empty name".into());
    }
    if name.len() > NAME_MAX {
        return Err(format!("action name is longer than {NAME_MAX} characters"));
    }
    if argv.len() < 2 {
        return Err("action needs a program and at least one argument slot".into());
    }
    if argv[0].trim().is_empty() {
        return Err("action program is empty".into());
    }
    if argv[0].contains('%') {
        return Err("argument 0: the program must not contain placeholders".into());
    }
    for (i, item) in argv.iter().enumerate() {
        if !item.is_ascii() {
            return Err(format!(
                "argument {i}: arguments are byte strings; keep them ASCII"
            ));
        }
        if item.contains('\u{0}') {
            return Err(format!("argument {i}: NUL is not representable in argv"));
        }
        for ph in ["%f", "%F", "%d"] {
            if item != ph && item.contains(ph) {
                return Err(format!(
                    "argument {i}: placeholders must stand alone, not inside a larger argument"
                ));
            }
        }
    }
    Ok(())
}

/// Decode a saved action line: whitespace-separated elements; a token that is
/// exactly a placeholder stays literal, everything else is percent-decoded
/// (write a literal `%` as `%25`). Returns `None` when the line does not
/// decode.
pub fn parse_escaped_argv(v: &str) -> Option<CustomAction> {
    let mut items = Vec::new();
    for tok in v.split_ascii_whitespace() {
        if matches!(tok, "%f" | "%F" | "%d" | "%%") {
            items.push(tok.to_string());
            continue;
        }
        let bytes = crate::config::unescape_bytes(tok)?;
        items.push(String::from_utf8(bytes).ok()?);
    }
    if items.len() < 2 {
        return None;
    }
    let name = items.remove(0);
    Some(CustomAction { name, argv: items })
}

/// Encode an action for saving: every element escaped and joined by spaces;
/// placeholder elements are written verbatim so hand-written config stays
/// readable. Returns `None` when an element cannot be represented.
pub fn encode_escaped_argv(a: &CustomAction) -> Option<String> {
    let mut out = Vec::new();
    let mut all = vec![a.name.clone()];
    all.extend(a.argv.iter().cloned());
    for item in all {
        for b in item.bytes() {
            if b == b'\n' || b == 0 {
                return None;
            }
        }
        if matches!(item.as_str(), "%f" | "%F" | "%d" | "%%") {
            out.push(item);
        } else {
            out.push(crate::config::escape_bytes(item.as_bytes()));
        }
    }
    Some(out.join(" "))
}

/// Expand a template into an argv. `%f` needs a selection; `%F` fans out to
/// one argument per selected path in entry order; `%d` is the active
/// directory; `%%` is a literal `%`.
pub fn expand_argv(
    argv: &[String],
    selected: &[PathBuf],
    dir: &Path,
) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::with_capacity(argv.len() + selected.len());
    for (i, item) in argv.iter().enumerate() {
        match item.as_str() {
            "%f" => {
                let first = selected.first().ok_or("nothing is selected")?;
                out.push(first.display().to_string());
            }
            "%F" => {
                if selected.is_empty() {
                    return Err("nothing is selected".into());
                }
                out.extend(selected.iter().map(|p| p.display().to_string()));
            }
            "%d" => out.push(dir.display().to_string()),
            "%%" => out.push("%".into()),
            _ => {
                if item.contains('%') && i > 0 {
                    return Err(format!("argument {i}: placeholders must stand alone"));
                }
                out.push(item.clone());
            }
        }
    }
    Ok(out)
}

/// Action report: `Ok` carries an exit summary, `Err` a spawn or status
/// failure. Stderr is summarised bounded (first 512 bytes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionOutcome {
    Exited { code: Option<i32>, summary: String },
    Err(String),
}

const STDERR_SUMMARY: usize = 512;

/// Spawn the action on a detached worker (never the UI thread), wait for it,
/// and report the outcome on the app channel. A long-lived process simply
/// keeps its worker waiting; the UI is not blocked.
pub fn spawn_and_report(
    argv: Vec<String>,
    dir: PathBuf,
    tx: std::sync::mpsc::Sender<crate::work::Msg>,
) {
    std::thread::Builder::new()
        .name("ms-custom-action".into())
        .spawn(move || {
            let outcome = run_to_completion(&argv, &dir);
            let _ = tx.send(crate::work::Msg::Action { result: outcome });
        })
        .expect("spawn custom-action worker");
}

fn run_to_completion(argv: &[String], dir: &Path) -> ActionOutcome {
    if argv.is_empty() {
        return ActionOutcome::Err("action argv is empty".into());
    }
    if !dir.is_dir() {
        return ActionOutcome::Err(format!("working directory vanished: {}", dir.display()));
    }
    let program = PathBuf::from(&argv[0]);
    let mut cmd = Command::new(&program);
    cmd.args(&argv[1..])
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        // Bounded capture of the first bytes of stderr for diagnostics; the
        // child keeps writing to /dev/null semantics afterwards.
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return ActionOutcome::Err(format!("cannot start {}: {e}", argv[0])),
    };
    let mut summary = String::new();
    if let Some(mut err) = child.stderr.take() {
        use std::io::Read;
        let mut buf = vec![0u8; STDERR_SUMMARY];
        let mut read = 0usize;
        while read < buf.len() {
            match err.read(&mut buf[read..]) {
                Ok(0) => break,
                Ok(n) => read += n,
                Err(_) => break,
            }
        }
        summary = String::from_utf8_lossy(&buf[..read]).trim().to_string();
    }
    match child.wait() {
        Ok(st) => {
            let code = st.code();
            let mut text = format!(
                "{} finished with {}",
                argv[0],
                match code {
                    Some(c) => format!("exit code {c}"),
                    None => "a signal".to_string(),
                }
            );
            if !summary.is_empty() {
                text.push_str(": ");
                text.push_str(&summary);
            }
            match code {
                Some(0) => ActionOutcome::Exited {
                    code,
                    summary: text,
                },
                _ => ActionOutcome::Err(text),
            }
        }
        Err(e) => ActionOutcome::Err(format!("cannot wait for {}: {e}", argv[0])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(name: &str, argv: &[&str]) -> CustomAction {
        CustomAction {
            name: name.into(),
            argv: argv.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn validation_rejects_bad_templates() {
        assert!(check_action("x", &["/bin/true".into(), "%f".into()]).is_ok());
        assert!(check_action("", &["/bin/true".into(), "%f".into()]).is_err());
        assert!(check_action("x", &["/bin/true".into()]).is_err());
        let embedded: String = "--file=%f".into();
        assert!(check_action("x", &["/bin/true".into(), embedded.clone()]).is_err());
        let in_prog: String = "%f".into();
        assert!(check_action("x", &[in_prog, "--flag".into()]).is_err());
        assert!(
            check_action(
                &"x".repeat(NAME_MAX + 1),
                &["/bin/true".into(), "%d".into()]
            )
            .is_err()
        );
    }

    #[test]
    fn roundtrip_survives_spaces_quotes_and_non_ascii() {
        let a = ok(
            "Open in play\u{e9}r",
            &[
                "/usr/bin/pl\u{e9}yer with space",
                "--title",
                "a; b \"quoted\"",
                "$() `back` $HOME",
                "%f",
            ],
        );
        let enc = encode_escaped_argv(&a).unwrap();
        let back = parse_escaped_argv(&enc).unwrap();
        assert_eq!(back, a);
        let bad = ok("n", &["with \" quote", "arg"]);
        assert!(encode_escaped_argv(&bad).is_some());
    }

    #[test]
    fn expansion_is_literal_and_never_a_shell() {
        let dir = Path::new("/tmp/dir with space");
        let sel = vec![
            PathBuf::from("/tmp/a $() ; rm -rf / 'quote'"),
            PathBuf::from("/tmp/b.txt"),
        ];
        let argv = vec![
            "/bin/echo".to_string(),
            "literal; $(dangerous) `back`".to_string(),
            "%f".into(),
            "%F".into(),
            "%d".into(),
        ];
        let out = expand_argv(&argv, &sel, dir).unwrap();
        assert_eq!(out[0], "/bin/echo");
        assert_eq!(out[1], "literal; $(dangerous) `back`");
        assert_eq!(out[2], "/tmp/a $() ; rm -rf / 'quote'");
        assert_eq!(out[3], sel[0].display().to_string());
        assert_eq!(out[4], sel[1].display().to_string());
        assert_eq!(out[5], dir.display().to_string());
        assert!(expand_argv(&argv, &[], dir).is_err());
    }

    #[test]
    fn run_reports_exit_status_without_interpreting_shell_syntax() {
        let dir = std::env::temp_dir().join(format!("ms-act-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let o = run_to_completion(
            &["/bin/echo".into(), "hello $(injection) `quotes`".into()],
            &dir,
        );
        assert!(matches!(o, ActionOutcome::Exited { code: Some(0), .. }));
        // Failing commands report the status and bounded stderr.
        let sh = std::env::temp_dir().join(format!("ms-act-sh-{}", std::process::id()));
        std::fs::write(&sh, b"#!/bin/sh\necho to-stderr-with-space >&2\nexit 3\n").unwrap();
        std::fs::set_permissions(&sh, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        // Run the script through an explicit interpreter: overlay filesystems can
        // briefly report ETXTBSY when executing a just-written file directly.
        let o = run_to_completion(
            &["/bin/sh".into(), sh.display().to_string(), "--flag".into()],
            &dir,
        );
        match o {
            ActionOutcome::Err(t) => {
                assert!(t.contains("exit code 3"), "{t}");
                assert!(t.contains("to-stderr"), "{t}");
            }
            other => panic!("{other:?}"),
        }
        // A programme that would only be safe via a shell stays literal argv:
        // the "program" name with shell syntax must fail to spawn, never run.
        let o = run_to_completion(&["echo hi; touch pwned".into()], &dir);
        assert!(matches!(o, ActionOutcome::Err(_)));
        assert!(!dir.join("pwned").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
