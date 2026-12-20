//! Parse static HTML, diff two renders by `data-gr-key`, and describe the
//! DOM edits that turn one into the other.
//!
//! The patch list is what a browser applies. Text, attributes, and control
//! values update the existing node. A view node that appears or disappears
//! is inserted or removed. The page root stays put.

use std::collections::{HashMap, HashSet};

use serde_json::{Map as JsonMap, Number, Value as JsonValue};

use super::HtmlError;
use super::document::stylesheet;

/// One step from a keyed element down to a node that has no `data-gr-key`.
///
/// [`DomStep::Child`] counts element children and skips text. [`DomStep::Control`]
/// is the descendant with that `data-gr-control`, not crossing into a nested
/// keyed widget.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DomStep {
    /// The nth element child. Text nodes are not counted.
    Child(u32),
    /// The control marked `data-gr-control` inside this widget.
    Control(String),
}

/// A DOM edit. Apply the list in order.
///
/// `parent: None` is the page root (`#gr-root`). A [`DomPatch::SetRules`]
/// value is the whole stylesheet (theme, structural CSS, and authored rules).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DomPatch {
    /// Set the text of the element at `path`. The element has no element children.
    SetText {
        /// `data-gr-key` of the widget that owns the text.
        key: String,
        /// Empty when the keyed element itself holds the text.
        path: Vec<DomStep>,
        /// Unescaped text.
        text: String,
    },
    /// Set or clear an attribute. `None` removes it.
    SetAttr {
        /// `data-gr-key` of the owning widget.
        key: String,
        /// Empty when the attribute is on the keyed element.
        path: Vec<DomStep>,
        /// Attribute name.
        name: String,
        /// New value, or `None` to remove the attribute.
        value: Option<String>,
    },
    /// Insert `html` as a child of `parent`, before `before`.
    Insert {
        /// Parent key. `None` is the page root.
        parent: Option<String>,
        /// Next keyed sibling. `None` appends.
        before: Option<String>,
        /// Outer HTML of the new node, as the static renderer writes it.
        html: String,
    },
    /// Remove the keyed element.
    Remove {
        /// `data-gr-key` of the node to remove.
        key: String,
    },
    /// Move an existing keyed element before `before` under `parent`.
    Move {
        /// `data-gr-key` of the node to move.
        key: String,
        /// Parent key. `None` is the page root.
        parent: Option<String>,
        /// Next keyed sibling after the move. `None` appends.
        before: Option<String>,
    },
    /// Replace the keyed element. The tag changed, so the node cannot be patched.
    Replace {
        /// `data-gr-key` of the node to replace.
        key: String,
        /// Outer HTML of the replacement.
        html: String,
    },
    /// Replace the children of a keyed element, or of the page root when `key` is `None`.
    ///
    /// Used when an unkeyed control's shape changes (a progress ring gaining a
    /// circle, a label appearing). Keyed inserts and removes stay individual
    /// patches.
    SetInner {
        /// Keyed element, or the page root when `None`.
        key: Option<String>,
        /// Inner HTML.
        html: String,
    },
    /// Replace the document stylesheet.
    SetRules {
        /// Theme, structural CSS, and authored rules.
        css: String,
    },
}

/// A DOM event read off a hydrated node.
///
/// `action_id` is `data-gr-on-{name}`. `target` is `data-gr-target-{name}`.
/// `payload` is the control value for `data-gr-payload-{name}`.
#[derive(Clone, Debug, PartialEq)]
pub struct DomEvent {
    /// `data-gr-key` of the node that declares the event.
    pub key: String,
    /// DOM event name (`click`, `change`).
    pub name: String,
    /// Action id (`key#event@epoch`). Empty when the attribute is missing.
    pub action_id: String,
    /// Mutation or task name.
    pub target: String,
    /// `invoke_action` payload. `None` for a click.
    pub payload: Option<JsonValue>,
}

/// What the browser control holds when an event fires.
///
/// The property is the live value. The HTML attribute lags behind typing.
#[derive(Clone, Debug, PartialEq)]
pub struct ControlReading {
    /// `type` attribute: `text`, `checkbox`, `range`, or empty.
    pub input_type: String,
    /// `.value`, as text.
    pub value: String,
    /// `.checked` for a checkbox or switch.
    pub checked: bool,
}

/// Build the `invoke_action` payload for one control reading.
///
/// `params` is `data-gr-payload-{event}` (space-separated names). An empty
/// list returns `None`. One name is filled from the control: a checkbox or
/// switch sends a bool, a whole number sends an integer, any other number
/// sends a float, and other controls send the string. More than one name is
/// an error.
///
/// # Errors
///
/// `params` lists more than one name.
pub fn payload_from_control(
    params: &str,
    reading: &ControlReading,
) -> Result<Option<JsonValue>, HtmlError> {
    let names: Vec<&str> = params.split_whitespace().collect();
    if names.is_empty() {
        return Ok(None);
    }
    if names.len() != 1 {
        return Err(HtmlError::render(
            "hydration sends one control value; this event lists more than one payload param",
        ));
    }
    let value = control_json(reading);
    let mut map = JsonMap::new();
    map.insert(names[0].to_string(), value);
    Ok(Some(JsonValue::Object(map)))
}

fn control_json(reading: &ControlReading) -> JsonValue {
    let kind = reading.input_type.to_ascii_lowercase();
    if kind == "checkbox" || kind == "radio" {
        return JsonValue::Bool(reading.checked);
    }
    if (kind == "range" || kind == "number")
        && let Ok(number) = reading.value.parse::<f64>()
    {
        if number.is_finite() && (number - number.round()).abs() < 1e-9 && number.abs() < 1e15 {
            return JsonValue::Number(Number::from(number.round() as i64));
        }
        if let Some(number) = Number::from_f64(number) {
            return JsonValue::Number(number);
        }
    }
    JsonValue::String(reading.value.clone())
}

