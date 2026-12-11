//! Bounded, line-oriented document rendering for Quick Look and the F3 viewer.
//!
//! The document keeps the original bytes for exact clipboard copies; the line
//! model only adds visual styling. Rendering never touches the filesystem.

use std::ops::Range;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Plain,
    Markdown,
    Json,
    Jsonl,
    Mermaid,
    Source,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    Body,
    Heading,
    Bullet,
    Quote,
    Code,
    Diagram,
    Error,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Token {
    Keyword,
    String,
    Comment,
    Number,
}

pub struct Line {
    pub text: String,
    pub style: Style,
    pub spans: Vec<(Range<usize>, Token)>,
}

pub struct Doc {
    pub kind: Kind,
    pub raw: String,
    /// JSON tree projection (empty for other kinds).
    pub tree: Vec<Line>,
    pub lines: Vec<Line>,
    /// True when a Markdown/JSON document can be shown raw instead.
    pub toggleable: bool,
    pub rendered: bool,
}

pub fn kind_for(name: &str) -> Kind {
    let ext = Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "md" | "markdown" => Kind::Markdown,
        "json" => Kind::Json,
        "jsonl" | "ndjson" => Kind::Jsonl,
        "mmd" | "mermaid" => Kind::Mermaid,
        "rs" | "py" | "js" | "mjs" | "ts" | "tsx" | "sh" | "bash" | "c" | "h" | "toml" | "yaml"
        | "yml" | "css" | "html" | "go" | "java" | "rb" => Kind::Source,
        _ => Kind::Plain,
    }
}

