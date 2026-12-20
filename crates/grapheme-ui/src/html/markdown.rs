//! A sanitized markdown subset for the `Markdown` element.
//!
//! Headings, paragraphs, lists, emphasis, inline code, links, and fenced
//! code become semantic tags. Authored HTML is escaped text. Link
//! destinations are the `http` / `https` / `mailto` allowlist, or a relative
//! path or fragment. Anything else is the link label with no anchor.

use super::format::{escape_attr, escape_text};
use super::paint::{highlight_lines, open_code};
use crate::media::{self, Href};

/// `source` as HTML. The string starts with a newline when it is not empty,
/// so a `<pre>` does not pick up the document indent.
pub(crate) fn render(source: &str) -> String {
    let lines = lines_of(source);
    let mut out = String::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim().is_empty() {
            i += 1;
            continue;
        }
        if let Some(fence) = fence_open(lines[i]) {
            i = write_fence(&lines, i, &fence, &mut out);
            continue;
        }
        if let Some((level, text)) = heading(lines[i]) {
            out.push('\n');
            out.push_str("<h");
            out.push(char::from(b'0' + level));
            out.push('>');
            inline(text, &mut out);
            out.push_str("</h");
            out.push(char::from(b'0' + level));
            out.push('>');
            i += 1;
            continue;
        }
        if is_thematic_break(lines[i]) {
            out.push_str("\n<hr>");
            i += 1;
            continue;
        }
        if blockquote_line(lines[i]).is_some() {
            i = write_blockquote(&lines, i, &mut out);
            continue;
        }
        if let Some(aligns) = table_header(&lines, i) {
            i = write_table(&lines, i, &aligns, &mut out);
            continue;
        }
        if list_marker(lines[i]).is_some() {
            i = write_list(&lines, i, &mut out);
            continue;
        }
        let start = i;
        i += 1;
        while i < lines.len()
            && !lines[i].trim().is_empty()
            && fence_open(lines[i]).is_none()
            && heading(lines[i]).is_none()
            && !is_thematic_break(lines[i])
            && blockquote_line(lines[i]).is_none()
            && table_header(&lines, i).is_none()
            && list_marker(lines[i]).is_none()
        {
            i += 1;
        }
        let mut text = String::new();
        for (index, line) in lines[start..i].iter().enumerate() {
            if index > 0 {
                text.push(' ');
            }
            text.push_str(line.trim());
        }
        out.push_str("\n<p>");
        inline(&text, &mut out);
        out.push_str("</p>");
    }
    out
}

fn lines_of(source: &str) -> Vec<&str> {
    source
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect()
}

fn is_thematic_break(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.len() < 3 {
        return false;
    }
    let mut marker: Option<u8> = None;
    let mut count = 0usize;
    for byte in trimmed.bytes() {
        if byte == b' ' || byte == b'\t' {
            continue;
        }
        if !matches!(byte, b'-' | b'*' | b'_') {
            return false;
        }
        match marker {
            None => marker = Some(byte),
            Some(prev) if prev != byte => return false,
            _ => {}
        }
        count += 1;
    }
    count >= 3
}

fn blockquote_line(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    let rest = trimmed.strip_prefix('>')?;
    Some(rest.strip_prefix(' ').unwrap_or(rest))
}

fn write_blockquote(lines: &[&str], mut index: usize, out: &mut String) -> usize {
    let mut inner = String::new();
    while index < lines.len() {
        let Some(body) = blockquote_line(lines[index]) else {
            break;
        };
        if !inner.is_empty() {
            inner.push('\n');
        }
        inner.push_str(body);
        index += 1;
    }
    out.push_str("\n<blockquote>");
    out.push_str(&render(&inner));
    out.push_str("\n</blockquote>");
    index
}

#[derive(Clone, Copy)]
enum Align {
    None,
    Left,
    Center,
    Right,
}