/// Diff two body fragments and their authored CSS.
///
/// `old_body` and `new_body` are the markup inside `#gr-root`, not a full
/// document. Rules are the authored CSS only; a difference becomes
/// [`DomPatch::SetRules`] with the full stylesheet.
///
/// # Errors
///
/// Either fragment is not the HTML this renderer writes.
pub fn diff_fragments(
    old_body: &str,
    old_rules: &str,
    new_body: &str,
    new_rules: &str,
) -> Result<Vec<DomPatch>, HtmlError> {
    let old_nodes = parse_fragment(old_body)?;
    let new_nodes = parse_fragment(new_body)?;
    let mut patches = match diff_siblings(&old_nodes, &new_nodes, None) {
        Ok(patches) => patches,
        Err(Rebuild) => vec![DomPatch::SetInner {
            key: None,
            html: new_body.to_string(),
        }],
    };
    if old_rules != new_rules {
        patches.push(DomPatch::SetRules {
            css: stylesheet(new_rules),
        });
    }
    Ok(patches)
}

/// A parsed page. The root is `#gr-root` (or the element with `data-gr-hydrate`).
#[derive(Clone, Debug)]
pub struct HtmlDom {
    root: Elem,
    style: String,
}

impl HtmlDom {
    /// Parse a document produced by [`super::render_str`].
    ///
    /// # Errors
    ///
    /// The markup is not well-formed, or it has no page root.
    pub fn parse(html: &str) -> Result<Self, HtmlError> {
        let nodes = parse_fragment(html)?;
        let root = find_root(&nodes).ok_or_else(|| {
            HtmlError::render("hydration found no #gr-root or data-gr-hydrate element")
        })?;
        let style = find_style(&nodes).unwrap_or_default();
        Ok(Self {
            root: root.clone(),
            style,
        })
    }

    /// Markup inside the page root, as parsed.
    pub fn inner(&self) -> &str {
        &self.root.raw_inner
    }

    /// Text of the first `<style>` element.
    pub fn style_text(&self) -> &str {
        &self.style
    }

    /// `data-gr-hydrate` on the page root.
    pub fn hydrate(&self) -> Option<&str> {
        self.root.attr("data-gr-hydrate")
    }

    /// `data-gr-glyph` on the page root.
    pub fn glyph(&self) -> Option<&str> {
        self.root.attr("data-gr-glyph")
    }

    /// Set `data-gr-hydrate` on the page root.
    pub fn set_hydrate(&mut self, value: &str) {
        self.root.set_attr("data-gr-hydrate", Some(value));
    }

    /// Significant text of the keyed element.
    pub fn text(&self, key: &str) -> Option<String> {
        self.find(key).map(|elem| elem.significant_text())
    }

    /// Attribute on the keyed element.
    pub fn attr(&self, key: &str, name: &str) -> Option<&str> {
        self.find(key).and_then(|elem| elem.attr(name))
    }

    /// Whether `key` is in the tree.
    pub fn has_key(&self, key: &str) -> bool {
        self.find(key).is_some()
    }

    /// Attribute on the `data-gr-control` node inside `key`.
    pub fn control_attr(&self, key: &str, control: &str, name: &str) -> Option<&str> {
        self.find(key)
            .and_then(|elem| find_control(elem, control))
            .and_then(|elem| elem.attr(name))
    }

    /// Whether that control has a boolean attribute (`checked`, `disabled`).
    pub fn control_flag(&self, key: &str, control: &str, name: &str) -> bool {
        self.find(key)
            .and_then(|elem| find_control(elem, control))
            .is_some_and(|elem| elem.has_attr(name))
    }

    /// Keys in tree order.
    pub fn keys(&self) -> Vec<String> {
        let mut keys = Vec::new();
        collect_keys(&self.root, &mut keys);
        keys
    }

    /// The event declared on the node whose `data-gr-target-{event}` is `target`.
    ///
    /// The payload is `None`. A change event fills it from the control.
    pub fn event_by_target(&self, event: &str, target: &str) -> Option<DomEvent> {
        let name = format!("data-gr-target-{event}");
        self.find_where(&name, target)
            .map(|elem| event_from_elem(elem, event))
    }

    /// The event declared on `key`.
    pub fn event_by_key(&self, event: &str, key: &str) -> Option<DomEvent> {
        self.find(key).map(|elem| event_from_elem(elem, event))
    }

    /// Apply `patches` to this tree.
    ///
    /// # Errors
    ///
    /// A patch names a missing key, or inserted HTML does not parse.
    pub fn apply(&mut self, patches: &[DomPatch]) -> Result<(), HtmlError> {
        for patch in patches {
            apply_patch(&mut self.root, &mut self.style, patch)?;
        }
        Ok(())
    }

    fn find(&self, key: &str) -> Option<&Elem> {
        find_key(&self.root, key)
    }

    fn find_where(&self, attr: &str, value: &str) -> Option<&Elem> {
        find_attr(&self.root, attr, value)
    }
}

fn event_from_elem(elem: &Elem, event: &str) -> DomEvent {
    DomEvent {
        key: elem.key().unwrap_or("").to_string(),
        name: event.to_string(),
        action_id: elem
            .attr(&format!("data-gr-on-{event}"))
            .unwrap_or("")
            .to_string(),
        target: elem
            .attr(&format!("data-gr-target-{event}"))
            .unwrap_or("")
            .to_string(),
        payload: None,
    }
}

