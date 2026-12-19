//! Map a renderer-free `style` object onto rndr layout and theme tokens.
//!
//! The compiler (RFC-0007 C.5) decides what a bare identifier means and stores
//! the choice: `"fill"`, a length, `{ "$role": "bg" }`, `"center"`. This module
//! is the only place those names become rndr types. It does not parse Grapheme.

use crate::error::GraphemeUiError;
use grapheme_runtime::eval_tree::{
    FluidLength, FluidMarginEdge, LengthUnit, StyleLength, StyleMargin, ThemePaint,
};
use grapheme_runtime::{
    Color as AuthoredColor, EvalTree, PropValue, StyleEdges, StyleNumber, StylePadding, StyleSize,
    StyleSlots, StyleWeight,
};
use rndr_core::{
    Absolute, Align, AlignSelf, App, Axis, Border, Color, Entity, Focus, Hidden, Input, Items,
    Justify, Label, Layout, MaxSize, Opacity, Padding, Parent, Radius, Schedule, Size, Sticky,
    TextOverflow, TextStyle, Viewport, World, Wrap, hit_test, interaction_pressed,
    system_appearance,
};
use rndr_ui::{Appearance, Token, UiTheme};

/// OS appearance is ignored while this resource is present.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ForcedAppearance(pub Appearance);

/// Resolved colour, either a theme token or an authored sRGB value.
#[derive(Clone, Copy, Debug)]
pub(crate) enum StyleColor {
    Token(Token),
    Explicit(Color),
    /// An author theme token. `dark` is the light color when the token has no override.
    Adaptive {
        light: Color,
        dark: Color,
    },
}

impl StyleColor {
    fn resolve(self, theme: &UiTheme) -> Color {
        match self {
            StyleColor::Token(token) => theme.color(token),
            StyleColor::Explicit(color) => color,
            StyleColor::Adaptive { light, dark } => {
                if theme.appearance == Appearance::Dark {
                    dark
                } else {
                    light
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Edges {
    top: f32,
    right: f32,
    bottom: f32,
    left: f32,
}

impl Edges {
    fn uniform(self) -> Option<f32> {
        (self.top == self.right && self.top == self.bottom && self.top == self.left)
            .then_some(self.top)
    }
}

/// Paint fields an interaction state may replace.
#[derive(Clone, Copy, Debug, Default)]
struct Paint {
    fill: Option<StyleColor>,
    ink: Option<StyleColor>,
    font_size: Option<f32>,
    weight: Option<u16>,
}

impl Paint {
    fn over(self, rest: Paint) -> Paint {
        Paint {
            fill: self.fill.or(rest.fill),
            ink: self.ink.or(rest.ink),
            font_size: self.font_size.or(rest.font_size),
            weight: self.weight.or(rest.weight),
        }
    }

    fn is_empty(self) -> bool {
        self.fill.is_none()
            && self.ink.is_none()
            && self.font_size.is_none()
            && self.weight.is_none()
    }
}

/// One element's style after the compiler has checked it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Style {
    width: Option<Size>,
    height: Option<Size>,
    min_width: Option<f32>,
    min_height: Option<f32>,
    max_width: Option<f32>,
    max_height: Option<f32>,
    padding: Option<Edges>,
    gap: Option<f32>,
    align: Option<Items>,
    justify: Option<Justify>,
    paint: Paint,
    hover: Option<Paint>,
    pressed: Option<Paint>,
    focused: Option<Paint>,
    disabled: Option<Paint>,
    direction: Option<Axis>,
    wrap: Option<bool>,
    visible: Option<bool>,
    /// `position: sticky` inset. `None` leaves the element in flow.
    sticky_top: Option<f32>,
    radius: Option<f32>,
    border_width: Option<f32>,
    border_color: Option<StyleColor>,
    opacity: Option<f32>,
    /// Horizontal `auto` margins center on the cross axis.
    margin_x_auto: bool,
    font: Option<String>,
    /// Line box as a multiple of the font size.
    line_ratio: Option<f32>,
    /// Extra advance in ems.
    letter_spacing_em: Option<f32>,
    transform: Option<TextCase>,
    whitespace: Option<WhiteSpace>,
    decoration: Option<TextDecoration>,
    below: Vec<Break>,
}

/// `transform` on text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextCase {
    Upper,
    Lower,
    Capitalize,
    None,
}

/// `whitespace`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WhiteSpace {
    Normal,
    Pre,
    PreWrap,
    NoWrap,
}

/// `decoration`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextDecoration {
    None,
    Underline,
}

/// One `below(px)` override. Nested `below` stays empty.
#[derive(Clone, Debug, Default)]
struct Break {
    px: i64,
    style: Style,
}

/// Sizes captured the first time a breakpoint overrides them.
#[derive(Clone, Copy, Debug, Default)]
struct RestLayout {
    axis: Option<Axis>,
    width: Option<Size>,
    height: Option<Size>,
}

impl rndr_core::Component for RestLayout {}

/// Authored style, reapplied when the viewport width changes.
#[derive(Clone, Debug)]
struct AuthoredStyle(Style);
impl rndr_core::Component for AuthoredStyle {}

/// Short-form link underline. `false` is `decoration: none`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LinkUnderline(pub bool);
impl rndr_core::Component for LinkUnderline {}

impl Style {
    /// Whether `style { width }` / `style { height }` was authored.
    pub(crate) fn sizes(&self) -> (bool, bool) {
        (self.width.is_some(), self.height.is_some())
    }

    fn paints_button(&self) -> bool {
        !self.paint.is_empty()
            || self.hover.is_some()
            || self.pressed.is_some()
            || self.focused.is_some()
            || self.disabled.is_some()
    }
}

/// Fill kept as a role so a theme change can recolor it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ThemedFill(StyleColor);
impl rndr_core::Component for ThemedFill {}

/// Label colour kept as a role so a theme change can recolor it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ThemedInk(StyleColor);
impl rndr_core::Component for ThemedInk {}

/// Button whose face and label follow interaction-state blocks.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ButtonStyle {
    face: Entity,
    label: Entity,
    enabled: bool,
    rest: Paint,
    hover: Option<Paint>,
    pressed: Option<Paint>,
    focused: Option<Paint>,
    disabled: Option<Paint>,
}
impl rndr_core::Component for ButtonStyle {}