fn source_ext(name: &str) -> String {
    Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

/// Build a document from already-read bounded text.
pub fn build(name: &str, raw: &str) -> Doc {
    let kind = kind_for(name);
    let mut tree = Vec::new();
    let (lines, toggleable, rendered) = match kind {
        Kind::Json => match serde_json::from_str::<serde_json::Value>(raw) {
            Ok(v) => {
                let pretty = serde_json::to_string_pretty(&v).unwrap_or_else(|_| raw.to_string());
                tree = json_tree(&v);
                (
                    pretty.lines().map(|l| line(l, Style::Code)).collect(),
                    true,
                    true,
                )
            }
            Err(_) => (
                raw.lines()
                    .map(|l| line(l, Style::Body))
                    .chain(std::iter::once(line(
                        "invalid JSON; showing raw source",
                        Style::Error,
                    )))
                    .collect(),
                false,
                false,
            ),
        },
        Kind::Jsonl => (
            raw.lines()
                .enumerate()
                .map(|(i, l)| {
                    let valid = serde_json::from_str::<serde_json::Value>(l).is_ok();
                    let mut ln = line(l, if valid { Style::Code } else { Style::Body });
                    if !valid {
                        ln.style = Style::Error;
                    }
                    let _ = i;
                    ln
                })
                .collect(),
            false,
            false,
        ),
        Kind::Mermaid => match mermaid_text::render_with_width(raw, Some(100)) {
            Ok(rendered) => (
                rendered.lines().map(|l| line(l, Style::Diagram)).collect(),
                true,
                true,
            ),
            Err(e) => (
                vec![
                    line("Mermaid could not be rendered:", Style::Error),
                    line(&e.to_string(), Style::Error),
                ],
                false,
                false,
            ),
        },
        Kind::Markdown => (render_markdown(raw), true, true),
        Kind::Source => {
            let ext = source_ext(name);
            (
                raw.lines().map(|l| highlight_line(l, &ext)).collect(),
                false,
                false,
            )
        }
        Kind::Plain => (
            raw.lines().map(|l| line(l, Style::Body)).collect(),
            false,
            false,
        ),
    };
    Doc {
        kind,
        raw: raw.to_string(),
        tree,
        lines,
        toggleable,
        rendered,
    }
}

fn json_tree(v: &serde_json::Value) -> Vec<Line> {
    fn walk(v: &serde_json::Value, depth: usize, out: &mut Vec<Line>) {
        if out.len() > 4000 {
            return;
        }
        let pad = "  ".repeat(depth);
        match v {
            serde_json::Value::Object(map) => {
                out.push(line(
                    &format!("{pad}{{ }} · {} keys", map.len()),
                    Style::Code,
                ));
                for (k, child) in map {
                    match child {
                        serde_json::Value::Object(m) => {
                            out.push(line(
                                &format!("{pad}  {k}: object · {} keys", m.len()),
                                Style::Bullet,
                            ));
                            walk(child, depth + 2, out);
                        }
                        serde_json::Value::Array(a) => {
                            out.push(line(
                                &format!("{pad}  {k}: array · {} items", a.len()),
                                Style::Bullet,
                            ));
                            walk(child, depth + 2, out);
                        }
                        _ => out.push(line(&format!("{pad}  {k}: {}", scalar(child)), Style::Code)),
                    }
                }
            }
            serde_json::Value::Array(a) => {
                out.push(line(&format!("{pad}[ ] · {} items", a.len()), Style::Code));
                for (i, child) in a.iter().enumerate() {
                    match child {
                        serde_json::Value::Object(m) => {
                            out.push(line(
                                &format!("{pad}  [{i}]: object · {} keys", m.len()),
                                Style::Bullet,
                            ));
                            walk(child, depth + 2, out);
                        }
                        serde_json::Value::Array(inner) => {
                            out.push(line(
                                &format!("{pad}  [{i}]: array · {} items", inner.len()),
                                Style::Bullet,
                            ));
                            walk(child, depth + 2, out);
                        }
                        _ => out.push(line(
                            &format!("{pad}  [{i}]: {}", scalar(child)),
                            Style::Code,
                        )),
                    }
                }
            }
            _ => out.push(line(&format!("{pad}{}", scalar(v)), Style::Code)),
        }
    }
    fn scalar(v: &serde_json::Value) -> String {
        match v {
            serde_json::Value::String(s) => format!("{s:?}"),
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::Bool(b) => b.to_string(),
            serde_json::Value::Null => "null".into(),
            other => other.to_string(),
        }
    }
    let mut out = Vec::new();
    walk(v, 0, &mut out);
    out
}

pub fn raw_lines(doc: &Doc) -> Vec<Line> {
    doc.raw.lines().map(|l| line(l, Style::Body)).collect()
}

fn line(text: &str, style: Style) -> Line {
    Line {
        text: text.to_string(),
        style,
        spans: Vec::new(),
    }
}

fn render_markdown(raw: &str) -> Vec<Line> {
    let mut out = Vec::new();
    let mut fence: Option<(String, String)> = None;
    for l in raw.lines() {
        if let Some((lang, body)) = &mut fence {
            if l.trim_start().starts_with("```") {
                let lang = lang.clone();
                let body = std::mem::take(body);
                if lang == "mermaid" {
                    match mermaid_text::render_with_width(&body, Some(96)) {
                        Ok(d) => out.extend(d.lines().map(|x| line(x, Style::Diagram))),
                        Err(e) => {
                            out.push(line("Mermaid could not be rendered:", Style::Error));
                            out.push(line(&e.to_string(), Style::Error));
                        }
                    }
                } else if lang.is_empty() {
                    out.extend(body.lines().map(|x| line(x, Style::Code)));
                } else {
                    out.extend(body.lines().map(|x| highlight_line(x, &lang)));
                }
                fence = None;
            } else {
                body.push_str(l);
                body.push('\n');
            }
            continue;
        }
        let t = l.trim_start();
        if t.starts_with("```") {
            let lang = t.trim_start_matches('`').trim().to_ascii_lowercase();
            fence = Some((lang, String::new()));
        } else if t.starts_with('#') {
            let text = t.trim_start_matches('#').trim_start();
            out.push(line(&inline(text), Style::Heading));
        } else if t.starts_with('>') {
            out.push(line(
                &inline(t.trim_start_matches('>').trim_start()),
                Style::Quote,
            ));
        } else if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") {
            out.push(line(&format!("• {}", inline(&t[2..])), Style::Bullet));
        } else if t.starts_with("![") {
            out.push(line(&inline(t), Style::Body));
        } else {
            out.push(line(&inline(l), Style::Body));
        }
    }
    if let Some((lang, body)) = fence {
        out.extend(body.lines().map(|x| line(x, Style::Code)));
        let _ = lang;
    }
    out
}

