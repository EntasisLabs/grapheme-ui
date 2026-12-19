//! Syntax-coloured source as escaped HTML spans.

use super::format::{escape_attr, escape_text};
use crate::syntax::{self, token_class};

/// `language-rust` when the info string's first word is a safe class token.
pub(crate) fn language_class(info: &str) -> Option<String> {
    let word = info
        .trim()
        .split([' ', '\t', ',', '{', '}'])
        .next()
        .unwrap_or("");
    let word = word.strip_prefix("language-").unwrap_or(word);
    if word.is_empty() {
        return None;
    }
    if word
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '_'))
    {
        Some(format!("language-{word}"))
    } else {
        None
    }
}

/// One source line per `gr-ln` span, so a wrapped line can hang-indent.
///
/// `--gr-in` is the count of leading spaces on that line. An empty line is a
/// single space so the line box keeps its height.
pub(crate) fn highlight_lines(text: &str, language: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let mut lines: Vec<&str> = text.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    let mut out = String::new();
    for line in lines {
        let indent = line.chars().take_while(|ch| *ch == ' ').count();
        let body = highlight_html(line, language);
        out.push_str("<span class=\"gr-ln\" style=\"--gr-in:");
        out.push_str(&indent.to_string());
        out.push_str("\">");
        if body.is_empty() {
            out.push(' ');
        } else {
            out.push_str(&body);
        }
        out.push_str("</span>");
    }
    out
}

/// Token colours for a JSON value painted as a `role: code` text node.
///
/// Keys, strings, numbers, and literals match the grapheme-lang.org trace
/// pane. Punctuation stays the element's own colour. Anything that is not a
/// JSON value is left alone.
pub(crate) fn highlight_json_html(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if !(trimmed.starts_with('{') || trimmed.starts_with('[')) {
        return None;
    }
    serde_json::from_str::<serde_json::Value>(trimmed).ok()?;
    Some(color_json(&escape_text(text)))
}

fn color_json(escaped: &str) -> String {
    let bytes = escaped.as_bytes();
    let mut out = String::with_capacity(escaped.len() + 32);
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i += 1;
                    if i < bytes.len() {
                        i += 1;
                    }
                    continue;
                }
                if bytes[i] == b'"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            let mut j = i;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let class = if bytes.get(j) == Some(&b':') {
                "gr-json-key"
            } else {
                "gr-json-str"
            };
            out.push_str("<span class=\"");
            out.push_str(class);
            out.push_str("\">");
            out.push_str(&escaped[start..i]);
            out.push_str("</span>");
            continue;
        }
        if is_json_number_start(bytes, i) {
            let start = i;
            if b == b'-' {
                i += 1;
            }
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if bytes.get(i) == Some(&b'.') && bytes.get(i + 1).is_some_and(|c| c.is_ascii_digit()) {
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
            }
            out.push_str("<span class=\"gr-json-num\">");
            out.push_str(&escaped[start..i]);
            out.push_str("</span>");
            continue;
        }
        if let Some(word) = json_literal(escaped, i) {
            out.push_str("<span class=\"gr-json-lit\">");
            out.push_str(word);
            out.push_str("</span>");
            i += word.len();
            continue;
        }
        let ch = escaped[i..].chars().next().unwrap_or('\u{fffd}');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn is_json_number_start(bytes: &[u8], index: usize) -> bool {
    match bytes.get(index) {
        Some(b) if b.is_ascii_digit() => true,
        Some(b'-') => bytes.get(index + 1).is_some_and(|c| c.is_ascii_digit()),
        _ => false,
    }
}

fn json_literal(text: &str, index: usize) -> Option<&'static str> {
    let rest = text.get(index..)?;
    let word = if rest.starts_with("true") {
        "true"
    } else if rest.starts_with("false") {
        "false"
    } else if rest.starts_with("null") {
        "null"
    } else {
        return None;
    };
    let prev_ok = index == 0
        || !text
            .as_bytes()
            .get(index - 1)
            .is_some_and(|b| b.is_ascii_alphanumeric());
    let next_ok = !text
        .as_bytes()
        .get(index + word.len())
        .is_some_and(|b| b.is_ascii_alphanumeric());
    if prev_ok && next_ok { Some(word) } else { None }
}

/// `text` as escaped HTML, with classified ranges wrapped in `gr-tok-*` spans.
pub(crate) fn highlight_html(text: &str, language: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;
    for (range, token) in syntax::tokens(text, language) {
        if range.start < cursor || range.end > text.len() {
            continue;
        }
        if range.start > cursor {
            out.push_str(&escape_text(&text[cursor..range.start]));
        }
        out.push_str("<span class=\"");
        out.push_str(token_class(token));
        out.push_str("\">");
        out.push_str(&escape_text(&text[range.start..range.end]));
        out.push_str("</span>");
        cursor = range.end;
    }
    if cursor < text.len() {
        out.push_str(&escape_text(&text[cursor..]));
    }
    out
}

/// Opening `<code …>` for a fenced block or a code block body.
pub(crate) fn open_code(language: &str) -> String {
    let mut tag = String::from("<code");
    if let Some(class) = language_class(language) {
        tag.push_str(" class=\"");
        tag.push_str(&escape_attr(&class));
        tag.push('"');
    }
    tag.push('>');
    tag
}
