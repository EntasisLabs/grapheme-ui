//! Attach the live session to a document. wasm32 only. No WebGPU.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use grapheme_ui::browser::{BrowserEffects, BrowserLocation, HostCallError};
use grapheme_ui::html::{
    ControlReading, DomEvent, DomPatch, DomStep, HtmlSession, RenderOptions, payload_from_control,
};
use js_sys::Reflect;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    Document, DomParser, Element, Event, Headers, HtmlAnchorElement, MouseEvent, Node, NodeList,
    Request, RequestCredentials, RequestInit, RequestMode, Response, SupportedType,
};

const ASYNC_ACTION_PENDING: &str = "__GR_ASYNC_ACTION_PENDING__";

#[derive(Clone)]
enum PendingAsyncCall {
    ServerAction(PendingServerAction),
    ClientCapability(PendingClientCapability),
}

#[derive(Clone)]
struct PendingServerAction {
    key: String,
    name: String,
    route: String,
    payload: serde_json::Value,
    client_state: Option<serde_json::Value>,
}

#[derive(Clone)]
struct PendingClientCapability {
    key: String,
    module: String,
    op: String,
    args: serde_json::Value,
}

struct WebBrowserEffects;

impl BrowserEffects for WebBrowserEffects {
    fn location(&self) -> BrowserLocation {
        let Some(window) = web_sys::window() else {
            return BrowserLocation::default();
        };
        let loc = window.location();
        BrowserLocation {
            href: loc.href().unwrap_or_default(),
            pathname: loc.pathname().unwrap_or_default(),
            search: loc.search().unwrap_or_default(),
            hash: loc.hash().unwrap_or_default(),
        }
    }

    fn replace_url(&self, example: Option<&str>, hash: Option<&str>) -> String {
        let Some(window) = web_sys::window() else {
            return String::new();
        };
        let loc = window.location();
        let origin = loc.origin().unwrap_or_default();
        let pathname = loc.pathname().unwrap_or_else(|_| "/".to_string());
        let search = match example.filter(|s| !s.is_empty()) {
            Some(ex) => format!("?example={}", encode_query_component(ex)),
            None => String::new(),
        };
        let hash_part = match hash.filter(|s| !s.is_empty()) {
            Some(h) if h.starts_with('#') => h.to_string(),
            Some(h) => format!("#{h}"),
            None => String::new(),
        };
        let relative = format!("{pathname}{search}{hash_part}");
        let full = format!("{origin}{relative}");
        if let Ok(history) = window.history() {
            let state = history.state().unwrap_or(JsValue::NULL);
            let _ = history.replace_state_with_url(&state, "", Some(&relative));
        }
        full
    }

    fn copy_text(&self, text: &str) -> bool {
        let Some(window) = web_sys::window() else {
            return false;
        };
        let clipboard = window.navigator().clipboard();
        let _ = clipboard.write_text(text);
        true
    }

    fn invoke_server_action_result(
        &self,
        name: &str,
        route: &str,
        payload: &serde_json::Value,
    ) -> Result<serde_json::Value, HostCallError> {
        let seq = DISPATCH_CALL_SEQ.with(|c| {
            let cur = c.get();
            c.set(cur.wrapping_add(1));
            cur
        });
        let payload_str = serde_json::to_string(payload).unwrap_or_default();
        let key = format!("serve\0{seq}\0{name}\0{route}\0{payload_str}");
        if let Some(cached) = ACTION_RESULTS.with(|cache| cache.borrow().get(&key).cloned()) {
            DISPATCH_CONSUMED_KEYS.with(|keys| keys.borrow_mut().push(key));
            return Ok(cached);
        }
        let client_state = CURRENT_CLIENT_STATE.with(|slot| slot.borrow().clone());
        PENDING_ACTION.with(|slot| {
            *slot.borrow_mut() = Some(PendingAsyncCall::ServerAction(PendingServerAction {
                key,
                name: name.to_string(),
                route: route.to_string(),
                payload: payload.clone(),
                client_state,
            }));
        });
        Err(HostCallError::Fatal(ASYNC_ACTION_PENDING.to_string()))
    }

