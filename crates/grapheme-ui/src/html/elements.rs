//! One function per catalog element.
//!
//! Add a row to [`STANDARD`] when a catalog element needs HTML. A name with
//! no row renders as a `div` with `data-gr-unmapped="true"` and its children
//! still walk. A host can replace a row with [`super::HtmlCatalog::register`].
//!
//! `Scroll`, `Link`, `Markdown`, `CodeBlock`, and `Image` are mapped here.
//! `Markdown` writes tags it escaped itself through
//! [`super::ElementCx::write_unescaped`].

use super::format::{escape_attr, escape_text, format_num, px};
use super::paint::{highlight_html, highlight_json_html, highlight_lines, open_code};
use super::{ElementCx, HtmlError};
use crate::media::{self, ImageLoc};

pub(crate) const STANDARD: &[(&str, super::ElementEmit)] = &[
    ("Column", emit_column),
    ("Row", emit_row),
    ("Stack", emit_stack),
    ("Spacer", emit_spacer),
    ("Text", emit_text),
    ("Button", emit_button),
    ("TextField", emit_text_field),
    ("Divider", emit_divider),
    ("Card", emit_card),
    ("Surface", emit_surface),
    ("Callout", emit_callout),
    ("Badge", emit_badge),
    ("Switch", emit_switch),
    ("Checkbox", emit_checkbox),
    ("Slider", emit_slider),
    ("ProgressBar", emit_progress_bar),
    ("ProgressRing", emit_progress_ring),
    ("Spinner", emit_spinner),
    ("Avatar", emit_avatar),
    ("Glow", emit_glow),
    ("Scroll", emit_scroll),
    ("Link", emit_link),
    ("Grid", emit_grid),
    ("Markdown", emit_markdown),
    ("CodeBlock", emit_code_block),
    ("CodeEditor", emit_code_editor),
    ("Image", emit_image),
];

pub(crate) fn emit_unmapped(cx: &mut ElementCx) -> Result<(), HtmlError> {
    let element = cx.element().to_string();
    cx.data("unmapped", "true");
    cx.class("gr-unmapped");
    cx.warn(format!(
        "no HTML mapping for '{element}'; emitting a div. Register an emitter or add one in html::elements"
    ));
    cx.open("div")?;
    cx.children()?;
    cx.close()
}

fn emit_column(cx: &mut ElementCx) -> Result<(), HtmlError> {
    emit_flex_group(cx)
}

fn emit_row(cx: &mut ElementCx) -> Result<(), HtmlError> {
    emit_flex_group(cx)
}

fn emit_stack(cx: &mut ElementCx) -> Result<(), HtmlError> {
    open_group(cx)
}

fn emit_flex_group(cx: &mut ElementCx) -> Result<(), HtmlError> {
    open_group(cx)
}

/// A layout box. The node's own key, when it is `header`, `nav`, `main`,
/// `footer`, or `section`, is the HTML element. Those names are already how
/// a view names its nodes. Anything else stays a `div` with `role="group"`.
fn open_group(cx: &mut ElementCx) -> Result<(), HtmlError> {
    if let Some(label) = owned_prop(cx, "label")
        && !label.trim().is_empty()
    {
        cx.attr("aria-label", &label);
    }
    let tag = landmark_tag(cx.key()).unwrap_or("div");
    if tag == "div" {
        cx.attr("role", "group");
    }
    if key_name(cx.key()) == "trace" {
        cx.class("gr-trace");
    }
    cx.open(tag)?;
    cx.children()?;
    cx.close()
}

fn key_name(key: &str) -> &str {
    key.rsplit('/').next().unwrap_or(key)
}

fn landmark_tag(key: &str) -> Option<&'static str> {
    let name = key_name(key);
    match name {
        "header" => Some("header"),
        "nav" => Some("nav"),
        "main" => Some("main"),
        "footer" => Some("footer"),
        "section" => Some("section"),
        // A view call replaces the callee root's key, so two sections under
        // one parent cannot both be named `section`. `section_hero` is still
        // a section.
        _ if name.starts_with("section_") && name.len() > "section_".len() => Some("section"),
        _ => None,
    }
}

fn emit_spacer(cx: &mut ElementCx) -> Result<(), HtmlError> {
    cx.attr("aria-hidden", "true");
    cx.open("div")?;
    cx.close()
}

