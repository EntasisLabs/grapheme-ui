//! Host capabilities for running Grapheme programs and browser effects from UI tasks.
//!
//! UI programs invoke these capabilities inside `task` blocks via the `browser`
//! module (`browser.run_grapheme`, `browser.location`, `browser.replace_url`,
//! `browser.copy_text`, `browser.share_playground`, `browser.encode_share`,
//! `browser.decode_share`). No Grapheme syntax extension is needed: the runtime
//! registers the `browser` host module on [`ModuleRegistry`] and dispatches its
//! calls through a capability interceptor backed by [`BrowserEffects`].
//!
//! `browser.run_grapheme` compiles and executes a Grapheme source string
//! in-process against the Wasm-safe stdlib profile (`core`, `json`, `csv`,
//! `yaml`, `html`). Host-only modules such as `http`, `sql`, and `io` fail
//! closed with the same diagnostic as `grapheme-wasm`.

use std::sync::{Arc, Mutex};

#[cfg(feature = "compiler")]
use grapheme_artifact::ExecutionOutcome;
pub use grapheme_runtime::HostCallError;
use grapheme_runtime::{
    CapabilityCall, CapabilityHost, EffectKind, ExportedOp, ModuleAbi, ModuleManifest,
    ModuleRegistry, ResourceLimits,
};
#[cfg(feature = "compiler")]
use grapheme_sdk::{GraphemeEngine, GraphemeSdkError};
#[cfg(feature = "compiler")]
use serde_json::Map;
use serde_json::{Value as JsonValue, json};
#[cfg(feature = "compiler")]
use web_time::Instant;

fn resolve_module(call: &CapabilityCall) -> String {
    call.module
        .as_deref()
        .map(str::to_ascii_lowercase)
        .or_else(|| {
            call.capability
                .split('.')
                .next()
                .map(str::to_ascii_lowercase)
        })
        .unwrap_or_default()
}

/// Capability host used by [`crate::html::HtmlSession`]: dispatches `browser.*`
/// and `serve.action` via [`BrowserEffects`], and when the `compiler` feature
/// is enabled falls back to the Wasm stdlib (`core`, `json`, `csv`, `yaml`, `html`).
#[cfg(feature = "html")]
pub(crate) struct HtmlCapabilityHost {
    pub(crate) effects: Arc<dyn BrowserEffects>,
}

#[cfg(feature = "html")]
impl CapabilityHost for HtmlCapabilityHost {
    fn call(&mut self, call: &CapabilityCall) -> Result<JsonValue, HostCallError> {
        if let Some(res) = dispatch_browser_call(self.effects.as_ref(), call) {
            return res;
        }
        let module = resolve_module(call);
        #[cfg(feature = "compiler")]
        if let Some(out) = grapheme_stdlib::registry::dispatch(&module, &call.op, &call.args) {
            return Ok(out);
        }
        #[cfg(not(feature = "compiler"))]
        if module == "core"
            && let Some(out) = dispatch_slim_core(&call.op, &call.args)
        {
            return Ok(out);
        }
        Err(HostCallError::Fatal(format!(
            "capability '{module}.{}' is not available in this browser runtime",
            call.op
        )))
    }
}

#[cfg(all(feature = "html", not(feature = "compiler")))]
fn dispatch_slim_core(op: &str, args: &JsonValue) -> Option<JsonValue> {
    match op {
        "set_fields" => {
            let fields = args
                .get("fields")
                .and_then(JsonValue::as_object)
                .cloned()
                .unwrap_or_default();
            let mut input = args
                .get("input")
                .and_then(JsonValue::as_object)
                .cloned()
                .or_else(|| args.get("__input").and_then(JsonValue::as_object).cloned())
                .unwrap_or_default();
            for (key, value) in fields {
                input.insert(key, value);
            }
            Some(JsonValue::Object(input))
        }
        "value" => Some(args.get("value").cloned().unwrap_or(JsonValue::Null)),
        "echo" => {
            let message = args
                .get("message")
                .and_then(JsonValue::as_str)
                .unwrap_or("");
            Some(json!({ "message": message }))
        }
        "tap" => Some(args.get("__input").cloned().unwrap_or(JsonValue::Null)),
        "merge" => {
            let mut left = args
                .get("left")
                .and_then(JsonValue::as_object)
                .cloned()
                .or_else(|| args.get("__input").and_then(JsonValue::as_object).cloned())
                .unwrap_or_default();
            if let Some(right) = args.get("right").and_then(JsonValue::as_object) {
                for (k, v) in right {
                    left.insert(k.clone(), v.clone());
                }
            }
            Some(JsonValue::Object(left))
        }
        _ => None,
    }
}

/// Wasm-safe stdlib capability host (`core`, `json`, `csv`, `yaml`, `html`).
///
/// Host-only modules such as `http`, `io`, `sql`, and `tcp` fail closed with
/// [`HostCallError::Fatal`], matching `grapheme-wasm`.
#[cfg(feature = "compiler")]
#[derive(Debug, Default)]
pub struct WasmStdlibHost;