/// Minimal inline Markdown cleanup for display. The raw document is still used
/// for clipboard copies, so no source characters are lost there.
fn inline(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '`' | '*' => {}
            '[' => {
                let mut label = String::new();
                let mut url = String::new();
                let mut in_url = false;
                for c in chars.by_ref() {
                    match c {
                        ']' => {}
                        '(' => in_url = true,
                        ')' => break,
                        _ if in_url => url.push(c),
                        _ => label.push(c),
                    }
                }
                out.push_str(&label);
                if !url.is_empty() {
                    out.push_str(&format!(" ({url})"));
                }
            }
            _ => out.push(c),
        }
    }
    out
}

fn highlight_line(text: &str, ext: &str) -> Line {
    let (line_comment, block) = match ext {
        "py" | "sh" | "bash" | "yaml" | "yml" | "toml" | "rb" => ("#", true),
        "rs" | "js" | "mjs" | "ts" | "tsx" | "c" | "h" | "go" | "java" | "css" => ("//", true),
        "html" => ("", true),
        _ => ("//", true),
    };
    let keywords: &[&str] = match ext {
        "rs" => &[
            "fn", "let", "mut", "pub", "use", "mod", "struct", "enum", "impl", "trait", "match",
            "if", "else", "for", "while", "loop", "return", "self", "Self", "const", "static",
            "async", "await", "move", "where", "type", "unsafe", "true", "false",
        ],
        "py" => &[
            "def", "class", "import", "from", "as", "if", "elif", "else", "for", "while", "return",
            "yield", "try", "except", "finally", "with", "lambda", "None", "True", "False", "and",
            "or", "not", "in", "is", "pass", "break", "continue",
        ],
        "js" | "mjs" | "ts" | "tsx" => &[
            "function",
            "const",
            "let",
            "var",
            "if",
            "else",
            "for",
            "while",
            "return",
            "class",
            "import",
            "export",
            "from",
            "async",
            "await",
            "new",
            "true",
            "false",
            "null",
            "undefined",
            "interface",
            "type",
        ],
        "sh" | "bash" => &[
            "if", "then", "else", "elif", "fi", "for", "while", "do", "done", "case", "esac",
            "function", "local", "export", "return", "set", "cd", "echo",
        ],
        "c" | "h" => &[
            "int", "char", "void", "struct", "union", "enum", "static", "const", "if", "else",
            "for", "while", "return", "typedef", "sizeof", "include",
        ],
        _ => &[],
    };
    let mut spans = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // Every `i` is a char boundary: ASCII markers advance one byte and all
        // other bytes advance by their UTF-8 length. `str::get` keeps the scan
        // panic-free even if a future branch breaks that invariant.
        if !line_comment.is_empty()
            && text
                .get(i..)
                .is_some_and(|rest| rest.starts_with(line_comment))
        {
            spans.push((i..text.len(), Token::Comment));
            break;
        }
        if block && text.get(i..).is_some_and(|rest| rest.starts_with("/*")) {
            let end = text
                .get(i + 2..)
                .and_then(|rest| rest.find("*/"))
                .map(|e| i + 4 + e)
                .unwrap_or(text.len());
            spans.push((i..end, Token::Comment));
            i = end;
            continue;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let quote = bytes[i];
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i += 1;
                    if i < text.len() {
                        i += next_char_len(text, i);
                    }
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += next_char_len(text, i);
            }
            spans.push((start..i.min(bytes.len()), Token::String));
            continue;
        }
        if bytes[i].is_ascii_digit() && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            spans.push((start..i, Token::Number));
            continue;
        }
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            if keywords.contains(&&text[start..i]) {
                spans.push((start..i, Token::Keyword));
            }
            continue;
        }
        i += next_char_len(text, i);
    }
    Line {
        text: text.to_string(),
        style: Style::Code,
        spans,
    }
}

