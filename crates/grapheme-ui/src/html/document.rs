//! Full HTML document: page meta, theme variables, and the structural sheet.

use rndr_core::{Color, MarkdownTheme};
use rndr_ui::{Appearance, Token, Typography, UiTheme};

use super::PageMeta;
use super::format::{escape_attr, escape_text, format_num};

struct ThemeVar {
    name: &'static str,
    token: Token,
}

const THEME_VARS: &[ThemeVar] = &[
    ThemeVar {
        name: "bg",
        token: Token::Canvas,
    },
    ThemeVar {
        name: "text",
        token: Token::Text,
    },
    ThemeVar {
        name: "text-secondary",
        token: Token::Secondary,
    },
    ThemeVar {
        name: "accent",
        token: Token::Accent,
    },
    ThemeVar {
        name: "separator",
        token: Token::SubtleStroke,
    },
    ThemeVar {
        name: "selection",
        token: Token::Selected,
    },
    ThemeVar {
        name: "control-off",
        token: Token::Content,
    },
    ThemeVar {
        name: "hover",
        token: Token::ControlHover,
    },
    ThemeVar {
        name: "pressed",
        token: Token::ControlPressed,
    },
    ThemeVar {
        name: "disabled",
        token: Token::Disabled,
    },
    ThemeVar {
        name: "on-accent",
        token: Token::OnAccent,
    },
    ThemeVar {
        name: "canvas",
        token: Token::Canvas,
    },
    ThemeVar {
        name: "navigation",
        token: Token::Navigation,
    },
    ThemeVar {
        name: "content",
        token: Token::Content,
    },
    ThemeVar {
        name: "raised",
        token: Token::Raised,
    },
    ThemeVar {
        name: "overlay",
        token: Token::Overlay,
    },
    ThemeVar {
        name: "glass",
        token: Token::Glass,
    },
    ThemeVar {
        name: "material",
        token: Token::Material,
    },
    ThemeVar {
        name: "panel",
        token: Token::Panel,
    },
    ThemeVar {
        name: "code-fill",
        token: Token::CodeFill,
    },
    ThemeVar {
        name: "strong-stroke",
        token: Token::StrongStroke,
    },
    ThemeVar {
        name: "focus",
        token: Token::Focus,
    },
    ThemeVar {
        name: "link",
        token: Token::Link,
    },
    ThemeVar {
        name: "accent-hover",
        token: Token::Hover,
    },
    ThemeVar {
        name: "accent-pressed",
        token: Token::Pressed,
    },
    ThemeVar {
        name: "info-text",
        token: Token::InfoText,
    },
    ThemeVar {
        name: "info-fill",
        token: Token::InfoFill,
    },
    ThemeVar {
        name: "info-stroke",
        token: Token::InfoStroke,
    },
    ThemeVar {
        name: "success-text",
        token: Token::SuccessText,
    },
    ThemeVar {
        name: "success-fill",
        token: Token::SuccessFill,
    },
    ThemeVar {
        name: "success-stroke",
        token: Token::SuccessStroke,
    },
    ThemeVar {
        name: "warning-text",
        token: Token::WarningText,
    },
    ThemeVar {
        name: "warning-fill",
        token: Token::WarningFill,
    },
    ThemeVar {
        name: "warning-stroke",
        token: Token::WarningStroke,
    },
    ThemeVar {
        name: "danger-text",
        token: Token::DangerText,
    },
    ThemeVar {
        name: "danger-fill",
        token: Token::DangerFill,
    },
    ThemeVar {
        name: "danger-stroke",
        token: Token::DangerStroke,
    },
];

const STRUCTURAL: &str = r#"
html { color-scheme: light dark; }
body {
  margin: 0;
  min-height: 100%;
  background: var(--gr-bg);
  color: var(--gr-text);
  font-family: var(--gr-font-ui);
  font-size: 14px;
  line-height: 20px;
  user-select: text;
  -webkit-user-select: text;
}
.gr-root {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  min-height: 100vh;
  box-sizing: border-box;
}
.gr-node, .gr-node * { box-sizing: border-box; }
.gr-node:focus-visible {
  outline: 2px solid var(--gr-focus);
  outline-offset: 2px;
}
.gr-column, .gr-card, .gr-surface, .gr-callout, .gr-glow {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
}
.gr-row {
  display: flex;
  flex-direction: row;
  align-items: flex-start;
}
.gr-grid {
  display: grid;
  align-items: start;
  min-width: 0;
}
.gr-stack { position: relative; display: grid; }
.gr-stack-base { grid-area: 1 / 1; }
.gr-stack-layer { position: absolute; inset: 0; }
.gr-column > .gr-spacer { flex: 1 1 auto; align-self: stretch; min-height: 0; width: 0; }
.gr-row > .gr-spacer { flex: 1 1 auto; align-self: stretch; min-width: 0; height: 0; }
.gr-scroll {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  overflow: auto;
  width: 100%;
  min-width: 0;
  min-height: 0;
  max-width: 100%;
  flex: 1 1 auto;
}
.gr-root > .gr-scroll { overflow: visible; }
/* Class specificity only. :where(a) drops the element, so this still beats the
   user-agent `a` rule, and a later [data-gr-key] rule wins on the same property.
   -webkit-text-fill-color follows that color. Under prefers-color-scheme: dark,
   Chrome otherwise keeps the system link blue on top of an authored color. */