#[cfg(feature = "compiler")]
impl CapabilityHost for WasmStdlibHost {
    fn call(&mut self, call: &CapabilityCall) -> Result<JsonValue, HostCallError> {
        let module = resolve_module(call);
        if let Some(out) = grapheme_stdlib::registry::dispatch(&module, &call.op, &call.args) {
            return Ok(out);
        }
        Err(HostCallError::Fatal(format!(
            "capability '{module}.{}' is outside the Wasm stdlib profile; host must provide grapheme.runtime.host.v1::call.capability",
            call.op
        )))
    }
}

/// Snapshot of the current page URL.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserLocation {
    /// Full document URL (`window.location.href`).
    pub href: String,
    /// Path component (`window.location.pathname`), e.g. `"/playground"`.
    pub pathname: String,
    /// Query string including leading `?` (`window.location.search`).
    pub search: String,
    /// Fragment including leading `#` (`window.location.hash`).
    pub hash: String,
}

/// Host bridge for browser-side effects invoked by `browser.*` tasks.
///
/// In a browser (`hydrate-web`), this talks to `window.location`,
/// `window.history.replaceState`, and `navigator.clipboard.writeText`.
/// In tests and native/headless runs, [`HeadlessBrowserEffects`] keeps an
/// in-memory location and clipboard log.
pub trait BrowserEffects: Send + Sync {
    /// Read the current document location.
    fn location(&self) -> BrowserLocation;

    /// Replace the current URL's query/hash via `history.replaceState` and
    /// return the resulting full URL string.
    fn replace_url(&self, example: Option<&str>, hash: Option<&str>) -> String;

    /// Copy `text` to the system clipboard. Returns `true` when dispatched.
    fn copy_text(&self, text: &str) -> bool;

    /// Invoke a typed server action (`POST /_gr/action/<name>`) for `route`.
    ///
    /// Returns the structured JSON response from the server (`{ ok, status,
    /// refused, state, ... }`). Default headless/native implementations fail
    /// closed with HTTP 403 (`no_server`).
    fn invoke_server_action(&self, name: &str, route: &str, _payload: &JsonValue) -> JsonValue {
        json!({
            "ok": false,
            "status": 403,
            "refused": true,
            "reason": "no_server",
            "action": name,
            "route": route,
            "diagnostic": format!("serve.action('{name}') requires an active Grapheme server"),
        })
    }

    /// Fallible variant of [`Self::invoke_server_action`].
    ///
    /// Browser runtimes can override this to signal an async-pending suspension
    /// via [`HostCallError::Fatal`] so the synchronous `StoreSession` aborts
    /// cleanly before mutating state and replays once `fetch` resolves.
    fn invoke_server_action_result(
        &self,
        name: &str,
        route: &str,
        payload: &JsonValue,
    ) -> Result<JsonValue, HostCallError> {
        Ok(self.invoke_server_action(name, route, payload))
    }

    /// Invoke an externally bridged client capability (such as `unkernel.exec`)
    /// registered on `window.__graphemeCapabilities[module][op]` in a browser.
    ///
    /// Like [`Self::invoke_server_action_result`], browser runtimes may return
    /// an async-pending suspension error so the synchronous `StoreSession` aborts
    /// cleanly and replays once the JS Promise resolves.
    fn invoke_client_capability_result(
        &self,
        module: &str,
        op: &str,
        _args: &JsonValue,
    ) -> Result<JsonValue, HostCallError> {
        Err(HostCallError::Fatal(format!(
            "client capability '{module}.{op}' requires a browser bridge (register window.__graphemeCapabilities.{module}.{op})"
        )))
    }
}

type ActionHandler = Box<dyn Fn(&str, &str, &JsonValue) -> JsonValue + Send + Sync>;
type ClientCapabilityHandler =
    Box<dyn Fn(&str, &str, &JsonValue) -> Result<JsonValue, HostCallError> + Send + Sync>;

/// In-memory [`BrowserEffects`] for tests, SSR, and native desktop sessions.
#[derive(Default)]
pub struct HeadlessBrowserEffects {
    state: Mutex<HeadlessState>,
    action_handler: Option<ActionHandler>,
    client_handler: Option<ClientCapabilityHandler>,
}

impl std::fmt::Debug for HeadlessBrowserEffects {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeadlessBrowserEffects")
            .field("state", &self.state)
            .field("has_action_handler", &self.action_handler.is_some())
            .field("has_client_handler", &self.client_handler.is_some())
            .finish()
    }
}

#[derive(Debug)]
struct HeadlessState {
    origin: String,
    location: BrowserLocation,
    copied: Vec<String>,
}

impl Default for HeadlessState {
    fn default() -> Self {
        Self {
            origin: "https://grapheme-lang.org".to_string(),
            location: BrowserLocation {
                href: "https://grapheme-lang.org/".to_string(),
                pathname: "/".to_string(),
                search: String::new(),
                hash: String::new(),
            },
            copied: Vec::new(),
        }
    }
}

impl HeadlessBrowserEffects {
    /// Start at `https://grapheme-lang.org/`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Start at a specific URL (e.g. `https://grapheme-lang.org/playground?example=csv`).
    pub fn with_url(url: &str) -> Self {
        let (origin, location) = parse_url_parts(url);
        Self {
            state: Mutex::new(HeadlessState {
                origin,
                location,
                copied: Vec::new(),
            }),
            action_handler: None,
            client_handler: None,
        }
    }