fn emit_text(cx: &mut ElementCx) -> Result<(), HtmlError> {
    let authored = owned_prop(cx, "role").unwrap_or_else(|| "reading".to_string());
    let role = authored.trim().to_ascii_lowercase();
    let (tag, class, known) = text_tag(&role);
    if !known {
        cx.warn(format!("unknown typography role '{role}'; using reading"));
    }
    cx.class(class);
    let text_role = if known { role } else { "reading".to_string() };
    cx.data("text-role", &text_role);
    if !cx.has_prop("content") {
        cx.warn("content is missing; showing empty text");
    }
    let content = cx.prop_text("content").unwrap_or_default();
    cx.open(tag)?;
    if text_role == "code"
        && let Some(html) = highlight_json_html(&content)
    {
        cx.write_inline(&html)?;
    } else {
        cx.text(&content)?;
    }
    cx.close()
}

fn text_tag(role: &str) -> (&'static str, &'static str, bool) {
    match role {
        "title" => ("h1", "gr-text-title", true),
        "heading" => ("h2", "gr-text-heading", true),
        "reading" => ("p", "gr-text-reading", true),
        "label" => ("span", "gr-text-label", true),
        "emphasis" => ("strong", "gr-text-emphasis", true),
        "secondary" => ("span", "gr-text-secondary", true),
        "caption" => ("span", "gr-text-caption", true),
        "overline" => ("span", "gr-text-overline", true),
        "code" => ("code", "gr-text-code", true),
        _ => ("p", "gr-text-reading", false),
    }
}

fn emit_button(cx: &mut ElementCx) -> Result<(), HtmlError> {
    let label = require_text(cx, "label")?;
    let variant = choice(
        cx,
        "variant",
        &["primary", "secondary", "quiet", "destructive"],
        "secondary",
    );
    cx.class(format!("gr-button-{variant}"));
    cx.data("variant", &variant);
    cx.attr("type", "button");
    if !enabled(cx) {
        cx.flag("disabled");
        cx.data("disabled", "true");
    }
    cx.open("button")?;
    cx.text(&label)?;
    cx.close()
}

fn emit_text_field(cx: &mut ElementCx) -> Result<(), HtmlError> {
    let label = owned_prop(cx, "label").unwrap_or_default();
    let value = cx.prop_text("value").unwrap_or_default();
    let placeholder = owned_prop(cx, "placeholder").unwrap_or_default();
    let visible = !label.trim().is_empty();
    cx.open("label")?;
    if visible {
        cx.child("span", &[("class", "gr-field-label")], Some(&label))?;
    }
    let mut attrs = vec![
        ("type", "text"),
        ("data-gr-control", "input"),
        ("value", value.as_str()),
    ];
    if !visible {
        attrs.push(("aria-label", "Text field"));
    }
    if !placeholder.is_empty() {
        attrs.push(("placeholder", placeholder.as_str()));
    }
    cx.void_child("input", &attrs)?;
    cx.close()
}

fn emit_divider(cx: &mut ElementCx) -> Result<(), HtmlError> {
    let label = owned_prop(cx, "label").unwrap_or_default();
    if label.trim().is_empty() {
        return cx.void("hr");
    }
    cx.attr("role", "separator");
    cx.open("div")?;
    cx.child("span", &[("class", "gr-divider-label")], Some(&label))?;
    cx.close()
}

fn emit_card(cx: &mut ElementCx) -> Result<(), HtmlError> {
    apply_surface(cx, "raised")?;
    apply_elevation(cx)?;
    let title = owned_prop(cx, "title").unwrap_or_default();
    if !title.trim().is_empty() {
        cx.attr("aria-label", &title);
    }
    cx.open("section")?;
    if !title.trim().is_empty() {
        cx.child("h2", &[("class", "gr-card-title")], Some(&title))?;
    }
    cx.children()?;
    cx.close()
}

fn emit_surface(cx: &mut ElementCx) -> Result<(), HtmlError> {
    apply_surface(cx, "canvas")?;
    apply_elevation(cx)?;
    cx.attr("role", "group");
    cx.open("div")?;
    cx.children()?;
    cx.close()
}

