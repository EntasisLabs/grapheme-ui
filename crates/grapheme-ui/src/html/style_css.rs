//! `style { }` slots to CSS declarations.
//!
//! The accepted names match the rndr projector: `fill` / `hug` / px,
//! padding, gap, align, justify, theme roles, and paint-only interaction
//! states. A state that sets no paint is an error, the same as a mount.

use grapheme_runtime::eval_tree::{
    FluidBorder, FluidEdges, FluidLength, FluidMargin, FluidMarginEdge, FluidPadding, StyleBorder,
    StyleLength, StyleMargin, ThemePaint,
};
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
    pub below: Vec<BelowRule>,
    pub gap_set: bool,
}

/// One `below(px)` block, already lowered to CSS declarations.
#[derive(Clone, Debug, Default)]
pub(crate) struct BelowRule {
    pub px: i64,
    pub decls: Vec<(String, String)>,
}

pub(crate) fn read_style(
    tree: &EvalTree,
    node: &EvalNode,
    parent: ParentAxis,
    text_role: Option<&str>,
    default_display: &str,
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
    from_slots(tree, slots, parent, text_role, default_display)
}

fn from_slots(
    tree: &EvalTree,
    slots: &StyleSlots,
    parent: ParentAxis,
    text_role: Option<&str>,
    default_display: &str,
) -> Result<NodeStyle, HtmlError> {
    let mut style = NodeStyle::default();
    layout_decls(&mut style.rest, tree, slots, parent, false, default_display)?;
    if slots.gap.is_some() || slots.fluid.gap.is_some() {
        style.gap_set = true;
    }
    style.rest.extend(paint_decls(tree, slots, text_role)?);
    if let Some(hover) = &slots.hover {
        style.hover = state_decls("hover", tree, hover, text_role, default_display)?;
    }
    if let Some(pressed) = &slots.pressed {
        style.pressed = state_decls("pressed", tree, pressed, text_role, default_display)?;
    }
    if let Some(focused) = &slots.focused {
        style.focused = state_decls("focused", tree, focused, text_role, default_display)?;
    }
    if let Some(disabled) = &slots.disabled {
        style.disabled = state_decls("disabled", tree, disabled, text_role, default_display)?;
    }
    let mut below = slots.below.clone();
    below.sort_by_key(|item| std::cmp::Reverse(item.px));
    for item in &below {
        let mut decls = Vec::new();
        layout_decls(&mut decls, tree, &item.style, parent, true, default_display)?;
        decls.extend(paint_decls(tree, &item.style, text_role)?);
        if !decls.is_empty() {
            style.below.push(BelowRule { px: item.px, decls });
        }
    }
    Ok(style)
}

fn layout_decls(
    decls: &mut Vec<(String, String)>,
    tree: &EvalTree,
    slots: &StyleSlots,
    parent: ParentAxis,
    responsive: bool,
    default_display: &str,
) -> Result<(), HtmlError> {
    if let Some(width) = &slots.fluid.width {
        upsert(decls, "width", fluid_length_css(width)?);
        if parent == ParentAxis::Row {
            upsert(decls, "flex", "0 0 auto");
        }
    } else if let Some(width) = slots.width {
        if responsive && matches!(width, StyleSize::Fill) {
            apply_width_fill_responsive(decls, parent)?;
        } else {
            apply_width(decls, parent, width)?;
        }
    }
    if let Some(height) = &slots.fluid.height {
        upsert(decls, "height", fluid_length_css(height)?);
        if parent == ParentAxis::Column {
            upsert(decls, "flex", "0 0 auto");
        }
    } else if let Some(height) = slots.height {
        apply_height(decls, parent, height)?;
    }
    if let Some(min) = &slots.fluid.min {
        apply_fluid_edges(decls, "min", min)?;
    } else if let Some(min) = slots.min {
        apply_edges(decls, "min", min)?;
    }
    if let Some(max) = &slots.fluid.max {
        apply_fluid_edges(decls, "max", max)?;
    } else if let Some(max) = slots.max {
        apply_edges(decls, "max", max)?;
    }
    if let Some(padding) = &slots.fluid.padding {
        upsert(decls, "padding", fluid_padding_css(padding)?);
    } else if let Some(padding) = slots.padding {
        upsert(decls, "padding", padding_css(padding)?);
    }
    if let Some(gap) = &slots.fluid.gap {
        upsert(decls, "gap", fluid_length_css(gap)?);
    } else if let Some(gap) = slots.gap {
        upsert(decls, "gap", px(length_of("gap", gap)?));
    }
    if let Some(align) = slots.align {
        upsert(decls, "align-items", align_css(tree.resolve(align))?);
    }
    if let Some(justify) = slots.justify {
        upsert(
            decls,
            "justify-content",
            justify_css(tree.resolve(justify))?,
        );
    }
    extra_decls(decls, tree, slots, default_display)?;
    Ok(())
}