struct Rebuild;

#[derive(Clone, Debug)]
struct Elem {
    tag: String,
    attrs: Vec<(String, Option<String>)>,
    children: Vec<Child>,
    raw_outer: String,
    raw_inner: String,
}

#[derive(Clone, Debug)]
enum Child {
    Text(String),
    Elem(Elem),
}

impl Elem {
    fn key(&self) -> Option<&str> {
        self.attr("data-gr-key")
    }

    fn control(&self) -> Option<&str> {
        self.attr("data-gr-control")
    }

    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find_map(|(attr, value)| (attr == name).then(|| value.as_deref().unwrap_or("")))
    }

    fn has_attr(&self, name: &str) -> bool {
        self.attrs.iter().any(|(attr, _)| attr == name)
    }

    fn set_attr(&mut self, name: &str, value: Option<&str>) {
        if let Some(value) = value {
            if let Some(slot) = self.attrs.iter_mut().find(|(attr, _)| attr == name) {
                slot.1 = Some(value.to_string());
            } else {
                self.attrs.push((name.to_string(), Some(value.to_string())));
            }
        } else {
            self.attrs.retain(|(attr, _)| attr != name);
        }
    }

    fn elements(&self) -> Vec<&Elem> {
        self.children
            .iter()
            .filter_map(|child| match child {
                Child::Elem(elem) => Some(elem),
                Child::Text(_) => None,
            })
            .collect()
    }

    fn significant_text(&self) -> String {
        let mut text = String::new();
        let preserve_ws = self.tag == "textarea";
        for child in &self.children {
            if let Child::Text(value) = child
                && (preserve_ws || !value.trim().is_empty())
            {
                text.push_str(value);
            }
        }
        text
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Ident {
    Key(String),
    Slot(String),
}

fn signature(elem: &Elem) -> String {
    format!(
        "{}|{}|{}|{}",
        elem.tag,
        elem.control().unwrap_or(""),
        elem.attr("class").unwrap_or(""),
        elem.attr("type").unwrap_or("")
    )
}

fn identify(elements: &[&Elem]) -> Vec<Ident> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    elements
        .iter()
        .map(|elem| match elem.key() {
            Some(key) => Ident::Key(key.to_string()),
            None => {
                let sig = signature(elem);
                let n = seen.entry(sig.clone()).or_insert(0);
                let id = Ident::Slot(format!("{sig}#{n}"));
                *n += 1;
                id
            }
        })
        .collect()
}

fn diff_siblings(
    old: &[Child],
    new: &[Child],
    parent: Option<&str>,
) -> Result<Vec<DomPatch>, Rebuild> {
    let old_elems = element_slice(old);
    let new_elems = element_slice(new);
    diff_elements(&old_elems, &new_elems, parent)
}

fn element_slice(children: &[Child]) -> Vec<&Elem> {
    children
        .iter()
        .filter_map(|child| match child {
            Child::Elem(elem) => Some(elem),
            Child::Text(_) => None,
        })
        .collect()
}

fn diff_elements(
    old: &[&Elem],
    new: &[&Elem],
    parent: Option<&str>,
) -> Result<Vec<DomPatch>, Rebuild> {
    let old_ids = identify(old);
    let new_ids = identify(new);
    if slots_need_rebuild(&old_ids, &new_ids) {
        return Err(Rebuild);
    }
    let surviving: HashSet<&str> = old_ids
        .iter()
        .filter_map(|id| match id {
            Ident::Key(key) => Some(key.as_str()),
            Ident::Slot(_) => None,
        })
        .filter(|key| {
            new_ids
                .iter()
                .any(|id| matches!(id, Ident::Key(other) if other == key))
        })
        .collect();

    let mut patches = Vec::new();
    let mut old_slot = 0usize;
    for (new_i, new_el) in new.iter().enumerate() {
        if new_el.key().is_some() {
            continue;
        }
        while old.get(old_slot).is_some_and(|elem| elem.key().is_some()) {
            old_slot += 1;
        }
        let Some(old_el) = old.get(old_slot) else {
            return Err(Rebuild);
        };
        let step = step_for(new_el, new_i);
        let owner = parent.unwrap_or("");
        if owner.is_empty() {
            return Err(Rebuild);
        }
        patches.extend(diff_unkeyed(old_el, new_el, owner, &[step])?);
        old_slot += 1;
    }

    for old_el in old {
        let Some(key) = old_el.key() else {
            continue;
        };
        if surviving.contains(key) {
            continue;
        }
        patches.push(DomPatch::Remove {
            key: key.to_string(),
        });
    }

    for (new_i, new_el) in new.iter().enumerate() {
        let Some(key) = new_el.key() else {
            continue;
        };
        if surviving.contains(key) {
            let old_i = old
                .iter()
                .position(|elem| elem.key() == Some(key))
                .expect("surviving key");
            patches.extend(diff_keyed(old[old_i], new_el)?);
            continue;
        }
        patches.push(DomPatch::Insert {
            parent: parent.map(str::to_string),
            before: next_surviving(new, new_i, &surviving),
            html: new_el.raw_outer.clone(),
        });
    }

    let old_keys = key_order(old);
    let new_keys = key_order(new);
    if old_keys != new_keys {
        for (new_i, new_el) in new.iter().enumerate() {
            let Some(key) = new_el.key() else {
                continue;
            };
            if !surviving.contains(key) {
                continue;
            }
            patches.push(DomPatch::Move {
                key: key.to_string(),
                parent: parent.map(str::to_string),
                before: next_key(new, new_i),
            });
        }
    }
    Ok(patches)
}