fn emit_callout(cx: &mut ElementCx) -> Result<(), HtmlError> {
    let tone = choice(
        cx,
        "tone",
        &["info", "success", "warning", "danger"],
        "info",
    );
    cx.class(format!("gr-tone-{tone}"));
    cx.data("tone", &tone);
    let title = owned_prop(cx, "title").unwrap_or_default();
    cx.attr("role", "status");
    if !title.trim().is_empty() {
        cx.attr("aria-label", &title);
    }
    cx.open("aside")?;
    if !title.trim().is_empty() {
        cx.child("p", &[("class", "gr-callout-title")], Some(&title))?;
    }
    cx.children()?;
    cx.close()
}

fn emit_badge(cx: &mut ElementCx) -> Result<(), HtmlError> {
    let label = require_text(cx, "label")?;
    let tone = choice(
        cx,
        "tone",
        &["neutral", "accent", "info", "success", "warning", "danger"],
        "neutral",
    );
    cx.class(format!("gr-tone-{tone}"));
    cx.data("tone", &tone);
    cx.attr("role", "status");
    cx.open("span")?;
    cx.text(&label)?;
    cx.close()
}

fn emit_switch(cx: &mut ElementCx) -> Result<(), HtmlError> {
    let label = require_text(cx, "label")?;
    let value = controlled_bool(cx, "value");
    cx.open("label")?;
    let mut attrs = vec![
        ("type", "checkbox"),
        ("role", "switch"),
        ("data-gr-control", "input"),
    ];
    if value {
        attrs.push(("checked", "checked"));
    }
    if !enabled(cx) {
        cx.data("disabled", "true");
        attrs.push(("disabled", "disabled"));
    }
    cx.void_child("input", &attrs)?;
    cx.child("span", &[("class", "gr-field-label")], Some(&label))?;
    cx.close()
}

fn emit_checkbox(cx: &mut ElementCx) -> Result<(), HtmlError> {
    let label = require_text(cx, "label")?;
    let value = controlled_bool(cx, "value");
    cx.open("label")?;
    let mut attrs = vec![("type", "checkbox"), ("data-gr-control", "input")];
    if value {
        attrs.push(("checked", "checked"));
    }
    if !enabled(cx) {
        cx.data("disabled", "true");
        attrs.push(("disabled", "disabled"));
    }
    cx.void_child("input", &attrs)?;
    cx.child("span", &[("class", "gr-field-label")], Some(&label))?;
    cx.close()
}

fn emit_slider(cx: &mut ElementCx) -> Result<(), HtmlError> {
    let label = require_text(cx, "label")?;
    let authored = cx.has_prop("min") || cx.has_prop("max") || cx.has_prop("step");
    let mut min = cx.prop_f64("min").unwrap_or(0.0);
    let mut max = cx.prop_f64("max").unwrap_or(100.0);
    let mut step = cx.prop_f64("step").unwrap_or(1.0);
    if authored && !(min < max && step.is_finite() && step > 0.0) {
        cx.warn("range needs min < max and step > 0; using 0 to 100 step 1");
        min = 0.0;
        max = 100.0;
        step = 1.0;
    }
    let value = match cx.prop_f64("value") {
        Some(value) => value,
        None => {
            cx.warn(format!(
                "value is missing; showing {} until the host passes it",
                format_num(min)
            ));
            min
        }
    };
    let min_text = format_num(min);
    let max_text = format_num(max);
    let step_text = format_num(step);
    let value_text = format_num(value);
    cx.open("label")?;
    cx.child("span", &[("class", "gr-field-label")], Some(&label))?;
    let mut attrs = vec![
        ("type", "range"),
        ("data-gr-control", "input"),
        ("min", min_text.as_str()),
        ("max", max_text.as_str()),
        ("step", step_text.as_str()),
        ("value", value_text.as_str()),
    ];
    if !enabled(cx) {
        cx.data("disabled", "true");
        attrs.push(("disabled", "disabled"));
    }
    cx.void_child("input", &attrs)?;
    cx.close()
}

fn emit_progress_bar(cx: &mut ElementCx) -> Result<(), HtmlError> {
    let label = require_text(cx, "label")?;
    let value = progress_value(cx);
    cx.attr("role", "progressbar");
    progress_aria(cx, value);
    cx.open("div")?;
    cx.child("span", &[("class", "gr-field-label")], Some(&label))?;
    match value {
        Some(value) => {
            let text = format_num(value);
            cx.child(
                "progress",
                &[
                    ("class", "gr-progress-native"),
                    ("data-gr-control", "progress"),
                    ("max", "1"),
                    ("value", text.as_str()),
                ],
                None,
            )?;
        }
        None => {
            cx.child(
                "progress",
                &[
                    ("class", "gr-progress-native"),
                    ("data-gr-control", "progress"),
                    ("max", "1"),
                ],
                None,
            )?;
        }
    }
    cx.close()
}