    /// Attach a custom server-action handler for headless tests.
    pub fn with_action_handler<F>(mut self, handler: F) -> Self
    where
        F: Fn(&str, &str, &JsonValue) -> JsonValue + Send + Sync + 'static,
    {
        self.action_handler = Some(Box::new(handler));
        self
    }

    /// Attach a custom client-capability handler (e.g. mocking `unkernel.*`) for headless tests.
    pub fn with_client_capability_handler<F>(mut self, handler: F) -> Self
    where
        F: Fn(&str, &str, &JsonValue) -> Result<JsonValue, HostCallError> + Send + Sync + 'static,
    {
        self.client_handler = Some(Box::new(handler));
        self
    }

    /// Strings passed to [`BrowserEffects::copy_text`], in order.
    pub fn copied(&self) -> Vec<String> {
        self.state
            .lock()
            .map(|guard| guard.copied.clone())
            .unwrap_or_default()
    }
}

impl BrowserEffects for HeadlessBrowserEffects {
    fn location(&self) -> BrowserLocation {
        self.state
            .lock()
            .map(|guard| guard.location.clone())
            .unwrap_or_default()
    }

    fn replace_url(&self, example: Option<&str>, hash: Option<&str>) -> String {
        let Ok(mut guard) = self.state.lock() else {
            return String::new();
        };
        let search = match example.filter(|value| !value.is_empty()) {
            Some(ex) => format!("?example={}", percent_encode_query(ex)),
            None => String::new(),
        };
        let hash = match hash.filter(|value| !value.is_empty()) {
            Some(h) if h.starts_with('#') => h.to_string(),
            Some(h) => format!("#{h}"),
            None => String::new(),
        };
        let href = format!(
            "{}{}{}{}",
            guard.origin, guard.location.pathname, search, hash
        );
        guard.location.search = search;
        guard.location.hash = hash;
        guard.location.href = href.clone();
        href
    }

    fn copy_text(&self, text: &str) -> bool {
        if let Ok(mut guard) = self.state.lock() {
            guard.copied.push(text.to_string());
            true
        } else {
            false
        }
    }

    fn invoke_server_action(&self, name: &str, route: &str, payload: &JsonValue) -> JsonValue {
        if let Some(handler) = &self.action_handler {
            return handler(name, route, payload);
        }
        json!({
            "ok": false,
            "status": 403,
            "refused": true,
            "reason": "no_server",
            "action": name,
            "route": route,
            "diagnostic": format!("serve.action('{name}') requires an active Grapheme server"),
        })
    }

    fn invoke_client_capability_result(
        &self,
        module: &str,
        op: &str,
        args: &JsonValue,
    ) -> Result<JsonValue, HostCallError> {
        if let Some(handler) = &self.client_handler {
            return handler(module, op, args);
        }
        Err(HostCallError::Fatal(format!(
            "client capability '{module}.{op}' requires a browser bridge (register window.__graphemeCapabilities.{module}.{op})"
        )))
    }
}

/// Register the `browser` and `serve` host modules on `registry` so tasks can
/// call `browser.*` and `serve.action`.
pub fn register_browser_module(registry: &mut ModuleRegistry) {
    let ops = [
        "run_grapheme",
        "location",
        "replace_url",
        "copy_text",
        "encode_share",
        "decode_share",
        "share_playground",
    ];
    registry.register_host_module(ModuleManifest {
        module_id: "browser".to_string(),
        version: "0.1.0".to_string(),
        abi: ModuleAbi::MirV1,
        entrypoint: "browser".to_string(),
        exported_ops: ops
            .into_iter()
            .map(|op| ExportedOp {
                op: op.to_string(),
                input_schema_ref: None,
                output_schema_ref: None,
                effect: EffectKind::Io,
            })
            .collect(),
        required_capabilities: Vec::new(),
        limits: ResourceLimits {
            max_cpu_ms: 10_000,
            max_memory_mb: 128,
            max_io_bytes: 16 * 1024 * 1024,
            max_network_calls: 0,
        },
    });

    registry.register_host_module(ModuleManifest {
        module_id: "serve".to_string(),
        version: "0.1.0".to_string(),
        abi: ModuleAbi::MirV1,
        entrypoint: "serve".to_string(),
        exported_ops: vec![ExportedOp {
            op: "action".to_string(),
            input_schema_ref: None,
            output_schema_ref: None,
            effect: EffectKind::Network,
        }],
        required_capabilities: Vec::new(),
        limits: ResourceLimits {
            max_cpu_ms: 10_000,
            max_memory_mb: 64,
            max_io_bytes: 4 * 1024 * 1024,
            max_network_calls: 16,
        },
    });
}

fn is_builtin_browser_or_stdlib_module(module: &str) -> bool {
    matches!(
        module,
        "core" | "json" | "csv" | "yaml" | "html" | "browser" | "serve"
    )
}

fn is_host_only_module(module: &str) -> bool {
    matches!(
        module,
        "fs" | "io"
            | "net"
            | "http"
            | "tcp"
            | "sql"
            | "surreal"
            | "secrets"
            | "env"
            | "smtp"
            | "compiler"
            | "process"
            | "os"
    )
}

