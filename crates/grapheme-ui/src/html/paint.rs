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
