//! `style { }` slots to CSS declarations.
//!
//! The accepted names match the rndr projector: `fill` / `hug` / px,
//! padding, gap, align, justify, theme roles, and paint-only interaction
//! states. A state that sets no paint is an error, the same as a mount.

use grapheme_runtime::{
    Color as AuthoredColor, EvalNode, EvalTree, PropValue, StyleNumber, StylePadding, StyleSize,
    StyleSlots, StyleWeight,
};

use super::HtmlError;
use super::emit::ParentAxis;
use super::format::px;

#[derive(Clone, Debug, Default)]
pub(crate) struct NodeStyle {
    pub rest: Vec<(String, String)>,
    pub hover: Vec<(String, String)>,
    pub pressed: Vec<(String, String)>,
    pub focused: Vec<(String, String)>,
    pub disabled: Vec<(String, String)>,
    pub gap_set: bool,
}

pub(crate) fn read_style(
    tree: &EvalTree,
    node: &EvalNode,
    parent: ParentAxis,
) -> Result<NodeStyle, HtmlError> {
    let Some(value) = node.prop(tree, "style") else {
        return Ok(NodeStyle::default());
    };
    if matches!(value, PropValue::Unit) {
        return Ok(NodeStyle::default());
    }
    let Some(slots) = value.as_style() else {
        return Err(HtmlError::render("style must be an object"));
    };
    from_slots(tree, slots, parent)
}

fn from_slots(
    tree: &EvalTree,
    slots: &StyleSlots,
    parent: ParentAxis,
) -> Result<NodeStyle, HtmlError> {
    let mut style = NodeStyle::default();
    if let Some(width) = slots.width {
        apply_width(&mut style.rest, parent, width)?;
    }
    if let Some(height) = slots.height {
        apply_height(&mut style.rest, parent, height)?;
    }
    if let Some(min) = slots.min {
        apply_edges(&mut style.rest, "min", min)?;
    }
    if let Some(max) = slots.max {
        apply_edges(&mut style.rest, "max", max)?;
    }
    if let Some(padding) = slots.padding {
        upsert(&mut style.rest, "padding", padding_css(padding)?);
    }
    if let Some(gap) = slots.gap {
        upsert(&mut style.rest, "gap", px(length_of("gap", gap)?));
        style.gap_set = true;
    }
    if let Some(align) = slots.align {
        upsert(
            &mut style.rest,
            "align-items",
            align_css(tree.resolve(align))?,
        );
    }
    if let Some(justify) = slots.justify {
        upsert(
            &mut style.rest,
            "justify-content",
            justify_css(tree.resolve(justify))?,
        );
    }
    style.rest.extend(paint_decls(tree, slots)?);
    if let Some(hover) = &slots.hover {
        style.hover = state_paint("hover", tree, hover)?;
    }
    if let Some(pressed) = &slots.pressed {
        style.pressed = state_paint("pressed", tree, pressed)?;
    }
    if let Some(focused) = &slots.focused {
        style.focused = state_paint("focused", tree, focused)?;
    }
    if let Some(disabled) = &slots.disabled {
        style.disabled = state_paint("disabled", tree, disabled)?;
    }
    Ok(style)
}

fn apply_width(
    decls: &mut Vec<(String, String)>,
    parent: ParentAxis,
    size: StyleSize,
) -> Result<(), HtmlError> {
    match size {
        StyleSize::Fill => match parent {
            ParentAxis::Row => {
                upsert(decls, "flex", "1 1 auto");
                upsert(decls, "min-width", "0");
                upsert(decls, "width", "auto");
            }
            ParentAxis::Column => {
                upsert(decls, "align-self", "stretch");
                upsert(decls, "width", "100%");
            }
            ParentAxis::Stack => {
                upsert(decls, "justify-self", "stretch");
                upsert(decls, "width", "100%");
            }
            ParentAxis::Grid => {
                upsert(decls, "min-width", "0");
                upsert(decls, "width", "100%");
            }
        },
        StyleSize::Hug => {
            upsert(decls, "width", "fit-content");
            if parent == ParentAxis::Row {
                upsert(decls, "flex", "0 0 auto");
            }
        }
        StyleSize::Px(number) => {
            upsert(decls, "width", px(length_of("width", number)?));
            if parent == ParentAxis::Row {
                upsert(decls, "flex", "0 0 auto");
            }
        }
    }
    Ok(())
}

