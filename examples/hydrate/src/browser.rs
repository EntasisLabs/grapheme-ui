//! Attach the live session to a document. wasm32 only. No WebGPU.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use grapheme_ui::html::{
    ControlReading, DomEvent, DomPatch, DomStep, HtmlSession, RenderOptions, payload_from_control,
};
use js_sys::Reflect;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{Document, Element, Event, Node, NodeList};

struct Live {
    session: HtmlSession,
    document: Document,
    bound: HashSet<String>,
}

thread_local! {
    static LIVE: RefCell<Option<Live>> = const { RefCell::new(None) };
    static PAINTING: Cell<bool> = const { Cell::new(false) };
}

pub fn hydrate(source: &str) -> Result<(), JsValue> {
    let window = web_sys::window().ok_or_else(|| js_err("hydration found no window"))?;
    let document = window
        .document()
        .ok_or_else(|| js_err("hydration found no document"))?;
    hydrate_in(&document, source)
}

pub fn hydrate_in(document: &Document, source: &str) -> Result<(), JsValue> {
    console_error_panic_hook::set_once();
    let root = page_root(document)?;
    if root.get_attribute("data-gr-hydrate").as_deref() == Some("done") {
        return Err(js_err("page is already hydrated"));
    }
    let source = program_source(document, source)?;
    let glyph = root.get_attribute("data-gr-glyph");
    let glyph = glyph.as_deref().filter(|glyph| !glyph.is_empty());
    let mut options = RenderOptions::default();
    options.meta.canonical = canonical_url(document)?;
    // The session's first render is the static page. Patches start from that
    // tree, not from the browser's serialized HTML, which would rewrite
    // attributes the parser normalized.
    let session = HtmlSession::open_with(&source, None, glyph, &options).map_err(html_err)?;
    LIVE.with(|slot| {
        *slot.borrow_mut() = Some(Live {
            session,
            document: document.clone(),
            bound: HashSet::new(),
        });
    });
    ensure_listeners(document)?;
    root.set_attribute("data-gr-hydrate", "done")?;
    let _ = root.remove_attribute("data-gr-error");
    Ok(())
}

fn canonical_url(document: &Document) -> Result<Option<String>, JsValue> {
    let Some(link) = document.query_selector("link[rel=\"canonical\"]")? else {
        return Ok(None);
    };
    Ok(link
        .get_attribute("href")
        .filter(|href| !href.trim().is_empty()))
}

fn program_source(document: &Document, source: &str) -> Result<String, JsValue> {
    if !source.trim().is_empty() {
        return Ok(source.to_string());
    }
    let script = document
        .query_selector("#gr-program")?
        .ok_or_else(|| js_err("pass the .gr program or add a #gr-program script"))?;
    let text = Node::text_content(script.as_ref()).unwrap_or_default();
    if text.trim().is_empty() {
        return Err(js_err("#gr-program is empty"));
    }
    Ok(text)
}

fn on_event(event: &Event) -> Result<(), JsValue> {
    if PAINTING.with(Cell::get) {
        return Ok(());
    }
    let Some(binding) = find_binding(event)? else {
        return Ok(());
    };
    let dom_event = read_event(&binding, event)?;
    let patches = LIVE.with(|slot| {
        let mut live = slot.borrow_mut();
        let live = live
            .as_mut()
            .ok_or_else(|| js_err("hydration has no session"))?;
        live.session.dispatch(&dom_event).map_err(html_err)
    })?;
    let document = LIVE
        .with(|slot| slot.borrow().as_ref().map(|live| live.document.clone()))
        .ok_or_else(|| js_err("hydration has no session"))?;
    PAINTING.with(|flag| flag.set(true));
    let applied = apply_patches(&document, &patches);
    PAINTING.with(|flag| flag.set(false));
    applied?;
    ensure_listeners(&document)?;
    let _ = page_root(&document).and_then(|root| {
        root.remove_attribute("data-gr-error")?;
        Ok(())
    });
    Ok(())
}

fn find_binding(event: &Event) -> Result<Option<Element>, JsValue> {
    let Some(target) = event.target() else {
        return Ok(None);
    };
    let node: Node = target.unchecked_into();
    let mut current = if node.node_type() == Node::ELEMENT_NODE {
        Some(Element::unchecked_from_js(node.into()))
    } else {
        node.parent_element()
    };
    let name = event.type_();
    let document = LIVE
        .with(|slot| slot.borrow().as_ref().map(|live| live.document.clone()))
        .ok_or_else(|| js_err("hydration has no session"))?;
    let root = page_root(&document)?;
    while let Some(el) = current {
        if lists_event(&el, &name) && el.get_attribute("data-gr-key").is_some() {
            return Ok(Some(el));
        }
        if Node::is_same_node(el.as_ref(), Some(root.as_ref())) {
            break;
        }
        current = el.parent_element();
    }
    Ok(None)
}