fn table_header(lines: &[&str], index: usize) -> Option<Vec<Align>> {
    let header = lines.get(index)?;
    let sep = lines.get(index + 1)?;
    if !header.contains('|') || !sep.contains('|') {
        return None;
    }
    let header_cells = split_table_row(header);
    let sep_cells = split_table_row(sep);
    if header_cells.is_empty() || header_cells.len() != sep_cells.len() {
        return None;
    }
    let mut aligns = Vec::with_capacity(sep_cells.len());
    for cell in sep_cells {
        let cell = cell.trim();
        if cell.is_empty() {
            return None;
        }
        let left = cell.starts_with(':');
        let right = cell.ends_with(':');
        let inner = cell.trim_matches(':');
        if inner.len() < 3 || !inner.bytes().all(|b| b == b'-') {
            return None;
        }
        aligns.push(match (left, right) {
            (true, true) => Align::Center,
            (true, false) => Align::Left,
            (false, true) => Align::Right,
            (false, false) => Align::None,
        });
    }
    Some(aligns)
}

fn split_table_row(line: &str) -> Vec<&str> {
    let trimmed = line.trim();
    let trimmed = trimmed.strip_prefix('|').unwrap_or(trimmed);
    let trimmed = trimmed.strip_suffix('|').unwrap_or(trimmed);
    let bytes = trimmed.as_bytes();
    let mut cells = Vec::new();
    let mut start = 0usize;
    let mut in_code = false;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if i + 1 < bytes.len() => i += 2,
            b'`' => {
                in_code = !in_code;
                i += 1;
            }
            b'|' if !in_code => {
                cells.push(trimmed[start..i].trim());
                i += 1;
                start = i;
            }
            _ => i += 1,
        }
    }
    cells.push(trimmed[start..].trim());
    cells
}

fn write_table(lines: &[&str], index: usize, aligns: &[Align], out: &mut String) -> usize {
    let header_cells = split_table_row(lines[index]);
    out.push_str("\n<div class=\"gr-table-wrap\"><table>\n<thead><tr>");
    for (col, cell) in header_cells.iter().enumerate() {
        write_table_cell(
            "th",
            cell,
            aligns.get(col).copied().unwrap_or(Align::None),
            out,
        );
    }
    out.push_str("</tr></thead>\n<tbody>");
    let mut next = index + 2;
    while next < lines.len() {
        let line = lines[next];
        if line.trim().is_empty() || !line.contains('|') {
            break;
        }
        let row = split_table_row(line);
        out.push_str("\n<tr>");
        for (col, align) in aligns.iter().enumerate() {
            let cell = row.get(col).copied().unwrap_or("");
            write_table_cell("td", cell, *align, out);
        }
        out.push_str("</tr>");
        next += 1;
    }
    out.push_str("\n</tbody></table></div>");
    next
}

fn write_table_cell(tag: &str, cell: &str, align: Align, out: &mut String) {
    out.push('<');
    out.push_str(tag);
    match align {
        Align::None => {}
        Align::Left => out.push_str(" style=\"text-align:left\""),
        Align::Center => out.push_str(" style=\"text-align:center\""),
        Align::Right => out.push_str(" style=\"text-align:right\""),
    }
    out.push('>');
    let unescaped = cell.replace("\\|", "|");
    inline(&unescaped, out);
    out.push_str("</");
    out.push_str(tag);
    out.push('>');
}

struct Fence<'a> {
    ch: u8,
    len: usize,
    info: &'a str,
}

fn fence_open(line: &str) -> Option<Fence<'_>> {
    let trimmed = line.trim_start();
    let indent = line.len() - trimmed.len();
    if indent >= 4 {
        return None;
    }
    let bytes = trimmed.as_bytes();
    let ch = *bytes.first()?;
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let len = bytes.iter().take_while(|b| **b == ch).count();
    if len < 3 {
        return None;
    }
    let info = trimmed[len..].trim();
    if ch == b'`' && info.contains('`') {
        return None;
    }
    Some(Fence { ch, len, info })
}

fn fence_close(line: &str, ch: u8, len: usize) -> bool {
    let trimmed = line.trim();
    let bytes = trimmed.as_bytes();
    bytes.len() >= len && bytes.iter().all(|b| *b == ch)
}