fn slots_need_rebuild(old: &[Ident], new: &[Ident]) -> bool {
    let old_slots: Vec<&Ident> = old
        .iter()
        .filter(|id| matches!(id, Ident::Slot(_)))
        .collect();
    let new_slots: Vec<&Ident> = new
        .iter()
        .filter(|id| matches!(id, Ident::Slot(_)))
        .collect();
    if old_slots != new_slots {
        return true;
    }
    let common: HashSet<&Ident> = old.iter().filter(|id| new.contains(*id)).collect();
    let old_common: Vec<&Ident> = old.iter().filter(|id| common.contains(id)).collect();
    let new_common: Vec<&Ident> = new.iter().filter(|id| common.contains(id)).collect();
    if old_common == new_common {
        return false;
    }
    for key in old.iter().filter(|id| matches!(id, Ident::Key(_))) {
        if !common.contains(key) {
            continue;
        }
        let old_before = slots_before(old, key);
        let new_before = slots_before(new, key);
        if old_before != new_before {
            return true;
        }
    }
    false
}

fn slots_before<'a>(ids: &'a [Ident], key: &'a Ident) -> Vec<&'a Ident> {
    ids.iter()
        .take_while(|id| *id != key)
        .filter(|id| matches!(id, Ident::Slot(_)))
        .collect()
}

fn next_surviving(new: &[&Elem], index: usize, surviving: &HashSet<&str>) -> Option<String> {
    new.iter().skip(index + 1).find_map(|elem| {
        elem.key()
            .filter(|key| surviving.contains(key))
            .map(str::to_string)
    })
}

fn next_key(new: &[&Elem], index: usize) -> Option<String> {
    new.iter()
        .skip(index + 1)
        .find_map(|elem| elem.key().map(str::to_string))
}

fn key_order(elements: &[&Elem]) -> Vec<String> {
    elements
        .iter()
        .filter_map(|elem| elem.key().map(str::to_string))
        .collect()
}

fn step_for(elem: &Elem, index: usize) -> DomStep {
    match elem.control() {
        Some(name) => DomStep::Control(name.to_string()),
        None => DomStep::Child(u32::try_from(index).unwrap_or(u32::MAX)),
    }
}

fn diff_keyed(old: &Elem, new: &Elem) -> Result<Vec<DomPatch>, Rebuild> {
    let Some(key) = new.key() else {
        return Err(Rebuild);
    };
    let key = key.to_string();
    if old.tag != new.tag {
        return Ok(vec![DomPatch::Replace {
            key,
            html: new.raw_outer.clone(),
        }]);
    }
    let mut patches = diff_attrs(old, new, &key, &[]);
    let old_text = old.significant_text();
    let new_text = new.significant_text();
    let old_elems = old.elements();
    let new_elems = new.elements();
    if old_text != new_text && (!old_elems.is_empty() || !new_elems.is_empty()) {
        patches.push(DomPatch::SetInner {
            key: Some(key),
            html: new.raw_inner.clone(),
        });
        return Ok(patches);
    }
    if old_text != new_text {
        patches.push(DomPatch::SetText {
            key: key.clone(),
            path: Vec::new(),
            text: new_text,
        });
    }
    match diff_elements(&old_elems, &new_elems, Some(&key)) {
        Ok(children) => patches.extend(children),
        Err(Rebuild) => patches.push(DomPatch::SetInner {
            key: Some(key),
            html: new.raw_inner.clone(),
        }),
    }
    Ok(patches)
}

fn diff_unkeyed(
    old: &Elem,
    new: &Elem,
    owner: &str,
    path: &[DomStep],
) -> Result<Vec<DomPatch>, Rebuild> {
    if old.tag != new.tag {
        return Err(Rebuild);
    }
    let mut patches = diff_attrs(old, new, owner, path);
    let old_text = old.significant_text();
    let new_text = new.significant_text();
    let old_elems = old.elements();
    let new_elems = new.elements();
    if old_text != new_text {
        if old_elems.is_empty() && new_elems.is_empty() {
            patches.push(DomPatch::SetText {
                key: owner.to_string(),
                path: path.to_vec(),
                text: new_text,
            });
        } else {
            return Err(Rebuild);
        }
    }
    if identify(&old_elems) != identify(&new_elems) {
        return Err(Rebuild);
    }
    for (index, (old_el, new_el)) in old_elems.iter().zip(new_elems.iter()).enumerate() {
        let mut child_path = path.to_vec();
        child_path.push(step_for(new_el, index));
        patches.extend(diff_unkeyed(old_el, new_el, owner, &child_path)?);
    }
    Ok(patches)
}

fn diff_attrs(old: &Elem, new: &Elem, key: &str, path: &[DomStep]) -> Vec<DomPatch> {
    let mut patches = Vec::new();
    let old_map: HashMap<&str, Option<&str>> = old
        .attrs
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_deref()))
        .collect();
    let new_names: HashSet<&str> = new.attrs.iter().map(|(name, _)| name.as_str()).collect();
    for (name, value) in &new.attrs {
        let next = value.as_deref();
        if old_map.get(name.as_str()).copied() != Some(next) {
            patches.push(DomPatch::SetAttr {
                key: key.to_string(),
                path: path.to_vec(),
                name: name.clone(),
                value: value.clone(),
            });
        }
    }
    for (name, _) in &old.attrs {
        if !new_names.contains(name.as_str()) {
            patches.push(DomPatch::SetAttr {
                key: key.to_string(),
                path: path.to_vec(),
                name: name.clone(),
                value: None,
            });
        }
    }
    patches
}