fn read_event(binding: &Element, event: &Event) -> Result<DomEvent, JsValue> {
    let name = event.type_();
    let key = binding.get_attribute("data-gr-key").unwrap_or_default();
    let action_id = binding
        .get_attribute(&format!("data-gr-on-{name}"))
        .unwrap_or_default();
    let target = binding
        .get_attribute(&format!("data-gr-target-{name}"))
        .unwrap_or_default();
    let params = binding
        .get_attribute(&format!("data-gr-payload-{name}"))
        .unwrap_or_default();
    let payload = if params.trim().is_empty() {
        None
    } else {
        let control = find_control(binding).ok_or_else(|| {
            js_err(format!(
                "event '{name}' on '{key}' needs a data-gr-control to fill its payload"
            ))
        })?;
        let reading = read_control(&control);
        payload_from_control(&params, &reading).map_err(html_err)?
    };
    Ok(DomEvent {
        key,
        name,
        action_id,
        target,
        payload,
    })
}

fn read_control(control: &Element) -> ControlReading {
    ControlReading {
        input_type: control.get_attribute("type").unwrap_or_default(),
        value: js_string(control, "value"),
        checked: js_bool(control, "checked"),
    }
}

fn find_control(el: &Element) -> Option<Element> {
    if el.get_attribute("data-gr-control").is_some() {
        return Some(el.clone());
    }
    for child in element_children(el) {
        if child.get_attribute("data-gr-key").is_some() {
            continue;
        }
        if child.get_attribute("data-gr-control").is_some() {
            return Some(child);
        }
        if let Some(found) = find_control(&child) {
            return Some(found);
        }
    }
    None
}

fn ensure_listeners(document: &Document) -> Result<(), JsValue> {
    let root = page_root(document)?;
    let names = event_names(&root)?;
    let fresh: Vec<String> = LIVE.with(|slot| {
        let mut live = slot.borrow_mut();
        let Some(live) = live.as_mut() else {
            return Vec::new();
        };
        names
            .into_iter()
            .filter(|name| live.bound.insert(name.clone()))
            .collect()
    });
    for name in fresh {
        let closure = Closure::wrap(Box::new(|event: Event| {
            if let Err(err) = on_event(&event) {
                report_error(&err);
            }
        }) as Box<dyn Fn(Event)>);
        root.add_event_listener_with_callback(&name, closure.as_ref().unchecked_ref())?;
        closure.forget();
    }
    Ok(())
}

fn event_names(root: &Element) -> Result<Vec<String>, JsValue> {
    let mut names = Vec::new();
    let list: NodeList = root.query_selector_all("[data-gr-events]")?;
    for index in 0..list.length() {
        let Some(node) = list.item(index) else {
            continue;
        };
        let el: Element = node.unchecked_into();
        let Some(events) = el.get_attribute("data-gr-events") else {
            continue;
        };
        for name in events.split_whitespace() {
            if !names.iter().any(|existing| existing == name) {
                names.push(name.to_string());
            }
        }
    }
    Ok(names)
}

fn apply_patches(document: &Document, patches: &[DomPatch]) -> Result<(), JsValue> {
    for patch in patches {
        apply_patch(document, patch)?;
    }
    Ok(())
}

fn apply_patch(document: &Document, patch: &DomPatch) -> Result<(), JsValue> {
    match patch {
        DomPatch::SetText { key, path, text } => {
            let el = locate(document, key, path)?;
            Node::set_text_content(el.as_ref(), Some(text));
        }
        DomPatch::SetAttr {
            key,
            path,
            name,
            value,
        } => {
            let el = locate(document, key, path)?;
            match value {
                Some(value) => el.set_attribute(name, value)?,
                None => el.remove_attribute(name)?,
            }
            mirror_property(&el, name, value.as_deref());
        }
        DomPatch::Insert {
            parent,
            before,
            html,
        } => {
            let parent = parent_el(document, parent.as_deref())?;
            match before {
                Some(key) => {
                    let sibling = find_key(document, key)?;
                    sibling.insert_adjacent_html("beforebegin", html)?;
                }
                None => parent.insert_adjacent_html("beforeend", html)?,
            }
        }
        DomPatch::Remove { key } => {
            find_key(document, key)?.remove();
        }
        DomPatch::Move {
            key,
            parent,
            before,
        } => {
            let node = find_key(document, key)?;
            match before {
                Some(before) => {
                    let sibling = find_key(document, before)?;
                    sibling.before_with_node_1(node.as_ref())?;
                }
                None => {
                    let parent = parent_el(document, parent.as_deref())?;
                    Node::append_child(parent.as_ref(), node.as_ref())?;
                }
            }
        }
        DomPatch::Replace { key, html } => {
            find_key(document, key)?.set_outer_html(html);
        }
        DomPatch::SetInner { key, html } => {
            let el = match key {
                Some(key) => find_key(document, key)?,
                None => page_root(document)?,
            };
            el.set_inner_html(html);
        }
        DomPatch::SetRules { css } => {
            let style = document
                .query_selector("head style")?
                .ok_or_else(|| js_err("hydration found no stylesheet"))?;
            Node::set_text_content(style.as_ref(), Some(css));
        }
    }
    Ok(())
}