fn emit_progress_ring(cx: &mut ElementCx) -> Result<(), HtmlError> {
    let label = require_text(cx, "label")?;
    let value = progress_value(cx);
    let size = positive_size(cx, "size", 24.0);
    cx.attr("role", "progressbar");
    progress_aria(cx, value);
    cx.open("div")?;
    cx.child("span", &[("class", "gr-field-label")], Some(&label))?;
    cx.write_unescaped(&ring_svg(value, size))?;
    cx.close()
}

fn emit_spinner(cx: &mut ElementCx) -> Result<(), HtmlError> {
    let label = require_text(cx, "label")?;
    let size = positive_size(cx, "size", 16.0);
    let glyph = format!("width:{};height:{}", px(size), px(size));
    cx.attr("role", "progressbar");
    cx.attr("aria-busy", "true");
    cx.open("div")?;
    cx.child(
        "span",
        &[
            ("class", "gr-spinner-glyph"),
            ("aria-hidden", "true"),
            ("style", glyph.as_str()),
        ],
        None,
    )?;
    cx.child("span", &[("class", "gr-field-label")], Some(&label))?;
    cx.close()
}

fn emit_avatar(cx: &mut ElementCx) -> Result<(), HtmlError> {
    let name = require_text(cx, "name")?;
    let size = positive_size(cx, "size", 32.0);
    if (size - 32.0).abs() > f64::EPSILON {
        let text = px(size);
        cx.declare("width", &text)?;
        cx.declare("height", &text)?;
        cx.declare("font-size", &px((size * 0.36).max(11.0)))?;
    }
    let status = avatar_status(cx);
    cx.attr("role", "img");
    cx.attr("aria-label", &name);
    cx.open("span")?;
    let letters = initials(&name);
    cx.child("span", &[("aria-hidden", "true")], Some(&letters))?;
    if let Some(status) = status {
        let class = format!("gr-avatar-status gr-status-{status}");
        cx.child(
            "span",
            &[
                ("class", class.as_str()),
                ("data-gr-status", status),
                ("aria-hidden", "true"),
            ],
            None,
        )?;
    }
    cx.close()
}

fn emit_scroll(cx: &mut ElementCx) -> Result<(), HtmlError> {
    open_group(cx)
}

fn emit_link(cx: &mut ElementCx) -> Result<(), HtmlError> {
    let label = cx.prop_text("label").unwrap_or_default();
    let href = owned_prop(cx, "href").unwrap_or_default();
    match media::html_link_href(&href) {
        Ok(href) => {
            cx.attr("href", &href.url);
            if href.external {
                cx.attr("rel", "noopener");
                if crate::media::is_offsite(&href.url, cx.site_host()) {
                    cx.class("gr-ext");
                }
            }
        }
        Err(message) => cx.warn(message),
    }
    let rich = cx.child_count() > 0;
    if rich {
        cx.class("gr-link-rich");
        if !label.is_empty() {
            cx.attr("aria-label", &label);
        }
    }
    cx.open("a")?;
    if rich {
        cx.children()?;
    } else if !label.is_empty() {
        cx.text(&label)?;
    }
    cx.close()
}

fn emit_grid(cx: &mut ElementCx) -> Result<(), HtmlError> {
    let template = match cx.grid_columns() {
        Ok(weights) => template_columns(&weights),
        Err(message) => {
            cx.warn(message);
            "1fr".to_string()
        }
    };
    cx.declare("grid-template-columns", &template)?;
    open_group(cx)
}

fn template_columns(weights: &[f64]) -> String {
    weights
        .iter()
        .map(|weight| format!("{}fr", format_num(*weight)))
        .collect::<Vec<_>>()
        .join(" ")
}

fn emit_markdown(cx: &mut ElementCx) -> Result<(), HtmlError> {
    let source = cx.prop_text("content").unwrap_or_default();
    cx.open("div")?;
    let html = super::markdown::render(&source);
    if !html.is_empty() {
        cx.write_unescaped(&html)?;
    }
    cx.close()
}