fn apply_patch(root: &mut Elem, style: &mut String, patch: &DomPatch) -> Result<(), HtmlError> {
    match patch {
        DomPatch::SetText { key, path, text } => {
            let elem = locate_mut(root, key, path)?;
            elem.children = vec![Child::Text(text.clone())];
        }
        DomPatch::SetAttr {
            key,
            path,
            name,
            value,
        } => {
            let elem = locate_mut(root, key, path)?;
            elem.set_attr(name, value.as_deref());
        }
        DomPatch::Insert {
            parent,
            before,
            html,
        } => {
            let parent = match parent {
                Some(key) => locate_mut(root, key, &[])?,
                None => root,
            };
            let elem = one_element(html)?;
            insert_elem(parent, before.as_deref(), elem);
        }
        DomPatch::Remove { key } => {
            if !remove_key(root, key) {
                return Err(HtmlError::render(format!(
                    "hydration cannot remove missing key '{key}'"
                )));
            }
        }
        DomPatch::Move {
            key,
            parent,
            before,
        } => {
            let elem = take_key(root, key).ok_or_else(|| {
                HtmlError::render(format!("hydration cannot move missing key '{key}'"))
            })?;
            let parent = match parent {
                Some(key) => locate_mut(root, key, &[])?,
                None => root,
            };
            insert_elem(parent, before.as_deref(), elem);
        }
        DomPatch::Replace { key, html } => {
            let elem = one_element(html)?;
            if !replace_key(root, key, elem) {
                return Err(HtmlError::render(format!(
                    "hydration cannot replace missing key '{key}'"
                )));
            }
        }
        DomPatch::SetInner { key, html } => {
            let parent = match key {
                Some(key) => locate_mut(root, key, &[])?,
                None => root,
            };
            parent.children = parse_fragment(html)?;
            parent.raw_inner = html.clone();
        }
        DomPatch::SetRules { css } => {
            *style = css.clone();
        }
    }
    Ok(())
}

fn one_element(html: &str) -> Result<Elem, HtmlError> {
    let nodes = parse_fragment(html)?;
    let mut elems = Vec::new();
    for node in nodes {
        if let Child::Elem(elem) = node {
            elems.push(elem);
        } else if let Child::Text(text) = &node
            && !text.trim().is_empty()
        {
            return Err(HtmlError::render(
                "hydration insert was not a single element",
            ));
        }
    }
    if elems.len() != 1 {
        return Err(HtmlError::render(
            "hydration insert was not a single element",
        ));
    }
    Ok(elems.remove(0))
}

fn insert_elem(parent: &mut Elem, before: Option<&str>, elem: Elem) {
    if let Some(before) = before
        && let Some(index) = parent.children.iter().position(
            |child| matches!(child, Child::Elem(existing) if existing.key() == Some(before)),
        )
    {
        parent.children.insert(index, Child::Elem(elem));
        return;
    }
    parent.children.push(Child::Elem(elem));
}

fn locate_mut<'a>(
    root: &'a mut Elem,
    key: &str,
    path: &[DomStep],
) -> Result<&'a mut Elem, HtmlError> {
    let elem = find_key_mut(root, key)
        .ok_or_else(|| HtmlError::render(format!("hydration cannot find data-gr-key '{key}'")))?;
    walk_mut(elem, path, key)
}

fn walk_mut<'a>(
    elem: &'a mut Elem,
    path: &[DomStep],
    key: &str,
) -> Result<&'a mut Elem, HtmlError> {
    if path.is_empty() {
        return Ok(elem);
    }
    match &path[0] {
        DomStep::Child(index) => {
            let mut seen = 0u32;
            for child in &mut elem.children {
                if let Child::Elem(child) = child {
                    if seen == *index {
                        return walk_mut(child, &path[1..], key);
                    }
                    seen += 1;
                }
            }
            Err(HtmlError::render(format!(
                "hydration path missed child {index} under '{key}'"
            )))
        }
        DomStep::Control(name) => {
            let name = name.clone();
            let child = find_control_index(elem, &name).ok_or_else(|| {
                HtmlError::render(format!(
                    "hydration path missed data-gr-control '{name}' under '{key}'"
                ))
            })?;
            walk_control(elem, child, &path[1..], key)
        }
    }
}

fn walk_control<'a>(
    elem: &'a mut Elem,
    index: usize,
    path: &[DomStep],
    key: &str,
) -> Result<&'a mut Elem, HtmlError> {
    let Child::Elem(child) = &mut elem.children[index] else {
        return Err(HtmlError::render(format!(
            "hydration path missed a control under '{key}'"
        )));
    };
    walk_mut(child, path, key)
}

fn find_control_index(elem: &Elem, name: &str) -> Option<usize> {
    elem.children.iter().position(|child| {
        matches!(child, Child::Elem(inner) if inner.key().is_none() && inner.control() == Some(name))
    })
}

fn remove_key(elem: &mut Elem, key: &str) -> bool {
    let index = elem
        .children
        .iter()
        .position(|child| matches!(child, Child::Elem(inner) if inner.key() == Some(key)));
    if let Some(index) = index {
        elem.children.remove(index);
        return true;
    }
    for child in &mut elem.children {
        if let Child::Elem(inner) = child
            && remove_key(inner, key)
        {
            return true;
        }
    }
    false
}