    fn invoke_client_capability_result(
        &self,
        module: &str,
        op: &str,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, HostCallError> {
        let seq = DISPATCH_CALL_SEQ.with(|c| {
            let cur = c.get();
            c.set(cur.wrapping_add(1));
            cur
        });
        let args_str = serde_json::to_string(args).unwrap_or_default();
        let key = format!("cap\0{seq}\0{module}\0{op}\0{args_str}");
        if let Some(cached) = ACTION_RESULTS.with(|cache| cache.borrow().get(&key).cloned()) {
            DISPATCH_CONSUMED_KEYS.with(|keys| keys.borrow_mut().push(key));
            return Ok(cached);
        }
        PENDING_ACTION.with(|slot| {
            *slot.borrow_mut() = Some(PendingAsyncCall::ClientCapability(
                PendingClientCapability {
                    key,
                    module: module.to_string(),
                    op: op.to_string(),
                    args: args.clone(),
                },
            ));
        });
        Err(HostCallError::Fatal(ASYNC_ACTION_PENDING.to_string()))
    }
}

fn is_forbidden_js_prop(name: &str) -> bool {
    matches!(
        name,
        "__proto__"
            | "constructor"
            | "prototype"
            | "__defineGetter__"
            | "__defineSetter__"
            | "__lookupGetter__"
            | "__lookupSetter__"
            | "toString"
            | "valueOf"
            | "hasOwnProperty"
    )
}

async fn invoke_js_client_capability(pending: &PendingClientCapability) -> serde_json::Value {
    if is_forbidden_js_prop(&pending.module) || is_forbidden_js_prop(&pending.op) {
        return client_cap_error(
            &pending.module,
            &pending.op,
            "refusing forbidden prototype property in client capability lookup",
        );
    }
    let Some(window) = web_sys::window() else {
        return client_cap_error(&pending.module, &pending.op, "browser window unavailable");
    };
    let registry_val = match Reflect::get(
        window.as_ref(),
        &JsValue::from_str("__graphemeCapabilities"),
    ) {
        Ok(val) if val.is_object() => val,
        _ => {
            return client_cap_error(
                &pending.module,
                &pending.op,
                &format!(
                    "window.__graphemeCapabilities.{} is not registered (load client bridge script)",
                    pending.module
                ),
            );
        }
    };
    let registry_obj: js_sys::Object = registry_val.unchecked_into();
    let mod_key = JsValue::from_str(&pending.module);
    if !js_sys::Object::has_own(&registry_obj, &mod_key) {
        return client_cap_error(
            &pending.module,
            &pending.op,
            &format!("client capability module '{}' not found", pending.module),
        );
    }
    let mod_val = match Reflect::get(&registry_obj, &mod_key) {
        Ok(val) if val.is_object() => val,
        _ => {
            return client_cap_error(
                &pending.module,
                &pending.op,
                &format!("client capability module '{}' not found", pending.module),
            );
        }
    };
    let mod_obj: js_sys::Object = mod_val.unchecked_into();
    let op_key = JsValue::from_str(&pending.op);
    if !js_sys::Object::has_own(&mod_obj, &op_key) {
        return client_cap_error(
            &pending.module,
            &pending.op,
            &format!(
                "client capability op '{}.{}' is not an own property",
                pending.module, pending.op
            ),
        );
    }
    let func_val = match Reflect::get(&mod_obj, &op_key) {
        Ok(val) if val.is_function() => val,
        _ => {
            return client_cap_error(
                &pending.module,
                &pending.op,
                &format!(
                    "client capability op '{}.{}' is not a function",
                    pending.module, pending.op
                ),
            );
        }
    };
    let func: js_sys::Function = func_val.unchecked_into();
    let args_json = serde_json::to_string(&pending.args).unwrap_or_else(|_| "{}".to_string());
    let js_args = js_sys::JSON::parse(&args_json).unwrap_or_else(|_| js_sys::Object::new().into());
    let call_out = match func.call1(&mod_obj, &js_args) {
        Ok(val) => val,
        Err(err) => {
            return client_cap_error(&pending.module, &pending.op, &format!("JS error: {err:?}"));
        }
    };
    let resolved = if let Ok(promise) = call_out.clone().dyn_into::<js_sys::Promise>() {
        match JsFuture::from(promise).await {
            Ok(val) => val,
            Err(err) => {
                return client_cap_error(
                    &pending.module,
                    &pending.op,
                    &format!("rejected promise: {err:?}"),
                );
            }
        }
    } else {
        call_out
    };
    match js_sys::JSON::stringify(&resolved)
        .ok()
        .and_then(|s| s.as_string())
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
    {
        Some(val) => val,
        None => client_cap_error(
            &pending.module,
            &pending.op,
            "client capability returned a non-JSON-serializable value",
        ),
    }
}

fn client_cap_error(module: &str, op: &str, diagnostic: &str) -> serde_json::Value {
    serde_json::json!({
        "ok": false,
        "exit_code": 1,
        "stdout": "",
        "stderr": diagnostic,
        "error": diagnostic,
        "module": module,
        "op": op,
    })
}

async fn fetch_server_action(pending: &PendingServerAction) -> serde_json::Value {
    let endpoint = format!("/_gr/action/{}", encode_query_component(&pending.name));
    let Some(window) = web_sys::window() else {
        return transport_error(&pending.name, "browser window unavailable");
    };
    let Ok(headers) = Headers::new() else {
        return transport_error(&pending.name, "failed to construct fetch Headers");
    };
    let _ = headers.set("Content-Type", "application/json");
    let _ = headers.set("Accept", "application/json");
    let _ = headers.set("X-Gr-Action", "1");

    let mut body = serde_json::json!({
        "route": pending.route,
        "payload": pending.payload,
    });
    if let Some(ref state) = pending.client_state
        && let Some(obj) = body.as_object_mut()
    {
        obj.insert("state".to_string(), state.clone());
    }
    let body_str = body.to_string();

    let init = RequestInit::new();
    init.set_method("POST");
    init.set_headers(&headers);
    init.set_credentials(RequestCredentials::SameOrigin);
    init.set_mode(RequestMode::SameOrigin);
    init.set_body(&JsValue::from_str(&body_str));

    let Ok(request) = Request::new_with_str_and_init(&endpoint, &init) else {
        return transport_error(&pending.name, &format!("failed to build POST {endpoint}"));
    };
    let resp_val = match JsFuture::from(window.fetch_with_request(&request)).await {
        Ok(val) => val,
        Err(err) => {
            return transport_error(&pending.name, &format!("POST {endpoint} failed: {err:?}"));
        }
    };
    let Ok(response) = resp_val.dyn_into::<Response>() else {
        return transport_error(&pending.name, "fetch did not return a Response");
    };
    let status = response.status();
    let text_promise = match response.text() {
        Ok(p) => p,
        Err(err) => {
            return transport_error(
                &pending.name,
                &format!("failed to read HTTP {status} body: {err:?}"),
            );
        }
    };
    let text = JsFuture::from(text_promise)
        .await
        .ok()
        .and_then(|v| v.as_string())
        .unwrap_or_default();

    if let Ok(mut parsed) = serde_json::from_str::<serde_json::Value>(&text) {
        if let Some(obj) = parsed.as_object_mut() {
            obj.entry("status".to_string())
                .or_insert_with(|| serde_json::json!(status));
        }
        return parsed;
    }
    serde_json::json!({
        "ok": false,
        "status": status,
        "refused": status == 403,
        "reason": "invalid_response",
        "action": pending.name,
        "diagnostic": format!("HTTP {status}: non-JSON server action response"),
    })
}

fn transport_error(action: &str, diagnostic: &str) -> serde_json::Value {
    serde_json::json!({
        "ok": false,
        "status": 0,
        "refused": false,
        "reason": "transport_error",
        "action": action,
        "diagnostic": diagnostic,
    })
}

fn encode_query_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{:02X}", byte));
        }
    }
    out
}