fn write_fence(lines: &[&str], index: usize, fence: &Fence<'_>, out: &mut String) -> usize {
    let mut body = String::new();
    let mut next = index + 1;
    while next < lines.len() {
        if fence_close(lines[next], fence.ch, fence.len) {
            next += 1;
            break;
        }
        if !body.is_empty() {
            body.push('\n');
        }
        body.push_str(lines[next]);
        next += 1;
    }
    out.push_str("\n<pre>");
    out.push_str(&open_code(fence.info));
    out.push_str(&highlight_lines(&body, fence.info));
    out.push_str("</code></pre>");
    next
}

fn heading(line: &str) -> Option<(u8, &str)> {
    let hashes = line.bytes().take_while(|b| *b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = &line[hashes..];
    if !rest.is_empty() && !rest.starts_with(' ') {
        return None;
    }
    let mut text = rest.trim();
    if let Some(split) = text.rfind(' ') {
        let tail = &text[split + 1..];
        if !tail.is_empty() && tail.bytes().all(|b| b == b'#') {
            text = text[..split].trim_end();
        }
    } else if !text.is_empty() && text.bytes().all(|b| b == b'#') {
        text = "";
    }
    Some((hashes as u8, text))
}

struct Marker<'a> {
    indent: usize,
    ordered: bool,
    number: u64,
    content: &'a str,
}

fn list_marker(line: &str) -> Option<Marker<'_>> {
    let indent = line.bytes().take_while(|b| *b == b' ').count();
    let rest = &line[indent..];
    let bytes = rest.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    if matches!(bytes[0], b'-' | b'*' | b'+') {
        if bytes.first() == Some(&b'*') && bytes.get(1) == Some(&b'*') {
            return None;
        }
        if bytes.get(1) != Some(&b' ') {
            return None;
        }
        return Some(Marker {
            indent,
            ordered: false,
            number: 1,
            content: rest[2..].trim_end(),
        });
    }
    let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 || digits > 9 {
        return None;
    }
    if !matches!(bytes.get(digits), Some(b'.' | b')')) || bytes.get(digits + 1) != Some(&b' ') {
        return None;
    }
    let number = rest[..digits].parse().ok()?;
    Some(Marker {
        indent,
        ordered: true,
        number,
        content: rest[digits + 2..].trim_end(),
    })
}

fn write_list(lines: &[&str], mut index: usize, out: &mut String) -> usize {
    let Some(first) = list_marker(lines[index]) else {
        return index;
    };
    let tag = if first.ordered { "ol" } else { "ul" };
    out.push('\n');
    out.push('<');
    out.push_str(tag);
    if first.ordered && first.number != 1 {
        out.push_str(" start=\"");
        out.push_str(&first.number.to_string());
        out.push('"');
    }
    out.push('>');
    while index < lines.len() {
        if lines[index].trim().is_empty() {
            let mut look = index + 1;
            while look < lines.len() && lines[look].trim().is_empty() {
                look += 1;
            }
            match lines.get(look).and_then(|line| list_marker(line)) {
                Some(marker)
                    if marker.ordered == first.ordered && marker.indent == first.indent =>
                {
                    index = look;
                }
                _ => break,
            }
        }
        let Some(marker) = list_marker(lines[index]) else {
            break;
        };
        if marker.indent != first.indent || marker.ordered != first.ordered {
            break;
        }
        out.push_str("\n<li>");
        inline(marker.content, out);
        index += 1;
        while index < lines.len() && !lines[index].trim().is_empty() {
            if let Some(nested) = list_marker(lines[index]) {
                if nested.indent > marker.indent {
                    index = write_list(lines, index, out);
                    continue;
                }
                break;
            }
            let indent = lines[index].bytes().take_while(|b| *b == b' ').count();
            if indent > marker.indent {
                out.push(' ');
                inline(lines[index].trim(), out);
                index += 1;
                continue;
            }
            break;
        }
        out.push_str("</li>");
    }
    out.push_str("\n</");
    out.push_str(tag);
    out.push('>');
    index
}