fn take_key(elem: &mut Elem, key: &str) -> Option<Elem> {
    let index = elem
        .children
        .iter()
        .position(|child| matches!(child, Child::Elem(inner) if inner.key() == Some(key)));
    if let Some(index) = index {
        let Child::Elem(found) = elem.children.remove(index) else {
            return None;
        };
        return Some(found);
    }
    for child in &mut elem.children {
        if let Child::Elem(inner) = child
            && let Some(found) = take_key(inner, key)
        {
            return Some(found);
        }
    }
    None
}

fn replace_key(elem: &mut Elem, key: &str, replacement: Elem) -> bool {
    for child in &mut elem.children {
        let Child::Elem(inner) = child else {
            continue;
        };
        if inner.key() == Some(key) {
            *inner = replacement;
            return true;
        }
        if replace_key(inner, key, replacement.clone()) {
            return true;
        }
    }
    false
}

fn find_key<'a>(elem: &'a Elem, key: &str) -> Option<&'a Elem> {
    if elem.key() == Some(key) {
        return Some(elem);
    }
    for child in elem.elements() {
        if let Some(found) = find_key(child, key) {
            return Some(found);
        }
    }
    None
}

fn find_key_mut<'a>(elem: &'a mut Elem, key: &str) -> Option<&'a mut Elem> {
    if elem.key() == Some(key) {
        return Some(elem);
    }
    for child in &mut elem.children {
        if let Child::Elem(inner) = child
            && let Some(found) = find_key_mut(inner, key)
        {
            return Some(found);
        }
    }
    None
}

fn find_control<'a>(elem: &'a Elem, name: &str) -> Option<&'a Elem> {
    for child in elem.elements() {
        if child.key().is_some() {
            continue;
        }
        if child.control() == Some(name) {
            return Some(child);
        }
        if let Some(found) = find_control(child, name) {
            return Some(found);
        }
    }
    None
}

fn find_attr<'a>(elem: &'a Elem, name: &str, value: &str) -> Option<&'a Elem> {
    if elem.attr(name) == Some(value) && elem.key().is_some() {
        return Some(elem);
    }
    for child in elem.elements() {
        if let Some(found) = find_attr(child, name, value) {
            return Some(found);
        }
    }
    None
}

fn find_root(nodes: &[Child]) -> Option<&Elem> {
    for node in nodes {
        let Child::Elem(elem) = node else {
            continue;
        };
        if elem.attr("id") == Some("gr-root") || elem.has_attr("data-gr-hydrate") {
            return Some(elem);
        }
        if let Some(found) = find_root_elem(elem) {
            return Some(found);
        }
    }
    None
}

fn find_root_elem(elem: &Elem) -> Option<&Elem> {
    for child in elem.elements() {
        if child.attr("id") == Some("gr-root") || child.has_attr("data-gr-hydrate") {
            return Some(child);
        }
        if let Some(found) = find_root_elem(child) {
            return Some(found);
        }
    }
    None
}

fn find_style(nodes: &[Child]) -> Option<String> {
    for node in nodes {
        let Child::Elem(elem) = node else {
            continue;
        };
        if let Some(style) = find_style_elem(elem) {
            return Some(style);
        }
    }
    None
}

fn find_style_elem(elem: &Elem) -> Option<String> {
    if elem.tag == "style" {
        return Some(elem.raw_inner.clone());
    }
    for child in elem.elements() {
        if let Some(style) = find_style_elem(child) {
            return Some(style);
        }
    }
    None
}

fn collect_keys(elem: &Elem, keys: &mut Vec<String>) {
    if let Some(key) = elem.key() {
        keys.push(key.to_string());
    }
    for child in elem.elements() {
        collect_keys(child, keys);
    }
}

struct Parser<'a> {
    src: &'a str,
    i: usize,
}

fn parse_fragment(html: &str) -> Result<Vec<Child>, HtmlError> {
    let mut parser = Parser { src: html, i: 0 };
    parser.nodes(None)
}

impl<'a> Parser<'a> {
    fn nodes(&mut self, stop: Option<&str>) -> Result<Vec<Child>, HtmlError> {
        let mut children = Vec::new();
        while self.i < self.src.len() {
            if let Some(stop) = stop
                && self.starts_with("</")
                && self.closing_is(stop)
            {
                break;
            }
            if self.starts_with("<!--") {
                self.skip_comment()?;
                continue;
            }
            if self.starts_with("<!") {
                self.skip_declaration()?;
                continue;
            }
            if self.peek() == Some('<') {
                if self.starts_with("</") {
                    return Err(self.error("unexpected closing tag"));
                }
                children.push(Child::Elem(self.element()?));
                continue;
            }
            let text = self.text_until_tag();
            if !text.is_empty() {
                children.push(Child::Text(text));
            }
        }
        Ok(children)
    }

    fn element(&mut self) -> Result<Elem, HtmlError> {
        let start = self.i;
        self.bump('<')?;
        let tag = self.tag_name()?;
        let attrs = self.attrs()?;
        let self_closing = self.consume_slash();
        self.skip_ws();
        self.bump('>')?;
        let void = self_closing || is_void(&tag);
        let (children, raw_inner) = if void {
            (Vec::new(), String::new())
        } else if is_raw(&tag) {
            let raw = self.raw_until_close(&tag)?;
            (vec![Child::Text(raw.clone())], raw)
        } else {
            let inner_start = self.i;
            let children = self.nodes(Some(&tag))?;
            let raw_inner = self.src[inner_start..self.i].to_string();
            if !self.closing_is(&tag) {
                return Err(self.error(format!("unclosed <{tag}>")));
            }
            self.bump('<')?;
            self.bump('/')?;
            let _ = self.tag_name()?;
            self.skip_ws();
            self.bump('>')?;
            (children, raw_inner)
        };
        Ok(Elem {
            tag,
            attrs,
            children,
            raw_outer: self.src[start..self.i].to_string(),
            raw_inner,
        })
    }