/// Scan a compiled artifact's MIR and register any external client capability
/// modules (such as `unkernel.*`) as `MirV1` host modules on `registry`, so
/// browser hydration can dispatch them through [`BrowserEffects::invoke_client_capability_result`].
#[cfg(feature = "html")]
pub fn register_artifact_client_modules(
    registry: &mut ModuleRegistry,
    artifact: &grapheme_artifact::ArtifactEnvelope,
) {
    use std::collections::{BTreeMap, BTreeSet};

    let mut ops_by_module: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for function in &artifact.payload.mir.functions {
        for block in &function.blocks {
            for inst in &block.instructions {
                let grapheme_artifact::MirInst::Call {
                    module,
                    op,
                    capability,
                    ..
                } = inst
                else {
                    continue;
                };
                let module_id = module
                    .as_deref()
                    .map(str::to_ascii_lowercase)
                    .or_else(|| capability.0.split('.').next().map(str::to_ascii_lowercase));
                let Some(module_id) = module_id else {
                    continue;
                };
                if module_id.is_empty()
                    || is_builtin_browser_or_stdlib_module(&module_id)
                    || is_host_only_module(&module_id)
                {
                    continue;
                }
                let op_name = if !op.is_empty() {
                    op.as_str()
                } else {
                    capability
                        .0
                        .split_once('.')
                        .map(|(_, rhs)| rhs)
                        .unwrap_or("")
                };
                if !op_name.is_empty() {
                    ops_by_module
                        .entry(module_id)
                        .or_default()
                        .insert(op_name.to_string());
                }
            }
        }
    }

    for (module_id, ops) in ops_by_module {
        registry.register_host_module(ModuleManifest {
            module_id: module_id.clone(),
            version: "0.1.0".to_string(),
            abi: ModuleAbi::MirV1,
            entrypoint: module_id,
            exported_ops: ops
                .into_iter()
                .map(|op| ExportedOp {
                    op,
                    input_schema_ref: None,
                    output_schema_ref: None,
                    effect: EffectKind::Io,
                })
                .collect(),
            required_capabilities: Vec::new(),
            limits: ResourceLimits {
                max_cpu_ms: 60_000,
                max_memory_mb: 256,
                max_io_bytes: 32 * 1024 * 1024,
                max_network_calls: 0,
            },
        });
    }
}

/// Capability interceptor handling `browser.*`, `serve.action`, and externally
/// bridged client capabilities (e.g. `unkernel.*`) against `effects`.
pub fn dispatch_browser_call(
    effects: &dyn BrowserEffects,
    call: &CapabilityCall,
) -> Option<Result<JsonValue, HostCallError>> {
    let module = call
        .module
        .as_deref()
        .map(str::to_ascii_lowercase)
        .or_else(|| {
            call.capability
                .split('.')
                .next()
                .map(str::to_ascii_lowercase)
        })?;
    if module == "serve" {
        return match call.op.as_str() {
            "action" => {
                let name = arg_str(&call.args, "name").unwrap_or("").trim();
                if name.is_empty() {
                    return Some(Err(HostCallError::Fatal(
                        "serve.action requires non-empty 'name'".into(),
                    )));
                }
                let route = arg_str(&call.args, "route")
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        let p = effects.location().pathname;
                        if p.is_empty() { "/".to_string() } else { p }
                    });
                let payload = call
                    .args
                    .get("payload")
                    .cloned()
                    .filter(|v| !v.is_null())
                    .unwrap_or_else(|| json!({}));
                Some(effects.invoke_server_action_result(name, &route, &payload))
            }
            other => Some(Err(HostCallError::Fatal(format!(
                "unknown serve capability op 'serve.{other}'"
            )))),
        };
    }
    if module != "browser" {
        if is_builtin_browser_or_stdlib_module(&module) || is_host_only_module(&module) {
            return None;
        }
        return Some(effects.invoke_client_capability_result(
            &module,
            call.op.as_str(),
            &call.args,
        ));
    }

    let result = match call.op.as_str() {
        "run_grapheme" => {
            #[cfg(feature = "compiler")]
            {
                let source = arg_str(&call.args, "source").unwrap_or("");
                let args_val = call.args.get("args");
                Ok(run_grapheme_value(source, args_val))
            }
            #[cfg(not(feature = "compiler"))]
            {
                Ok(error_payload(
                    "NO_COMPILER",
                    "browser.run_grapheme requires the full hydrate-web bundle (compiler feature)",
                    0,
                ))
            }
        }
        "location" => {
            let loc = effects.location();
            let example = query_param(&loc.search, "example").unwrap_or_default();
            let decoded = loc
                .hash
                .strip_prefix("#code=")
                .and_then(decode_share_payload);
            let (has_share, share_code, share_args) = match decoded {
                Some((code, args)) => (true, code, args),
                None => (false, String::new(), String::new()),
            };
            Ok(json!({
                "href": loc.href,
                "pathname": loc.pathname,
                "search": loc.search,
                "hash": loc.hash,
                "example": example,
                "has_share": has_share,
                "share_code": share_code,
                "share_args": share_args,
            }))
        }
        "replace_url" => {
            let example = arg_str(&call.args, "example").filter(|s| !s.is_empty());
            let hash = arg_str(&call.args, "hash").filter(|s| !s.is_empty());
            let url = effects.replace_url(example, hash);
            Ok(json!({ "url": url }))
        }
        "copy_text" => {
            let text = arg_str(&call.args, "text").unwrap_or("");
            let ok = effects.copy_text(text);
            Ok(json!({ "ok": ok }))
        }
        "encode_share" => {
            let source = arg_str(&call.args, "source").unwrap_or("");
            let args = arg_str(&call.args, "args").unwrap_or("");
            let encoded = encode_share_payload(source, args);
            Ok(json!({ "code": encoded }))
        }
        "decode_share" => {
            let raw = arg_str(&call.args, "code")
                .or_else(|| arg_str(&call.args, "hash"))
                .unwrap_or("");
            let trimmed = raw.strip_prefix("#code=").unwrap_or(raw);
            match decode_share_payload(trimmed) {
                Some((source, args)) => Ok(json!({
                    "ok": true,
                    "source": source,
                    "args": args,
                })),
                None => Ok(json!({
                    "ok": false,
                    "source": "",
                    "args": "",
                })),
            }
        }
        "share_playground" => {
            let source = arg_str(&call.args, "source").unwrap_or("");
            let args = arg_str(&call.args, "args").unwrap_or("");
            let encoded = encode_share_payload(source, args);
            let hash = format!("code={encoded}");
            let url = effects.replace_url(None, Some(&hash));
            let copied = effects.copy_text(&url);
            Ok(json!({
                "ok": true,
                "copied": copied,
                "url": url,
                "hash": format!("#{hash}"),
            }))
        }
        other => Err(HostCallError::Fatal(format!(
            "unknown browser capability op 'browser.{other}'"
        ))),
    };
    Some(result)
}