struct StyleSystemsInstalled;

/// Register theme following and authored-style application. Idempotent.
pub(crate) fn install(app: &mut App) {
    if app.world().has_resource::<StyleSystemsInstalled>() {
        return;
    }
    app.world_mut().insert_resource(StyleSystemsInstalled);
    app.add_system_front(Schedule::Layout, follow_appearance);
    app.add_system(Schedule::Layout, apply_authored_style);
    app.add_system(Schedule::Layout, apply_breakpoints);
}

pub(crate) fn sync_box(world: &mut World, entity: Entity, style: &Style) {
    world.insert(entity, AuthoredStyle(style.clone()));
    let style_owned = active_style(style, viewport_width(world));
    let style = &style_owned;
    remember_rest(world, entity, style);
    if let Some(layout) = world.get_mut::<Layout>(entity) {
        if let Some(gap) = style.gap {
            layout.gap = gap;
        }
        if let Some(width) = style.width {
            layout.width = width;
        }
        if let Some(height) = style.height {
            layout.height = height;
        }
        if let Some(min_width) = style.min_width {
            layout.min_width = min_width;
        }
        if let Some(min_height) = style.min_height {
            layout.min_height = min_height;
        }
        if let Some(padding) = style.padding
            && padding.uniform().is_some()
        {
            layout.padding = padding.top;
        } else if style.padding.is_some() {
            layout.padding = 0.0;
        }
    }
    match style.padding {
        Some(padding) if padding.uniform().is_none() => {
            world.insert(
                entity,
                Padding {
                    top: padding.top,
                    right: padding.right,
                    bottom: padding.bottom,
                    left: padding.left,
                },
            );
        }
        Some(_) | None => {
            if world.has::<Padding>(entity) {
                world.remove::<Padding>(entity);
            }
        }
    }
    match (style.justify, style.align) {
        (None, None) => {
            if world.has::<Align>(entity) {
                world.remove::<Align>(entity);
            }
        }
        (justify, items) => {
            world.insert(
                entity,
                Align {
                    justify: justify.unwrap_or_default(),
                    items: items.unwrap_or_default(),
                },
            );
        }
    }
    match (style.max_width, style.max_height) {
        (None, None) => {
            if world.has::<MaxSize>(entity) {
                world.remove::<MaxSize>(entity);
            }
        }
        (width, height) => {
            world.insert(
                entity,
                MaxSize {
                    width: width.unwrap_or(f32::INFINITY),
                    height: height.unwrap_or(f32::INFINITY),
                },
            );
        }
    }
    apply_extras(world, entity, style);
}

fn remember_rest(world: &mut World, entity: Entity, style: &Style) {
    let mut rest = world.get::<RestLayout>(entity).copied().unwrap_or_default();
    if let Some(layout) = world.get::<Layout>(entity).copied() {
        if style.direction.is_some() && rest.axis.is_none() {
            rest.axis = Some(layout.axis);
        }
        if style.width.is_some() && rest.width.is_none() {
            rest.width = Some(layout.width);
        }
        if style.height.is_some() && rest.height.is_none() {
            rest.height = Some(layout.height);
        }
    }
    if rest.axis.is_some() || rest.width.is_some() || rest.height.is_some() {
        world.insert(entity, rest);
    }
}

fn mentions(style: &Style, prop: fn(&Style) -> bool) -> bool {
    prop(style) || style.below.iter().any(|item| prop(&item.style))
}

fn apply_extras(world: &mut World, entity: Entity, style: &Style) {
    // `style` is the breakpoint that is active now. A widget may already
    // have placed Radius, Border, or AlignSelf. Only touch those when the
    // program sets the matching key, including inside `below()`.
    let full = world
        .get::<AuthoredStyle>(entity)
        .map(|authored| authored.0.clone())
        .unwrap_or_else(|| style.clone());
    if let Some(direction) = style.direction {
        if let Some(layout) = world.get_mut::<Layout>(entity) {
            layout.axis = direction;
        }
    } else if let Some(axis) = world.get::<RestLayout>(entity).and_then(|rest| rest.axis)
        && let Some(layout) = world.get_mut::<Layout>(entity)
    {
        layout.axis = axis;
    }
    if style.width.is_none()
        && let Some(width) = world.get::<RestLayout>(entity).and_then(|rest| rest.width)
        && let Some(layout) = world.get_mut::<Layout>(entity)
    {
        layout.width = width;
    }
    if style.height.is_none()
        && let Some(height) = world.get::<RestLayout>(entity).and_then(|rest| rest.height)
        && let Some(layout) = world.get_mut::<Layout>(entity)
    {
        layout.height = height;
    }
    match style.visible {
        Some(false) => world.insert(entity, Hidden),
        Some(true) => {
            if world.has::<Hidden>(entity) {
                world.remove::<Hidden>(entity);
            }
        }
        None if mentions(&full, |item| item.visible.is_some()) && world.has::<Hidden>(entity) => {
            world.remove::<Hidden>(entity);
        }
        None => {}
    }
    match style.wrap {
        Some(true) => world.insert(
            entity,
            Wrap {
                line_gap: style.gap.unwrap_or(0.0),
            },
        ),
        Some(false) => {
            if world.has::<Wrap>(entity) {
                world.remove::<Wrap>(entity);
            }
        }
        None if mentions(&full, |item| item.wrap.is_some()) && world.has::<Wrap>(entity) => {
            world.remove::<Wrap>(entity);
        }
        None => {}
    }
    match style.sticky_top {
        Some(top) => world.insert(entity, Sticky::top(top)),
        None if mentions(&full, |item| item.sticky_top.is_some())
            && world.has::<Sticky>(entity) =>
        {
            world.remove::<Sticky>(entity);
        }
        None => {}
    }
    match style.radius {
        Some(radius) => world.insert(entity, Radius(radius)),
        None if mentions(&full, |item| item.radius.is_some()) && world.has::<Radius>(entity) => {
            world.remove::<Radius>(entity);
        }
        None => {}
    }
    match (style.border_width, style.border_color) {
        (Some(width), Some(color)) => {
            let theme = world.resource::<UiTheme>().cloned().unwrap_or_default();
            world.insert(
                entity,
                Border {
                    color: color.resolve(&theme),
                    width,
                },
            );
        }
        _ if mentions(&full, |item| item.border_width.is_some()) && world.has::<Border>(entity) => {
            world.remove::<Border>(entity);
        }
        _ => {}
    }
    match style.opacity {
        Some(opacity) => world.insert(entity, Opacity(opacity)),
        None if mentions(&full, |item| item.opacity.is_some()) && world.has::<Opacity>(entity) => {
            world.remove::<Opacity>(entity);
        }
        None => {}
    }
    if style.margin_x_auto {
        world.insert(entity, AlignSelf(Items::Center));
    } else if mentions(&full, |item| item.margin_x_auto) && world.has::<AlignSelf>(entity) {
        world.remove::<AlignSelf>(entity);
    }
    if let Some(decoration) = style.decoration {
        world.insert(
            entity,
            LinkUnderline(decoration == TextDecoration::Underline),
        );
    } else if mentions(&full, |item| item.decoration.is_some())
        && world.has::<LinkUnderline>(entity)
    {
        world.remove::<LinkUnderline>(entity);
    }
}