fn inline(text: &str, out: &mut String) {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && let Some(ch) = text[i + 1..].chars().next()
            && is_escaped(ch)
        {
            push_char(out, ch);
            i += 1 + ch.len_utf8();
            continue;
        }
        if bytes[i] == b'`' {
            let len = bytes[i..].iter().take_while(|b| **b == b'`').count();
            if let Some(end) = find_backticks(text, i + len, len) {
                out.push_str("<code>");
                push_text(out, &text[i + len..end]);
                out.push_str("</code>");
                i = end + len;
                continue;
            }
        }
        if bytes[i] == b'['
            && let Some((html, next)) = try_link(text, i)
        {
            out.push_str(&html);
            i = next;
            continue;
        }
        if text[i..].starts_with("**") || text[i..].starts_with("__") {
            let delim = &text[i..i + 2];
            if let Some(end) = find_delim(text, i + 2, delim) {
                out.push_str("<strong>");
                inline(&text[i + 2..end], out);
                out.push_str("</strong>");
                i = end + 2;
                continue;
            }
        }
        let emph = bytes[i] == b'*' || (bytes[i] == b'_' && underscore_open(text, i));
        if emph && let Some(end) = find_em(text, i + 1, bytes[i]) {
            out.push_str("<em>");
            inline(&text[i + 1..end], out);
            out.push_str("</em>");
            i = end + 1;
            continue;
        }
        let start = i;
        i = advance(text, i);
        while i < bytes.len() && !is_special(bytes[i]) {
            i = advance(text, i);
        }
        push_text(out, &text[start..i]);
    }
}

fn try_link(text: &str, start: usize) -> Option<(String, usize)> {
    let label_end = find_literal(text, start + 1, "](")?;
    let url_start = label_end + 2;
    let url_end = find_balanced_paren(text, url_start)?;
    let label = &text[start + 1..label_end];
    let mut html = String::new();
    match media::markdown_href(&text[url_start..url_end]) {
        Some(href) => write_anchor(&mut html, &href, label),
        None => inline(label, &mut html),
    }
    Some((html, url_end + 1))
}

fn write_anchor(out: &mut String, href: &Href, label: &str) {
    out.push_str("<a href=\"");
    out.push_str(&escape_attr(&href.url));
    out.push('"');
    if href.external {
        out.push_str(" rel=\"noopener\"");
    }
    out.push('>');
    inline(label, out);
    out.push_str("</a>");
}

fn find_backticks(text: &str, from: usize, len: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let run = bytes[i..].iter().take_while(|b| **b == b'`').count();
            if run == len {
                return Some(i);
            }
            i += run;
            continue;
        }
        i = advance(text, i);
    }
    None
}

fn find_delim(text: &str, from: usize, delim: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let needle = delim.as_bytes();
    let mut i = from;
    while i + needle.len() <= bytes.len() {
        if bytes[i] == b'\\' {
            i = skip_escaped(text, i);
            continue;
        }
        if bytes[i..].starts_with(needle) {
            return Some(i);
        }
        i = advance(text, i);
    }
    None
}

fn find_em(text: &str, from: usize, delim: u8) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i = skip_escaped(text, i);
            continue;
        }
        if bytes[i] == delim {
            if delim == b'*' && bytes.get(i + 1) == Some(&b'*') {
                i += 2;
                continue;
            }
            if delim == b'_' && !underscore_close(text, i) {
                i += 1;
                continue;
            }
            return Some(i);
        }
        i = advance(text, i);
    }
    None
}

/// Index of the `)` that closes a link destination, allowing nested parentheses.
fn find_balanced_paren(text: &str, from: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut i = from;
    let mut depth = 0i32;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i = skip_escaped(text, i);
            continue;
        }
        if bytes[i] == b'(' {
            depth += 1;
            i += 1;
            continue;
        }
        if bytes[i] == b')' {
            if depth == 0 {
                return Some(i);
            }
            depth -= 1;
            i += 1;
            continue;
        }
        i = advance(text, i);
    }
    None
}

fn find_literal(text: &str, from: usize, needle: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let needle = needle.as_bytes();
    let mut i = from;
    while i + needle.len() <= bytes.len() {
        if bytes[i] == b'\\' {
            i = skip_escaped(text, i);
            continue;
        }
        if bytes[i..].starts_with(needle) {
            return Some(i);
        }
        i = advance(text, i);
    }
    None
}

