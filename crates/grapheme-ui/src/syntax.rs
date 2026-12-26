//! Token colours for `CodeBlock`.
//!
//! `gr` and `grapheme` use a scanner whose token classes are the lexical
//! rules in grapheme 0.12's `grapheme.pest` (comments, strings, numbers,
//! keywords, scalars, `$` variables, `@` directives). Other info strings go
//! through rndr's [`code_tokens`]. Punctuation stays plain, the same way
//! rndr leaves operators uncoloured.

use std::ops::Range;

use rndr_core::{CodeLanguage, CodeToken, code_tokens};
#[cfg(feature = "compiler")]
use rndr_core::{CodePalette, TextSpan, code_spans};

/// Keywords with a word boundary in `grapheme.pest` (0.12). Sorted.
const KEYWORDS: &[&str] = &[
    "apply",
    "call",
    "case",
    "const",
    "current",
    "default",
    "derive",
    "diff",
    "disabled",
    "else",
    "enum",
    "error",
    "errors",
    "expose",
    "fail",
    "focused",
    "for",
    "fragment",
    "from",
    "glyph",
    "hover",
    "if",
    "import",
    "in",
    "is",
    "iterator",
    "key",
    "let",
    "match",
    "module",
    "mutable",
    "mutation",
    "node",
    "on",
    "pipeline",
    "pressed",
    "propose",
    "proposed",
    "query",
    "return",
    "schema",
    "set",
    "singleton",
    "state",
    "state_machine",
    "struct",
    "style",
    "subscription",
    "tag",
    "task",
    "terminal",
    "then",
    "throws",
    "transient",
    "transition",
    "type",
    "types",
    "using",
    "view",
];

/// `bool_lit` and `null_lit`.
const CONSTANTS: &[&str] = &["false", "null", "true"];

/// `scalar_type`.
const SCALARS: &[&str] = &["Any", "Bool", "Float", "Int", "Json", "String"];

/// Classified ranges for `language`, in byte order.
///
/// `gr` / `grapheme` use the pest token set. Anything else uses rndr, which
/// falls back to a generic scan when the info string is unknown.
pub(crate) fn tokens(text: &str, language: &str) -> Vec<(Range<usize>, CodeToken)> {
    if is_grapheme(language) {
        grapheme_tokens(text)
    } else {
        code_tokens(text, CodeLanguage::from_info(language))
    }
}

/// [`tokens`] coloured with `palette`, adjacent runs of one colour merged.
#[cfg(feature = "compiler")]
pub(crate) fn spans(text: &str, language: &str, palette: &CodePalette) -> Vec<TextSpan> {
    if is_grapheme(language) {
        paint(grapheme_tokens(text), palette)
    } else {
        code_spans(text, CodeLanguage::from_info(language), palette)
    }
}

/// CSS class for a [`CodeToken`] span. The stylesheet binds each class to a
/// `--gr-code-*` variable.
pub(crate) fn token_class(token: CodeToken) -> &'static str {
    match token {
        CodeToken::Keyword => "gr-tok-keyword",
        CodeToken::Type => "gr-tok-type",
        CodeToken::Function => "gr-tok-function",
        CodeToken::String | CodeToken::Inserted => "gr-tok-string",
        CodeToken::Number | CodeToken::Constant => "gr-tok-number",
        CodeToken::Comment => "gr-tok-comment",
        CodeToken::Meta => "gr-tok-meta",
        CodeToken::Deleted => "gr-tok-deleted",
    }
}

#[cfg(feature = "compiler")]
fn paint(tokens: Vec<(Range<usize>, CodeToken)>, palette: &CodePalette) -> Vec<TextSpan> {
    let mut spans: Vec<TextSpan> = Vec::new();
    for (range, token) in tokens {
        let color = palette.color(token);
        match spans.last_mut() {
            Some(last) if last.end == range.start && last.color == color => last.end = range.end,
            _ => spans.push(TextSpan::new(range.start, range.end, color)),
        }
    }
    spans
}

/// First info-string word, matching [`CodeLanguage::from_info`].
fn info_word(info: &str) -> &str {
    info.trim()
        .trim_start_matches(['{', '.'])
        .split([' ', '\t', ',', '{', '}', ':'])
        .next()
        .unwrap_or("")
}

fn is_grapheme(info: &str) -> bool {
    let word = info_word(info);
    let word = word.strip_prefix("language-").unwrap_or(word);
    matches!(word.to_ascii_lowercase().as_str(), "gr" | "grapheme")
}