/// Compile and run `source` in-process against [`WasmStdlibHost`].
///
/// `args_json` is an optional JSON string bound as entrypoint parameters (blank
/// means no args). Returns a structured JSON object for UI bindings (`ok`,
/// `phase`, `outcome`, `status_label`, `artifact_id`, `elapsed_ms`,
/// `step_count`, `steps_summary`, `failed_step`, `steps`, `tail_steps`,
/// `final_state`, `raw_json`, `error_code`, `message`, `lint_warnings`).
#[cfg(feature = "compiler")]
pub fn run_grapheme_source(source: &str, args_json: Option<&str>) -> JsonValue {
    let args_val = args_json.map(|s| JsonValue::String(s.to_string()));
    run_grapheme_value(source, args_val.as_ref())
}

#[cfg(feature = "compiler")]
fn run_grapheme_value(source: &str, args_val: Option<&JsonValue>) -> JsonValue {
    let started = Instant::now();
    let parsed_args = match args_val {
        None | Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                serde_json::from_str::<JsonValue>(trimmed)
                    .map(Some)
                    .map_err(|err| format!("invalid args JSON: {err}"))
            }
        }
        Some(other) => Ok(Some(other.clone())),
    };

    let args = match parsed_args {
        Ok(args) => args,
        Err(message) => {
            let elapsed_ms = elapsed_ms(started);
            return error_payload("CLIENT_ERROR", &message, elapsed_ms);
        }
    };

    let mut builder = GraphemeEngine::builder()
        .with_strict_stage_b_container_execution(false)
        .with_prefer_stage_b_wasix(false)
        .with_initial_state_current(json!({}))
        .with_host_factory(|| Box::new(WasmStdlibHost));
    if let Some(args) = args {
        builder = builder.with_entrypoint_args(args);
    }
    let engine = builder.build();

    match engine.execute_source(source) {
        Ok(payload) => {
            let elapsed_ms = elapsed_ms(started);
            format_execute_payload(payload, elapsed_ms)
        }
        Err(err) => {
            let elapsed_ms = elapsed_ms(started);
            let code = match &err {
                GraphemeSdkError::Compiler(_) => "COMPILE_ERROR",
                GraphemeSdkError::Runtime(_) => "RUNTIME_ERROR",
                _ => "ENGINE_ERROR",
            };
            error_payload(code, &err.to_string(), elapsed_ms)
        }
    }
}