struct Live {
    session: HtmlSession,
    document: Document,
}

thread_local! {
    static LIVE: RefCell<Option<Live>> = const { RefCell::new(None) };
    static BOUND: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static PAINTING: Cell<bool> = const { Cell::new(false) };
    static NAV_INSTALLED: Cell<bool> = const { Cell::new(false) };
    static NAV_EPOCH: Cell<u64> = const { Cell::new(0) };
    static ACTION_RESULTS: RefCell<HashMap<String, serde_json::Value>> = RefCell::new(HashMap::new());
    static DISPATCH_CALL_SEQ: Cell<u32> = const { Cell::new(0) };
    static DISPATCH_CONSUMED_KEYS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static IN_FLIGHT_ASYNC: Cell<usize> = const { Cell::new(0) };
    static PENDING_ACTION: RefCell<Option<PendingAsyncCall>> = const { RefCell::new(None) };
    static CURRENT_CLIENT_STATE: RefCell<Option<serde_json::Value>> = const { RefCell::new(None) };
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
    let glyph = root.get_attribute("data-gr-glyph");
    let glyph = glyph.as_deref().filter(|glyph| !glyph.is_empty());
    let mut options = RenderOptions::default();
    options.meta.canonical = canonical_url(document)?;
    // The session's first render is the static page. Patches start from that
    // tree, not from the browser's serialized HTML, which would rewrite
    // attributes the parser normalized.
    let effects: Arc<dyn BrowserEffects> = Arc::new(WebBrowserEffects);
    let mut session = if source.trim().is_empty()
        && let Some(artifact) = embedded_artifact(document)?
    {
        HtmlSession::open_artifact_with_effects(artifact, glyph, &options, effects)
            .map_err(html_err)?
    } else {
        #[cfg(feature = "compiler")]
        {
            let source = program_source(document, source)?;
            HtmlSession::open_with_effects(&source, None, glyph, &options, effects)
                .map_err(html_err)?
        }
        #[cfg(not(feature = "compiler"))]
        {
            return Err(js_err(
                "slim hydrator requires a pre-compiled #gr-artifact script",
            ));
        }
    };
    if let Some((loader_name, loader_args)) = embedded_loader(document) {
        let _ = session
            .invoke_if_present(&loader_name, loader_args)
            .map_err(html_err)?;
    }
    let init_patches = session.invoke_if_present("Init", None).map_err(html_err)?;
    LIVE.with(|slot| {
        *slot.borrow_mut() = Some(Live {
            session,
            document: document.clone(),
        });
    });
    if !init_patches.is_empty() {
        PAINTING.with(|flag| flag.set(true));
        let applied = apply_patches(document, &init_patches);
        PAINTING.with(|flag| flag.set(false));
        applied?;
    }
    ensure_listeners(document)?;
    ensure_navigation_listeners(document)?;
    root.set_attribute("data-gr-hydrate", "done")?;
    let _ = root.remove_attribute("data-gr-error");
    Ok(())
}