    fn raw_until_close(&mut self, tag: &str) -> Result<String, HtmlError> {
        let close = format!("</{tag}");
        let lower = self.src[self.i..].to_ascii_lowercase();
        let Some(at) = lower.find(&close) else {
            return Err(self.error(format!("unclosed <{tag}>")));
        };
        let raw = self.src[self.i..self.i + at].to_string();
        self.i += at;
        self.bump('<')?;
        self.bump('/')?;
        let _ = self.tag_name()?;
        self.skip_ws();
        self.bump('>')?;
        Ok(raw)
    }

    fn attrs(&mut self) -> Result<Vec<(String, Option<String>)>, HtmlError> {
        let mut attrs = Vec::new();
        loop {
            self.skip_ws();
            match self.peek() {
                Some('>' | '/') | None => break,
                Some(ch) if ch.is_ascii_alphabetic() || ch == '_' || ch == ':' => {}
                Some(_) => return Err(self.error("malformed attribute")),
            }
            let name = self.attr_name()?;
            self.skip_ws();
            if self.peek() == Some('=') {
                self.i += 1;
                self.skip_ws();
                let value = self.attr_value()?;
                attrs.push((name, Some(value)));
            } else {
                attrs.push((name, Some(String::new())));
            }
        }
        Ok(attrs)
    }

    fn attr_value(&mut self) -> Result<String, HtmlError> {
        match self.peek() {
            Some('"') => {
                self.i += 1;
                let raw = self.until('"')?;
                Ok(decode_entities(&raw))
            }
            Some('\'') => {
                self.i += 1;
                let raw = self.until('\'')?;
                Ok(decode_entities(&raw))
            }
            Some(_) => {
                let start = self.i;
                while let Some(ch) = self.peek() {
                    if ch.is_whitespace() || ch == '>' || ch == '/' {
                        break;
                    }
                    self.i += ch.len_utf8();
                }
                Ok(decode_entities(&self.src[start..self.i]))
            }
            None => Err(self.error("truncated attribute")),
        }
    }

    fn text_until_tag(&mut self) -> String {
        let start = self.i;
        while self.i < self.src.len() && self.peek() != Some('<') {
            self.i += self.peek().map(|ch| ch.len_utf8()).unwrap_or(1);
        }
        decode_entities(&self.src[start..self.i])
    }

    fn tag_name(&mut self) -> Result<String, HtmlError> {
        let start = self.i;
        let Some(first) = self.peek() else {
            return Err(self.error("missing tag name"));
        };
        if !first.is_ascii_alphabetic() {
            return Err(self.error("missing tag name"));
        }
        self.i += 1;
        while let Some(ch) = self.peek() {
            if ch.is_ascii_alphanumeric() || ch == '-' {
                self.i += 1;
            } else {
                break;
            }
        }
        Ok(self.src[start..self.i].to_ascii_lowercase())
    }

    fn attr_name(&mut self) -> Result<String, HtmlError> {
        let start = self.i;
        while let Some(ch) = self.peek() {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == ':' {
                self.i += 1;
            } else {
                break;
            }
        }
        if start == self.i {
            return Err(self.error("missing attribute name"));
        }
        Ok(self.src[start..self.i].to_ascii_lowercase())
    }

    fn closing_is(&self, tag: &str) -> bool {
        let rest = &self.src[self.i..];
        let prefix = format!("</{tag}");
        rest.len() >= prefix.len()
            && rest[..prefix.len()].eq_ignore_ascii_case(&prefix)
            && rest[prefix.len()..]
                .chars()
                .next()
                .is_some_and(|ch| ch.is_whitespace() || ch == '>')
    }

    fn skip_comment(&mut self) -> Result<(), HtmlError> {
        if let Some(at) = self.src[self.i..].find("-->") {
            self.i += at + 3;
            Ok(())
        } else {
            Err(self.error("unclosed comment"))
        }
    }

    fn skip_declaration(&mut self) -> Result<(), HtmlError> {
        if let Some(at) = self.src[self.i..].find('>') {
            self.i += at + 1;
            Ok(())
        } else {
            Err(self.error("unclosed declaration"))
        }
    }