fn grapheme_tokens(text: &str) -> Vec<(Range<usize>, CodeToken)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut prev: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            let start = i;
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i = advance(text, i);
            }
            push(&mut out, start..i, CodeToken::Comment);
            prev = Some(b'/');
            continue;
        }
        if b == b'"' {
            let start = i;
            i = scan_string(text, i);
            push(&mut out, start..i, CodeToken::String);
            prev = Some(b'"');
            continue;
        }
        if b == b'$' {
            let start = i;
            i += 1;
            if ident_start(bytes.get(i).copied()) {
                i = scan_ident(bytes, i);
                while bytes.get(i) == Some(&b'.') && ident_start(bytes.get(i + 1).copied()) {
                    i += 1;
                    i = scan_ident(bytes, i);
                }
                push(&mut out, start..i, CodeToken::Meta);
                prev = Some(b'e');
            } else {
                prev = Some(b'$');
            }
            continue;
        }
        if b == b'@' {
            let start = i;
            i += 1;
            if ident_start(bytes.get(i).copied()) {
                i = scan_ident(bytes, i);
                push(&mut out, start..i, CodeToken::Meta);
                prev = Some(b'd');
            } else {
                prev = Some(b'@');
            }
            continue;
        }
        if b == b'-' && minus_is_sign(prev) && bytes.get(i + 1).is_some_and(|c| c.is_ascii_digit())
        {
            let start = i;
            i = scan_number(bytes, i + 1);
            push(&mut out, start..i, CodeToken::Number);
            prev = Some(b'0');
            continue;
        }
        if b.is_ascii_digit() {
            let start = i;
            i = scan_number(bytes, i);
            push(&mut out, start..i, CodeToken::Number);
            prev = Some(b'0');
            continue;
        }
        if ident_start(Some(b)) {
            let start = i;
            i = scan_ident(bytes, i);
            let word = &text[start..i];
            let token = classify_word(word, bytes, i)
                .or_else(|| leads_line(text, start, i).then_some(CodeToken::Keyword));
            if let Some(token) = token {
                push(&mut out, start..i, token);
            }
            prev = Some(b'a');
            continue;
        }
        prev = Some(if b.is_ascii() { b } else { 0 });
        i = advance(text, i);
    }
    out
}

fn push(out: &mut Vec<(Range<usize>, CodeToken)>, range: Range<usize>, token: CodeToken) {
    if range.end <= range.start {
        return;
    }
    if let Some((last, kind)) = out.last_mut()
        && last.end == range.start
        && *kind == token
    {
        last.end = range.end;
        return;
    }
    out.push((range, token));
}

/// Whether the word at `start..end` opens its line and another word or a
/// string follows it on that line.
///
/// Only declarations and clauses read that way, and a syntax extension
/// (RFC-0021) may name either anything: `api Billing on Store`,
/// `bind id: path.id`. A list of known words cannot cover them.
fn leads_line(text: &str, start: usize, end: usize) -> bool {
    let line = text[..start].rfind('\n').map_or(0, |at| at + 1);
    let rest = text[end..].trim_start_matches([' ', '\t']).as_bytes();
    if !text[line..start].trim().is_empty() || rest.len() == text.len() - end {
        return false;
    }
    match rest.first() {
        Some(b'"') => true,
        // `fn main()` is a call after a stray word, not a clause.
        first => ident_start(first.copied()) && rest.get(scan_ident(rest, 0)) != Some(&b'('),
    }
}

fn classify_word(word: &str, bytes: &[u8], mut i: usize) -> Option<CodeToken> {
    if KEYWORDS.binary_search(&word).is_ok() {
        return Some(CodeToken::Keyword);
    }
    if CONSTANTS.binary_search(&word).is_ok() {
        return Some(CodeToken::Constant);
    }
    if SCALARS.binary_search(&word).is_ok() {
        return Some(CodeToken::Type);
    }
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if bytes.get(i) == Some(&b'(') {
        Some(CodeToken::Function)
    } else {
        None
    }
}

fn scan_string(text: &str, mut i: usize) -> usize {
    let bytes = text.as_bytes();
    i += 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i = advance(text, i);
            if i < bytes.len() {
                i = advance(text, i);
            }
            continue;
        }
        if bytes[i] == b'"' {
            return i + 1;
        }
        i = advance(text, i);
    }
    i
}

fn scan_number(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if bytes.get(i) == Some(&b'.') && bytes.get(i + 1).is_some_and(|c| c.is_ascii_digit()) {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
    }
    i
}

fn scan_ident(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && ident_continue(bytes[i]) {
        i += 1;
    }
    i
}

fn ident_start(byte: Option<u8>) -> bool {
    byte.is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
}