fn embedded_artifact(
    document: &Document,
) -> Result<Option<grapheme_artifact::ArtifactEnvelope>, JsValue> {
    let Some(script) = document.query_selector("#gr-artifact")? else {
        return Ok(None);
    };
    let text = Node::text_content(script.as_ref()).unwrap_or_default();
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let artifact = serde_json::from_str::<grapheme_artifact::ArtifactEnvelope>(trimmed)
        .map_err(|err| js_err(format!("failed to parse #gr-artifact: {err}")))?;
    Ok(Some(artifact))
}

fn canonical_url(document: &Document) -> Result<Option<String>, JsValue> {
    let Some(link) = document.query_selector("link[rel=\"canonical\"]")? else {
        return Ok(None);
    };
    Ok(link
        .get_attribute("href")
        .filter(|href| !href.trim().is_empty()))
}

#[cfg(feature = "compiler")]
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
    let Some((binding, mapped_name)) = find_binding(event)? else {
        return Ok(());
    };
    let dom_event = read_event(&binding, &mapped_name)?;
    dispatch_and_paint(&dom_event)
}

fn dispatch_and_paint(dom_event: &DomEvent) -> Result<(), JsValue> {
    let client_state = LIVE.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|live| live.session.state_snapshot().ok())
    });
    CURRENT_CLIENT_STATE.with(|slot| {
        *slot.borrow_mut() = client_state;
    });
    DISPATCH_CALL_SEQ.with(|c| c.set(0));
    DISPATCH_CONSUMED_KEYS.with(|keys| keys.borrow_mut().clear());
    PENDING_ACTION.with(|slot| {
        *slot.borrow_mut() = None;
    });

    let dispatch_result = LIVE.with(|slot| {
        let mut live = slot.borrow_mut();
        let live = live
            .as_mut()
            .ok_or_else(|| js_err("hydration has no session"))?;
        Ok::<_, JsValue>(live.session.dispatch(dom_event))
    })?;

    CURRENT_CLIENT_STATE.with(|slot| {
        *slot.borrow_mut() = None;
    });

    let patches = match dispatch_result {
        Ok(patches) => {
            let consumed =
                DISPATCH_CONSUMED_KEYS.with(|keys| std::mem::take(&mut *keys.borrow_mut()));
            ACTION_RESULTS.with(|cache| {
                let mut map = cache.borrow_mut();
                for k in consumed {
                    map.remove(&k);
                }
                if IN_FLIGHT_ASYNC.with(Cell::get) == 0 {
                    map.clear();
                }
            });
            patches
        }
        Err(err) => {
            let is_async_pending = err.to_string().contains(ASYNC_ACTION_PENDING);
            let pending = PENDING_ACTION.with(|slot| slot.borrow_mut().take());
            if is_async_pending && let Some(pending) = pending {
                let epoch = NAV_EPOCH.with(Cell::get);
                let replay_event = dom_event.clone();
                IN_FLIGHT_ASYNC.with(|c| c.set(c.get().saturating_add(1)));
                wasm_bindgen_futures::spawn_local(async move {
                    let (key, response) = match pending {
                        PendingAsyncCall::ServerAction(act) => {
                            let res = fetch_server_action(&act).await;
                            (act.key, res)
                        }
                        PendingAsyncCall::ClientCapability(cap) => {
                            let res = invoke_js_client_capability(&cap).await;
                            (cap.key, res)
                        }
                    };
                    if NAV_EPOCH.with(Cell::get) != epoch {
                        return;
                    }
                    IN_FLIGHT_ASYNC.with(|c| c.set(c.get().saturating_sub(1)));
                    ACTION_RESULTS.with(|cache| {
                        cache.borrow_mut().insert(key, response);
                    });
                    if let Err(err) = dispatch_and_paint(&replay_event) {
                        report_error(&err);
                    }
                });
                return Ok(());
            }
            if IN_FLIGHT_ASYNC.with(Cell::get) == 0 {
                ACTION_RESULTS.with(|cache| cache.borrow_mut().clear());
            }
            return Err(html_err(err));
        }
    };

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