/// UTF-8 length of the character starting at `i`, or one byte when `i` is not a
/// char boundary. Callers only advance to boundaries; the fallback prevents a
/// malformed index from looping forever instead of panicking.
fn next_char_len(text: &str, i: usize) -> usize {
    text.get(i..)
        .and_then(|rest| rest.chars().next())
        .map_or(1, char::len_utf8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_renders_headings_lists_and_mermaid() {
        let doc = build(
            "x.md",
            "# Title\n\n- one\n\n```mermaid\ngraph TD\nA-->B\n```\n",
        );
        assert_eq!(doc.kind, Kind::Markdown);
        assert!(doc.toggleable);
        assert!(
            doc.lines
                .iter()
                .any(|l| l.text == "Title" && l.style == Style::Heading)
        );
        assert!(doc.lines.iter().any(|l| l.text.starts_with("• one")));
        assert!(doc.lines.iter().any(|l| l.style == Style::Diagram));
    }

    #[test]
    fn json_pretty_and_invalid_are_handled() {
        let doc = build("x.json", "{\"a\":1}");
        assert!(doc.lines.iter().any(|l| l.text.contains("\"a\"")));
        let bad = build("x.json", "{oops");
        assert!(bad.lines.iter().any(|l| l.style == Style::Error));
    }

    #[test]
    fn source_tokens_classify_strings_comments_and_keywords() {
        let doc = build("x.rs", "let s = \"hi\"; // c");
        let spans = &doc.lines[0].spans;
        assert!(
            spans
                .iter()
                .any(|(r, t)| &doc.lines[0].text[r.clone()] == "let" && *t == Token::Keyword)
        );
        assert!(spans.iter().any(|(_, t)| *t == Token::String));
        assert!(spans.iter().any(|(_, t)| *t == Token::Comment));
    }

    #[test]
    fn standalone_mermaid_renders() {
        let doc = build("d.mmd", "graph TD\nA[Start] --> B[End]\n");
        assert!(doc.lines.iter().any(|l| l.style == Style::Diagram));
    }
    #[test]
    fn highlight_line_handles_escaped_multibyte_utf8_safely() {
        let text = r#"let s = "\é\😀\""; // ok"#;
        let line = highlight_line(text, "rs");
        let (range, _) = line
            .spans
            .iter()
            .find(|(_, t)| *t == Token::String)
            .expect("string token");
        assert_eq!(&line.text[range.clone()], r#""\é\😀\"""#);
        let (comment, _) = line
            .spans
            .iter()
            .find(|(_, t)| *t == Token::Comment)
            .expect("comment token");
        assert!(line.text[comment.clone()].contains("// ok"));
        assert!(
            line.spans
                .iter()
                .any(|(r, t)| *t == Token::Keyword && &line.text[r.clone()] == "let")
        );
    }

    fn assert_spans_are_valid(line: &Line) {
        let mut previous_end = 0;
        for (range, _) in &line.spans {
            assert!(range.start <= range.end);
            assert!(range.end <= line.text.len());
            assert!(
                line.text.is_char_boundary(range.start),
                "span start {} is inside a UTF-8 character in {:?}",
                range.start,
                line.text
            );
            assert!(
                line.text.is_char_boundary(range.end),
                "span end {} is inside a UTF-8 character in {:?}",
                range.end,
                line.text
            );
            assert!(range.start >= previous_end, "spans must not overlap");
            let _ = &line.text[range.clone()];
            previous_end = range.end;
        }
    }

    #[test]
    fn source_highlighting_handles_non_ascii_outside_strings() {
        for (name, text) in [
            ("x.py", "café = 1"),
            ("x.py", "\u{feff}import os"),
            ("x.py", "def naïve():\n    return 'é'"),
            ("x.py", "价值 = 1  # 注释"),
            ("x.py", "🙂 = 1"),
            ("x.py", "x = 1\u{fffd}"),
            ("x.rs", "let café = \"é\"; /* é */"),
            ("x.md", "```py\ncafé = 1\n```"),
        ] {
            let doc = build(name, text);
            for line in &doc.lines {
                assert_spans_are_valid(line);
            }
        }
    }

    #[test]
    fn non_ascii_code_does_not_hide_following_tokens() {
        let line = highlight_line("café = 1 # geschlossen", "py");
        assert_spans_are_valid(&line);
        assert!(
            line.spans
                .iter()
                .any(|(r, t)| *t == Token::Number && &line.text[r.clone()] == "1")
        );
        assert!(
            line.spans
                .iter()
                .any(|(r, t)| *t == Token::Comment && line.text[r.clone()].contains("geschlossen"))
        );
    }
}