fn locate(document: &Document, key: &str, path: &[DomStep]) -> Result<Element, JsValue> {
    let mut el = find_key(document, key)?;
    for step in path {
        el = match step {
            DomStep::Child(index) => element_children(&el)
                .into_iter()
                .nth(*index as usize)
                .ok_or_else(|| {
                    js_err(format!("hydration path missed child {index} under '{key}'"))
                })?,
            DomStep::Control(name) => find_named_control(&el, name).ok_or_else(|| {
                js_err(format!(
                    "hydration path missed data-gr-control '{name}' under '{key}'"
                ))
            })?,
        };
    }
    Ok(el)
}

fn find_named_control(el: &Element, name: &str) -> Option<Element> {
    for child in element_children(el) {
        if child.get_attribute("data-gr-key").is_some() {
            continue;
        }
        if child.get_attribute("data-gr-control").as_deref() == Some(name) {
            return Some(child);
        }
        if let Some(found) = find_named_control(&child, name) {
            return Some(found);
        }
    }
    None
}

fn parent_el(document: &Document, key: Option<&str>) -> Result<Element, JsValue> {
    match key {
        Some(key) => find_key(document, key),
        None => page_root(document),
    }
}

fn find_key(document: &Document, key: &str) -> Result<Element, JsValue> {
    let root = page_root(document)?;
    root.query_selector(&format!("[data-gr-key=\"{}\"]", escape_attr(key)))?
        .ok_or_else(|| js_err(format!("hydration cannot find data-gr-key '{key}'")))
}

fn page_root(document: &Document) -> Result<Element, JsValue> {
    if let Some(root) = document.query_selector("#gr-root")? {
        return Ok(root);
    }
    document
        .query_selector("[data-gr-hydrate]")?
        .ok_or_else(|| js_err("hydration found no #gr-root or data-gr-hydrate element"))
}

fn element_children(el: &Element) -> Vec<Element> {
    let list = Node::child_nodes(el.as_ref());
    let mut children = Vec::new();
    for index in 0..list.length() {
        let Some(node) = list.item(index) else {
            continue;
        };
        if node.node_type() == Node::ELEMENT_NODE {
            children.push(node.unchecked_into());
        }
    }
    children
}

fn lists_event(el: &Element, name: &str) -> bool {
    el.get_attribute("data-gr-events")
        .is_some_and(|events| events.split_whitespace().any(|event| event == name))
}

fn mirror_property(el: &Element, name: &str, value: Option<&str>) {
    let tag = el.tag_name().to_ascii_lowercase();
    let control = el.get_attribute("data-gr-control").unwrap_or_default();
    let input = tag == "input" || control == "input";
    let progress = tag == "progress" || control == "progress";
    if input && name == "value" {
        let _ = Reflect::set(
            el,
            &JsValue::from_str("value"),
            &JsValue::from_str(value.unwrap_or("")),
        );
    }
    if input && (name == "checked" || name == "disabled") {
        let _ = Reflect::set(
            el,
            &JsValue::from_str(name),
            &JsValue::from_bool(value.is_some()),
        );
    }
    if progress
        && name == "value"
        && let Some(text) = value.and_then(|text| text.parse::<f64>().ok())
    {
        let _ = Reflect::set(el, &JsValue::from_str("value"), &JsValue::from_f64(text));
    }
}

fn js_string(value: &JsValue, key: &str) -> String {
    Reflect::get(value, &JsValue::from_str(key))
        .ok()
        .and_then(|value| value.as_string())
        .unwrap_or_default()
}

fn js_bool(value: &JsValue, key: &str) -> bool {
    Reflect::get(value, &JsValue::from_str(key))
        .ok()
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
}

fn escape_attr(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn report_error(err: &JsValue) {
    let message = err.as_string().unwrap_or_else(|| format!("{err:?}"));
    let Some(document) = LIVE.with(|slot| slot.borrow().as_ref().map(|live| live.document.clone()))
    else {
        return;
    };
    if let Ok(root) = page_root(&document) {
        let _ = root.set_attribute("data-gr-error", &message);
    }
}

fn html_err(err: grapheme_ui::html::HtmlError) -> JsValue {
    js_err(err.to_string())
}

fn js_err(message: impl Into<String>) -> JsValue {
    JsValue::from_str(&message.into())
}