/// Remember fill and text colour so a later theme change can recolor them.
pub(crate) fn sync_paint(world: &mut World, entity: Entity, style: &Style) {
    let style_owned = active_style(style, viewport_width(world));
    let style = &style_owned;
    remember(world, entity, style.paint.fill, true);
    remember(world, entity, style.paint.ink, false);
    if style.paint.font_size.is_some()
        || style.paint.weight.is_some()
        || style.font.is_some()
        || style.line_ratio.is_some()
        || style.letter_spacing_em.is_some()
    {
        let mut text = world.get::<TextStyle>(entity).cloned().unwrap_or_default();
        if let Some(size) = style.paint.font_size {
            text.size = size;
        }
        if let Some(weight) = style.paint.weight {
            text.weight = weight;
        }
        if let Some(font) = &style.font {
            text.family = font.clone();
        }
        if let Some(ratio) = style.line_ratio {
            text.line_height = Some(ratio);
        }
        if let Some(em) = style.letter_spacing_em {
            text.letter_spacing = em * text.size;
        }
        world.insert(entity, text);
    }
    if let Some(whitespace) = style.whitespace
        && let Some(label) = world.get_mut::<Label>(entity)
    {
        label.overflow = match whitespace {
            WhiteSpace::Normal | WhiteSpace::PreWrap => TextOverflow::Wrap,
            WhiteSpace::Pre | WhiteSpace::NoWrap => TextOverflow::Visible,
        };
    }
}

/// Rewrite a label that was just set from the source prop.
pub(crate) fn sync_text(world: &mut World, entity: Entity, style: &Style) {
    let Some(case) = style.transform else {
        return;
    };
    let Some(whitespace) = style.whitespace else {
        if let Some(label) = world.get_mut::<Label>(entity) {
            label.text = apply_case(&label.text, case);
        }
        return;
    };
    if let Some(label) = world.get_mut::<Label>(entity) {
        label.text = apply_space(&label.text, whitespace);
        label.text = apply_case(&label.text, case);
    }
}

fn remember(world: &mut World, entity: Entity, color: Option<StyleColor>, fill: bool) {
    let Some(color) = color else {
        if fill {
            if world.has::<ThemedFill>(entity) {
                world.remove::<ThemedFill>(entity);
                world.remove::<Color>(entity);
            }
        } else if world.has::<ThemedInk>(entity) {
            world.remove::<ThemedInk>(entity);
            if let Some(label) = world.get_mut::<Label>(entity) {
                label.color = None;
            }
        }
        return;
    };
    let theme = world.resource::<UiTheme>().cloned().unwrap_or_default();
    let resolved = color.resolve(&theme);
    if fill {
        world.insert(entity, ThemedFill(color));
        world.insert(entity, resolved);
    } else {
        world.insert(entity, ThemedInk(color));
        if let Some(label) = world.get_mut::<Label>(entity) {
            label.color = Some(resolved);
        }
    }
}

/// Record interaction paints for a button. `face` is the control's filled child.
pub(crate) fn sync_button(
    world: &mut World,
    root: Entity,
    face: Entity,
    label: Entity,
    enabled: bool,
    style: &Style,
) {
    sync_box(world, root, style);
    if !style.paints_button() {
        if world.has::<ButtonStyle>(root) {
            world.remove::<ButtonStyle>(root);
        }
        return;
    }
    world.insert(
        root,
        ButtonStyle {
            face,
            label,
            enabled,
            rest: style.paint,
            hover: style.hover,
            pressed: style.pressed,
            focused: style.focused,
            disabled: style.disabled,
        },
    );
}

/// Fill currently painted for `entity`: a button's face, or the entity itself.
pub(crate) fn fill_of(world: &World, entity: Entity) -> Option<Color> {
    world
        .get::<ButtonStyle>(entity)
        .and_then(|style| world.get::<Color>(style.face).copied())
        .or_else(|| world.get::<Color>(entity).copied())
}

/// Label colour for `entity`: a button's label, or the entity's own label.
pub(crate) fn ink_of(world: &World, entity: Entity) -> Option<Color> {
    if let Some(style) = world.get::<ButtonStyle>(entity) {
        return world
            .get::<Label>(style.label)
            .and_then(|label| label.color);
    }
    world.get::<Label>(entity).and_then(|label| label.color)
}