fn emit_code_block(cx: &mut ElementCx) -> Result<(), HtmlError> {
    let code = cx.prop_text("code").unwrap_or_default();
    let title = owned_prop(cx, "title").unwrap_or_default();
    let language = owned_prop(cx, "language").unwrap_or_default();
    let language = language.trim();
    if !language.is_empty() {
        cx.data("language", language);
    }
    cx.open("figure")?;
    if !title.trim().is_empty() {
        cx.child(
            "figcaption",
            &[("class", "gr-code-title")],
            Some(title.trim()),
        )?;
    }
    let mut block = String::from("\n<pre>");
    block.push_str(&open_code(language));
    block.push_str(&highlight_lines(&code, language));
    block.push_str("</code></pre>");
    cx.write_unescaped(&block)?;
    cx.close()
}

fn emit_code_editor(cx: &mut ElementCx) -> Result<(), HtmlError> {
    let value = cx.prop_text("value").unwrap_or_default();
    let language = owned_prop(cx, "language").unwrap_or_default();
    let language = language.trim();
    let placeholder = owned_prop(cx, "placeholder").unwrap_or_default();
    let label = owned_prop(cx, "label").unwrap_or_default();
    if !language.is_empty() {
        cx.data("language", language);
    }
    let hl_key = format!("{}#hl", cx.key());
    cx.open("div")?;

    let mut hl = String::from("\n<pre class=\"gr-editor-hl\" aria-hidden=\"true\" data-gr-key=\"");
    hl.push_str(&escape_attr(&hl_key));
    hl.push_str("\">");
    hl.push_str(&open_code(language));
    let colored = highlight_html(&value, language);
    hl.push_str(&colored);
    if value.is_empty() || value.ends_with('\n') {
        hl.push(' ');
    }
    hl.push_str("</code></pre>");
    cx.write_unescaped(&hl)?;

    let mut ta = String::from(
        "\n<textarea class=\"gr-editor-input\" data-gr-control=\"input\" spellcheck=\"false\" autocomplete=\"off\" autocapitalize=\"off\"",
    );
    let aria = if !label.trim().is_empty() {
        label.trim()
    } else if !placeholder.trim().is_empty() {
        placeholder.trim()
    } else {
        "Code editor"
    };
    ta.push_str(" aria-label=\"");
    ta.push_str(&escape_attr(aria));
    ta.push('"');
    if !placeholder.is_empty() {
        ta.push_str(" placeholder=\"");
        ta.push_str(&escape_attr(&placeholder));
        ta.push('"');
    }
    ta.push('>');
    ta.push_str(&escape_text(&value));
    ta.push_str("</textarea>");
    cx.write_unescaped(&ta)?;

    cx.close()
}

fn emit_image(cx: &mut ElementCx) -> Result<(), HtmlError> {
    let src = owned_prop(cx, "src").unwrap_or_default();
    let alt = owned_prop(cx, "alt").unwrap_or_default();
    match media::locate_image(&src) {
        ImageLoc::Empty => cx.warn("empty image source"),
        ImageLoc::Remote(url) => {
            cx.attr("src", &url);
        }
        ImageLoc::Path(path) => {
            cx.attr("src", path);
            if let Some((width, height)) = super::image_size::dimensions(path) {
                cx.attr("width", &width.to_string());
                cx.attr("height", &height.to_string());
            }
        }
        ImageLoc::Rejected(message) => cx.warn(message),
    }
    cx.attr("alt", &alt);
    cx.attr("loading", "lazy");
    cx.void("img")
}

fn emit_glow(cx: &mut ElementCx) -> Result<(), HtmlError> {
    let color = owned_prop(cx, "color").unwrap_or_default();
    let mut radius = cx.prop_f64("radius").unwrap_or(24.0);
    let mut intensity = cx.prop_f64("intensity").unwrap_or(0.65);
    if !radius.is_finite() || !(1.0..=96.0).contains(&radius) {
        let clamped = radius.clamp(1.0, 96.0);
        if cx.has_prop("radius") {
            cx.warn(format!("{radius} is outside 1..=96; using {clamped}"));
        }
        radius = if cx.has_prop("radius") { clamped } else { 24.0 };
    }
    if !intensity.is_finite() || !(0.0..=1.0).contains(&intensity) {
        let clamped = intensity.clamp(0.0, 1.0);
        if cx.has_prop("intensity") {
            cx.warn(format!("{intensity} is outside 0..=1; using {clamped}"));
        }
        intensity = if cx.has_prop("intensity") {
            clamped
        } else {
            0.65
        };
    }
    let shadow = glow_shadow(&color, radius, intensity);
    if !color.trim().is_empty() && parse_hex(color.trim()).is_none() {
        cx.warn(format!(
            "could not read '{color}' as #RRGGBB; using the accent color"
        ));
    }
    cx.declare("box-shadow", &shadow)?;
    cx.attr("role", "group");
    cx.open("div")?;
    cx.children()?;
    cx.close()
}