fn on_editor_keydown(event: &Event) -> Result<(), JsValue> {
    if PAINTING.with(Cell::get) {
        return Ok(());
    }
    let Ok(key_event) = event.clone().dyn_into::<web_sys::KeyboardEvent>() else {
        return Ok(());
    };
    let Some(target) = event.target() else {
        return Ok(());
    };
    let Ok(textarea) = target.dyn_into::<web_sys::HtmlTextAreaElement>() else {
        return Ok(());
    };
    let Some(binding) = find_binding_for_element(textarea.as_ref(), None)? else {
        return Ok(());
    };
    if binding.get_attribute("data-gr-element").as_deref() != Some("CodeEditor") {
        return Ok(());
    }
    let key = key_event.key();
    if (key_event.meta_key() || key_event.ctrl_key())
        && key == "Enter"
        && lists_event(&binding, "submit")
    {
        key_event.prevent_default();
        let dom_event = read_event(&binding, "submit")?;
        return dispatch_and_paint(&dom_event);
    }
    if key == "Tab" {
        key_event.prevent_default();
        let value = textarea.value();
        let start = textarea.selection_start().ok().flatten().unwrap_or(0) as usize;
        let end = textarea
            .selection_end()
            .ok()
            .flatten()
            .unwrap_or(start as u32) as usize;
        let utf16: Vec<u16> = value.encode_utf16().collect();
        let s = start.min(utf16.len());
        let e = end.min(utf16.len());
        let mut next = Vec::with_capacity(utf16.len() + 2);
        next.extend_from_slice(&utf16[..s]);
        next.push(b' ' as u16);
        next.push(b' ' as u16);
        next.extend_from_slice(&utf16[e..]);
        let next_str = String::from_utf16_lossy(&next);
        textarea.set_value(&next_str);
        let caret = (s + 2) as u32;
        let _ = textarea.set_selection_range(caret, caret);
        if lists_event(&binding, "change") {
            let dom_event = read_event(&binding, "change")?;
            return dispatch_and_paint(&dom_event);
        }
    }
    Ok(())
}

fn on_editor_scroll(event: &Event) {
    let Some(target) = event.target() else {
        return;
    };
    let Ok(textarea) = target.dyn_into::<web_sys::HtmlTextAreaElement>() else {
        return;
    };
    let Some(parent) = textarea.parent_element() else {
        return;
    };
    if parent.get_attribute("data-gr-element").as_deref() != Some("CodeEditor") {
        return;
    }
    if let Ok(Some(hl)) = parent.query_selector(".gr-editor-hl") {
        hl.set_scroll_top(textarea.scroll_top());
        hl.set_scroll_left(textarea.scroll_left());
    }
}

