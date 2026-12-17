//! Escaping and stable number spelling for the static document.

/// Visible text. Escapes `&`, `<`, and `>`.
pub(crate) fn escape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\u{0000}' => out.push('\u{FFFD}'),
            ch => out.push(ch),
        }
    }
    out
}

/// A double-quoted attribute value.
pub(crate) fn escape_attr(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\u{0000}' => out.push('\u{FFFD}'),
            ch => out.push(ch),
        }
    }
    out
}

/// A double-quoted CSS string. `<` is escaped so a key cannot close `<style>`.
pub(crate) fn css_string(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '<' => out.push_str("\\3C "),
            '\n' => out.push_str("\\A "),
            '\r' => out.push_str("\\D "),
            '\u{0000}' => out.push_str("\\FFFD "),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// HTML id derived from a view key. `/` and other separators become `-`.
///
/// `data-gr-key` keeps the original key. This id is only unique after the
/// writer suffixes a collision.
pub(crate) fn html_id(key: &str) -> String {
    let mut id = String::from("gr-");
    let mut dash = true;
    for ch in key.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            id.push(ch);
            dash = false;
        } else if !dash {
            id.push('-');
            dash = true;
        }
    }
    if id.ends_with('-') && id.len() > 3 {
        id.pop();
    }
    if id == "gr" || id == "gr-" {
        "gr-node".to_string()
    } else {
        id
    }
}

/// `40` for `40.0`, `0.4` for `0.4`. Non-finite numbers become `0`.
pub(crate) fn format_num(number: f64) -> String {
    if !number.is_finite() {
        return "0".to_string();
    }
    if (number - number.round()).abs() < 1e-9 && number.abs() < 1e15 {
        return format!("{}", number.round() as i64);
    }
    let text = format!("{number:.6}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// A CSS length in px.
pub(crate) fn px(number: f64) -> String {
    format!("{}px", format_num(number))
}

pub(crate) fn is_ident(text: &str) -> bool {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() || first == '_' => {}
        _ => return false,
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

pub(crate) fn is_css_value(text: &str) -> bool {
    !text.is_empty()
        && !text
            .chars()
            .any(|ch| matches!(ch, '<' | '>' | '{' | '}' | '\n' | '\r' | '\u{0000}'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_and_ids_are_stable() {
        assert_eq!(escape_text("a <b> & c"), "a &lt;b&gt; &amp; c");
        assert_eq!(escape_attr("say \"hi\""), "say &quot;hi&quot;");
        assert_eq!(
            html_id("CounterView/actions/increment"),
            "gr-CounterView-actions-increment"
        );
        assert_eq!(format_num(40.0), "40");
        assert_eq!(format_num(0.4), "0.4");
        assert_eq!(format_num(0.75), "0.75");
        assert!(css_string("a<b").contains("\\3C "));
    }
}