/// The button face rndr paints, which is the label's parent.
pub(crate) fn button_face(world: &World, label: Entity) -> Option<Entity> {
    world.get::<Parent>(label).map(|parent| parent.entity)
}

/// Main axis of `parent`, used so a Spacer fills the stack it sits in.
pub(crate) fn parent_axis(world: &World, parent: Entity) -> rndr_core::Axis {
    world
        .get::<Layout>(parent)
        .map(|layout| layout.axis)
        .unwrap_or(rndr_core::Axis::Column)
}

/// Pin every child after the first to the stack's box. The first stays in
/// flow so a hugging stack still has a size.
pub(crate) fn pin_overlay(world: &mut World, children: &[Entity]) {
    if let Some(first) = children.first()
        && world.has::<Absolute>(*first)
    {
        world.remove::<Absolute>(*first);
    }
    for child in children.iter().skip(1) {
        world.insert(*child, Absolute::fill(0.0));
    }
}

fn viewport_width(world: &World) -> f32 {
    world
        .resource::<Viewport>()
        .map(|viewport| viewport.width)
        .unwrap_or(800.0)
}

fn active_style(style: &Style, width: f32) -> Style {
    let mut out = style.clone();
    out.below.clear();
    let mut matching: Vec<&Break> = style
        .below
        .iter()
        .filter(|item| width <= item.px as f32)
        .collect();
    matching.sort_by_key(|item| std::cmp::Reverse(item.px));
    for item in matching {
        overlay(&mut out, &item.style);
    }
    out
}

fn overlay(base: &mut Style, over: &Style) {
    if over.width.is_some() {
        base.width = over.width;
    }
    if over.height.is_some() {
        base.height = over.height;
    }
    if over.direction.is_some() {
        base.direction = over.direction;
    }
    if over.wrap.is_some() {
        base.wrap = over.wrap;
    }
    if over.visible.is_some() {
        base.visible = over.visible;
    }
    if over.sticky_top.is_some() {
        base.sticky_top = over.sticky_top;
    }
    if over.gap.is_some() {
        base.gap = over.gap;
    }
    if over.paint.fill.is_some() {
        base.paint.fill = over.paint.fill;
    }
    if over.paint.ink.is_some() {
        base.paint.ink = over.paint.ink;
    }
    if over.paint.font_size.is_some() {
        base.paint.font_size = over.paint.font_size;
    }
    if over.paint.weight.is_some() {
        base.paint.weight = over.paint.weight;
    }
    if over.font.is_some() {
        base.font.clone_from(&over.font);
    }
    if over.line_ratio.is_some() {
        base.line_ratio = over.line_ratio;
    }
    if over.radius.is_some() {
        base.radius = over.radius;
    }
    if over.border_width.is_some() {
        base.border_width = over.border_width;
        base.border_color = over.border_color;
    }
    if over.opacity.is_some() {
        base.opacity = over.opacity;
    }
}

fn apply_case(text: &str, case: TextCase) -> String {
    match case {
        TextCase::Upper => text.to_uppercase(),
        TextCase::Lower => text.to_lowercase(),
        TextCase::Capitalize => {
            let mut chars = text.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        }
        TextCase::None => text.to_string(),
    }
}

fn apply_space(text: &str, whitespace: WhiteSpace) -> String {
    match whitespace {
        WhiteSpace::Pre | WhiteSpace::PreWrap => text.to_string(),
        WhiteSpace::Normal | WhiteSpace::NoWrap => {
            let mut out = String::new();
            let mut gap = false;
            for ch in text.chars() {
                if ch.is_whitespace() {
                    gap = true;
                } else {
                    if gap && !out.is_empty() {
                        out.push(' ');
                    }
                    gap = false;
                    out.push(ch);
                }
            }
            out
        }
    }
}

fn apply_breakpoints(world: &mut World) {
    let width = viewport_width(world);
    let styled = world.entities_with::<AuthoredStyle>();
    for entity in styled {
        let Some(style) = world.get::<AuthoredStyle>(entity).cloned() else {
            continue;
        };
        if style.0.below.is_empty() {
            continue;
        }
        sync_box(world, entity, &style.0);
        sync_paint(world, entity, &style.0);
    }
    crate::grid::refresh(world, width);
}

fn follow_appearance(world: &mut World) {
    let mut theme = world.resource::<UiTheme>().cloned().unwrap_or_default();
    if let Some(forced) = world.resource::<ForcedAppearance>().copied() {
        theme.appearance = forced.0;
    } else {
        theme = theme.follow_system(&system_appearance(world));
    }
    let changed = world
        .resource::<UiTheme>()
        .is_none_or(|current| current.appearance != theme.appearance);
    if changed {
        world.insert_resource(theme);
    }
}

fn apply_authored_style(world: &mut World) {
    let theme = world.resource::<UiTheme>().cloned().unwrap_or_default();
    for entity in world.entities_with::<ThemedFill>() {
        let Some(ThemedFill(color)) = world.get::<ThemedFill>(entity).copied() else {
            continue;
        };
        world.insert(entity, color.resolve(&theme));
    }
    for entity in world.entities_with::<ThemedInk>() {
        let Some(ThemedInk(color)) = world.get::<ThemedInk>(entity).copied() else {
            continue;
        };
        if let Some(label) = world.get_mut::<Label>(entity) {
            label.color = Some(color.resolve(&theme));
        }
    }
    // After themed fills, so a button state wins over the resting colour.
    apply_buttons(world, &theme);
}

fn ancestor_button(world: &World, mut entity: Entity) -> Option<Entity> {
    loop {
        if world.has::<ButtonStyle>(entity) {
            return Some(entity);
        }
        entity = world.get::<Parent>(entity)?.entity;
    }
}

