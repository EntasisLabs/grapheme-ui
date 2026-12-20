//! Walk an evaluated view tree into HTML, one element at a time.

use std::collections::HashSet;

use grapheme_runtime::{EvalNode, EvalTree, NodeId};

use super::format::{escape_attr, escape_text, html_id, is_css_value, is_ident, px};
use super::style_css::{self, upsert};
use super::{ElementEmit, HtmlCatalog, HtmlError, HtmlWarning};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ParentAxis {
    Column,
    Row,
    Stack,
    Grid,
}

impl ParentAxis {
    fn of(element: &str) -> Self {
        match element {
            "Row" => Self::Row,
            "Stack" => Self::Stack,
            "Grid" => Self::Grid,
            _ => Self::Column,
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum StackSlot {
    None,
    Base,
    Layer(usize),
}

struct Writer {
    body: String,
    rules: String,
    warnings: Vec<HtmlWarning>,
    ids: HashSet<String>,
    keys: HashSet<String>,
    catalog: HtmlCatalog,
    /// Canonical host, when the page named one. Off-site links use it.
    site_host: Option<String>,
}

impl Writer {
    fn new(catalog: HtmlCatalog, site_host: Option<String>) -> Self {
        Self {
            body: String::new(),
            rules: String::new(),
            warnings: Vec::new(),
            ids: HashSet::new(),
            keys: HashSet::new(),
            catalog,
            site_host,
        }
    }

    fn indent(&mut self, depth: usize) {
        self.body.push('\n');
        for _ in 0..depth {
            self.body.push_str("  ");
        }
    }
}

/// Borrowed view node while an emitter writes its tag.
///
/// Call [`Self::open`] or [`Self::void`] once, then [`Self::close`] for a
/// non-void tag. [`Self::children`] walks child elements between those calls.
pub struct ElementCx<'a> {
    writer: &'a mut Writer,
    tree: &'a EvalTree,
    id: NodeId,
    element: String,
    html_id: String,
    classes: Vec<String>,
    attrs: Vec<(String, String)>,
    flags: Vec<String>,
    data: Vec<(String, String)>,
    extra: Vec<(String, String)>,
    style: style_css::NodeStyle,
    depth: usize,
    opened: bool,
    closed: bool,
    wrote_block: bool,
    tag: String,
}

impl<'a> ElementCx<'a> {
    /// View key. Stable across renders of the same program.
    pub fn key(&self) -> &str {
        self.node().key(self.tree)
    }

    /// Catalog element name used to pick this emitter.
    pub fn element(&self) -> &str {
        &self.element
    }

    /// Catalog accessibility role, when the node has one.
    pub fn role(&self) -> Option<&str> {
        self.node().role(self.tree)
    }

    /// String prop. Other scalars are [`Self::prop_text`].
    pub fn prop_str(&self, name: &str) -> Option<&str> {
        self.node().prop_str(self.tree, name)
    }

    /// Bool prop.
    pub fn prop_bool(&self, name: &str) -> Option<bool> {
        self.node().prop_bool(self.tree, name)
    }

    /// Numeric prop. Integers convert when they fit in `f64`.
    pub fn prop_f64(&self, name: &str) -> Option<f64> {
        self.node().prop_f64(self.tree, name)
    }

    /// Label text: strings unquoted, every other scalar in compact JSON.
    pub fn prop_text(&self, name: &str) -> Option<String> {
        self.node().prop_display(self.tree, name)
    }

    /// Whether the element set `name`, including a null value.
    pub fn has_prop(&self, name: &str) -> bool {
        self.node().prop(self.tree, name).is_some()
    }

    /// Number of child elements. A style block is not a child.
    pub fn child_count(&self) -> usize {
        self.node().children().len()
    }

    /// `Grid` column weights. See [`crate::grid::column_weights`].
    pub(crate) fn grid_columns(&self) -> Result<Vec<f64>, String> {
        crate::grid::column_weights(self.tree, self.node())
    }

    /// Mutation or task bound to `event`.
    pub fn event_target(&self, event: &str) -> Option<&str> {
        self.node()
            .event(self.tree, event)
            .map(|binding| binding.target(self.tree))
    }

    /// Action id bound to `event`, including its epoch.
    pub fn event_id(&self, event: &str) -> Option<&str> {
        self.node().event_id(self.tree, event)
    }

    /// Canonical host from the page meta, when one was set.
    pub(crate) fn site_host(&self) -> Option<&str> {
        self.writer.site_host.as_deref()
    }

    /// Markup written inside the open tag, without an extra newline.
    ///
    /// [`Self::write_unescaped`] indents, which would become leading
    /// whitespace inside `whitespace: pre`.
    pub(crate) fn write_inline(&mut self, html: &str) -> Result<(), HtmlError> {
        self.ensure_open()?;
        self.writer.body.push_str(html);
        Ok(())
    }

    /// Extra class token, such as `gr-button-primary`.
    pub fn class(&mut self, token: impl Into<String>) {
        let token = token.into();
        if is_ident(&token) || is_class(&token) {
            if !self.classes.iter().any(|class| class == &token) {
                self.classes.push(token);
            }
        } else {
            self.warn(format!("ignored class token '{token}'"));
        }
    }

    /// Attribute on the element root. The value is escaped.
    pub fn attr(&mut self, name: &str, value: &str) {
        if is_ident(name) {
            self.attrs.push((name.to_string(), value.to_string()));
        } else {
            self.warn(format!("ignored attribute '{name}'"));
        }
    }

    /// Boolean attribute (`disabled`, `checked`) on the element root.
    pub fn flag(&mut self, name: &str) {
        if is_ident(name) {
            if !self.flags.iter().any(|flag| flag == name) {
                self.flags.push(name.to_string());
            }
        } else {
            self.warn(format!("ignored attribute '{name}'"));
        }
    }

    /// `data-gr-{name}="{value}"` on the element root.
    pub fn data(&mut self, name: &str, value: &str) {
        if is_class(name) {
            self.data.push((name.to_string(), value.to_string()));
        } else {
            self.warn(format!("ignored data attribute '{name}'"));
        }
    }

    /// Authored CSS on this node's `[data-gr-key]` rule.
    ///
    /// `value` must not contain `<`, `>`, braces, or newlines.
    pub fn declare(&mut self, property: &str, value: &str) -> Result<(), HtmlError> {
        if !is_class(property) || !is_css_value(value) {
            let key = self.key().to_string();
            return Err(HtmlError::render(format!(
                "node '{key}': rejected CSS declaration {property}: {value}"
            )));
        }
        upsert(&mut self.extra, property, value.to_string());
        Ok(())
    }

    /// A note collected on the page. Rendering still succeeds.
    pub fn warn(&mut self, message: impl Into<String>) {
        let key = self.key().to_string();
        let element = self.element.clone();
        self.writer.warnings.push(HtmlWarning {
            key,
            element,
            message: message.into(),
        });
    }

    /// Open the element root. Identity attributes are written here.
    pub fn open(&mut self, tag: &str) -> Result<(), HtmlError> {
        self.start(tag, false)
    }

    /// Write a void element root (`hr`, `img`) and close it.
    pub fn void(&mut self, tag: &str) -> Result<(), HtmlError> {
        self.start(tag, true)
    }

    /// Escaped text inside the open element.
    pub fn text(&mut self, text: &str) -> Result<(), HtmlError> {
        self.ensure_open()?;
        self.writer.body.push_str(&escape_text(text));
        Ok(())
    }

    /// Nested element with optional text and a closing tag.
    pub fn child(
        &mut self,
        tag: &str,
        attrs: &[(&str, &str)],
        text: Option<&str>,
    ) -> Result<(), HtmlError> {
        self.ensure_open()?;
        self.write_nested(tag, attrs, text, false)
    }

    /// Nested void element (`input`).
    pub fn void_child(&mut self, tag: &str, attrs: &[(&str, &str)]) -> Result<(), HtmlError> {
        self.ensure_open()?;
        self.write_nested(tag, attrs, None, true)
    }

    /// Markup this emitter generated. Text the program authored must already
    /// be escaped; this writes `html` unchanged.
    pub fn write_unescaped(&mut self, html: &str) -> Result<(), HtmlError> {
        self.ensure_open()?;
        self.wrote_block = true;
        if !html.starts_with('\n') {
            self.writer.indent(self.depth + 1);
        }
        self.writer.body.push_str(html);
        Ok(())
    }

    /// Child elements, in tree order.
    pub fn children(&mut self) -> Result<(), HtmlError> {
        self.ensure_open()?;
        let axis = ParentAxis::of(&self.element);
        let ids: Vec<NodeId> = self.node().children().to_vec();
        if ids.is_empty() {
            return Ok(());
        }
        self.wrote_block = true;
        for (index, id) in ids.into_iter().enumerate() {
            let slot = match axis {
                ParentAxis::Stack if index == 0 => StackSlot::Base,
                ParentAxis::Stack => StackSlot::Layer(index),
                _ => StackSlot::None,
            };
            emit_node(self.writer, self.tree, id, self.depth + 1, axis, slot)?;
        }
        Ok(())
    }

    /// Close the tag opened by [`Self::open`].
    pub fn close(&mut self) -> Result<(), HtmlError> {
        if !self.opened || self.closed {
            let key = self.key().to_string();
            return Err(HtmlError::render(format!(
                "node '{key}': close without an open tag"
            )));
        }
        if self.wrote_block {
            self.writer.indent(self.depth);
        }
        self.writer.body.push_str("</");
        self.writer.body.push_str(&self.tag);
        self.writer.body.push('>');
        self.closed = true;
        Ok(())
    }

    fn node(&self) -> &EvalNode {
        self.tree.node(self.id)
    }

    fn start(&mut self, tag: &str, void: bool) -> Result<(), HtmlError> {
        if self.opened {
            let key = self.key().to_string();
            return Err(HtmlError::render(format!(
                "node '{key}': the element tag is already open"
            )));
        }
        if !is_ident(tag) {
            return Err(HtmlError::render(format!("invalid HTML tag '{tag}'")));
        }
        self.tag = tag.to_string();
        self.opened = true;
        self.closed = void;
        self.writer.indent(self.depth);
        self.writer.body.push('<');
        self.writer.body.push_str(tag);
        self.write_identity();
        self.writer.body.push('>');
        Ok(())
    }

    fn write_identity(&mut self) {
        let id = self.html_id.clone();
        let classes = self.classes.join(" ");
        let key = self.key().to_string();
        let element = self.element.clone();
        let role = self.role().map(str::to_string);
        let view = self.node().view_name(self.tree).map(str::to_string);
        let events = event_attrs(self.tree, self.node());
        let data = self.data.clone();
        let attrs = self.attrs.clone();
        let flags = self.flags.clone();
        let body = &mut self.writer.body;
        push_attr(body, "id", &id);
        if !classes.is_empty() {
            push_attr(body, "class", &classes);
        }
        push_attr(body, "data-gr-key", &key);
        push_attr(body, "data-gr-element", &element);
        if let Some(role) = role {
            push_attr(body, "data-gr-role", &role);
        }
        if let Some(view) = view {
            push_attr(body, "data-gr-view", &view);
        }
        for (name, value) in &events {
            push_attr(body, name, value);
        }
        for (name, value) in &data {
            push_attr(body, &format!("data-gr-{name}"), value);
        }
        for (name, value) in &attrs {
            push_attr(body, name, value);
        }
        for flag in &flags {
            body.push(' ');
            body.push_str(flag);
        }
    }

    fn ensure_open(&self) -> Result<(), HtmlError> {
        if self.opened && !self.closed {
            Ok(())
        } else {
            let key = self.key().to_string();
            Err(HtmlError::render(format!(
                "node '{key}': write the tag with open before its contents"
            )))
        }
    }

    fn write_nested(
        &mut self,
        tag: &str,
        attrs: &[(&str, &str)],
        text: Option<&str>,
        void: bool,
    ) -> Result<(), HtmlError> {
        if !is_ident(tag) {
            return Err(HtmlError::render(format!("invalid HTML tag '{tag}'")));
        }
        self.wrote_block = true;
        self.writer.indent(self.depth + 1);
        self.writer.body.push('<');
        self.writer.body.push_str(tag);
        for (name, value) in attrs {
            if is_ident(name) {
                push_attr(&mut self.writer.body, name, value);
            }
        }
        self.writer.body.push('>');
        if !void {
            if let Some(text) = text {
                self.writer.body.push_str(&escape_text(text));
            }
            self.writer.body.push_str("</");
            self.writer.body.push_str(tag);
            self.writer.body.push('>');
        }
        Ok(())
    }

    fn flush(&mut self) {
        for (property, value) in self.extra.drain(..) {
            upsert(&mut self.style.rest, &property, value);
        }
        let key = self.key().to_string();
        self.writer
            .rules
            .push_str(&style_css::format_rules(&key, &self.style));
    }
}

fn is_class(token: &str) -> bool {
    !token.is_empty()
        && !token.starts_with('-')
        && token
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

fn push_attr(out: &mut String, name: &str, value: &str) {
    out.push(' ');
    out.push_str(name);
    out.push_str("=\"");
    out.push_str(&escape_attr(value));
    out.push('"');
}

fn event_attrs(tree: &EvalTree, node: &EvalNode) -> Vec<(String, String)> {
    let mut names = Vec::new();
    let mut details = Vec::new();
    for (name_id, binding) in node.events.iter() {
        let name = tree.resolve(name_id).to_string();
        if !is_class(&name) {
            continue;
        }
        names.push(name.clone());
        if let Some(id) = binding.action_id(tree) {
            details.push((format!("data-gr-on-{name}"), id.to_string()));
        }
        details.push((
            format!("data-gr-target-{name}"),
            binding.target(tree).to_string(),
        ));
        let params = binding.payload_params(tree);
        if !params.is_empty() {
            details.push((format!("data-gr-payload-{name}"), params.join(" ")));
        }
    }
    let mut attrs = Vec::new();
    if !names.is_empty() {
        attrs.push(("data-gr-events".to_string(), names.join(" ")));
    }
    attrs.extend(details);
    attrs
}

pub(crate) fn render(
    tree: &EvalTree,
    catalog: HtmlCatalog,
    themes: &crate::theme::ThemeBook,
    canonical: Option<&str>,
) -> Result<(String, String, Vec<HtmlWarning>), HtmlError> {
    if !tree.is_evaluated() {
        return Err(HtmlError::render("view tree was not evaluated"));
    }
    let mut writer = Writer::new(catalog, crate::media::site_host(canonical));
    emit_node(
        &mut writer,
        tree,
        tree.root,
        3,
        ParentAxis::Column,
        StackSlot::None,
    )?;
    let mut rules = theme_rules(themes);
    rules.push_str(&writer.rules);
    Ok((writer.body, rules, writer.warnings))
}

fn theme_rules(themes: &crate::theme::ThemeBook) -> String {
    if themes.is_empty() {
        return String::new();
    }
    let (light, dark) = themes.css_blocks();
    let mut css = String::from(":root {\n");
    css.push_str(&light);
    css.push_str("}\n");
    if !dark.is_empty() {
        css.push_str("@media (prefers-color-scheme: dark) {\n  :root {\n");
        css.push_str(&dark);
        css.push_str("  }\n}\n");
    }
    css
}

fn emit_node(
    writer: &mut Writer,
    tree: &EvalTree,
    id: NodeId,
    depth: usize,
    parent: ParentAxis,
    slot: StackSlot,
) -> Result<(), HtmlError> {
    let node = tree.node(id);
    let key = node.key(tree).to_string();
    if key.is_empty() {
        return Err(HtmlError::render("View IR node missing key"));
    }
    let element = match node.prim(tree) {
        Some(name) if !name.is_empty() => name.to_string(),
        _ if node.view_name(tree).is_some() => "Column".to_string(),
        _ => {
            return Err(HtmlError::render(format!(
                "node '{key}' has neither $prim nor $view"
            )));
        }
    };
    if !writer.keys.insert(key.clone()) {
        writer.warnings.push(HtmlWarning {
            key: key.clone(),
            element: element.clone(),
            message: "duplicate data-gr-key".to_string(),
        });
    }
    let text_role = node.prop_str(tree, "role");
    let default_display = element_display(&element, node, tree, text_role);
    let mut style = style_css::read_style(tree, node, parent, text_role, default_display)
        .map_err(|err| HtmlError::render(format!("node '{key}': {err}")))?;
    if matches!(element.as_str(), "Column" | "Row") && !style.gap_set {
        match node.prop_f64(tree, "gap") {
            Some(gap) if gap.is_finite() && gap >= 0.0 => {
                upsert(&mut style.rest, "gap", px(gap));
            }
            Some(gap) => {
                writer.warnings.push(HtmlWarning {
                    key: key.clone(),
                    element: element.clone(),
                    message: format!("gap {gap} is not a length >= 0"),
                });
            }
            None => {}
        }
    }
    if let StackSlot::Layer(index) = slot {
        upsert(&mut style.rest, "z-index", index.to_string());
    }
    let html_id = allocate_id(&mut writer.ids, &key);
    let emit = writer.catalog.resolve(&element);
    let mut cx = ElementCx {
        writer,
        tree,
        id,
        element: element.clone(),
        html_id,
        classes: vec![
            "gr-node".to_string(),
            format!("gr-{}", element.to_ascii_lowercase()),
        ],
        attrs: Vec::new(),
        flags: Vec::new(),
        data: Vec::new(),
        extra: Vec::new(),
        style,
        depth,
        opened: false,
        closed: false,
        wrote_block: false,
        tag: String::new(),
    };
    match slot {
        StackSlot::Base => cx.class("gr-stack-base"),
        StackSlot::Layer(_) => cx.class("gr-stack-layer"),
        StackSlot::None => {}
    }
    let result = emit(&mut cx);
    if result.is_ok() {
        cx.flush();
        if !cx.closed {
            return Err(HtmlError::render(format!(
                "node '{key}': '{element}' did not close its tag"
            )));
        }
    }
    result
}

fn element_display(
    element: &str,
    node: &EvalNode,
    tree: &EvalTree,
    text_role: Option<&str>,
) -> &'static str {
    match element {
        "Column" | "Row" | "Scroll" | "Card" | "Surface" | "Callout" | "Glow" | "Markdown"
        | "CodeBlock" | "TextField" | "Slider" | "Switch" | "Checkbox" | "ProgressBar"
        | "ProgressRing" | "Spinner" => "flex",
        "Grid" | "Stack" | "CodeEditor" => "grid",
        "Button" | "Badge" | "Avatar" => "inline-flex",
        "Link" => {
            if node.children().is_empty() {
                "inline"
            } else {
                "inline-flex"
            }
        }
        "Text" => match text_role
            .map(str::trim)
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            None | Some("title") | Some("heading") | Some("reading") => "block",
            Some(_) => "inline",
        },
        "Divider"
            if node
                .prop_str(tree, "label")
                .is_some_and(|label| !label.trim().is_empty()) =>
        {
            "flex"
        }
        "Divider" => "block",
        _ => "block",
    }
}

fn allocate_id(used: &mut HashSet<String>, key: &str) -> String {
    let base = html_id(key);
    if used.insert(base.clone()) {
        return base;
    }
    let mut suffix = 2u32;
    loop {
        let next = format!("{base}-{suffix}");
        if used.insert(next.clone()) {
            return next;
        }
        suffix += 1;
    }
}

impl HtmlCatalog {
    pub(crate) fn resolve(&self, name: &str) -> ElementEmit {
        self.entries
            .iter()
            .find(|(entry, _)| entry == name)
            .map(|(_, emit)| *emit)
            .unwrap_or(super::elements::emit_unmapped)
    }
}