fn apply_height(
    decls: &mut Vec<(String, String)>,
    parent: ParentAxis,
    size: StyleSize,
) -> Result<(), HtmlError> {
    match size {
        StyleSize::Fill => match parent {
            ParentAxis::Column => {
                upsert(decls, "flex", "1 1 auto");
                upsert(decls, "min-height", "0");
            }
            ParentAxis::Row => {
                upsert(decls, "align-self", "stretch");
                upsert(decls, "height", "100%");
            }
            ParentAxis::Stack => {
                upsert(decls, "align-self", "stretch");
                upsert(decls, "height", "100%");
            }
            ParentAxis::Grid => {
                upsert(decls, "min-height", "0");
                upsert(decls, "height", "100%");
            }
        },
        StyleSize::Hug => {
            upsert(decls, "height", "fit-content");
            if parent == ParentAxis::Column {
                upsert(decls, "flex", "0 0 auto");
            }
        }
        StyleSize::Px(number) => {
            upsert(decls, "height", px(length_of("height", number)?));
            if parent == ParentAxis::Column {
                upsert(decls, "flex", "0 0 auto");
            }
        }
    }
    Ok(())
}

fn apply_edges(
    decls: &mut Vec<(String, String)>,
    prop: &str,
    edges: grapheme_runtime::StyleEdges,
) -> Result<(), HtmlError> {
    if edges.width.is_none() && edges.height.is_none() {
        return Err(HtmlError::render(format!(
            "style property '{prop}' needs width, height, or both"
        )));
    }
    if let Some(width) = edges.width {
        upsert(
            decls,
            &format!("{prop}-width"),
            px(length_of("width", width)?),
        );
    }
    if let Some(height) = edges.height {
        upsert(
            decls,
            &format!("{prop}-height"),
            px(length_of("height", height)?),
        );
    }
    Ok(())
}

fn padding_css(padding: StylePadding) -> Result<String, HtmlError> {
    match padding {
        StylePadding::Uniform(number) => Ok(px(length_of("padding", number)?)),
        StylePadding::Edges {
            top,
            right,
            bottom,
            left,
        } => {
            let top = edge("top", top)?;
            let right = edge("right", right)?;
            let bottom = edge("bottom", bottom)?;
            let left = edge("left", left)?;
            if top == right && top == bottom && top == left {
                Ok(px(top))
            } else if top == bottom && right == left {
                Ok(format!("{} {}", px(top), px(right)))
            } else {
                Ok(format!(
                    "{} {} {} {}",
                    px(top),
                    px(right),
                    px(bottom),
                    px(left)
                ))
            }
        }
    }
}

fn paint_decls(tree: &EvalTree, slots: &StyleSlots) -> Result<Vec<(String, String)>, HtmlError> {
    let mut decls = Vec::new();
    if let Some(fill) = &slots.fill {
        decls.push((
            "background-color".to_string(),
            color_css("fill", tree, fill)?,
        ));
    }
    if let Some(ink) = &slots.color {
        decls.push(("color".to_string(), color_css("color", tree, ink)?));
    }
    if let Some(size) = slots.size {
        decls.push(("font-size".to_string(), px(length_of("size", size)?)));
    }
    if let Some(weight) = slots.weight {
        decls.push(("font-weight".to_string(), weight_css(tree, weight)?));
    }
    Ok(decls)
}

fn state_paint(
    name: &str,
    tree: &EvalTree,
    slots: &StyleSlots,
) -> Result<Vec<(String, String)>, HtmlError> {
    let paint = paint_decls(tree, slots)?;
    if paint.is_empty() {
        return Err(HtmlError::render(format!(
            "style state '{name}' sets no paint"
        )));
    }
    Ok(paint)
}

fn color_css(prop: &str, tree: &EvalTree, color: &AuthoredColor) -> Result<String, HtmlError> {
    match color {
        AuthoredColor::Role(role) => role_css(prop, tree.resolve(*role)),
        AuthoredColor::Rgba(rgba) => {
            let literal = tree.resolve(rgba.literal);
            if is_hex(literal) {
                Ok(literal.to_string())
            } else {
                Ok(format!(
                    "#{:02x}{:02x}{:02x}{:02x}",
                    rgba.r, rgba.g, rgba.b, rgba.a
                ))
            }
        }
    }
}

fn is_hex(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('#') else {
        return false;
    };
    matches!(rest.len(), 3 | 4 | 6 | 8) && rest.chars().all(|ch| ch.is_ascii_hexdigit())
}