#[cfg(feature = "compiler")]
fn format_execute_payload(
    payload: grapheme_sdk::ExecuteResultPayload,
    elapsed_ms: u64,
) -> JsonValue {
    let ok = matches!(payload.execution.outcome, ExecutionOutcome::Succeeded);
    let outcome = match payload.execution.outcome {
        ExecutionOutcome::Succeeded => "succeeded",
        ExecutionOutcome::RetryableFailure => "retryable_failure",
        ExecutionOutcome::FatalFailure => "fatal_failure",
    };

    let pipeline = payload
        .final_state
        .get("pipeline")
        .and_then(JsonValue::as_array)
        .cloned()
        .unwrap_or_default();

    let steps: Vec<JsonValue> = pipeline
        .iter()
        .enumerate()
        .map(|(fallback_idx, entry)| {
            let index = entry
                .get("index")
                .and_then(JsonValue::as_u64)
                .map(|n| n as usize)
                .unwrap_or(fallback_idx);
            let raw_fn = entry
                .get("function_name")
                .and_then(JsonValue::as_str)
                .unwrap_or("main");
            let function_name = if raw_fn.starts_with("__inline") {
                "inline"
            } else {
                raw_fn
            };
            let op = entry.get("op").and_then(JsonValue::as_str).unwrap_or("");
            let step_ok = entry.get("ok").and_then(JsonValue::as_bool).unwrap_or(true);
            let shape = entry
                .get("output")
                .map(shape_of)
                .unwrap_or_else(|| "null".to_string());
            let iter = entry
                .get("iteration_index")
                .and_then(JsonValue::as_u64)
                .map(|n| format!("#{n}"))
                .unwrap_or_default();
            let depth = entry
                .get("call_depth")
                .and_then(JsonValue::as_u64)
                .unwrap_or(0);
            json!({
                "id": format!("step-{index}"),
                "index": index,
                "num": format!("{:02}", index + 1),
                "function_name": function_name,
                "op": op,
                "ok": step_ok,
                "shape": shape,
                "iter": iter,
                "depth": depth,
            })
        })
        .collect();

    let step_count = steps.len();
    let tail_start = step_count.saturating_sub(10);
    let tail_steps: Vec<JsonValue> = steps[tail_start..].to_vec();

    let failed_step = steps
        .iter()
        .find(|step| !step.get("ok").and_then(JsonValue::as_bool).unwrap_or(true))
        .and_then(|step| step.get("index").and_then(JsonValue::as_u64))
        .map(|idx| idx as usize + 1)
        .unwrap_or(0);

    let (phase, status_label, error_code, message) = if ok {
        ("ok", "ok".to_string(), String::new(), String::new())
    } else {
        let code = match payload.execution.outcome {
            ExecutionOutcome::Succeeded => "SUCCEEDED",
            ExecutionOutcome::RetryableFailure => "RETRYABLE_FAILURE",
            ExecutionOutcome::FatalFailure => "FATAL_FAILURE",
        };
        let msg = payload
            .execution
            .message
            .clone()
            .unwrap_or_else(|| "execution did not succeed".to_string());
        if step_count > 0 {
            let step_num = if failed_step > 0 { failed_step } else { 1 };
            (
                "refused",
                format!("refused · step {:02}", step_num),
                code.to_string(),
                msg,
            )
        } else {
            ("error", "failed".to_string(), code.to_string(), msg)
        }
    };

    let current = payload
        .final_state
        .get("current")
        .cloned()
        .unwrap_or(JsonValue::Null);
    let final_state = if ok {
        serde_json::to_string_pretty(&current).unwrap_or_else(|_| "null".to_string())
    } else {
        String::new()
    };

    let lint_warnings: Vec<String> = payload
        .lint_warnings
        .iter()
        .map(|w| {
            serde_json::to_value(w)
                .ok()
                .and_then(|v| {
                    let msg = v.get("message").and_then(JsonValue::as_str)?;
                    let code = v.get("code").and_then(JsonValue::as_str);
                    Some(match code {
                        Some(code) => format!("{code}: {msg}"),
                        None => msg.to_string(),
                    })
                })
                .unwrap_or_else(|| format!("{w:?}"))
        })
        .collect();

    let mut raw_obj = Map::new();
    raw_obj.insert("ok".to_string(), JsonValue::Bool(ok));
    raw_obj.insert(
        "artifact_id".to_string(),
        JsonValue::String(payload.artifact_id.clone()),
    );
    raw_obj.insert(
        "execution".to_string(),
        serde_json::to_value(&payload.execution).unwrap_or(JsonValue::Null),
    );
    raw_obj.insert("final_state".to_string(), payload.final_state);
    if !payload.lint_warnings.is_empty() {
        raw_obj.insert(
            "lint_warnings".to_string(),
            serde_json::to_value(&payload.lint_warnings).unwrap_or(JsonValue::Array(Vec::new())),
        );
    }
    if !ok {
        raw_obj.insert(
            "error".to_string(),
            json!({ "code": error_code, "message": message }),
        );
    }
    let raw_json = serde_json::to_string_pretty(&JsonValue::Object(raw_obj)).unwrap_or_default();

    let step_word = if step_count == 1 { "step" } else { "steps" };
    let steps_summary = format!("{step_count} {step_word} · {elapsed_ms} ms");

    json!({
        "ok": ok,
        "phase": phase,
        "outcome": outcome,
        "status_label": status_label,
        "artifact_id": payload.artifact_id,
        "elapsed_ms": elapsed_ms,
        "elapsed_label": format!("{elapsed_ms} ms"),
        "step_count": step_count,
        "trace_tab": format!("Trace ({step_count})"),
        "steps_summary": steps_summary,
        "failed_step": failed_step,
        "steps": steps,
        "tail_steps": tail_steps,
        "final_state": final_state,
        "raw_json": raw_json,
        "error_code": error_code,
        "message": message,
        "lint_warnings": lint_warnings,
    })
}

fn error_payload(code: &str, message: &str, elapsed_ms: u64) -> JsonValue {
    let raw = json!({
        "ok": false,
        "error": {
            "code": code,
            "message": message,
        }
    });
    let raw_json = serde_json::to_string_pretty(&raw).unwrap_or_default();
    json!({
        "ok": false,
        "phase": "error",
        "outcome": "failed",
        "status_label": "failed",
        "artifact_id": "",
        "elapsed_ms": elapsed_ms,
        "elapsed_label": format!("{elapsed_ms} ms"),
        "step_count": 0,
        "trace_tab": "Trace (0)",
        "steps_summary": format!("0 steps · {elapsed_ms} ms"),
        "failed_step": 0,
        "steps": [],
        "tail_steps": [],
        "final_state": "",
        "raw_json": raw_json,
        "error_code": code,
        "message": message,
        "lint_warnings": [],
    })
}