fn find_binding(event: &Event) -> Result<Option<(Element, String)>, JsValue> {
    let Some(target) = event.target() else {
        return Ok(None);
    };
    let node: Node = target.unchecked_into();
    let start = if node.node_type() == Node::ELEMENT_NODE {
        Some(Element::unchecked_from_js(node.into()))
    } else {
        node.parent_element()
    };
    let Some(start) = start else {
        return Ok(None);
    };
    let raw_name = event.type_();
    let mapped = if raw_name == "input" {
        "change"
    } else {
        raw_name.as_str()
    };
    if let Some(el) = find_binding_for_element(&start, Some(mapped))? {
        if raw_name == "input"
            && el.get_attribute("data-gr-element").as_deref() != Some("CodeEditor")
        {
            return Ok(None);
        }
        return Ok(Some((el, mapped.to_string())));
    }
    Ok(None)
}

fn find_binding_for_element(
    start: &Element,
    event_name: Option<&str>,
) -> Result<Option<Element>, JsValue> {
    let mut current = Some(start.clone());
    let document = LIVE
        .with(|slot| slot.borrow().as_ref().map(|live| live.document.clone()))
        .ok_or_else(|| js_err("hydration has no session"))?;
    let root = page_root(&document)?;
    while let Some(el) = current {
        if el.get_attribute("data-gr-key").is_some()
            && event_name.is_none_or(|name| lists_event(&el, name))
        {
            return Ok(Some(el));
        }
        if Node::is_same_node(el.as_ref(), Some(root.as_ref())) {
            break;
        }
        current = el.parent_element();
    }
    Ok(None)
}