fn apply_buttons(world: &mut World, theme: &UiTheme) {
    let focused = world.resource::<Focus>().and_then(|focus| focus.entity);
    let pointer = world
        .resource::<Input>()
        .map(|input| input.pointer.position);
    let hovered = pointer
        .and_then(|at| hit_test(world, at[0], at[1]))
        .and_then(|hit| ancestor_button(world, hit));
    let roots = world.entities_with::<ButtonStyle>();
    for root in roots {
        let Some(style) = world.get::<ButtonStyle>(root).copied() else {
            continue;
        };
        let state = if !style.enabled {
            style.disabled
        } else if interaction_pressed(world, root) {
            style.pressed
        } else if hovered == Some(root) {
            style.hover
        } else if focused == Some(root) {
            style.focused
        } else {
            None
        };
        let paint = state.unwrap_or_default().over(style.rest);
        if let Some(fill) = paint.fill {
            world.insert(style.face, fill.resolve(theme));
        }
        if let Some(ink) = paint.ink
            && let Some(label) = world.get_mut::<Label>(style.label)
        {
            label.color = Some(ink.resolve(theme));
        }
        if paint.font_size.is_some() || paint.weight.is_some() {
            let mut text = world
                .get::<TextStyle>(style.label)
                .cloned()
                .unwrap_or_default();
            if let Some(size) = paint.font_size {
                text.size = size;
            }
            if let Some(weight) = paint.weight {
                text.weight = weight;
            }
            world.insert(style.label, text);
        }
    }
}

/// Read a `style` prop. Missing style is the default, which changes nothing.
///
/// `style` is [`StyleSlots`] when the compiler checked it. Anything else is
/// rejected: a host does not guess at an untyped object.
pub(crate) fn read(
    tree: &EvalTree,
    style: Option<&PropValue>,
    themes: &crate::theme::ThemeBook,
    text_role: Option<&str>,
) -> Result<Style, GraphemeUiError> {
    let Some(value) = style else {
        return Ok(Style::default());
    };
    if matches!(value, PropValue::Unit) {
        return Ok(Style::default());
    }
    let Some(slots) = value.as_style() else {
        return Err(GraphemeUiError::Unsupported(
            "style must be an object".to_string(),
        ));
    };
    from_slots(tree, slots, themes, text_role)
}

fn from_slots(
    tree: &EvalTree,
    slots: &StyleSlots,
    themes: &crate::theme::ThemeBook,
    text_role: Option<&str>,
) -> Result<Style, GraphemeUiError> {
    let mut style = Style::default();
    if let Some(width) = &slots.fluid.width {
        style.width = Some(Size::Px(fluid_px(width)?));
    } else if let Some(width) = slots.width {
        style.width = Some(size_of("width", width)?);
    }
    if let Some(height) = &slots.fluid.height {
        style.height = Some(Size::Px(fluid_px(height)?));
    } else if let Some(height) = slots.height {
        style.height = Some(size_of("height", height)?);
    }
    if let Some(min) = &slots.fluid.min {
        if min.width.is_none() && min.height.is_none() {
            return Err(GraphemeUiError::Unsupported(
                "style property 'min' needs width, height, or both".to_string(),
            ));
        }
        style.min_width = min.width.as_ref().map(fluid_px).transpose()?;
        style.min_height = min.height.as_ref().map(fluid_px).transpose()?;
    } else if let Some(min) = slots.min {
        let (width, height) = edges_of("min", min)?;
        style.min_width = width;
        style.min_height = height;
    }
    if let Some(max) = &slots.fluid.max {
        if max.width.is_none() && max.height.is_none() {
            return Err(GraphemeUiError::Unsupported(
                "style property 'max' needs width, height, or both".to_string(),
            ));
        }
        style.max_width = max.width.as_ref().map(fluid_px).transpose()?;
        style.max_height = max.height.as_ref().map(fluid_px).transpose()?;
    } else if let Some(max) = slots.max {
        let (width, height) = edges_of("max", max)?;
        style.max_width = width;
        style.max_height = height;
    }
    if let Some(padding) = &slots.fluid.padding {
        style.padding = Some(Edges {
            top: padding
                .top
                .as_ref()
                .map(fluid_px)
                .transpose()?
                .unwrap_or(0.0),
            right: padding
                .right
                .as_ref()
                .map(fluid_px)
                .transpose()?
                .unwrap_or(0.0),
            bottom: padding
                .bottom
                .as_ref()
                .map(fluid_px)
                .transpose()?
                .unwrap_or(0.0),
            left: padding
                .left
                .as_ref()
                .map(fluid_px)
                .transpose()?
                .unwrap_or(0.0),
        });
    } else if let Some(padding) = slots.padding {
        style.padding = Some(padding_of(padding)?);
    }
    if let Some(gap) = &slots.fluid.gap {
        style.gap = Some(fluid_px(gap)?);
    } else if let Some(gap) = slots.gap {
        style.gap = Some(length_of("gap", gap)?);
    }
    if let Some(align) = slots.align {
        style.align = Some(align_of(tree.resolve(align))?);
    }
    if let Some(justify) = slots.justify {
        style.justify = Some(justify_of(tree.resolve(justify))?);
    }
    style.paint = paint_of(tree, slots, themes)?;
    if let Some(hover) = &slots.hover {
        style.hover = Some(state_paint("hover", tree, hover, themes)?);
    }
    if let Some(pressed) = &slots.pressed {
        style.pressed = Some(state_paint("pressed", tree, pressed, themes)?);
    }
    if let Some(focused) = &slots.focused {
        style.focused = Some(state_paint("focused", tree, focused, themes)?);
    }
    if let Some(disabled) = &slots.disabled {
        style.disabled = Some(state_paint("disabled", tree, disabled, themes)?);
    }
    box_fields(&mut style, tree, slots, themes, text_role)?;
    for item in &slots.below {
        let mut over = Style {
            paint: paint_of(tree, &item.style, themes)?,
            ..Style::default()
        };
        box_fields(&mut over, tree, &item.style, themes, text_role)?;
        if let Some(width) = &item.style.fluid.width {
            over.width = Some(Size::Px(fluid_px(width)?));
        } else if let Some(width) = item.style.width {
            over.width = Some(size_of("width", width)?);
        }
        if let Some(height) = &item.style.fluid.height {
            over.height = Some(Size::Px(fluid_px(height)?));
        } else if let Some(height) = item.style.height {
            over.height = Some(size_of("height", height)?);
        }
        style.below.push(Break {
            px: item.px,
            style: over,
        });
    }
    Ok(style)
}