:where(a).gr-link {
  color: var(--gr-link);
  -webkit-text-fill-color: currentColor;
  text-decoration: underline;
  text-decoration-color: currentColor;
  text-decoration-thickness: 1px;
  text-underline-offset: 0.18em;
}
a.gr-ext::after {
  content: "";
  display: inline-block;
  width: 0.62em;
  height: 0.62em;
  margin-left: 0.28em;
  vertical-align: 0.08em;
  background: currentColor;
  opacity: 0.7;
  -webkit-mask: var(--gr-ext-icon) center / contain no-repeat;
  mask: var(--gr-ext-icon) center / contain no-repeat;
}
a.gr-link-rich {
  display: inline-flex;
  flex-direction: column;
  align-items: stretch;
}
img.gr-image { max-width: 100%; height: auto; display: block; }
.gr-markdown {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: 12px;
  max-width: 100%;
}
.gr-markdown h1, .gr-markdown h2, .gr-markdown h3, .gr-markdown h4, .gr-markdown h5, .gr-markdown h6,
.gr-markdown p, .gr-markdown ul, .gr-markdown ol, .gr-markdown blockquote {
  margin: 0;
  max-width: 68ch;
}
.gr-markdown h2 { margin-top: 1.5rem; font-size: 1.3rem; line-height: 1.3; letter-spacing: -0.015em; }
.gr-markdown h3 { margin-top: 1.15rem; font-size: 1.05rem; line-height: 1.35; }
.gr-markdown ul, .gr-markdown ol { padding-left: 1.25rem; }
.gr-markdown li { margin: 0.25rem 0; }
.gr-markdown blockquote {
  padding: 0.25rem 0 0.25rem 1rem;
  border-left: 3px solid var(--gr-accent);
  color: var(--gr-text-secondary);
}
.gr-markdown hr {
  border: 0;
  border-top: 1px solid var(--gr-border);
  width: 100%;
  margin: 0.75rem 0;
}
.gr-table-wrap {
  width: 100%;
  max-width: 100%;
  overflow-x: auto;
}
.gr-markdown table {
  border-collapse: collapse;
  width: 100%;
  font-size: 0.92rem;
}
.gr-markdown th, .gr-markdown td {
  border: 1px solid var(--gr-border);
  padding: 0.45rem 0.65rem;
  text-align: left;
  vertical-align: top;
}
.gr-markdown th {
  font-weight: 600;
  background: color-mix(in srgb, var(--gr-accent) 8%, transparent);
}
.gr-markdown a { color: var(--gr-link); }
.gr-markdown code, .gr-codeblock code, .gr-codeeditor code {
  font-family: var(--gr-font-code);
}
.gr-markdown :not(pre) > code {
  background: var(--gr-code-fill);
  padding: 0.1em 0.35em;
  border-radius: 4px;
}
.gr-codeblock {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: 6px;
  margin: 0;
  padding: 12px;
  max-width: 100%;
  background: var(--gr-code-block);
  color: var(--gr-code-text);
  border-radius: 8px;
}
.gr-code-title {
  color: var(--gr-text-secondary);
  font-family: var(--gr-font-ui);
  font-size: 12px;
  line-height: 16px;
}
.gr-codeblock pre, .gr-markdown pre {
  margin: 0;
  overflow: auto;
  max-width: 100%;
  font-family: var(--gr-font-code);
  font-size: 13px;
  line-height: 20px;
  white-space: pre-wrap;
  overflow-wrap: break-word;
  tab-size: 2;
  color: var(--gr-code-text);
}
.gr-codeblock pre { background: transparent; }
.gr-markdown pre {
  background: var(--gr-code-block);
  padding: 0.9rem 1.05rem;
  border-radius: 6px;
}
.gr-codeeditor {
  position: relative;
  display: grid;
  width: 100%;
  min-width: 0;
  min-height: 120px;
  overflow: hidden;
  background: var(--gr-surface);
  color: var(--gr-text);
}
.gr-editor-hl, .gr-editor-input {
  grid-area: 1 / 1;
  width: 100%;
  height: 100%;
  margin: 0;
  padding: 14px 18px;
  border: 0;
  font-family: var(--gr-font-code);
  font-size: 13.5px;
  line-height: 1.65;
  tab-size: 2;
  white-space: pre-wrap;
  overflow-wrap: break-word;
  overflow: auto;
  box-sizing: border-box;
}
.gr-editor-hl {
  pointer-events: none;
  background: transparent;
  color: inherit;
}
.gr-editor-hl code {
  white-space: inherit;
  overflow-wrap: inherit;
}
.gr-editor-input {
  background: transparent;
  color: transparent;
  caret-color: var(--gr-text);
  resize: none;
  outline: none;
}
.gr-editor-input::placeholder {
  color: var(--gr-text-secondary);
  opacity: 0.75;
}
.gr-editor-input::selection {
  background: color-mix(in srgb, var(--gr-accent) 25%, transparent);
}
.gr-editor-hl .gr-tok-keyword { color: #2f6f4a; font-weight: 500; }
.gr-editor-hl .gr-tok-type { color: #6a4f2b; }
.gr-editor-hl .gr-tok-function { color: #1f3528; font-weight: 600; }
.gr-editor-hl .gr-tok-string { color: #8a4b2a; }
.gr-editor-hl .gr-tok-number { color: #8a4b2a; }
.gr-editor-hl .gr-tok-comment { color: #7a877c; font-style: italic; }
.gr-editor-hl .gr-tok-meta { color: #7a5a1e; }
.gr-editor-hl .gr-tok-deleted { color: #9c3d20; }
@media (prefers-color-scheme: dark) {
  .gr-editor-hl .gr-tok-keyword { color: var(--gr-code-keyword); }
  .gr-editor-hl .gr-tok-type { color: var(--gr-code-type); }
  .gr-editor-hl .gr-tok-function { color: var(--gr-code-function); }
  .gr-editor-hl .gr-tok-string { color: var(--gr-code-string); }
  .gr-editor-hl .gr-tok-number { color: var(--gr-code-number); }
  .gr-editor-hl .gr-tok-comment { color: var(--gr-code-comment); }
  .gr-editor-hl .gr-tok-meta { color: var(--gr-code-meta); }
  .gr-editor-hl .gr-tok-deleted { color: var(--gr-code-deleted); }
}
/* Wrapped continuations hang 2ch past the line's own indent. */
.gr-ln {
  display: block;
  padding-left: calc((var(--gr-in, 0) + 2) * 1ch);
  text-indent: calc((var(--gr-in, 0) + 2) * -1ch);
}
.gr-json-key { color: #cfe0d3; }
.gr-json-str { color: #f0b48a; }
.gr-json-num { color: #9ec9f5; }
.gr-json-lit { color: #e8c38f; }
@keyframes gr-slide-in {
  from { transform: translateY(3px); opacity: 0; }
}
.gr-trace > .gr-node {
  animation: gr-slide-in 200ms ease;
}
@media (max-width: 600px) {
  footer.gr-column .gr-grid > .gr-column:first-child {
    padding-bottom: 4px;
    border-bottom: 1px solid rgba(31, 53, 40, 0.14);
  }
  footer.gr-column .gr-grid > .gr-column:not(:first-child) {
    flex-direction: row;
    flex-wrap: wrap;
    align-items: baseline;
    column-gap: 16px;
    row-gap: 3px;
  }
  footer.gr-column .gr-grid > .gr-column:not(:first-child) > :first-child {
    flex-basis: 100%;
  }
  footer.gr-column .gr-grid > .gr-column:not(:first-child) a {
    padding-top: 5px;
    padding-bottom: 5px;
  }
}
@media (max-width: 600px) and (prefers-color-scheme: dark) {
  footer.gr-column .gr-grid > .gr-column:first-child {
    border-bottom-color: rgba(236, 232, 223, 0.18);
  }
}
.gr-tok-keyword { color: var(--gr-code-keyword); }
.gr-tok-type { color: var(--gr-code-type); }
.gr-tok-function { color: var(--gr-code-function); }
.gr-tok-string { color: var(--gr-code-string); }
.gr-tok-number { color: var(--gr-code-number); }
.gr-tok-comment { color: var(--gr-code-comment); }
.gr-tok-meta { color: var(--gr-code-meta); }
.gr-tok-deleted { color: var(--gr-code-deleted); }
/* Role `code` is the mono face. The chip is inline code in markdown prose. */
.gr-button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font: inherit;
  font-size: 14px;
  line-height: 20px;
  padding: 6px 12px;
  border-radius: 8px;
  border: 1px solid var(--gr-strong-stroke);
  background: var(--gr-content);
  color: var(--gr-text);
  cursor: pointer;
}
.gr-button:disabled {
  cursor: default;
  color: var(--gr-disabled);
}
.gr-button-primary {
  background: var(--gr-accent);
  color: var(--gr-on-accent);
  border-color: transparent;
}
.gr-button-primary:hover { background: var(--gr-accent-hover); }
.gr-button-primary:active { background: var(--gr-accent-pressed); }
.gr-button-quiet { background: transparent; border-color: transparent; }
.gr-button-destructive {
  background: var(--gr-danger-fill);
  color: var(--gr-danger-text);
  border-color: var(--gr-danger-stroke);
}
.gr-textfield, .gr-slider, .gr-switch, .gr-checkbox, .gr-progressbar, .gr-progressring, .gr-spinner {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 4px;
}
.gr-field-label { color: var(--gr-text); }
.gr-textfield input, .gr-slider input {
  font: inherit;
  color: var(--gr-text);
  background: var(--gr-content);
}
.gr-textfield input {
  padding: 6px 8px;
  border: 1px solid var(--gr-strong-stroke);
  border-radius: 6px;
  min-width: 12em;
}
.gr-card, .gr-surface-raised {
  background: var(--gr-raised);
}
.gr-card {
  padding: 16px;
  border: 1px solid var(--gr-separator);
  border-radius: 12px;
}
.gr-card-title, .gr-callout-title {
  margin: 0 0 8px;
  font-size: 14px;
  line-height: 20px;
  font-weight: 600;
}
.gr-surface-canvas { background: var(--gr-canvas); }
.gr-surface-navigation { background: var(--gr-navigation); }
.gr-surface-content { background: var(--gr-content); }
.gr-surface-overlay { background: var(--gr-overlay); }
.gr-surface-glass { background: var(--gr-glass); }
.gr-surface-material { background: var(--gr-material); }
.gr-surface-panel { background: var(--gr-panel); }
.gr-surface-transparent { background: transparent; }
.gr-callout {
  padding: 12px 16px;
  border-radius: 10px;
  border: 1px solid var(--gr-info-stroke);
}
.gr-tone-neutral { background: var(--gr-content); color: var(--gr-text); }
.gr-tone-accent { background: var(--gr-accent); color: var(--gr-on-accent); }
.gr-tone-info { background: var(--gr-info-fill); color: var(--gr-info-text); border-color: var(--gr-info-stroke); }
.gr-tone-success { background: var(--gr-success-fill); color: var(--gr-success-text); border-color: var(--gr-success-stroke); }
.gr-tone-warning { background: var(--gr-warning-fill); color: var(--gr-warning-text); border-color: var(--gr-warning-stroke); }
.gr-tone-danger { background: var(--gr-danger-fill); color: var(--gr-danger-text); border-color: var(--gr-danger-stroke); }
.gr-badge {
  display: inline-flex;
  align-items: center;
  padding: 2px 8px;
  border-radius: 999px;
  font-size: 12px;
  line-height: 16px;
  font-weight: 600;
  background: var(--gr-content);
  color: var(--gr-text);
}
:where(hr.gr-divider) {
  border: 0;
  border-top: 1px solid var(--gr-separator);
  width: 100%;
  margin: 8px 0;
  height: 0;
}
div.gr-divider {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  color: var(--gr-text-secondary);
  font-size: 12px;
}
div.gr-divider::before, div.gr-divider::after {
  content: "";
  flex: 1 1 auto;
  border-top: 1px solid var(--gr-separator);
}
.gr-avatar {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 32px;
  height: 32px;
  border-radius: 999px;
  background: var(--gr-selection);
  color: var(--gr-text);
  font-size: 12px;
  font-weight: 600;
  position: relative;
}
.gr-avatar-status {
  position: absolute;
  width: 8px;
  height: 8px;
  border-radius: 999px;
  right: 0;
  bottom: 0;
  box-shadow: 0 0 0 2px var(--gr-bg);
}
.gr-status-online { background: var(--gr-success-stroke); }
.gr-status-away { background: var(--gr-warning-stroke); }
.gr-status-busy { background: var(--gr-danger-stroke); }
.gr-status-offline { background: var(--gr-disabled); }
.gr-progress-native { width: 160px; height: 8px; }
.gr-spinner-glyph {
  width: 16px;
  height: 16px;
  border-radius: 999px;
  border: 2px solid var(--gr-separator);
  border-top-color: var(--gr-accent);
  animation: gr-spin 0.8s linear infinite;
}
@keyframes gr-spin { to { transform: rotate(360deg); } }
@media (prefers-reduced-motion: reduce) {
  .gr-spinner-glyph { animation: none; }
  .gr-trace > .gr-node { animation: none; }
}
"#;

pub(crate) fn document(
    meta: &PageMeta,
    glyph: Option<&str>,
    body: &str,
    rules: &str,
) -> Result<String, super::HtmlError> {
    let title = resolved_title(meta, glyph);
    let lang = meta
        .lang
        .as_deref()
        .filter(|lang| !lang.trim().is_empty())
        .unwrap_or("en");
    let mut html = String::new();
    html.push_str("<!DOCTYPE html>\n");
    html.push_str("<!-- grapheme-ui static html. data-gr-key is the hydration identity. -->\n");
    html.push_str("<html lang=\"");
    html.push_str(&escape_attr(lang));
    html.push_str("\">\n  <head>\n");
    html.push_str("    <meta charset=\"utf-8\">\n");
    html.push_str("    <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    html.push_str("    <meta name=\"color-scheme\" content=\"light dark\">\n");
    if let Some(favicon) = meta
        .favicon
        .as_deref()
        .filter(|text| !text.trim().is_empty())
    {
        push_favicon(&mut html, favicon)?;
    }
    html.push_str("    <title>");
    html.push_str(&escape_text(&title));
    html.push_str("</title>\n");
    if let Some(description) = meta.description.as_deref().filter(|text| !text.is_empty()) {
        meta_name(&mut html, "description", description);
    }
    if let Some(canonical) = meta.canonical.as_deref().filter(|text| !text.is_empty()) {
        html.push_str("    <link rel=\"canonical\" href=\"");
        html.push_str(&escape_attr(canonical));
        html.push_str("\">\n");
    }
    let og_title = meta
        .og_title
        .as_deref()
        .filter(|text| !text.is_empty())
        .unwrap_or(title.as_str());
    meta_property(&mut html, "og:title", og_title);
    let og_description = meta
        .og_description
        .as_deref()
        .filter(|text| !text.is_empty())
        .or(meta.description.as_deref().filter(|text| !text.is_empty()));
    if let Some(description) = og_description {
        meta_property(&mut html, "og:description", description);
    }
    let og_url = meta
        .og_url
        .as_deref()
        .filter(|text| !text.is_empty())
        .or(meta.canonical.as_deref().filter(|text| !text.is_empty()));
    if let Some(url) = og_url {
        meta_property(&mut html, "og:url", url);
    }
    let og_type = meta
        .og_type
        .as_deref()
        .filter(|text| !text.is_empty())
        .unwrap_or("website");
    meta_property(&mut html, "og:type", og_type);
    if let Some(image) = meta.og_image.as_deref().filter(|text| !text.is_empty()) {
        meta_property(&mut html, "og:image", image);
        if let Some(width) = meta.og_image_width {
            check_image_px("og:image:width", width)?;
            meta_property(&mut html, "og:image:width", &width.to_string());
        }
        if let Some(height) = meta.og_image_height {
            check_image_px("og:image:height", height)?;
            meta_property(&mut html, "og:image:height", &height.to_string());
        }
        if let Some(alt) = meta.og_image_alt.as_deref().filter(|text| !text.is_empty()) {
            meta_property(&mut html, "og:image:alt", alt);
        }
    }
    if let Some(site) = meta.site_name.as_deref().filter(|text| !text.is_empty()) {
        meta_property(&mut html, "og:site_name", site);
    }
    push_twitter(&mut html, meta, og_title, og_description)?;
    push_theme_color(&mut html, meta)?;
    html.push_str(&head_elements(&meta.head)?);
    html.push_str("    <style>\n");
    html.push_str(&stylesheet(rules));
    html.push_str("    </style>\n  </head>\n  <body>\n");
    html.push_str("    <div id=\"gr-root\" class=\"gr-root\" data-gr-hydrate=\"pending\"");
    if let Some(glyph) = glyph.filter(|glyph| !glyph.is_empty()) {
        html.push_str(" data-gr-glyph=\"");
        html.push_str(&escape_attr(glyph));
        html.push('"');
    }
    html.push('>');
    html.push_str(body);
    html.push_str("\n    </div>\n  </body>\n</html>\n");
    Ok(html)
}

/// `<link>` elements for [`PageMeta::head`], one per line, indented for `<head>`.
fn head_elements(entries: &[String]) -> Result<String, super::HtmlError> {
    let mut out = String::new();
    for entry in entries {
        out.push_str("    ");
        out.push_str(&normalize_head_link(entry)?);
        out.push('\n');
    }
    Ok(out)
}

fn normalize_head_link(raw: &str) -> Result<String, super::HtmlError> {
    let text = raw.trim();
    let Some(rest) = strip_link_open(text) else {
        return Err(super::HtmlError::render(
            "head entry must be one <link> element",
        ));
    };
    let (attrs, close) = parse_link_attrs(rest)?;
    let close = close.trim();
    if close != ">" && close != "/>" {
        return Err(super::HtmlError::render(
            "head entry must be one <link> element",
        ));
    }
    emit_link(&attrs)
}

fn strip_link_open(text: &str) -> Option<&str> {
    if text.len() < 5 || !text[..5].eq_ignore_ascii_case("<link") {
        return None;
    }
    let rest = &text[5..];
    match rest.chars().next() {
        Some(ch) if ch.is_ascii_whitespace() || ch == '>' || ch == '/' => Some(rest),
        _ => None,
    }
}

struct LinkAttr {
    name: String,
    value: Option<String>,
}

fn parse_link_attrs(mut input: &str) -> Result<(Vec<LinkAttr>, &str), super::HtmlError> {
    let mut attrs = Vec::new();
    loop {
        input = input.trim_start();
        if input.is_empty() {
            return Err(super::HtmlError::render("head <link> is missing '>'"));
        }
        if input.starts_with('>') || input.starts_with("/>") {
            return Ok((attrs, input));
        }
        let (name, after_name) = take_attr_name(input)
            .ok_or_else(|| super::HtmlError::render("head <link> has an invalid attribute name"))?;
        let name = name.to_ascii_lowercase();
        let after_name_trimmed = after_name.trim_start();
        if let Some(rest) = after_name_trimmed.strip_prefix('=') {
            let rest = rest.trim_start();
            let Some(rest) = rest.strip_prefix('"') else {
                return Err(super::HtmlError::render(
                    "head <link> attribute values must be double-quoted",
                ));
            };
            let Some(end) = rest.find('"') else {
                return Err(super::HtmlError::render(
                    "head <link> attribute value is missing its closing quote",
                ));
            };
            let value = &rest[..end];
            if value
                .chars()
                .any(|ch| matches!(ch, '<' | '>' | '\n' | '\r' | '\u{0000}'))
            {
                return Err(super::HtmlError::render(
                    "head <link> attribute value contains a forbidden character",
                ));
            }
            attrs.push(LinkAttr {
                name,
                value: Some(value.to_string()),
            });
            input = &rest[end + 1..];
        } else {
            attrs.push(LinkAttr { name, value: None });
            input = after_name_trimmed;
        }
    }
}

fn take_attr_name(input: &str) -> Option<(&str, &str)> {
    let mut chars = input.chars();
    let first = chars.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    let mut len = first.len_utf8();
    for ch in chars {
        if ch.is_ascii_alphanumeric() || ch == '-' {
            len += ch.len_utf8();
        } else {
            break;
        }
    }
    Some((&input[..len], &input[len..]))
}

fn emit_link(attrs: &[LinkAttr]) -> Result<String, super::HtmlError> {
    const NAMES: &[&str] = &[
        "rel",
        "href",
        "crossorigin",
        "as",
        "type",
        "media",
        "referrerpolicy",
    ];
    const RELS: &[&str] = &["stylesheet", "preconnect", "preload", "dns-prefetch"];
    {
        let mut seen = Vec::new();
        for attr in attrs {
            if !NAMES.contains(&attr.name.as_str()) {
                return Err(super::HtmlError::render(format!(
                    "head <link> attribute '{}' is not allowed",
                    attr.name
                )));
            }
            if seen.contains(&attr.name.as_str()) {
                return Err(super::HtmlError::render(format!(
                    "head <link> attribute '{}' is repeated",
                    attr.name
                )));
            }
            seen.push(attr.name.as_str());
        }
    }
    let rel = attr_value(attrs, "rel").ok_or_else(|| {
        super::HtmlError::render("head <link> requires rel=\"stylesheet\", \"preconnect\", \"preload\", or \"dns-prefetch\"")
    })?;
    let rel = rel.to_ascii_lowercase();
    if !RELS.contains(&rel.as_str()) {
        return Err(super::HtmlError::render(format!(
            "head <link> rel must be stylesheet, preconnect, preload, or dns-prefetch, found {rel}"
        )));
    }
    let href = attr_value(attrs, "href")
        .ok_or_else(|| super::HtmlError::render("head <link> requires an http(s) href"))?;
    if !is_http_url(href) {
        return Err(super::HtmlError::render(
            "head <link> href must be an http(s) URL",
        ));
    }
    if let Some(cross) = attrs.iter().find(|attr| attr.name == "crossorigin")
        && let Some(value) = &cross.value
    {
        let value = value.to_ascii_lowercase();
        if !matches!(value.as_str(), "" | "anonymous" | "use-credentials") {
            return Err(super::HtmlError::render(
                "head <link> crossorigin must be anonymous or use-credentials",
            ));
        }
    }
    let mut out = String::from("<link");
    for attr in attrs {
        out.push(' ');
        if attr.name == "rel" {
            out.push_str("rel=\"");
            out.push_str(&rel);
            out.push('"');
            continue;
        }
        out.push_str(&attr.name);
        if let Some(value) = &attr.value {
            out.push_str("=\"");
            out.push_str(&escape_attr(value));
            out.push('"');
        }
    }
    out.push('>');
    Ok(out)
}

fn attr_value<'a>(attrs: &'a [LinkAttr], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|attr| attr.name == name)
        .and_then(|attr| attr.value.as_deref())
}

fn is_http_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let rest = if let Some(rest) = lower.strip_prefix("https://") {
        rest
    } else if let Some(rest) = lower.strip_prefix("http://") {
        rest
    } else {
        return false;
    };
    !rest.is_empty()
        && !url
            .chars()
            .any(|ch| ch.is_whitespace() || matches!(ch, '\\' | '"' | '\'' | '<' | '>'))
}

fn resolved_title(meta: &PageMeta, glyph: Option<&str>) -> String {
    meta.title
        .as_deref()
        .filter(|title| !title.trim().is_empty())
        .map(str::to_string)
        .or_else(|| glyph.filter(|glyph| !glyph.is_empty()).map(str::to_string))
        .unwrap_or_else(|| "Grapheme".to_string())
}

fn push_favicon(html: &mut String, href: &str) -> Result<(), super::HtmlError> {
    let href = href.trim();
    if !is_favicon_href(href) {
        return Err(super::HtmlError::render(
            "favicon must be an http(s) URL or a relative path",
        ));
    }
    html.push_str("    <link rel=\"icon\" href=\"");
    html.push_str(&escape_attr(href));
    html.push_str("\">\n");
    Ok(())
}

fn is_favicon_href(url: &str) -> bool {
    if url.is_empty()
        || url.chars().any(|ch| {
            ch.is_whitespace() || ch.is_control() || matches!(ch, '"' | '\'' | '<' | '>' | '\\')
        })
    {
        return false;
    }
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("javascript:")
        || lower.starts_with("data:")
        || lower.starts_with("file:")
        || lower.starts_with("vbscript:")
    {
        return false;
    }
    if is_http_url(url) {
        return true;
    }
    if url.contains(':') || url.starts_with("//") || url.split('/').any(|part| part == "..") {
        return false;
    }
    true
}

fn check_image_px(name: &str, value: u32) -> Result<(), super::HtmlError> {
    if value == 0 {
        return Err(super::HtmlError::render(format!(
            "{name} must be a positive pixel count"
        )));
    }
    Ok(())
}

fn push_twitter(
    html: &mut String,
    meta: &PageMeta,
    og_title: &str,
    og_description: Option<&str>,
) -> Result<(), super::HtmlError> {
    let Some(card) = meta.twitter_card.as_deref().filter(|text| !text.is_empty()) else {
        return Ok(());
    };
    let card = card.trim().to_ascii_lowercase();
    if !matches!(
        card.as_str(),
        "summary" | "summary_large_image" | "app" | "player"
    ) {
        return Err(super::HtmlError::render(format!(
            "twitter:card must be summary, summary_large_image, app, or player, found {card}"
        )));
    }
    meta_name(html, "twitter:card", &card);
    let title = meta
        .twitter_title
        .as_deref()
        .filter(|text| !text.is_empty())
        .unwrap_or(og_title);
    meta_name(html, "twitter:title", title);
    let description = meta
        .twitter_description
        .as_deref()
        .filter(|text| !text.is_empty())
        .or(og_description);
    if let Some(description) = description {
        meta_name(html, "twitter:description", description);
    }
    let image = meta
        .twitter_image
        .as_deref()
        .filter(|text| !text.is_empty())
        .or(meta.og_image.as_deref().filter(|text| !text.is_empty()));
    if let Some(image) = image {
        meta_name(html, "twitter:image", image);
    }
    Ok(())
}

fn push_theme_color(html: &mut String, meta: &PageMeta) -> Result<(), super::HtmlError> {
    let light = meta
        .theme_color
        .as_deref()
        .filter(|text| !text.trim().is_empty());
    let dark = meta
        .theme_color_dark
        .as_deref()
        .filter(|text| !text.trim().is_empty());
    if let Some(color) = light {
        check_theme_color(color)?;
    }
    if let Some(color) = dark {
        check_theme_color(color)?;
    }
    match (light, dark) {
        (None, None) => {}
        (Some(color), None) => meta_name(html, "theme-color", color.trim()),
        (None, Some(color)) => {
            meta_name_media(
                html,
                "theme-color",
                color.trim(),
                "(prefers-color-scheme: dark)",
            );
        }
        (Some(light), Some(dark)) => {
            meta_name_media(
                html,
                "theme-color",
                light.trim(),
                "(prefers-color-scheme: light)",
            );
            meta_name_media(
                html,
                "theme-color",
                dark.trim(),
                "(prefers-color-scheme: dark)",
            );
        }
    }
    Ok(())
}

fn check_theme_color(color: &str) -> Result<(), super::HtmlError> {
    let color = color.trim();
    let Some(rest) = color.strip_prefix('#') else {
        return Err(super::HtmlError::render(
            "theme-color must be a #rgb or #rrggbb colour",
        ));
    };
    if !matches!(rest.len(), 3 | 6) || !rest.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err(super::HtmlError::render(
            "theme-color must be a #rgb or #rrggbb colour",
        ));
    }
    Ok(())
}

fn meta_name(html: &mut String, name: &str, content: &str) {
    html.push_str("    <meta name=\"");
    html.push_str(name);
    html.push_str("\" content=\"");
    html.push_str(&escape_attr(content));
    html.push_str("\">\n");
}

fn meta_name_media(html: &mut String, name: &str, content: &str, media: &str) {
    html.push_str("    <meta name=\"");
    html.push_str(name);
    html.push_str("\" content=\"");
    html.push_str(&escape_attr(content));
    html.push_str("\" media=\"");
    html.push_str(&escape_attr(media));
    html.push_str("\">\n");
}

fn meta_property(html: &mut String, property: &str, content: &str) {
    html.push_str("    <meta property=\"");
    html.push_str(property);
    html.push_str("\" content=\"");
    html.push_str(&escape_attr(content));
    html.push_str("\">\n");
}

pub(crate) fn stylesheet(rules: &str) -> String {
    let mut css = theme_css();
    css.push_str(STRUCTURAL);
    css.push('\n');
    css.push_str(rules);
    css
}

fn theme_css() -> String {
    let light = UiTheme {
        appearance: Appearance::Light,
        ..UiTheme::default()
    };
    let dark = UiTheme {
        appearance: Appearance::Dark,
        ..UiTheme::default()
    };
    let fonts = UiTheme::default();
    let mut css = String::from(
        ":root {\n  color-scheme: light dark;\n  --gr-ext-icon: url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 12 12' fill='none' stroke='%23000' stroke-width='1.6' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M3 9 9 3M4.5 3H9v4.5'/%3E%3C/svg%3E\");\n",
    );
    for var in THEME_VARS {
        css.push_str("  --gr-");
        css.push_str(var.name);
        css.push_str(": ");
        css.push_str(&css_color(light.color(var.token)));
        css.push_str(";\n");
    }
    css.push_str("  --gr-font-ui: ");
    css.push_str(&font_stack(&fonts.ui_family, false));
    css.push_str(";\n  --gr-font-reading: ");
    css.push_str(&font_stack(&fonts.reading_family, false));
    css.push_str(";\n  --gr-font-code: ");
    css.push_str(&font_stack(&fonts.code_family, true));
    css.push_str(";\n");
    push_code_palette(&mut css, "  ");
    css.push_str("}\n@media (prefers-color-scheme: dark) {\n  :root {\n");
    for var in THEME_VARS {
        css.push_str("    --gr-");
        css.push_str(var.name);
        css.push_str(": ");
        css.push_str(&css_color(dark.color(var.token)));
        css.push_str(";\n");
    }
    css.push_str("  }\n}\n");
    css.push_str(&typography_css(&fonts));
    css
}

fn font_stack(family: &str, code: bool) -> String {
    // IBM Plex is the document face grapheme-lang.org loads. A page that does
    // not fetch it skips the missing family and paints the next one (Inter,
    // or the mono fallback). Text that never sets `font` then matches the
    // loaded face instead of staying on Inter.
    if code || family.eq_ignore_ascii_case("monospace") {
        return "\"IBM Plex Mono\", ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
            .to_string();
    }
    let family = if family
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == ' ')
        && !family.is_empty()
    {
        family
    } else {
        "Inter"
    };
    format!("\"IBM Plex Sans\", {family}, system-ui, sans-serif")
}

fn typography_css(theme: &UiTheme) -> String {
    let rows = [
        (
            Typography::Reading,
            "gr-text-reading",
            "var(--gr-text)",
            true,
        ),
        (Typography::Title, "gr-text-title", "var(--gr-text)", true),
        (
            Typography::Heading,
            "gr-text-heading",
            "var(--gr-text)",
            true,
        ),
        (Typography::Label, "gr-text-label", "var(--gr-text)", false),
        (
            Typography::Emphasis,
            "gr-text-emphasis",
            "var(--gr-text)",
            false,
        ),
        (
            Typography::Secondary,
            "gr-text-secondary",
            "var(--gr-text-secondary)",
            false,
        ),
        (
            Typography::Caption,
            "gr-text-caption",
            "var(--gr-text-secondary)",
            false,
        ),
        (
            Typography::Overline,
            "gr-text-overline",
            "var(--gr-text-secondary)",
            false,
        ),
        (Typography::Code, "gr-text-code", "var(--gr-text)", false),
    ];
    let mut css = String::new();
    for (role, class, color, reading) in rows {
        let style = theme.typography(role);
        let line = style
            .line_height
            .map(|ratio| style.size * ratio)
            .unwrap_or(style.size);
        let family = if role == Typography::Code {
            "var(--gr-font-code)"
        } else if reading {
            "var(--gr-font-reading)"
        } else {
            "var(--gr-font-ui)"
        };
        css.push('.');
        css.push_str(class);
        css.push_str(" {\n  margin: 0;\n  font-family: ");
        css.push_str(family);
        css.push_str(";\n  font-size: ");
        css.push_str(&px_f32(style.size));
        css.push_str(";\n  line-height: ");
        css.push_str(&px_f32(line));
        css.push_str(";\n  font-weight: ");
        css.push_str(&style.weight.to_string());
        css.push_str(";\n  color: ");
        css.push_str(color);
        css.push_str(";\n");
        if style.letter_spacing.abs() > 0.01 {
            css.push_str("  letter-spacing: ");
            css.push_str(&px_f32(style.letter_spacing));
            css.push_str(";\n");
        }
        css.push_str("}\n");
    }
    css
}

/// Code token colours from rndr's palette. They are tuned for the dark
/// `code_bg` that [`MarkdownTheme::default`] uses, so the code surface stays
/// that fill in both color schemes.
fn push_code_palette(css: &mut String, indent: &str) {
    let theme = MarkdownTheme::default();
    let palette = theme.code_palette();
    let vars = [
        ("code-block", theme.code_bg),
        ("code-text", theme.code),
        ("code-keyword", palette.keyword),
        ("code-type", palette.type_name),
        ("code-function", palette.function),
        ("code-string", palette.string),
        ("code-number", palette.number),
        ("code-comment", palette.comment),
        ("code-meta", palette.meta),
        ("code-deleted", palette.deleted),
    ];
    for (name, color) in vars {
        css.push_str(indent);
        css.push_str("--gr-");
        css.push_str(name);
        css.push_str(": ");
        css.push_str(&css_color(color));
        css.push_str(";\n");
    }
}

fn px_f32(value: f32) -> String {
    format!("{}px", format_num(f64::from(value)))
}

fn css_color(color: Color) -> String {
    let red = channel(color.r);
    let green = channel(color.g);
    let blue = channel(color.b);
    if (color.a - 1.0).abs() < 0.001 {
        format!("#{red:02x}{green:02x}{blue:02x}")
    } else {
        let alpha = (f64::from(color.a) * 1000.0).round() / 1000.0;
        format!("rgba({red}, {green}, {blue}, {alpha})")
    }
}

fn channel(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_font_links_are_normalized() {
        let sheet = normalize_head_link(
            r#"<link href="https://fonts.googleapis.com/css2?family=IBM+Plex+Mono:wght@400;500&family=IBM+Plex+Sans:wght@400;500;600&display=swap" rel="stylesheet">"#,
        )
        .unwrap();
        assert!(sheet.starts_with("<link href=\"https://fonts.googleapis.com/css2?family=IBM+Plex+Mono:wght@400;500&amp;family=IBM+Plex+Sans:wght@400;500;600&amp;display=swap\" rel=\"stylesheet\">"), "{sheet}");
        let preconnect = normalize_head_link(
            r#"<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>"#,
        )
        .unwrap();
        assert_eq!(
            preconnect,
            "<link rel=\"preconnect\" href=\"https://fonts.gstatic.com\" crossorigin>"
        );
    }

    #[test]
    fn a_script_is_not_a_head_link() {
        let err =
            normalize_head_link(r#"<script src="https://example.com/a.js"></script>"#).unwrap_err();
        assert!(err.to_string().contains("<link>"), "{err}");
    }

    #[test]
    fn a_javascript_href_is_rejected() {
        let err = normalize_head_link(r#"<link rel="stylesheet" href="javascript:alert(1)">"#)
            .unwrap_err();
        assert!(err.to_string().contains("http(s)"), "{err}");
    }

    #[test]
    fn social_tags_favicon_theme_color_and_the_plex_stack() {
        let meta = PageMeta {
            title: Some("Grapheme".into()),
            description: Some("A language".into()),
            og_image: Some("https://grapheme-lang.org/og.png".into()),
            og_image_width: Some(1200),
            og_image_height: Some(630),
            og_image_alt: Some("Grapheme card".into()),
            twitter_card: Some("summary_large_image".into()),
            theme_color: Some("#1f3528".into()),
            theme_color_dark: Some("#141a16".into()),
            favicon: Some("favicon.svg".into()),
            ..PageMeta::default()
        };
        let html = document(&meta, None, "", "").unwrap();
        assert!(html.contains("<link rel=\"icon\" href=\"favicon.svg\">"));
        assert!(html.contains("property=\"og:image:width\" content=\"1200\""));
        assert!(html.contains("property=\"og:image:height\" content=\"630\""));
        assert!(html.contains("property=\"og:image:alt\" content=\"Grapheme card\""));
        assert!(html.contains("name=\"twitter:card\" content=\"summary_large_image\""));
        assert!(html.contains("name=\"twitter:title\" content=\"Grapheme\""));
        assert!(html.contains("name=\"twitter:description\" content=\"A language\""));
        assert!(
            html.contains("name=\"twitter:image\" content=\"https://grapheme-lang.org/og.png\"")
        );
        assert!(html.contains(
            "name=\"theme-color\" content=\"#1f3528\" media=\"(prefers-color-scheme: light)\""
        ));
        assert!(html.contains(
            "name=\"theme-color\" content=\"#141a16\" media=\"(prefers-color-scheme: dark)\""
        ));
        let css = stylesheet("");
        assert!(
            css.contains("\"IBM Plex Sans\", Inter, system-ui, sans-serif"),
            "{css}"
        );
        assert!(css.contains(
            "\"IBM Plex Mono\", ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
        ));
    }

    #[test]
    fn favicon_theme_color_and_twitter_card_reject_unsafe_values() {
        let mut meta = PageMeta {
            favicon: Some("javascript:alert(1)".into()),
            ..PageMeta::default()
        };
        assert!(document(&meta, None, "", "").is_err());
        meta.favicon = None;
        meta.theme_color = Some("blue".into());
        assert!(document(&meta, None, "", "").is_err());
        meta.theme_color = None;
        meta.twitter_card = Some("feed".into());
        assert!(document(&meta, None, "", "").is_err());
        meta.twitter_card = None;
        meta.og_image = Some("https://grapheme-lang.org/og.png".into());
        meta.og_image_width = Some(0);
        assert!(document(&meta, None, "", "").is_err());
    }
}