fn skip_escaped(text: &str, i: usize) -> usize {
    let next = advance(text, i);
    if next < text.len() {
        advance(text, next)
    } else {
        next
    }
}

fn underscore_open(text: &str, i: usize) -> bool {
    let prev_ok = text[..i]
        .chars()
        .next_back()
        .is_none_or(|ch| !ch.is_ascii_alphanumeric());
    let next_ok = text[i + 1..]
        .chars()
        .next()
        .is_some_and(|ch| !ch.is_whitespace());
    prev_ok && next_ok
}

fn underscore_close(text: &str, i: usize) -> bool {
    let prev_ok = text[..i]
        .chars()
        .next_back()
        .is_none_or(|ch| !ch.is_whitespace());
    let next_ok = text[i + 1..]
        .chars()
        .next()
        .is_none_or(|ch| !ch.is_ascii_alphanumeric());
    prev_ok && next_ok
}

fn is_escaped(ch: char) -> bool {
    matches!(
        ch,
        '\\' | '`' | '*' | '_' | '[' | ']' | '(' | ')' | '#' | '+' | '-' | '.' | '!' | '<' | '>'
    )
}

fn is_special(byte: u8) -> bool {
    matches!(byte, b'\\' | b'`' | b'[' | b'*' | b'_')
}

fn push_text(out: &mut String, text: &str) {
    out.push_str(&escape_text(text));
}

fn push_char(out: &mut String, ch: char) {
    let mut buf = [0; 4];
    push_text(out, ch.encode_utf8(&mut buf));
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

    #[test]
    fn markdown_is_semantic_and_escaped() {
        let html = render(
            "# Hello\n\nA *typed* **workflow** with `code`.\n\n- one\n- two\n\n1. first\n\n```gr\nview Page on Store {}\n```\n\nSee [docs](https://grapheme-lang.org/docs) and [local](/docs).\n\n<script>alert(1)</script>\n\n[nope](javascript:alert(1))\n",
        );
        assert!(html.contains("<h1>Hello</h1>"));
        assert!(html.contains("<em>typed</em>"));
        assert!(html.contains("<strong>workflow</strong>"));
        assert!(html.contains("<code>code</code>"));
        assert!(html.contains("<ul>\n<li>one</li>\n<li>two</li>\n</ul>"));
        assert!(html.contains("<ol>\n<li>first</li>\n</ol>"));
        assert!(html.contains("<pre><code class=\"language-gr\">"));
        assert!(html.contains("gr-tok-keyword"));
        assert!(html.contains("href=\"https://grapheme-lang.org/docs\""));
        assert!(html.contains("rel=\"noopener\""));
        assert!(html.contains("href=\"/docs\""));
        assert!(
            render("[a](https://example.com/f(1))").contains("href=\"https://example.com/f(1)\"")
        );
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(!html.contains("javascript:"));
        assert!(html.contains("<p>nope</p>"));
        assert!(!html.contains(">nope</a>"));
        assert!(!html.contains("<a href=\"javascript:"));
    }

    #[test]
    fn markdown_renders_tables_blockquotes_and_hr() {
        let html = render(
            "> A quoted note with `code`.\n\n---\n\n| Name | Value |\n| :--- | ---: |\n| `alpha` | 42 |\n| beta | **ok** |\n",
        );
        assert!(
            html.contains(
                "<blockquote>\n<p>A quoted note with <code>code</code>.</p>\n</blockquote>"
            ),
            "{html}"
        );
        assert!(html.contains("<hr>"), "{html}");
        assert!(
            html.contains("<div class=\"gr-table-wrap\"><table>"),
            "{html}"
        );
        assert!(
            html.contains("<th style=\"text-align:left\">Name</th>"),
            "{html}"
        );
        assert!(
            html.contains("<th style=\"text-align:right\">Value</th>"),
            "{html}"
        );
        assert!(
            html.contains("<td style=\"text-align:left\"><code>alpha</code></td>"),
            "{html}"
        );
        assert!(
            html.contains("<td style=\"text-align:right\"><strong>ok</strong></td>"),
            "{html}"
        );
    }
}