fn role_css(prop: &str, role: &str) -> Result<String, HtmlError> {
    let value = match role {
        "bg" => "var(--gr-bg)",
        "text" => "var(--gr-text)",
        "text_secondary" => "var(--gr-text-secondary)",
        "accent" => "var(--gr-accent)",
        "separator" => "var(--gr-separator)",
        "selection" => "var(--gr-selection)",
        "control_off" => "var(--gr-control-off)",
        "hover" => "var(--gr-hover)",
        "press" | "pressed" => "var(--gr-pressed)",
        "disabled" => "var(--gr-disabled)",
        "transparent" => "transparent",
        _ => {
            return Err(HtmlError::render(format!(
                "style property '{prop}' has no theme role '{role}'"
            )));
        }
    };
    Ok(value.to_string())
}

fn align_css(name: &str) -> Result<&'static str, HtmlError> {
    match name {
        "start" => Ok("flex-start"),
        "center" => Ok("center"),
        "end" => Ok("flex-end"),
        "stretch" => Ok("stretch"),
        _ => Err(HtmlError::render(format!(
            "style property 'align' expects start, center, end, or stretch, found {name}"
        ))),
    }
}

fn justify_css(name: &str) -> Result<&'static str, HtmlError> {
    match name {
        "start" => Ok("flex-start"),
        "center" => Ok("center"),
        "end" => Ok("flex-end"),
        "space_between" => Ok("space-between"),
        "space_around" => Ok("space-around"),
        "space_evenly" => Ok("space-evenly"),
        _ => Err(HtmlError::render(format!(
            "style property 'justify' expects start, center, end, space_between, space_around, or space_evenly, found {name}"
        ))),
    }
}

fn weight_css(tree: &EvalTree, weight: StyleWeight) -> Result<String, HtmlError> {
    match weight {
        StyleWeight::Named(name) => match tree.resolve(name) {
            "regular" => Ok("400".to_string()),
            "medium" => Ok("500".to_string()),
            "semibold" => Ok("600".to_string()),
            "bold" => Ok("700".to_string()),
            text => Err(HtmlError::render(format!(
                "style property 'weight' expects regular, medium, semibold, bold, or 100..=900, found {text}"
            ))),
        },
        StyleWeight::Steps(int) => {
            if (100..=900).contains(&int) {
                Ok(int.to_string())
            } else {
                Err(HtmlError::render(format!(
                    "style property 'weight' expects an integer from 100 to 900, found {int}"
                )))
            }
        }
    }
}

fn length_of(prop: &str, number: StyleNumber) -> Result<f64, HtmlError> {
    let number = number.as_f64();
    if !number.is_finite() || number < 0.0 {
        return Err(HtmlError::render(format!(
            "style property '{prop}' expects a length >= 0, found {number}"
        )));
    }
    Ok(number)
}

fn edge(name: &str, value: Option<StyleNumber>) -> Result<f64, HtmlError> {
    match value {
        Some(number) => length_of(name, number),
        None => Ok(0.0),
    }
}

pub(crate) fn upsert(decls: &mut Vec<(String, String)>, property: &str, value: impl Into<String>) {
    let value = value.into();
    if let Some(slot) = decls.iter_mut().find(|(name, _)| name == property) {
        slot.1 = value;
    } else {
        decls.push((property.to_string(), value));
    }
}

pub(crate) fn format_rules(key: &str, style: &NodeStyle) -> String {
    let selector = format!("[data-gr-key={}]", super::format::css_string(key));
    let mut out = String::new();
    push_rule(&mut out, &selector, &style.rest);
    push_rule(&mut out, &format!("{selector}:hover"), &style.hover);
    push_rule(&mut out, &format!("{selector}:active"), &style.pressed);
    push_rule(
        &mut out,
        &format!("{selector}:focus-visible"),
        &style.focused,
    );
    if !style.disabled.is_empty() {
        push_rule(
            &mut out,
            &format!("{selector}[data-gr-disabled=\"true\"],\n{selector}:disabled"),
            &style.disabled,
        );
    }
    out
}

fn push_rule(out: &mut String, selector: &str, decls: &[(String, String)]) {
    if decls.is_empty() {
        return;
    }
    out.push_str(selector);
    out.push_str(" {\n");
    for (property, value) in decls {
        out.push_str("  ");
        out.push_str(property);
        out.push_str(": ");
        out.push_str(value);
        out.push_str(";\n");
    }
    out.push_str("}\n");
}