fn ident_continue(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn minus_is_sign(prev: Option<u8>) -> bool {
    match prev {
        None => true,
        Some(b) if b.is_ascii_alphanumeric() || matches!(b, b'_' | b')' | b']' | b'"') => false,
        Some(_) => true,
    }
}

fn advance(text: &str, i: usize) -> usize {
    match text[i..].chars().next() {
        Some(ch) => i + ch.len_utf8(),
        None => i,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<(&str, CodeToken)> {
        tokens(text, "gr")
            .into_iter()
            .map(|(range, token)| (&text[range], token))
            .collect()
    }

    #[test]
    fn keyword_tables_are_sorted() {
        let mut words = KEYWORDS.to_vec();
        words.sort_unstable();
        words.dedup();
        assert_eq!(words, KEYWORDS);
        assert!(CONSTANTS.is_sorted());
        assert!(SCALARS.is_sorted());
    }

    #[test]
    fn grapheme_tokens_follow_the_pest_lexemes() {
        let text = "\
// a view
view PageView on Page {
  title: Text(content: $heading, role: \"title\")
  n: Int = -3
  ratio: Float = 1.5
  ok: Bool = true
  @doc
  http.get(url: \"a\")
}
";
        let found = kinds(text);
        assert!(found.contains(&("// a view", CodeToken::Comment)));
        assert!(found.contains(&("view", CodeToken::Keyword)));
        assert!(found.contains(&("on", CodeToken::Keyword)));
        assert!(found.contains(&("Text", CodeToken::Function)));
        assert!(found.contains(&("$heading", CodeToken::Meta)));
        assert!(found.contains(&("\"title\"", CodeToken::String)));
        assert!(found.contains(&("Int", CodeToken::Type)));
        assert!(found.contains(&("-3", CodeToken::Number)));
        assert!(found.contains(&("1.5", CodeToken::Number)));
        assert!(found.contains(&("true", CodeToken::Constant)));
        assert!(found.contains(&("@doc", CodeToken::Meta)));
        assert!(found.contains(&("get", CodeToken::Function)));
        assert!(!found.iter().any(|(word, _)| *word == "PageView"));
        assert!(
            !found
                .iter()
                .any(|(word, kind)| { *word == "fn" && *kind == CodeToken::Keyword })
        );
    }

    #[test]
    fn extension_declarations_and_clauses_read_as_keywords() {
        let text = "api Billing on Store {\n  expose Get as get \"/x\" {\n    bind id: path.id\n  }\n  notify \"#a\"\n  title: Text\n  description: \"d\"\n}";
        let words: Vec<&str> = kinds(text)
            .into_iter()
            .filter(|(_, kind)| *kind == CodeToken::Keyword)
            .map(|(word, _)| word)
            .collect();
        assert_eq!(words, ["api", "on", "expose", "bind", "notify"]);
    }

    #[test]
    fn a_signed_literal_is_split_from_subtraction() {
        let found = kinds("count: Int = x-1\nstart: Int = -2");
        assert!(found.contains(&("1", CodeToken::Number)));
        assert!(!found.iter().any(|(word, _)| *word == "-1"));
        assert!(found.contains(&("-2", CodeToken::Number)));
    }

    #[test]
    fn strings_keep_escapes_and_do_not_interpolate() {
        let text = "\"say \\\"hi\\\" {$name}\"";
        let found = kinds(text);
        assert_eq!(found, vec![(text, CodeToken::String)]);
    }

    #[test]
    fn fn_is_a_keyword_in_rust_and_an_ident_in_grapheme() {
        let rust = tokens("fn main() {}", "rust");
        assert!(rust.iter().any(|(range, token)| {
            &"fn main() {}"[range.clone()] == "fn" && *token == CodeToken::Keyword
        }));
        let gr = tokens("fn main() {}", "language-gr");
        assert!(gr.iter().any(|(range, token)| {
            &"fn main() {}"[range.clone()] == "main" && *token == CodeToken::Function
        }));
        assert!(!gr.iter().any(|(range, token)| {
            &"fn main() {}"[range.clone()] == "fn" && *token == CodeToken::Keyword
        }));
    }

    #[test]
    fn grapheme_spans_cover_keywords() {
        let palette = rndr_core::MarkdownTheme::default().code_palette();
        let text = "view Page on Store { }";
        let spans = spans(text, "grapheme", &palette);
        assert!(
            spans
                .iter()
                .any(|span| &text[span.start..span.end] == "view")
        );
        assert!(spans.iter().any(|span| &text[span.start..span.end] == "on"));
    }
}