#[cfg(feature = "compiler")]
fn elapsed_ms(started: Instant) -> u64 {
    started.elapsed().as_millis().min(u64::MAX as u128) as u64
}

#[cfg(feature = "compiler")]
fn shape_of(value: &JsonValue) -> String {
    match value {
        JsonValue::Null => "null".to_string(),
        JsonValue::Bool(_) => "boolean".to_string(),
        JsonValue::Number(_) => "number".to_string(),
        JsonValue::String(_) => "string".to_string(),
        JsonValue::Array(items) => format!("list[{}]", items.len()),
        JsonValue::Object(map) => {
            if map.get("_kind").and_then(JsonValue::as_str) == Some("object")
                && let Some(keys) = map.get("_keys").and_then(JsonValue::as_u64)
            {
                return format!("object{{{keys}}}");
            }
            format!("object{{{}}}", map.len())
        }
    }
}

fn arg_str<'a>(args: &'a JsonValue, key: &str) -> Option<&'a str> {
    args.get(key).and_then(JsonValue::as_str)
}

/// Encode `{ s, a? }` into the UTF-8 Base64 format used by `grapheme-lang.org/playground#code=...`.
pub fn encode_share_payload(source: &str, args: &str) -> String {
    let payload = if args.is_empty() {
        json!({ "s": source })
    } else {
        json!({ "s": source, "a": args })
    };
    let text = serde_json::to_string(&payload).unwrap_or_default();
    b64_encode(text.as_bytes())
}

/// Decode a `playground#code=...` Base64 payload into `(source, args)`.
pub fn decode_share_payload(encoded: &str) -> Option<(String, String)> {
    let bytes = b64_decode(encoded)?;
    let text = String::from_utf8(bytes).ok()?;
    let value: JsonValue = serde_json::from_str(&text).ok()?;
    let source = value.get("s")?.as_str()?.to_string();
    let args = value
        .get("a")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_string();
    Some((source, args))
}

/// Build an `Arc<dyn BrowserEffects>` backed by [`HeadlessBrowserEffects`].
pub fn headless_effects() -> Arc<dyn BrowserEffects> {
    Arc::new(HeadlessBrowserEffects::new())
}

fn query_param(search: &str, name: &str) -> Option<String> {
    let query = search.strip_prefix('?').unwrap_or(search);
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if percent_decode(k) == name {
            return Some(percent_decode(v));
        }
    }
    None
}

fn parse_url_parts(url: &str) -> (String, BrowserLocation) {
    let (without_hash, hash) = match url.split_once('#') {
        Some((before, after)) => (before, format!("#{after}")),
        None => (url, String::new()),
    };
    let (without_query, search) = match without_hash.split_once('?') {
        Some((before, after)) => (before, format!("?{after}")),
        None => (without_hash, String::new()),
    };
    let (origin, pathname) = if let Some(scheme_end) = without_query.find("://") {
        let rest_start = scheme_end + 3;
        match without_query[rest_start..].find('/') {
            Some(slash) => (
                without_query[..rest_start + slash].to_string(),
                without_query[rest_start + slash..].to_string(),
            ),
            None => (without_query.to_string(), "/".to_string()),
        }
    } else if without_query.starts_with('/') {
        (String::new(), without_query.to_string())
    } else {
        (String::new(), format!("/{without_query}"))
    };
    (
        origin,
        BrowserLocation {
            href: url.to_string(),
            pathname,
            search,
            hash,
        },
    )
}

fn percent_encode_query(input: &str) -> String {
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

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((hi << 4) | lo);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(B64_TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn b64_decode(input: &str) -> Option<Vec<u8>> {
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !clean.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(clean.len() / 4 * 3);
    let (chunks, _) = clean.as_chunks::<4>();
    for chunk in chunks {
        let a = b64_val(chunk[0])?;
        let b = b64_val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = b64_val(chunk[2])?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = b64_val(chunk[3])?;
                out.push((c << 6) | d);
            }
        }
    }
    Some(out)
}