fn box_fields(
    style: &mut Style,
    tree: &EvalTree,
    slots: &StyleSlots,
    themes: &crate::theme::ThemeBook,
    text_role: Option<&str>,
) -> Result<(), GraphemeUiError> {
    if let Some(direction) = slots.direction {
        style.direction = Some(match tree.resolve(direction) {
            "row" => Axis::Row,
            "column" => Axis::Column,
            other => {
                return Err(GraphemeUiError::Unsupported(format!(
                    "style property 'direction' expects row or column, found {other}"
                )));
            }
        });
    }
    if let Some(wrap) = slots.wrap {
        style.wrap = Some(wrap);
    }
    if let Some(visible) = slots.visible {
        style.visible = Some(visible);
    }
    if let Some(position) = slots.position {
        match tree.resolve(position) {
            "static" => style.sticky_top = None,
            "sticky" => {
                let top = if let Some(top) = &slots.fluid.top {
                    fluid_px(top)?
                } else {
                    slots
                        .top
                        .map(|top| length_of("top", top))
                        .transpose()?
                        .unwrap_or(0.0)
                };
                style.sticky_top = Some(top);
            }
            other => {
                return Err(GraphemeUiError::Unsupported(format!(
                    "style property 'position' expects static or sticky, found {other}"
                )));
            }
        }
    } else if let Some(top) = &slots.fluid.top {
        style.sticky_top = Some(fluid_px(top)?);
    } else if let Some(top) = slots.top {
        style.sticky_top = Some(length_of("top", top)?);
    }
    if let Some(radius) = &slots.fluid.radius {
        style.radius = Some(fluid_px(radius)?);
    } else if let Some(radius) = slots.radius {
        style.radius = Some(length_of("radius", radius)?);
    }
    if let Some(border) = &slots.fluid.border {
        style.border_width = Some(fluid_px(&border.width)?);
        style.border_color = Some(paint_color(
            "border",
            tree,
            border.color.as_ref(),
            border.theme.as_ref(),
            themes,
        )?);
    } else if let Some(border) = &slots.border {
        style.border_width = Some(length_of("border", border.width)?);
        style.border_color = Some(paint_color(
            "border",
            tree,
            border.color.as_ref(),
            border.theme.as_ref(),
            themes,
        )?);
    }
    if let Some(opacity) = slots.opacity {
        let value = opacity.as_f64();
        if !value.is_finite() || !(0.0..=1.0).contains(&value) {
            return Err(GraphemeUiError::Unsupported(format!(
                "style property 'opacity' expects a number from 0 through 1, found {value}"
            )));
        }
        style.opacity = Some(value as f32);
    }
    if let Some(margin) = &slots.fluid.margin {
        style.margin_x_auto = matches!(margin.left, Some(FluidMarginEdge::Auto))
            || matches!(margin.right, Some(FluidMarginEdge::Auto));
    } else if let Some(margin) = slots.margin {
        style.margin_x_auto = matches!(margin.left, Some(StyleLength::Auto))
            || matches!(margin.right, Some(StyleLength::Auto));
        margin_padding(margin)?;
    }
    if let Some(font) = slots.font {
        style.font = Some(tree.resolve(font).to_string());
    }
    if let Some(spacing) = slots.letter_spacing {
        style.letter_spacing_em = Some(spacing.as_f64() as f32);
    }
    if let Some(transform) = slots.transform {
        style.transform = Some(match tree.resolve(transform) {
            "uppercase" => TextCase::Upper,
            "lowercase" => TextCase::Lower,
            "capitalize" => TextCase::Capitalize,
            "none" => TextCase::None,
            other => {
                return Err(GraphemeUiError::Unsupported(format!(
                    "style property 'transform' expects uppercase, lowercase, capitalize, or none, found {other}"
                )));
            }
        });
    }
    if let Some(whitespace) = slots.whitespace {
        style.whitespace = Some(match tree.resolve(whitespace) {
            "normal" => WhiteSpace::Normal,
            "pre" => WhiteSpace::Pre,
            "pre_wrap" => WhiteSpace::PreWrap,
            "nowrap" => WhiteSpace::NoWrap,
            other => {
                return Err(GraphemeUiError::Unsupported(format!(
                    "style property 'whitespace' expects normal, pre, pre_wrap, or nowrap, found {other}"
                )));
            }
        });
    }
    if let Some(decoration) = slots.decoration {
        style.decoration = Some(match tree.resolve(decoration) {
            "none" => TextDecoration::None,
            "underline" => TextDecoration::Underline,
            other => {
                return Err(GraphemeUiError::Unsupported(format!(
                    "style property 'decoration' expects none or underline, found {other}"
                )));
            }
        });
    }
    if let Some(size) = &slots.fluid.size {
        let size = fluid_px(size)?;
        style.paint.font_size = Some(size);
        if slots.line_height.is_none() {
            style.line_ratio = Some(crate::type_scale::role_line_ratio(text_role));
        }
    } else if let Some(size) = slots.size {
        let size = length_of("size", size)?;
        style.paint.font_size = Some(size);
        if slots.line_height.is_none() {
            style.line_ratio = Some(crate::type_scale::role_line_ratio(text_role));
        }
    }
    if let Some(line_height) = slots.line_height {
        style.line_ratio = Some(line_ratio_of(line_height, slots.size)?);
    }
    Ok(())
}