/// `width: fill` inside `below()` has to fill a row that has become a column.
fn apply_width_fill_responsive(
    decls: &mut Vec<(String, String)>,
    parent: ParentAxis,
) -> Result<(), HtmlError> {
    apply_width(decls, parent, StyleSize::Fill)?;
    upsert(decls, "width", "100%");
    upsert(decls, "align-self", "stretch");
    upsert(decls, "min-width", "0");
    Ok(())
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

fn paint_decls(
    tree: &EvalTree,
    slots: &StyleSlots,
    text_role: Option<&str>,
) -> Result<Vec<(String, String)>, HtmlError> {
    let mut decls = Vec::new();
    if let Some(theme) = &slots.fill_theme {
        decls.push(("background-color".to_string(), theme_css(theme, tree)));
    } else if let Some(fill) = &slots.fill {
        decls.push((
            "background-color".to_string(),
            color_css("fill", tree, fill)?,
        ));
    }
    if let Some(theme) = &slots.color_theme {
        decls.push(("color".to_string(), theme_css(theme, tree)));
        decls.push((
            "-webkit-text-fill-color".to_string(),
            "currentColor".to_string(),
        ));
    } else if let Some(ink) = &slots.color {
        decls.push(("color".to_string(), color_css("color", tree, ink)?));
        decls.push((
            "-webkit-text-fill-color".to_string(),
            "currentColor".to_string(),
        ));
    }
    if let Some(size) = &slots.fluid.size {
        decls.push(("font-size".to_string(), fluid_length_css(size)?));
        if slots.line_height.is_none() {
            let ratio = crate::type_scale::role_line_ratio(text_role);
            decls.push((
                "line-height".to_string(),
                crate::html::format::format_num(f64::from(ratio)),
            ));
        }
    } else if let Some(size) = slots.size {
        let size = length_of("size", size)?;
        decls.push(("font-size".to_string(), px(size)));
        if slots.line_height.is_none() {
            let ratio = crate::type_scale::role_line_ratio(text_role);
            decls.push(("line-height".to_string(), px(size * f64::from(ratio))));
        }
    }
    if let Some(line_height) = slots.line_height {
        decls.push((
            "line-height".to_string(),
            line_height_css(line_height, slots.size)?,
        ));
    }
    if let Some(weight) = slots.weight {
        decls.push(("font-weight".to_string(), weight_css(tree, weight)?));
    }
    if let Some(font) = slots.font {
        decls.push(("font-family".to_string(), font_family(tree.resolve(font))));
    }
    if let Some(spacing) = slots.letter_spacing {
        decls.push((
            "letter-spacing".to_string(),
            format!("{}em", crate::html::format::format_num(spacing.as_f64())),
        ));
    }
    if let Some(transform) = slots.transform {
        decls.push((
            "text-transform".to_string(),
            text_transform(tree.resolve(transform))?.to_string(),
        ));
    }
    if let Some(decoration) = slots.decoration {
        decls.push((
            "text-decoration".to_string(),
            decoration_css(tree.resolve(decoration))?.to_string(),
        ));
    }
    if let Some(whitespace) = slots.whitespace {
        decls.push((
            "white-space".to_string(),
            whitespace_css(tree.resolve(whitespace))?.to_string(),
        ));
    }
    if let Some(opacity) = slots.opacity {
        decls.push((
            "opacity".to_string(),
            crate::html::format::format_num(opacity.as_f64()),
        ));
    }
    Ok(decls)
}

fn state_decls(
    name: &str,
    tree: &EvalTree,
    slots: &StyleSlots,
    text_role: Option<&str>,
    default_display: &str,
) -> Result<Vec<(String, String)>, HtmlError> {
    let mut decls = Vec::new();
    layout_decls(
        &mut decls,
        tree,
        slots,
        ParentAxis::Column,
        false,
        default_display,
    )?;
    decls.extend(paint_decls(tree, slots, text_role)?);
    if decls.is_empty() {
        return Err(HtmlError::render(format!(
            "style state '{name}' sets no paint"
        )));
    }
    Ok(decls)
}

fn theme_css(theme: &ThemePaint, tree: &EvalTree) -> String {
    crate::theme::css_var(tree.resolve(theme.theme), tree.resolve(theme.key))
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

fn extra_decls(
    decls: &mut Vec<(String, String)>,
    tree: &EvalTree,
    slots: &StyleSlots,
    default_display: &str,
) -> Result<(), HtmlError> {
    if let Some(visible) = slots.visible {
        upsert(
            decls,
            "display",
            if visible { default_display } else { "none" },
        );
    }
    if let Some(direction) = slots.direction {
        upsert(
            decls,
            "flex-direction",
            match tree.resolve(direction) {
                "row" => "row",
                "column" => "column",
                other => {
                    return Err(HtmlError::render(format!(
                        "style property 'direction' expects row or column, found {other}"
                    )));
                }
            },
        );
    }
    if let Some(wrap) = slots.wrap {
        upsert(decls, "flex-wrap", if wrap { "wrap" } else { "nowrap" });
    }
    if let Some(position) = slots.position {
        let name = tree.resolve(position);
        let css = match name {
            "static" => "static",
            "sticky" => "sticky",
            other => {
                return Err(HtmlError::render(format!(
                    "style property 'position' expects static or sticky, found {other}"
                )));
            }
        };
        upsert(decls, "position", css);
    }
    if let Some(top) = &slots.fluid.top {
        upsert(decls, "top", fluid_length_css(top)?);
    } else if let Some(top) = slots.top {
        upsert(decls, "top", px(length_of("top", top)?));
    }
    if let Some(radius) = &slots.fluid.radius {
        upsert(decls, "border-radius", fluid_length_css(radius)?);
    } else if let Some(radius) = slots.radius {
        upsert(decls, "border-radius", px(length_of("radius", radius)?));
    }
    if let Some(border) = &slots.fluid.border {
        upsert(decls, "border", fluid_border_css(tree, border)?);
    } else if let Some(border) = &slots.border {
        upsert(decls, "border", border_css(tree, border)?);
    }
    if let Some(margin) = &slots.fluid.margin {
        upsert(decls, "margin", fluid_margin_css(margin)?);
    } else if let Some(margin) = slots.margin {
        upsert(decls, "margin", margin_css(margin)?);
    }
    if let Some(columns) = &slots.columns {
        let weights = crate::grid::weights_from_style(columns).map_err(HtmlError::render)?;
        upsert(
            decls,
            "grid-template-columns",
            weights
                .iter()
                .map(|weight| format!("{}fr", super::format::format_num(*weight)))
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    Ok(())
}

fn border_css(tree: &EvalTree, border: &StyleBorder) -> Result<String, HtmlError> {
    let width = px(length_of("border", border.width)?);
    let color = if let Some(theme) = &border.theme {
        theme_css(theme, tree)
    } else if let Some(color) = &border.color {
        color_css("border", tree, color)?
    } else {
        return Err(HtmlError::render(
            "style property 'border' needs a color".to_string(),
        ));
    };
    Ok(format!("{width} solid {color}"))
}

fn margin_css(margin: StyleMargin) -> Result<String, HtmlError> {
    let top = margin_edge("top", margin.top)?;
    let right = margin_edge("right", margin.right)?;
    let bottom = margin_edge("bottom", margin.bottom)?;
    let left = margin_edge("left", margin.left)?;
    Ok(format!("{top} {right} {bottom} {left}"))
}

fn margin_edge(name: &str, value: Option<StyleLength>) -> Result<String, HtmlError> {
    match value {
        Some(StyleLength::Auto) => Ok("auto".to_string()),
        Some(StyleLength::Px(number)) => Ok(px(length_of(name, number)?)),
        None => Ok("0px".to_string()),
    }
}

fn fluid_length_css(length: &FluidLength) -> Result<String, HtmlError> {
    fluid_expr_css(length, false)
}

fn fluid_expr_css(length: &FluidLength, in_math: bool) -> Result<String, HtmlError> {
    match length {
        FluidLength::Unit { value, unit } => {
            let number = value.as_f64();
            if !number.is_finite() {
                return Err(HtmlError::render(format!(
                    "style length expects a finite number, found {number}"
                )));
            }
            Ok(format!(
                "{}{}",
                super::format::format_num(number),
                unit.as_str()
            ))
        }
        FluidLength::Clamp {
            min,
            preferred,
            max,
        } => Ok(format!(
            "clamp({}, {}, {})",
            fluid_expr_css(min, true)?,
            fluid_expr_css(preferred, true)?,
            fluid_expr_css(max, true)?
        )),
        FluidLength::Min(args) => {
            let parts = args
                .iter()
                .map(|arg| fluid_expr_css(arg, true))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(format!("min({})", parts.join(", ")))
        }
        FluidLength::Max(args) => {
            let parts = args
                .iter()
                .map(|arg| fluid_expr_css(arg, true))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(format!("max({})", parts.join(", ")))
        }
        FluidLength::Add { left, right } => {
            let expr = format!(
                "{} + {}",
                fluid_expr_css(left, true)?,
                fluid_expr_css(right, true)?
            );
            Ok(if in_math {
                expr
            } else {
                format!("calc({expr})")
            })
        }
        FluidLength::Sub { left, right } => {
            let l = fluid_expr_css(left, true)?;
            let r = match right.as_ref() {
                FluidLength::Add { .. } | FluidLength::Sub { .. } => {
                    format!("({})", fluid_expr_css(right, true)?)
                }
                _ => fluid_expr_css(right, true)?,
            };
            let expr = format!("{l} - {r}");
            Ok(if in_math {
                expr
            } else {
                format!("calc({expr})")
            })
        }
    }
}

fn apply_fluid_edges(
    decls: &mut Vec<(String, String)>,
    prop: &str,
    edges: &FluidEdges,
) -> Result<(), HtmlError> {
    if edges.width.is_none() && edges.height.is_none() {
        return Err(HtmlError::render(format!(
            "style property '{prop}' needs width, height, or both"
        )));
    }
    if let Some(width) = &edges.width {
        upsert(decls, &format!("{prop}-width"), fluid_length_css(width)?);
    }
    if let Some(height) = &edges.height {
        upsert(decls, &format!("{prop}-height"), fluid_length_css(height)?);
    }
    Ok(())
}

fn fluid_padding_css(padding: &FluidPadding) -> Result<String, HtmlError> {
    let edge = |value: &Option<FluidLength>| match value {
        Some(length) => fluid_length_css(length),
        None => Ok("0px".to_string()),
    };
    let top = edge(&padding.top)?;
    let right = edge(&padding.right)?;
    let bottom = edge(&padding.bottom)?;
    let left = edge(&padding.left)?;
    if top == right && top == bottom && top == left {
        Ok(top)
    } else if top == bottom && right == left {
        Ok(format!("{top} {right}"))
    } else {
        Ok(format!("{top} {right} {bottom} {left}"))
    }
}

fn fluid_border_css(tree: &EvalTree, border: &FluidBorder) -> Result<String, HtmlError> {
    let width = fluid_length_css(&border.width)?;
    let color = if let Some(theme) = &border.theme {
        theme_css(theme, tree)
    } else if let Some(color) = &border.color {
        color_css("border", tree, color)?
    } else {
        return Err(HtmlError::render(
            "style property 'border' needs a color".to_string(),
        ));
    };
    Ok(format!("{width} solid {color}"))
}

fn fluid_margin_css(margin: &FluidMargin) -> Result<String, HtmlError> {
    let edge = |value: &Option<FluidMarginEdge>| match value {
        Some(FluidMarginEdge::Auto) => Ok("auto".to_string()),
        Some(FluidMarginEdge::Length(length)) => fluid_length_css(length),
        None => Ok("0px".to_string()),
    };
    Ok(format!(
        "{} {} {} {}",
        edge(&margin.top)?,
        edge(&margin.right)?,
        edge(&margin.bottom)?,
        edge(&margin.left)?
    ))
}

fn line_height_css(
    line_height: StyleNumber,
    size: Option<StyleNumber>,
) -> Result<String, HtmlError> {
    match line_height {
        StyleNumber::Float(ratio) => {
            if !ratio.is_finite() || ratio <= 0.0 {
                return Err(HtmlError::render(format!(
                    "style property 'line_height' expects a ratio > 0, found {ratio}"
                )));
            }
            Ok(super::format::format_num(ratio))
        }
        StyleNumber::Int(pixels) => {
            if pixels <= 0 {
                return Err(HtmlError::render(format!(
                    "style property 'line_height' expects px > 0, found {pixels}"
                )));
            }
            let _ = size;
            Ok(px(pixels as f64))
        }
    }
}

fn font_family(name: &str) -> String {
    let family = if name
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == ' ' || ch == '-' || ch == '_')
        && !name.is_empty()
    {
        if name.contains(' ') {
            format!("\"{name}\"")
        } else {
            name.to_string()
        }
    } else {
        "sans-serif".to_string()
    };
    let generic = if name.to_ascii_lowercase().contains("mono") {
        "ui-monospace, monospace"
    } else {
        "sans-serif"
    };
    format!("{family}, {generic}")
}

fn text_transform(name: &str) -> Result<&'static str, HtmlError> {
    match name {
        "uppercase" => Ok("uppercase"),
        "lowercase" => Ok("lowercase"),
        "capitalize" => Ok("capitalize"),
        "none" => Ok("none"),
        other => Err(HtmlError::render(format!(
            "style property 'transform' expects uppercase, lowercase, capitalize, or none, found {other}"
        ))),
    }
}

fn decoration_css(name: &str) -> Result<&'static str, HtmlError> {
    match name {
        "none" => Ok("none"),
        "underline" => Ok("underline"),
        other => Err(HtmlError::render(format!(
            "style property 'decoration' expects none or underline, found {other}"
        ))),
    }
}

fn whitespace_css(name: &str) -> Result<&'static str, HtmlError> {
    match name {
        "normal" => Ok("normal"),
        "pre" => Ok("pre"),
        "pre_wrap" => Ok("pre-wrap"),
        "nowrap" => Ok("nowrap"),
        other => Err(HtmlError::render(format!(
            "style property 'whitespace' expects normal, pre, pre_wrap, or nowrap, found {other}"
        ))),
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
    for below in &style.below {
        if below.decls.is_empty() {
            continue;
        }
        out.push_str("@media (max-width: ");
        out.push_str(&below.px.to_string());
        out.push_str("px) {\n");
        push_rule(&mut out, &selector, &below.decls);
        out.push_str("}\n");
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