    fn consume_slash(&mut self) -> bool {
        self.skip_ws();
        if self.peek() == Some('/') {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn until(&mut self, end: char) -> Result<String, HtmlError> {
        let start = self.i;
        while let Some(ch) = self.peek() {
            self.i += ch.len_utf8();
            if ch == end {
                return Ok(self.src[start..self.i - end.len_utf8()].to_string());
            }
        }
        Err(self.error("truncated quoted value"))
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(|ch| ch.is_whitespace()) {
            self.i += self.peek().map(|ch| ch.len_utf8()).unwrap_or(1);
        }
    }

    fn bump(&mut self, expected: char) -> Result<(), HtmlError> {
        if self.peek() == Some(expected) {
            self.i += expected.len_utf8();
            Ok(())
        } else {
            Err(self.error(format!("expected '{expected}'")))
        }
    }

    fn starts_with(&self, prefix: &str) -> bool {
        self.src[self.i..].starts_with(prefix)
    }

    fn peek(&self) -> Option<char> {
        self.src[self.i..].chars().next()
    }

    fn error(&self, message: impl Into<String>) -> HtmlError {
        HtmlError::render(format!("html parse at byte {}: {}", self.i, message.into()))
    }
}

fn is_void(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

fn is_raw(tag: &str) -> bool {
    tag == "script" || tag == "style"
}

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if let Some(end) = rest.find(';') {
            let token = &rest[1..end];
            if let Some(ch) = named_entity(token).or_else(|| numeric_entity(token)) {
                out.push(ch);
                rest = &rest[end + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

fn named_entity(token: &str) -> Option<char> {
    match token {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => None,
    }
}

fn numeric_entity(token: &str) -> Option<char> {
    let hex = token.strip_prefix('#')?;
    let code = if let Some(hex) = hex.strip_prefix('x').or_else(|| hex.strip_prefix('X')) {
        u32::from_str_radix(hex, 16).ok()?
    } else {
        hex.parse().ok()?
    };
    char::from_u32(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(html: &str) -> HtmlDom {
        HtmlDom::parse(&format!(
            "<div id=\"gr-root\" data-gr-hydrate=\"pending\">{html}</div>"
        ))
        .expect("parse")
    }

    #[test]
    fn text_patch_keeps_the_element() {
        let old = r#"<p data-gr-key="value">Count: 0</p>"#;
        let new = r#"<p data-gr-key="value">Count: 1</p>"#;
        let patches = diff_fragments(old, "", new, "").expect("diff");
        assert!(patches.iter().any(|patch| matches!(
            patch,
            DomPatch::SetText { key, text, .. } if key == "value" && text == "Count: 1"
        )));
        assert!(
            !patches
                .iter()
                .any(|patch| matches!(patch, DomPatch::Remove { .. } | DomPatch::Replace { .. }))
        );
        let mut dom = body(old);
        dom.apply(&patches).expect("apply");
        assert_eq!(dom.text("value").as_deref(), Some("Count: 1"));
        assert!(dom.has_key("value"));
    }

    #[test]
    fn insert_and_remove_a_keyed_sibling() {
        let old = r#"<p data-gr-key="a">A</p><p data-gr-key="b">B</p>"#;
        let new = r#"<p data-gr-key="a">A</p><p data-gr-key="c">C</p><p data-gr-key="b">B</p>"#;
        let patches = diff_fragments(old, "", new, "").expect("diff");
        assert!(patches.iter().any(|patch| matches!(patch, DomPatch::Insert { html, .. } if html.contains("data-gr-key=\"c\""))));
        let mut dom = body(old);
        dom.apply(&patches).expect("apply");
        assert_eq!(
            dom.keys()
                .into_iter()
                .filter(|key| key != "gr-root")
                .collect::<Vec<_>>(),
            vec!["a".to_string(), "c".to_string(), "b".to_string()]
        );
        let back = diff_fragments(new, "", old, "").expect("diff");
        dom.apply(&back).expect("remove");
        assert!(!dom.has_key("c"));
        assert!(dom.has_key("b"));
    }

    #[test]
    fn reorder_keyed_siblings() {
        let old = r#"<p data-gr-key="a">A</p><p data-gr-key="b">B</p>"#;
        let new = r#"<p data-gr-key="b">B</p><p data-gr-key="a">A</p>"#;
        let patches = diff_fragments(old, "", new, "").expect("diff");
        let mut dom = body(old);
        dom.apply(&patches).expect("apply");
        let keys: Vec<_> = dom
            .keys()
            .into_iter()
            .filter(|key| key == "a" || key == "b")
            .collect();
        assert_eq!(keys, vec!["b".to_string(), "a".to_string()]);
    }

    #[test]
    fn control_value_and_checked_patch_in_place() {
        let old = r#"<label data-gr-key="field"><input type="text" data-gr-control="input" value="Ada"></label>"#;
        let new = r#"<label data-gr-key="field"><input type="text" data-gr-control="input" value="Bo"></label>"#;
        let patches = diff_fragments(old, "", new, "").expect("diff");
        assert!(patches.iter().any(|patch| matches!(
            patch,
            DomPatch::SetAttr { name, value: Some(value), path, .. }
                if name == "value" && value == "Bo" && matches!(path.first(), Some(DomStep::Control(control)) if control == "input")
        )));
        let mut dom = body(old);
        dom.apply(&patches).expect("apply");
        assert_eq!(dom.control_attr("field", "input", "value"), Some("Bo"));

        let off =
            r#"<label data-gr-key="power"><input type="checkbox" data-gr-control="input"></label>"#;
        let on = r#"<label data-gr-key="power"><input type="checkbox" data-gr-control="input" checked="checked"></label>"#;
        let patches = diff_fragments(off, "", on, "").expect("diff");
        let mut dom = body(off);
        dom.apply(&patches).expect("apply");
        assert!(dom.control_flag("power", "input", "checked"));
    }

    #[test]
    fn rules_become_a_stylesheet_patch() {
        let patches = diff_fragments(
            "<p data-gr-key=\"a\">A</p>",
            "",
            "<p data-gr-key=\"a\">A</p>",
            "x { color: red; }\n",
        )
        .expect("diff");
        let DomPatch::SetRules { css } = patches.last().expect("rules") else {
            panic!("expected rules");
        };
        assert!(css.contains("x { color: red; }"));
        assert!(css.contains("--gr-bg"));
    }

    #[test]
    fn checkbox_payload_is_a_bool() {
        let payload = payload_from_control(
            "value",
            &ControlReading {
                input_type: "checkbox".into(),
                value: "on".into(),
                checked: true,
            },
        )
        .expect("payload")
        .expect("some");
        assert_eq!(payload, serde_json::json!({ "value": true }));
    }
}