fn line_ratio_of(
    line_height: StyleNumber,
    size: Option<StyleNumber>,
) -> Result<f32, GraphemeUiError> {
    match line_height {
        StyleNumber::Float(ratio) => {
            if !ratio.is_finite() || ratio <= 0.0 {
                return Err(GraphemeUiError::Unsupported(format!(
                    "style property 'line_height' expects a ratio > 0, found {ratio}"
                )));
            }
            Ok(ratio as f32)
        }
        StyleNumber::Int(pixels) => {
            if pixels <= 0 {
                return Err(GraphemeUiError::Unsupported(format!(
                    "style property 'line_height' expects px > 0, found {pixels}"
                )));
            }
            let size = size
                .map(|size| length_of("size", size))
                .transpose()?
                .unwrap_or(16.0);
            Ok(pixels as f32 / size)
        }
    }
}

fn margin_padding(margin: StyleMargin) -> Result<(), GraphemeUiError> {
    for (name, edge) in [
        ("top", margin.top),
        ("right", margin.right),
        ("bottom", margin.bottom),
        ("left", margin.left),
    ] {
        if let Some(StyleLength::Px(number)) = edge {
            let _ = length_of(name, number)?;
        }
    }
    Ok(())
}

fn paint_of(
    tree: &EvalTree,
    slots: &StyleSlots,
    themes: &crate::theme::ThemeBook,
) -> Result<Paint, GraphemeUiError> {
    let mut paint = Paint::default();
    if slots.fill_theme.is_some() || slots.fill.is_some() {
        paint.fill = Some(paint_color(
            "fill",
            tree,
            slots.fill.as_ref(),
            slots.fill_theme.as_ref(),
            themes,
        )?);
    }
    if slots.color_theme.is_some() || slots.color.is_some() {
        paint.ink = Some(paint_color(
            "color",
            tree,
            slots.color.as_ref(),
            slots.color_theme.as_ref(),
            themes,
        )?);
    }
    if let Some(size) = &slots.fluid.size {
        paint.font_size = Some(fluid_px(size)?);
    } else if let Some(size) = slots.size {
        paint.font_size = Some(length_of("size", size)?);
    }
    if let Some(weight) = slots.weight {
        paint.weight = Some(weight_of(tree, weight)?);
    }
    Ok(paint)
}

/// Layout inside a state is legal Grapheme. v1 restyles paint only, and a
/// state that sets none is a projector error.
fn state_paint(
    name: &str,
    tree: &EvalTree,
    slots: &StyleSlots,
    themes: &crate::theme::ThemeBook,
) -> Result<Paint, GraphemeUiError> {
    let paint = paint_of(tree, slots, themes)?;
    if paint.is_empty() && !state_has_layout(slots) {
        return Err(GraphemeUiError::Unsupported(format!(
            "style state '{name}' sets no paint"
        )));
    }
    Ok(paint)
}

fn state_has_layout(slots: &StyleSlots) -> bool {
    slots.width.is_some()
        || slots.fluid.width.is_some()
        || slots.height.is_some()
        || slots.fluid.height.is_some()
        || slots.gap.is_some()
        || slots.fluid.gap.is_some()
        || slots.padding.is_some()
        || slots.fluid.padding.is_some()
        || slots.direction.is_some()
        || slots.wrap.is_some()
        || slots.visible.is_some()
        || slots.position.is_some()
        || slots.radius.is_some()
        || slots.fluid.radius.is_some()
        || slots.border.is_some()
        || slots.fluid.border.is_some()
        || slots.margin.is_some()
        || slots.fluid.margin.is_some()
        || slots.font.is_some()
        || slots.decoration.is_some()
        || slots.opacity.is_some()
}

fn fluid_px(length: &FluidLength) -> Result<f32, GraphemeUiError> {
    let val = eval_fluid_f64(length)?;
    Ok(val.max(0.0) as f32)
}

fn eval_fluid_f64(length: &FluidLength) -> Result<f64, GraphemeUiError> {
    match length {
        FluidLength::Unit { value, unit } => {
            let v = value.as_f64();
            if !v.is_finite() {
                return Err(GraphemeUiError::Unsupported(format!(
                    "style length expects a finite number, found {v}"
                )));
            }
            Ok(match unit {
                LengthUnit::Px => v,
                LengthUnit::Rem | LengthUnit::Em => v * 16.0,
                LengthUnit::Vw => v * 8.0,
                LengthUnit::Vh => v * 6.0,
                LengthUnit::Ch => v * 8.8,
            })
        }
        FluidLength::Clamp {
            min,
            preferred,
            max,
        } => {
            let lo = eval_fluid_f64(min)?;
            let pref = eval_fluid_f64(preferred)?;
            let hi = eval_fluid_f64(max)?;
            Ok(pref.min(hi).max(lo))
        }
        FluidLength::Min(args) => {
            let mut best = f64::INFINITY;
            for arg in args {
                best = best.min(eval_fluid_f64(arg)?);
            }
            Ok(best)
        }
        FluidLength::Max(args) => {
            let mut best = f64::NEG_INFINITY;
            for arg in args {
                best = best.max(eval_fluid_f64(arg)?);
            }
            Ok(best)
        }
        FluidLength::Add { left, right } => Ok(eval_fluid_f64(left)? + eval_fluid_f64(right)?),
        FluidLength::Sub { left, right } => Ok(eval_fluid_f64(left)? - eval_fluid_f64(right)?),
    }
}

fn size_of(prop: &str, size: StyleSize) -> Result<Size, GraphemeUiError> {
    match size {
        StyleSize::Fill => Ok(Size::Fill),
        StyleSize::Hug => Ok(Size::Hug),
        StyleSize::Px(length) => Ok(Size::Px(length_of(prop, length)?)),
    }
}

fn edges_of(prop: &str, edges: StyleEdges) -> Result<(Option<f32>, Option<f32>), GraphemeUiError> {
    if edges.width.is_none() && edges.height.is_none() {
        return Err(GraphemeUiError::Unsupported(format!(
            "style property '{prop}' needs width, height, or both"
        )));
    }
    Ok((
        match edges.width {
            Some(width) => Some(length_of("width", width)?),
            None => None,
        },
        match edges.height {
            Some(height) => Some(length_of("height", height)?),
            None => None,
        },
    ))
}