fn read_event(binding: &Element, name: &str) -> Result<DomEvent, JsValue> {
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
        name: name.to_string(),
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
    let mut names = event_names(&root)?;
    let has_editor = root
        .query_selector("[data-gr-element=\"CodeEditor\"]")?
        .is_some();
    if has_editor {
        for extra in ["input", "keydown", "scroll"] {
            if !names.iter().any(|existing| existing == extra) {
                names.push(extra.to_string());
            }
        }
    }
    let fresh: Vec<String> = BOUND.with(|slot| {
        let mut bound = slot.borrow_mut();
        names
            .into_iter()
            .filter(|name| bound.insert(name.clone()))
            .collect()
    });
    for name in fresh {
        if name == "keydown" {
            let closure = Closure::wrap(Box::new(|event: Event| {
                if let Err(err) = on_editor_keydown(&event) {
                    report_error(&err);
                }
            }) as Box<dyn Fn(Event)>);
            root.add_event_listener_with_callback("keydown", closure.as_ref().unchecked_ref())?;
            closure.forget();
            continue;
        }
        if name == "scroll" {
            let closure = Closure::wrap(Box::new(|event: Event| {
                on_editor_scroll(&event);
            }) as Box<dyn Fn(Event)>);
            root.add_event_listener_with_callback_and_bool(
                "scroll",
                closure.as_ref().unchecked_ref(),
                true,
            )?;
            closure.forget();
            continue;
        }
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

fn ensure_navigation_listeners(document: &Document) -> Result<(), JsValue> {
    if NAV_INSTALLED.with(Cell::get) {
        return Ok(());
    }
    let Some(window) = web_sys::window() else {
        return Ok(());
    };

    let click_closure = Closure::wrap(Box::new(|event: Event| {
        on_nav_click(&event);
    }) as Box<dyn Fn(Event)>);
    document.add_event_listener_with_callback("click", click_closure.as_ref().unchecked_ref())?;
    click_closure.forget();

    let popstate_closure = Closure::wrap(Box::new(|_event: Event| {
        if let Some(window) = web_sys::window() {
            let loc = window.location();
            let dest = format!(
                "{}{}{}",
                loc.pathname().unwrap_or_else(|_| "/".to_string()),
                loc.search().unwrap_or_default(),
                loc.hash().unwrap_or_default()
            );
            navigate_to(&dest, false);
        }
    }) as Box<dyn Fn(Event)>);
    window
        .add_event_listener_with_callback("popstate", popstate_closure.as_ref().unchecked_ref())?;
    popstate_closure.forget();

    NAV_INSTALLED.with(|flag| flag.set(true));
    Ok(())
}

fn on_nav_click(event: &Event) {
    if event.default_prevented() {
        return;
    }
    let Ok(mouse) = event.clone().dyn_into::<MouseEvent>() else {
        return;
    };
    if mouse.button() != 0
        || mouse.meta_key()
        || mouse.ctrl_key()
        || mouse.shift_key()
        || mouse.alt_key()
    {
        return;
    }
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(document) = window.document() else {
        return;
    };
    let Ok(root) = page_root(&document) else {
        return;
    };
    let Some(anchor) = find_anchor_in_root(event, &root) else {
        return;
    };
    if anchor.has_attribute("download") || anchor.has_attribute("data-gr-reload") {
        return;
    }
    let target = anchor.target();
    if !target.is_empty() && !target.eq_ignore_ascii_case("_self") {
        return;
    }
    let Some(raw_href) = anchor.get_attribute("href") else {
        return;
    };
    let trimmed = raw_href.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('#')
        || trimmed.starts_with("mailto:")
        || trimmed.starts_with("tel:")
        || trimmed.starts_with("javascript:")
    {
        return;
    }
    let loc = window.location();
    let current_origin = loc.origin().unwrap_or_default();
    let link_origin = anchor.origin();
    if current_origin.is_empty() || link_origin != current_origin {
        return;
    }
    let link_path = anchor.pathname();
    let link_search = anchor.search();
    let link_hash = anchor.hash();
    if link_path == loc.pathname().unwrap_or_default()
        && link_search == loc.search().unwrap_or_default()
        && !link_hash.is_empty()
    {
        return;
    }
    if looks_like_static_asset(&link_path) {
        return;
    }

    event.prevent_default();
    let dest = format!("{link_path}{link_search}{link_hash}");
    navigate_to(&dest, true);
}

fn find_anchor_in_root(event: &Event, root: &Element) -> Option<HtmlAnchorElement> {
    let target = event.target()?;
    let node: Node = target.unchecked_into();
    let mut current = if node.node_type() == Node::ELEMENT_NODE {
        Some(Element::unchecked_from_js(node.into()))
    } else {
        node.parent_element()
    };
    let mut found: Option<HtmlAnchorElement> = None;
    let mut inside_root = false;
    while let Some(el) = current {
        if found.is_none() && el.tag_name().eq_ignore_ascii_case("a") {
            found = el.clone().dyn_into::<HtmlAnchorElement>().ok();
        }
        if Node::is_same_node(el.as_ref(), Some(root.as_ref())) {
            inside_root = true;
            break;
        }
        current = el.parent_element();
    }
    if inside_root { found } else { None }
}

fn looks_like_static_asset(pathname: &str) -> bool {
    let last_segment = pathname.rsplit('/').next().unwrap_or("");
    let Some((_, ext)) = last_segment.rsplit_once('.') else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "txt"
            | "wasm"
            | "js"
            | "mjs"
            | "css"
            | "png"
            | "jpg"
            | "jpeg"
            | "svg"
            | "webp"
            | "ico"
            | "json"
            | "xml"
            | "pdf"
            | "woff"
            | "woff2"
            | "zip"
    )
}

fn navigate_to(dest: &str, push_history: bool) {
    let epoch = NAV_EPOCH.with(|cell| {
        let next = cell.get().wrapping_add(1);
        cell.set(next);
        next
    });
    IN_FLIGHT_ASYNC.with(|c| c.set(0));
    ACTION_RESULTS.with(|cache| cache.borrow_mut().clear());
    PENDING_ACTION.with(|slot| {
        *slot.borrow_mut() = None;
    });

    let dest = dest.to_string();
    wasm_bindgen_futures::spawn_local(async move {
        let Some(window) = web_sys::window() else {
            return;
        };
        let Some(document) = window.document() else {
            return;
        };
        let html = fetch_spa_html(&window, &dest).await;
        if NAV_EPOCH.with(Cell::get) != epoch {
            return;
        }
        let swapped =
            html.is_some_and(|body| apply_spa_swap(&window, &document, &dest, push_history, &body));
        if !swapped {
            let _ = window.location().assign(&dest);
        }
    });
}

async fn fetch_spa_html(window: &web_sys::Window, dest: &str) -> Option<String> {
    let headers = Headers::new().ok()?;
    let _ = headers.set("X-Gr-Nav", "1");
    let _ = headers.set("Accept", "text/html");
    let init = RequestInit::new();
    init.set_method("GET");
    init.set_headers(&headers);
    init.set_credentials(RequestCredentials::SameOrigin);
    init.set_mode(RequestMode::SameOrigin);
    let request = Request::new_with_str_and_init(dest, &init).ok()?;
    let resp_val = JsFuture::from(window.fetch_with_request(&request))
        .await
        .ok()?;
    let response: Response = resp_val.dyn_into().ok()?;
    let status = response.status();
    if status == 0 || status >= 500 {
        return None;
    }
    let content_type = response
        .headers()
        .get("content-type")
        .ok()
        .flatten()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !content_type.contains("text/html") {
        return None;
    }
    let text_promise = response.text().ok()?;
    JsFuture::from(text_promise).await.ok()?.as_string()
}

fn apply_spa_swap(
    window: &web_sys::Window,
    document: &Document,
    dest: &str,
    push_history: bool,
    html: &str,
) -> bool {
    let Ok(parser) = DomParser::new() else {
        return false;
    };
    let Ok(next_doc) = parser.parse_from_string(html, SupportedType::TextHtml) else {
        return false;
    };
    let Ok(Some(next_root)) = next_doc.query_selector("#gr-root") else {
        return false;
    };
    let has_program = next_doc
        .query_selector("#gr-program")
        .ok()
        .flatten()
        .is_some();
    let has_artifact = next_doc
        .query_selector("#gr-artifact")
        .ok()
        .flatten()
        .is_some();
    if !has_program && !has_artifact {
        return false;
    }
    let Ok(live_root) = page_root(document) else {
        return false;
    };

    document.set_title(&next_doc.title());

    if let (Ok(Some(live_style)), Ok(Some(next_style))) = (
        document.query_selector("head style"),
        next_doc.query_selector("head style"),
    ) {
        Node::set_text_content(live_style.as_ref(), next_style.text_content().as_deref());
    }

    if let Ok(Some(next_canonical)) = next_doc.query_selector("link[rel=\"canonical\"]")
        && let Some(href) = next_canonical.get_attribute("href")
        && let Ok(Some(live_canonical)) = document.query_selector("link[rel=\"canonical\"]")
    {
        let _ = live_canonical.set_attribute("href", &href);
    }

    if let Some(glyph) = next_root.get_attribute("data-gr-glyph") {
        let _ = live_root.set_attribute("data-gr-glyph", &glyph);
    } else {
        let _ = live_root.remove_attribute("data-gr-glyph");
    }
    let _ = live_root.set_attribute("data-gr-hydrate", "pending");
    let _ = live_root.remove_attribute("data-gr-error");
    live_root.set_inner_html(&next_root.inner_html());

    sync_embedded_script(document, &next_doc, "gr-program", "text/grapheme");
    sync_embedded_script(document, &next_doc, "gr-artifact", "application/json");
    sync_embedded_script(document, &next_doc, "gr-load", "application/json");

    if hydrate_in(document, "").is_err() {
        return false;
    }

    if push_history && let Ok(history) = window.history() {
        let _ = history.push_state_with_url(&JsValue::NULL, "", Some(dest));
    }
    if push_history && !dest.contains('#') {
        window.scroll_to_with_x_and_y(0.0, 0.0);
    }

    true
}

fn sync_embedded_script(document: &Document, next_doc: &Document, id: &str, script_type: &str) {
    let selector = format!("#{id}");
    if let Ok(Some(existing)) = document.query_selector(&selector) {
        existing.remove();
    }
    let Ok(Some(next_script)) = next_doc.query_selector(&selector) else {
        return;
    };
    let Some(body) = document.body() else {
        return;
    };
    let Ok(el) = document.create_element("script") else {
        return;
    };
    let _ = el.set_attribute("id", id);
    let _ = el.set_attribute("type", script_type);
    Node::set_text_content(el.as_ref(), next_script.text_content().as_deref());
    let _ = Node::append_child(body.as_ref(), el.as_ref());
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
            if el.tag_name().eq_ignore_ascii_case("textarea") {
                if js_string(&el, "value") != *text {
                    let _ =
                        Reflect::set(&el, &JsValue::from_str("value"), &JsValue::from_str(text));
                }
            } else {
                Node::set_text_content(el.as_ref(), Some(text));
            }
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

fn embedded_loader(document: &Document) -> Option<(String, Option<serde_json::Value>)> {
    let el = document.query_selector("#gr-load").ok().flatten()?;
    let raw = el.text_content()?;
    let parsed: serde_json::Value = serde_json::from_str(raw.trim()).ok()?;
    let loader = parsed
        .get("loader")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let args = parsed.get("args").cloned().filter(|v| !v.is_null());
    Some((loader, args))
}