fn glow_shadow(color: &str, radius: f64, intensity: f64) -> String {
    let alpha = format_num(intensity.clamp(0.0, 1.0));
    let radius = format_num(radius);
    match parse_hex(color) {
        Some((red, green, blue)) => {
            format!("0 0 {radius}px rgba({red}, {green}, {blue}, {alpha})")
        }
        None => format!(
            "0 0 {radius}px color-mix(in srgb, var(--gr-accent) {percent}%, transparent)",
            percent = format_num(intensity.clamp(0.0, 1.0) * 100.0)
        ),
    }
}

fn parse_hex(text: &str) -> Option<(u8, u8, u8)> {
    let rest = text.trim().strip_prefix('#')?;
    let (red, green, blue) = match rest.len() {
        3 | 4 => {
            let chars: Vec<char> = rest.chars().collect();
            (
                hex_byte(&[chars[0], chars[0]])?,
                hex_byte(&[chars[1], chars[1]])?,
                hex_byte(&[chars[2], chars[2]])?,
            )
        }
        6 | 8 => {
            let bytes = rest.as_bytes();
            (
                hex_byte(&[bytes[0] as char, bytes[1] as char])?,
                hex_byte(&[bytes[2] as char, bytes[3] as char])?,
                hex_byte(&[bytes[4] as char, bytes[5] as char])?,
            )
        }
        _ => return None,
    };
    Some((red, green, blue))
}

fn hex_byte(chars: &[char]) -> Option<u8> {
    let text: String = chars.iter().collect();
    u8::from_str_radix(&text, 16).ok()
}

fn ring_svg(value: Option<f64>, size: f64) -> String {
    let size_text = format_num(size);
    let mut svg = format!(
        "<svg width=\"{size_text}\" height=\"{size_text}\" viewBox=\"0 0 36 36\" aria-hidden=\"true\" data-gr-control=\"ring\">"
    );
    svg.push_str(
        "<circle cx=\"18\" cy=\"18\" r=\"15\" fill=\"none\" stroke=\"var(--gr-separator)\" stroke-width=\"3\"/>",
    );
    if let Some(value) = value {
        let circ = 2.0 * std::f64::consts::PI * 15.0;
        let dash = format_num(value.clamp(0.0, 1.0) * circ);
        let rest = format_num(circ);
        svg.push_str(&format!(
            "<circle cx=\"18\" cy=\"18\" r=\"15\" fill=\"none\" stroke=\"var(--gr-accent)\" stroke-width=\"3\" stroke-linecap=\"round\" stroke-dasharray=\"{dash} {rest}\" transform=\"rotate(-90 18 18)\"/>"
        ));
    }
    svg.push_str("</svg>");
    svg
}

fn apply_surface(cx: &mut ElementCx, default_name: &str) -> Result<(), HtmlError> {
    let authored = owned_prop(cx, "surface");
    let raw = authored.unwrap_or_else(|| default_name.to_string());
    let normalized = raw.trim().to_ascii_lowercase();
    let kind = match normalized.as_str() {
        "glass" | "material" | "panel" | "canvas" | "navigation" | "content" | "raised"
        | "overlay" | "transparent" => normalized,
        "clear" => "transparent".to_string(),
        "solid" => "solid".to_string(),
        other => {
            cx.warn(format!(
                "unknown surface '{other}'. Expected glass, material, panel, canvas, navigation, content, raised, overlay, transparent, or solid"
            ));
            default_name.to_string()
        }
    };
    if kind != "solid" {
        cx.class(format!("gr-surface-{kind}"));
    }
    cx.data("surface", &kind);
    Ok(())
}