fn b64_val(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "compiler")]
    #[test]
    fn wasm_runner_executes_pure_and_transform_programs() {
        let src = r#"
import core from "grapheme/core"
import csv from "grapheme/csv"

query ActivePeople {
  set {
    raw: "name,team,status\nAda,platform,active\nLin,data,inactive\nSam,platform,active"
  }
  |> csv.to_list(text: $state.raw)
  |> core.filter(items: $state, field: "status", equals: "active")
  |> core.map(items: $state, field: "name")
}
"#;
        let out = run_grapheme_source(src, None);
        assert_eq!(out["ok"], json!(true), "{out}");
        assert_eq!(out["phase"], json!("ok"));
        assert!(!out["artifact_id"].as_str().unwrap().is_empty(), "{out}");
        assert_eq!(out["step_count"], json!(4));
        assert!(out["final_state"].as_str().unwrap().contains("Ada"));

        let yaml_src = r#"
import core from "grapheme/core"
import yaml from "grapheme/yaml"

query Yaml {
  set { text: "service: checkout\nreplicas: 3" }
  |> yaml.to_json(text: $state.text)
}
"#;
        let yaml_out = run_grapheme_source(yaml_src, None);
        assert_eq!(yaml_out["ok"], json!(true), "{yaml_out}");
        assert!(
            yaml_out["final_state"]
                .as_str()
                .unwrap()
                .contains("checkout")
        );
    }

    #[cfg(feature = "compiler")]
    #[test]
    fn wasm_runner_refuses_http_outside_profile() {
        let src = r#"
import http from "grapheme/http"

query NeedsHttp {
  http.get(url: "https://example.com")
}
"#;
        let out = run_grapheme_source(src, None);
        assert_eq!(out["ok"], json!(false), "{out}");
        assert_eq!(out["phase"], json!("refused"));
        assert_eq!(out["status_label"], json!("refused · step 01"));
        assert!(
            out["message"]
                .as_str()
                .unwrap()
                .contains("outside the Wasm stdlib profile"),
            "{out}"
        );
    }

    #[test]
    fn share_payload_round_trips_utf8() {
        let src = "fn main {\n  core.value(value: \"café → ok\")\n}\n";
        let args = "{\"label\": \"grapheme\"}";
        let encoded = encode_share_payload(src, args);
        let (decoded_src, decoded_args) = decode_share_payload(&encoded).expect("decode");
        assert_eq!(decoded_src, src);
        assert_eq!(decoded_args, args);
    }

    #[test]
    fn headless_effects_updates_url_and_records_clipboard() {
        let fx =
            HeadlessBrowserEffects::with_url("https://grapheme-lang.org/playground?example=csv");
        assert_eq!(fx.location().pathname, "/playground");
        assert_eq!(fx.location().search, "?example=csv");
        let updated = fx.replace_url(None, Some("code=abc"));
        assert_eq!(updated, "https://grapheme-lang.org/playground#code=abc");
        assert!(fx.copy_text(&updated));
        assert_eq!(fx.copied(), vec![updated]);
    }

    #[test]
    fn serve_action_dispatches_to_effects_and_fails_closed_headless() {
        let call = CapabilityCall {
            capability: "serve.action".to_string(),
            module: Some("serve".to_string()),
            op: "action".to_string(),
            args: json!({
                "name": "SaveNote",
                "payload": { "text": "hello" },
            }),
            arg_count: 2,
            step_index: 0,
        };

        let headless = HeadlessBrowserEffects::with_url("https://example.test/posts/abc");
        let denied = dispatch_browser_call(&headless, &call)
            .expect("handled")
            .expect("json envelope");
        assert_eq!(denied["ok"], false);
        assert_eq!(denied["status"], 403);
        assert_eq!(denied["refused"], true);
        assert_eq!(denied["reason"], "no_server");
        assert_eq!(denied["route"], "/posts/abc");

        let wired = HeadlessBrowserEffects::with_url("https://example.test/posts/abc")
            .with_action_handler(|name, route, payload| {
                json!({
                    "ok": true,
                    "status": 200,
                    "action": name,
                    "route": route,
                    "echo": payload["text"],
                })
            });
        let ok = dispatch_browser_call(&wired, &call)
            .expect("handled")
            .expect("json envelope");
        assert_eq!(ok["ok"], true);
        assert_eq!(ok["status"], 200);
        assert_eq!(ok["action"], "SaveNote");
        assert_eq!(ok["route"], "/posts/abc");
        assert_eq!(ok["echo"], "hello");
    }

    #[test]
    fn client_capability_dispatches_to_bridge_and_fails_closed_headless() {
        let call = CapabilityCall {
            capability: "unkernel.exec".to_string(),
            module: Some("unkernel".to_string()),
            op: "exec".to_string(),
            args: json!({ "cmd": "uname", "args": ["-a"] }),
            arg_count: 2,
            step_index: 0,
        };

        let headless = HeadlessBrowserEffects::new();
        let err = dispatch_browser_call(&headless, &call)
            .expect("handled")
            .expect_err("must fail closed without client bridge");
        let msg = format!("{err:?}");
        assert!(msg.contains("unkernel.exec"), "{msg}");

        let wired =
            HeadlessBrowserEffects::new().with_client_capability_handler(|module, op, args| {
                Ok(json!({
                    "ok": true,
                    "module": module,
                    "op": op,
                    "stdout": format!("Linux unkernel ({})", args["cmd"].as_str().unwrap_or("")),
                }))
            });
        let ok = dispatch_browser_call(&wired, &call)
            .expect("handled")
            .expect("client bridge succeeds");
        assert_eq!(ok["ok"], true);
        assert_eq!(ok["module"], "unkernel");
        assert_eq!(ok["op"], "exec");
        assert_eq!(ok["stdout"], "Linux unkernel (uname)");

        let fs_call = CapabilityCall {
            capability: "fs.read_file".to_string(),
            module: Some("fs".to_string()),
            op: "read_file".to_string(),
            args: json!({ "path": "/etc/passwd" }),
            arg_count: 1,
            step_index: 0,
        };
        assert!(
            dispatch_browser_call(&wired, &fs_call).is_none(),
            "host-only modules like fs must not dispatch to JS client bridge"
        );
    }
}