fn padding_of(padding: StylePadding) -> Result<Edges, GraphemeUiError> {
    match padding {
        StylePadding::Uniform(length) => {
            let length = length_of("padding", length)?;
            Ok(Edges {
                top: length,
                right: length,
                bottom: length,
                left: length,
            })
        }
        StylePadding::Edges {
            top,
            right,
            bottom,
            left,
        } => Ok(Edges {
            top: edge_of("top", top)?,
            right: edge_of("right", right)?,
            bottom: edge_of("bottom", bottom)?,
            left: edge_of("left", left)?,
        }),
    }
}

fn edge_of(name: &str, value: Option<StyleNumber>) -> Result<f32, GraphemeUiError> {
    match value {
        Some(length) => length_of(name, length),
        None => Ok(0.0),
    }
}

fn align_of(name: &str) -> Result<Items, GraphemeUiError> {
    match name {
        "start" => Ok(Items::Start),
        "center" => Ok(Items::Center),
        "end" => Ok(Items::End),
        "stretch" => Ok(Items::Stretch),
        _ => Err(GraphemeUiError::Unsupported(format!(
            "style property 'align' expects start, center, end, or stretch, found {name}"
        ))),
    }
}

fn justify_of(name: &str) -> Result<Justify, GraphemeUiError> {
    match name {
        "start" => Ok(Justify::Start),
        "center" => Ok(Justify::Center),
        "end" => Ok(Justify::End),
        "space_between" => Ok(Justify::SpaceBetween),
        "space_around" => Ok(Justify::SpaceAround),
        "space_evenly" => Ok(Justify::SpaceEvenly),
        _ => Err(GraphemeUiError::Unsupported(format!(
            "style property 'justify' expects start, center, end, space_between, space_around, or space_evenly, found {name}"
        ))),
    }
}

fn paint_color(
    prop: &str,
    tree: &EvalTree,
    color: Option<&AuthoredColor>,
    theme: Option<&ThemePaint>,
    themes: &crate::theme::ThemeBook,
) -> Result<StyleColor, GraphemeUiError> {
    if let Some(theme) = theme {
        let name = tree.resolve(theme.theme);
        let key = tree.resolve(theme.key);
        let Some(resolved) = themes.color(name, key) else {
            return Err(GraphemeUiError::Unsupported(format!(
                "style property '{prop}' references theme '{name}.{key}', which has no color"
            )));
        };
        return Ok(StyleColor::Adaptive {
            light: resolved.light,
            dark: resolved.dark,
        });
    }
    match color {
        Some(color) => color_of(prop, tree, color),
        None => Err(GraphemeUiError::Unsupported(format!(
            "style property '{prop}' needs a color"
        ))),
    }
}

fn color_of(
    prop: &str,
    tree: &EvalTree,
    color: &AuthoredColor,
) -> Result<StyleColor, GraphemeUiError> {
    match color {
        AuthoredColor::Role(role) => role_color(prop, tree.resolve(*role)),
        AuthoredColor::Rgba(rgba) => Ok(StyleColor::Explicit(Color::rgba(
            rgba.r as f32 / 255.0,
            rgba.g as f32 / 255.0,
            rgba.b as f32 / 255.0,
            rgba.a as f32 / 255.0,
        ))),
    }
}

pub(crate) fn theme_channels(role: &str, dark: bool) -> Result<[f32; 4], GraphemeUiError> {
    let theme = UiTheme {
        appearance: if dark {
            Appearance::Dark
        } else {
            Appearance::Light
        },
        ..UiTheme::default()
    };
    let color = role_color("theme", role)?.resolve(&theme);
    Ok([color.r, color.g, color.b, color.a])
}

fn role_color(prop: &str, role: &str) -> Result<StyleColor, GraphemeUiError> {
    let token = match role {
        "bg" => Token::Canvas,
        "text" => Token::Text,
        "text_secondary" => Token::Secondary,
        "accent" => Token::Accent,
        "separator" => Token::SubtleStroke,
        "selection" => Token::Selected,
        "control_off" => Token::Content,
        "hover" => Token::ControlHover,
        "press" | "pressed" => Token::ControlPressed,
        "disabled" => Token::Disabled,
        "transparent" => return Ok(StyleColor::Explicit(Color::rgba(0.0, 0.0, 0.0, 0.0))),
        _ => {
            return Err(GraphemeUiError::Unsupported(format!(
                "style property '{prop}' has no theme role '{role}'"
            )));
        }
    };
    Ok(StyleColor::Token(token))
}

fn weight_of(tree: &EvalTree, weight: StyleWeight) -> Result<u16, GraphemeUiError> {
    match weight {
        StyleWeight::Named(name) => match tree.resolve(name) {
            "regular" => Ok(400),
            "medium" => Ok(500),
            "semibold" => Ok(600),
            "bold" => Ok(700),
            text => Err(GraphemeUiError::Unsupported(format!(
                "style property 'weight' expects regular, medium, semibold, bold, or 100..=900, found {text}"
            ))),
        },
        StyleWeight::Steps(int) => {
            if (100..=900).contains(&int) {
                Ok(int as u16)
            } else {
                Err(GraphemeUiError::Unsupported(format!(
                    "style property 'weight' expects an integer from 100 to 900, found {int}"
                )))
            }
        }
    }
}

fn length_of(prop: &str, number: StyleNumber) -> Result<f32, GraphemeUiError> {
    finite(prop, number.as_f64())
}

fn finite(prop: &str, number: f64) -> Result<f32, GraphemeUiError> {
    if !number.is_finite() || number < 0.0 {
        return Err(GraphemeUiError::Unsupported(format!(
            "style property '{prop}' expects a length >= 0, found {number}"
        )));
    }
    Ok(number as f32)
}