fn apply_elevation(cx: &mut ElementCx) -> Result<(), HtmlError> {
    let Some(value) = cx.prop_f64("elevation") else {
        return Ok(());
    };
    if value == 0.0 {
        return Ok(());
    }
    if !value.is_finite() || value < 0.0 {
        cx.warn(format!(
            "{value} is not a positive height; clearing elevation"
        ));
        return Ok(());
    }
    let clamped = value.min(256.0);
    if value > 256.0 {
        cx.warn(format!("{value} is above 256; using {clamped}"));
    }
    cx.data("elevation", &format_num(clamped));
    let y = (clamped / 8.0).max(1.0);
    let blur = (clamped / 2.0).max(1.0);
    cx.declare(
        "box-shadow",
        &format!(
            "0 {}px {}px rgba(0, 0, 0, 0.18)",
            format_num(y),
            format_num(blur)
        ),
    )
}

fn progress_value(cx: &mut ElementCx) -> Option<f64> {
    if cx.prop_bool("busy").unwrap_or(false) {
        return None;
    }
    let value = cx.prop_f64("value").unwrap_or(0.0);
    if (0.0..=1.0).contains(&value) {
        Some(value)
    } else {
        let clamped = value.clamp(0.0, 1.0);
        cx.warn(format!("{value} is outside 0.0..=1.0; using {clamped}"));
        Some(clamped)
    }
}

fn progress_aria(cx: &mut ElementCx, value: Option<f64>) {
    cx.attr("aria-valuemin", "0");
    cx.attr("aria-valuemax", "1");
    match value {
        Some(value) => {
            cx.attr("aria-valuenow", &format_num(value));
        }
        None => {
            cx.attr("aria-busy", "true");
        }
    }
}

fn positive_size(cx: &mut ElementCx, name: &str, default: f64) -> f64 {
    match cx.prop_f64(name) {
        None => default,
        Some(size) if size.is_finite() && size > 0.0 && size <= 512.0 => size,
        Some(size) => {
            cx.warn(format!("{size} is not a size in 0..=512; using {default}"));
            default
        }
    }
}

fn avatar_status(cx: &mut ElementCx) -> Option<&'static str> {
    let status = owned_prop(cx, "status")?;
    match status.trim().to_ascii_lowercase().as_str() {
        "" | "none" => None,
        "online" => Some("online"),
        "away" => Some("away"),
        "busy" => Some("busy"),
        "offline" => Some("offline"),
        other => {
            cx.warn(format!(
                "unknown status '{other}'; omitting the presence dot"
            ));
            None
        }
    }
}

fn initials(name: &str) -> String {
    let parts: Vec<&str> = name
        .split_whitespace()
        .filter(|part| !part.is_empty())
        .collect();
    let mut out = String::new();
    if parts.len() >= 2 {
        push_first(&mut out, parts[0]);
        push_first(&mut out, parts[1]);
    } else if let Some(word) = parts.first() {
        push_first(&mut out, word);
    }
    out
}

fn push_first(out: &mut String, word: &str) {
    if let Some(ch) = word.chars().next() {
        for upper in ch.to_uppercase() {
            out.push(upper);
        }
    }
}

fn choice(cx: &mut ElementCx, prop: &str, known: &[&str], default: &str) -> String {
    let Some(value) = owned_prop(cx, prop) else {
        return default.to_string();
    };
    let normalized = value.trim().to_ascii_lowercase();
    if known.contains(&normalized.as_str()) {
        normalized
    } else {
        cx.warn(format!("unknown {prop} '{normalized}'; using {default}"));
        default.to_string()
    }
}

fn enabled(cx: &ElementCx) -> bool {
    cx.prop_bool("enabled").unwrap_or(true)
}

fn controlled_bool(cx: &mut ElementCx, name: &str) -> bool {
    if !cx.has_prop(name) {
        cx.warn(format!(
            "prop '{name}' is missing; showing false until the host passes it"
        ));
        return false;
    }
    cx.prop_bool(name).unwrap_or(false)
}

fn require_text(cx: &ElementCx, name: &str) -> Result<String, HtmlError> {
    match cx.prop_text(name) {
        Some(text) if !text.trim().is_empty() => Ok(text),
        Some(_) => Err(HtmlError::render(format!(
            "node '{}': '{}' prop '{name}' is blank",
            cx.key(),
            cx.element()
        ))),
        None => Err(HtmlError::render(format!(
            "node '{}': '{}' prop '{name}' is missing",
            cx.key(),
            cx.element()
        ))),
    }
}

fn owned_prop(cx: &ElementCx, name: &str) -> Option<String> {
    cx.prop_str(name).map(str::to_string)
}
