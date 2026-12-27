//! Sandboxed WASI/WASIX SSR renderer and file-based router for `grapheme serve`.
//!
//! Reads a single JSON request envelope on stdin:
//! `{ "module": "serve_ssr", "op": "<op>", "args": { ... } }`
//! and writes a normalized Wasix host envelope on stdout:
//! `{ "data": <result>, "meta": { "module": "serve_ssr", "op": "<op>" }, "error": null }`.
//!
//! No sockets and no filesystem access happen inside this Wasm module: the
//! `.gr` orchestrator (`serve.gr`) performs all policy-gated `net.*` / `fs.*` /
//! `compiler.*` calls through the host runtime and delegates pure routing,
//! CLI argument parsing, MIME mapping, and `grapheme-ui::html` SSR here.

mod site_build;

use std::collections::BTreeMap;
use std::io::{self, Read, Write};

use grapheme_ui::html::{HtmlSession, PageMeta, RenderOptions};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue, json};

#[derive(Debug, Deserialize)]
struct WasixRequest {
    #[serde(default)]
    module: String,
    op: String,
    #[serde(default)]
    args: JsonValue,
}

#[derive(Debug, Serialize)]
struct WasixResponse {
    data: JsonValue,
    meta: JsonValue,
    error: Option<String>,
}

fn main() {
    let mut input = String::new();
    if let Err(err) = io::stdin().read_to_string(&mut input) {
        emit_response(WasixResponse {
            data: JsonValue::Null,
            meta: json!({ "module": "serve_ssr" }),
            error: Some(format!("read stdin: {err}")),
        });
        return;
    }

    let req: WasixRequest = match serde_json::from_str(&input) {
        Ok(r) => r,
        Err(err) => {
            emit_response(WasixResponse {
                data: JsonValue::Null,
                meta: json!({ "module": "serve_ssr" }),
                error: Some(format!("parse wasix request: {err}")),
            });
            return;
        }
    };

    let op = req.op.clone();
    let module = if req.module.is_empty() {
        "serve_ssr".to_string()
    } else {
        req.module
    };

    match dispatch(&op, &req.args) {
        Ok(data) => emit_response(WasixResponse {
            data,
            meta: json!({ "module": module, "op": op }),
            error: None,
        }),
        Err(err) => emit_response(WasixResponse {
            data: JsonValue::Null,
            meta: json!({ "module": module, "op": op }),
            error: Some(err),
        }),
    }
}

fn emit_response(resp: WasixResponse) {
    let serialized = serde_json::to_string(&resp)
        .unwrap_or_else(|_| "{\"data\":null,\"meta\":{},\"error\":\"serialize failed\"}".into());
    let mut stdout = io::stdout().lock();
    let _ = stdout.write_all(serialized.as_bytes());
    let _ = stdout.write_all(b"\n");
    let _ = stdout.flush();
}

fn dispatch(op: &str, args: &JsonValue) -> Result<JsonValue, String> {
    match op {
        "parse_cli" => op_parse_cli(args),
        "resolve_plan" => op_resolve_plan(args),
        "render_page" => op_render_page(args),
        "render_error" => op_render_error(args),
        "static_response" => op_static_response(args),
        "json_response" => op_json_response(args),
        "site_build_init" => site_build::op_site_build_init(args),
        "site_build_step" => site_build::op_site_build_step(args),
        other => Err(format!("unknown serve_ssr op '{other}'")),
    }
}

fn op_parse_cli(args: &JsonValue) -> Result<JsonValue, String> {
    let ctx = args.get("context").unwrap_or(args);
    let cfg = ctx.get("config").and_then(JsonValue::as_object);

    let mut host = cfg
        .and_then(|c| c.get("host"))
        .and_then(JsonValue::as_str)
        .unwrap_or("127.0.0.1")
        .to_string();
    let mut port: u16 = cfg
        .and_then(|c| c.get("port"))
        .and_then(JsonValue::as_u64)
        .map(|p| p as u16)
        .unwrap_or(4173);
    let mut bind_override = cfg
        .and_then(|c| c.get("bind"))
        .and_then(JsonValue::as_str)
        .map(str::to_string);
    let mut routes_dir = cfg
        .and_then(|c| c.get("routes_dir"))
        .and_then(JsonValue::as_str)
        .unwrap_or("routes")
        .to_string();
    let mut public_dir = cfg
        .and_then(|c| c.get("public_dir"))
        .and_then(JsonValue::as_str)
        .unwrap_or("public")
        .to_string();
    let mut hmr_enabled = cfg
        .and_then(|c| c.get("hmr").or_else(|| c.get("dev")))
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);
    let mut hydrate_pkg = cfg
        .and_then(|c| c.get("hydrate_pkg"))
        .and_then(JsonValue::as_str)
        .unwrap_or("/_gr/pkg/hydrate_slim.js")
        .to_string();
    let mut max_requests = cfg
        .and_then(|c| c.get("max_requests"))
        .and_then(JsonValue::as_u64);
    let mut cross_origin_isolation: Option<String> = cfg
        .and_then(|c| c.get("cross_origin_isolation"))
        .and_then(parse_isolation_value);
    let mut client_scripts: Vec<String> = Vec::new();
    if let Some(arr) = cfg
        .and_then(|c| c.get("client_scripts"))
        .and_then(JsonValue::as_array)
    {
        for item in arr {
            if let Some(raw) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                client_scripts.push(validate_client_script_url(raw)?);
            }
        }
    }

    if let Some(cli_args) = ctx.get("cli_args").and_then(JsonValue::as_array) {
        let strs: Vec<&str> = cli_args.iter().filter_map(JsonValue::as_str).collect();
        let mut i = 0;
        while i < strs.len() {
            match strs[i] {
                "--bind" | "-b" => {
                    let val = strs
                        .get(i + 1)
                        .ok_or_else(|| format!("{} requires a <host:port> value", strs[i]))?;
                    bind_override = Some((*val).to_string());
                    i += 2;
                }
                "--host" => {
                    let val = strs
                        .get(i + 1)
                        .ok_or("--host requires a hostname or IP value")?;
                    host = (*val).to_string();
                    bind_override = None;
                    i += 2;
                }
                "--port" | "-p" => {
                    let val = strs
                        .get(i + 1)
                        .ok_or_else(|| format!("{} requires a port number", strs[i]))?;
                    port = val
                        .parse::<u16>()
                        .map_err(|_| format!("invalid --port '{val}'"))?;
                    bind_override = None;
                    i += 2;
                }
                "--routes" => {
                    let val = strs
                        .get(i + 1)
                        .ok_or("--routes requires a directory path")?;
                    routes_dir = (*val).to_string();
                    i += 2;
                }
                "--public" => {
                    let val = strs
                        .get(i + 1)
                        .ok_or("--public requires a directory path")?;
                    public_dir = (*val).to_string();
                    i += 2;
                }
                "--hydrate-pkg" => {
                    let val = strs.get(i + 1).ok_or("--hydrate-pkg requires a URL path")?;
                    hydrate_pkg = (*val).to_string();
                    i += 2;
                }
                "--dev" | "--hmr" => {
                    hmr_enabled = true;
                    i += 1;
                }
                "--no-hmr" | "--prod" => {
                    hmr_enabled = false;
                    i += 1;
                }
                "--cross-origin-isolation" => {
                    cross_origin_isolation = Some("credentialless".to_string());
                    i += 1;
                }
                "--client-script" => {
                    let val = strs
                        .get(i + 1)
                        .ok_or("--client-script requires a script URL path")?;
                    client_scripts.push(validate_client_script_url(val)?);
                    i += 2;
                }
                "--max-requests" => {
                    let val = strs
                        .get(i + 1)
                        .ok_or("--max-requests requires an integer")?;
                    let n = val
                        .parse::<u64>()
                        .map_err(|_| format!("invalid --max-requests '{val}'"))?;
                    max_requests = Some(n);
                    i += 2;
                }
                flag if flag.starts_with('-') => {
                    return Err(format!(
                        "unknown flag '{flag}' for `grapheme serve` (supported: --dev, --prod, --no-hmr, --host, --port/-p, --bind/-b, --routes, --public, --hydrate-pkg, --cross-origin-isolation, --client-script, --max-requests)"
                    ));
                }
                pos => {
                    return Err(format!(
                        "project directory '{pos}' does not exist (pass an existing directory or run `grapheme serve` from inside your project)"
                    ));
                }
            }
        }
    }

    let bind = bind_override.unwrap_or_else(|| format!("{host}:{port}"));
    let hmr_path = if hmr_enabled {
        JsonValue::String("/_gr/hmr".to_string())
    } else {
        JsonValue::Null
    };
    let scan_dirs = json!([routes_dir.clone(), public_dir.clone()]);
    let watch_paths = if hmr_enabled {
        scan_dirs.clone()
    } else {
        json!([])
    };

    Ok(json!({
        "bind": bind,
        "dev": hmr_enabled,
        "routes_dir": routes_dir,
        "public_dir": public_dir,
        "scan_dirs": scan_dirs,
        "hmr_path": hmr_path,
        "watch_paths": watch_paths,
        "hydrate_pkg": hydrate_pkg,
        "max_requests": max_requests,
        "cross_origin_isolation": cross_origin_isolation,
        "client_scripts": client_scripts,
    }))
}

fn validate_client_script_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if !trimmed.starts_with('/') || trimmed.starts_with("//") || trimmed.starts_with("/\\") {
        return Err(format!(
            "client_scripts entry '{trimmed}' must be a same-origin relative path starting with '/'"
        ));
    }
    if trimmed.contains('\\')
        || trimmed
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>'))
    {
        return Err(format!(
            "client_scripts entry '{trimmed}' contains disallowed characters"
        ));
    }
    Ok(trimmed.to_string())
}

fn parse_isolation_value(v: &JsonValue) -> Option<String> {
    if let Some(b) = v.as_bool() {
        return b.then(|| "credentialless".to_string());
    }
    if let Some(s) = v.as_str() {
        let trimmed = s.trim();
        if trimmed.eq_ignore_ascii_case("require-corp") {
            return Some("require-corp".to_string());
        }
        if trimmed.eq_ignore_ascii_case("credentialless") || trimmed.eq_ignore_ascii_case("true") {
            return Some("credentialless".to_string());
        }
    }
    None
}

fn apply_isolation_headers(
    headers: &mut serde_json::Map<String, JsonValue>,
    isolation: Option<&str>,
    is_static: bool,
) {
    let Some(coep) = isolation.filter(|s| !s.is_empty()) else {
        return;
    };
    headers.insert(
        "cross-origin-opener-policy".to_string(),
        JsonValue::String("same-origin".to_string()),
    );
    headers.insert(
        "cross-origin-embedder-policy".to_string(),
        JsonValue::String(coep.to_string()),
    );
    if is_static {
        headers.insert(
            "cross-origin-resource-policy".to_string(),
            JsonValue::String("same-origin".to_string()),
        );
    }
}

#[derive(Debug, Clone)]
enum RouteSegment {
    Static(String),
    Param(String),
    CatchAll(String),
}

#[derive(Debug, Clone)]
struct CompiledRoute {
    rel_path: String,
    full_path: String,
    segments: Vec<RouteSegment>,
    is_not_found: bool,
}

impl CompiledRoute {
    fn specificity(&self) -> (u8, usize, usize) {
        let mut has_catch_all = 0u8;
        let mut static_count = 0usize;
        for seg in &self.segments {
            match seg {
                RouteSegment::Static(_) => static_count += 1,
                RouteSegment::Param(_) => {}
                RouteSegment::CatchAll(_) => has_catch_all = 1,
            }
        }
        // Sort ascending: non-catch-all first, more static segments first, more total segments first.
        (
            has_catch_all,
            usize::MAX - static_count,
            usize::MAX - self.segments.len(),
        )
    }

    fn match_path(&self, req_segments: &[&str]) -> Option<BTreeMap<String, String>> {
        if self.is_not_found {
            return None;
        }
        let mut params = BTreeMap::new();
        let mut r_idx = 0usize;
        let mut p_idx = 0usize;
        while r_idx < self.segments.len() {
            match &self.segments[r_idx] {
                RouteSegment::Static(lit) => {
                    if p_idx >= req_segments.len() || req_segments[p_idx] != lit {
                        return None;
                    }
                    r_idx += 1;
                    p_idx += 1;
                }
                RouteSegment::Param(name) => {
                    if p_idx >= req_segments.len() || req_segments[p_idx].is_empty() {
                        return None;
                    }
                    params.insert(name.clone(), req_segments[p_idx].to_string());
                    r_idx += 1;
                    p_idx += 1;
                }
                RouteSegment::CatchAll(name) => {
                    let rest = req_segments[p_idx..].join("/");
                    params.insert(name.clone(), rest);
                    return Some(params);
                }
            }
        }
        if p_idx == req_segments.len() {
            Some(params)
        } else {
            None
        }
    }
}

fn parse_route_file(rel_path: &str, full_path: &str) -> Option<CompiledRoute> {
    let trimmed = rel_path.strip_suffix(".gr")?;
    if trimmed == "404" {
        return Some(CompiledRoute {
            rel_path: rel_path.to_string(),
            full_path: full_path.to_string(),
            segments: Vec::new(),
            is_not_found: true,
        });
    }

    let raw_parts: Vec<&str> = trimmed.split('/').filter(|s| !s.is_empty()).collect();
    let mut segments = Vec::new();
    for (idx, part) in raw_parts.iter().enumerate() {
        let is_last = idx + 1 == raw_parts.len();
        if is_last && *part == "index" {
            continue;
        }
        if let Some(inner) = part.strip_prefix("[...").and_then(|s| s.strip_suffix(']'))
            && !inner.is_empty()
        {
            segments.push(RouteSegment::CatchAll(inner.to_string()));
            continue;
        }
        if let Some(inner) = part.strip_prefix('[').and_then(|s| s.strip_suffix(']'))
            && !inner.is_empty()
        {
            segments.push(RouteSegment::Param(inner.to_string()));
            continue;
        }
        segments.push(RouteSegment::Static((*part).to_string()));
    }

    Some(CompiledRoute {
        rel_path: rel_path.to_string(),
        full_path: full_path.to_string(),
        segments,
        is_not_found: false,
    })
}

fn normalize_url_path(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "/" {
        return Ok("/".to_string());
    }
    let mut clean_parts = Vec::new();
    for part in trimmed.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err("path traversal is not allowed".to_string());
        }
        clean_parts.push(part);
    }
    if clean_parts.is_empty() {
        Ok("/".to_string())
    } else {
        Ok(format!("/{}", clean_parts.join("/")))
    }
}

fn op_resolve_plan(args: &JsonValue) -> Result<JsonValue, String> {
    let request = args
        .get("request")
        .ok_or("resolve_plan requires 'request'")?;
    let context = args.get("context").cloned().unwrap_or_else(|| json!({}));
    let parsed_cli = op_parse_cli(&json!({ "context": context }))?;
    let hmr_path = parsed_cli
        .get("hmr_path")
        .cloned()
        .unwrap_or(JsonValue::Null);
    let hydrate_pkg = parsed_cli
        .get("hydrate_pkg")
        .and_then(JsonValue::as_str)
        .unwrap_or("/pkg/hydrate_web.js")
        .to_string();
    let cross_origin_isolation = parsed_cli
        .get("cross_origin_isolation")
        .cloned()
        .unwrap_or(JsonValue::Null);
    let client_scripts = parsed_cli
        .get("client_scripts")
        .cloned()
        .unwrap_or_else(|| json!([]));

    let raw_path = request
        .get("path")
        .and_then(JsonValue::as_str)
        .unwrap_or("/");
    let clean_path = match normalize_url_path(raw_path) {
        Ok(p) => p,
        Err(msg) => {
            return Ok(json!({
                "kind": "error",
                "status": 400,
                "title": "Bad Request",
                "message": msg,
                "hmr_path": hmr_path,
                "cross_origin_isolation": cross_origin_isolation,
            }));
        }
    };

    let routes_dir = parsed_cli
        .get("routes_dir")
        .and_then(JsonValue::as_str)
        .unwrap_or("routes")
        .trim_matches('/')
        .to_string();
    let public_dir = parsed_cli
        .get("public_dir")
        .and_then(JsonValue::as_str)
        .unwrap_or("public")
        .trim_matches('/')
        .to_string();

    let mut derived_public_entries: Vec<JsonValue> = Vec::new();
    let mut derived_route_entries: Vec<JsonValue> = Vec::new();
    if let Some(all_entries) = args.get("entries").and_then(JsonValue::as_array) {
        let pub_prefix = format!("{public_dir}/");
        let routes_prefix = format!("{routes_dir}/");
        for entry in all_entries {
            let rel = entry
                .get("rel_path")
                .and_then(JsonValue::as_str)
                .unwrap_or("");
            let path = entry.get("path").and_then(JsonValue::as_str).unwrap_or(rel);
            let is_file = entry
                .get("is_file")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            if !is_file {
                continue;
            }
            if let Some(sub) = rel.strip_prefix(&pub_prefix) {
                derived_public_entries.push(json!({
                    "rel_path": sub,
                    "path": path,
                    "is_file": true,
                }));
            } else if let Some(sub) = rel.strip_prefix(&routes_prefix) {
                derived_route_entries.push(json!({
                    "rel_path": sub,
                    "path": path,
                    "is_file": true,
                }));
            }
        }
    }

    let public_entries_slice: &[JsonValue] = args
        .get("public_entries")
        .and_then(JsonValue::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&derived_public_entries);
    let route_entries_slice: &[JsonValue] = args
        .get("route_entries")
        .and_then(JsonValue::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&derived_route_entries);

    // 0. Bundled capability assets (`/_gr/pkg/hydrate_slim.js`, `hydrate_slim_bg.wasm`, etc.).
    if let Some(pkg_file) = clean_path.strip_prefix("/_gr/pkg/") {
        if pkg_file.is_empty() || pkg_file.contains('/') || pkg_file.contains("..") {
            return Ok(json!({
                "kind": "error",
                "status": 400,
                "title": "Bad Request",
                "message": "invalid bundled asset path",
                "hmr_path": hmr_path,
                "cross_origin_isolation": cross_origin_isolation,
            }));
        }
        return Ok(json!({
            "kind": "static",
            "file_path": format!("package:assets/pkg/{pkg_file}"),
            "url_path": clean_path,
            "hmr_path": hmr_path,
            "cross_origin_isolation": cross_origin_isolation,
        }));
    }

    // 1. Check static files in `public/` first.
    let rel_static = clean_path.trim_start_matches('/');
    if !rel_static.is_empty() {
        for entry in public_entries_slice {
            let is_file = entry
                .get("is_file")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            if !is_file {
                continue;
            }
            let entry_rel = entry
                .get("rel_path")
                .and_then(JsonValue::as_str)
                .unwrap_or("");
            if entry_rel == rel_static {
                let full_path = entry
                    .get("path")
                    .and_then(JsonValue::as_str)
                    .unwrap_or(entry_rel);
                return Ok(json!({
                    "kind": "static",
                    "file_path": full_path,
                    "url_path": clean_path,
                    "hmr_path": hmr_path,
                    "cross_origin_isolation": cross_origin_isolation,
                }));
            }
        }
    }

    // 2. Match `.gr` routes in `routes/`.
    let mut routes = Vec::new();
    let mut not_found_route: Option<CompiledRoute> = None;
    for entry in route_entries_slice {
        let is_file = entry
            .get("is_file")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        if !is_file {
            continue;
        }
        let rel = entry
            .get("rel_path")
            .and_then(JsonValue::as_str)
            .unwrap_or("");
        let full = entry.get("path").and_then(JsonValue::as_str).unwrap_or(rel);
        if let Some(compiled) = parse_route_file(rel, full) {
            if compiled.is_not_found {
                not_found_route = Some(compiled);
            } else {
                routes.push(compiled);
            }
        }
    }
    routes.sort_by(|a, b| {
        a.specificity()
            .cmp(&b.specificity())
            .then_with(|| a.rel_path.cmp(&b.rel_path))
    });

    // 2a. Typed server actions: `POST /_gr/action/<name>` with JSON `{ route, payload, state? }`.
    if let Some(action_raw) = clean_path.strip_prefix("/_gr/action/") {
        let method = request
            .get("method")
            .and_then(JsonValue::as_str)
            .unwrap_or("GET");
        if !method.eq_ignore_ascii_case("POST") {
            return Ok(json!({
                "kind": "action_error",
                "status": 405,
                "cross_origin_isolation": cross_origin_isolation,
                "payload": {
                    "ok": false,
                    "refused": true,
                    "reason": "method_not_allowed",
                    "diagnostic": "server actions require HTTP POST",
                },
            }));
        }
        if let Err((reason, diagnostic)) = validate_action_csrf(request) {
            return Ok(json!({
                "kind": "action_error",
                "status": 403,
                "cross_origin_isolation": cross_origin_isolation,
                "payload": {
                    "ok": false,
                    "status": 403,
                    "refused": true,
                    "reason": reason,
                    "diagnostic": diagnostic,
                },
            }));
        }
        let action_name = action_raw.trim_matches('/');
        if action_name.is_empty() || action_name.contains('/') {
            return Ok(json!({
                "kind": "action_error",
                "status": 400,
                "cross_origin_isolation": cross_origin_isolation,
                "payload": {
                    "ok": false,
                    "refused": true,
                    "reason": "invalid_action_name",
                    "diagnostic": format!("invalid server action name '{action_name}'"),
                },
            }));
        }
        let body_str = request
            .get("body")
            .and_then(JsonValue::as_str)
            .unwrap_or("");
        let body_json: JsonValue = if body_str.trim().is_empty() {
            json!({})
        } else {
            match serde_json::from_str(body_str) {
                Ok(v) => v,
                Err(err) => {
                    return Ok(json!({
                        "kind": "action_error",
                        "status": 400,
                        "cross_origin_isolation": cross_origin_isolation,
                        "payload": {
                            "ok": false,
                            "refused": false,
                            "reason": "invalid_json",
                            "diagnostic": format!("invalid JSON body: {err}"),
                        },
                    }));
                }
            }
        };
        let route_raw = body_json
            .get("route")
            .and_then(JsonValue::as_str)
            .unwrap_or("/");
        let target_route_path = match normalize_url_path(route_raw) {
            Ok(p) => p,
            Err(msg) => {
                return Ok(json!({
                    "kind": "action_error",
                    "status": 400,
                    "cross_origin_isolation": cross_origin_isolation,
                    "payload": {
                        "ok": false,
                        "refused": true,
                        "reason": "invalid_route",
                        "diagnostic": msg,
                    },
                }));
            }
        };
        let payload = body_json
            .get("payload")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let client_state = body_json
            .get("state")
            .cloned()
            .filter(JsonValue::is_object)
            .unwrap_or(JsonValue::Null);

        let target_segments: Vec<&str> = target_route_path
            .trim_start_matches('/')
            .split('/')
            .filter(|s| !s.is_empty())
            .collect();
        let query = request.get("query").cloned().unwrap_or_else(|| json!({}));
        let cookies = request.get("cookies").cloned().unwrap_or_else(|| json!({}));

        for route in &routes {
            if let Some(params) = route.match_path(&target_segments) {
                let mut loader_map = Map::new();
                for (k, v) in &params {
                    loader_map.insert(k.clone(), JsonValue::String(v.clone()));
                }
                loader_map.insert("params".to_string(), json!(params));
                loader_map.insert("query".to_string(), query);
                loader_map.insert("cookies".to_string(), cookies);
                loader_map.insert(
                    "path".to_string(),
                    JsonValue::String(target_route_path.clone()),
                );
                return Ok(json!({
                    "kind": "action",
                    "action": action_name,
                    "route_rel": route.rel_path,
                    "route_path": route.full_path,
                    "url_path": target_route_path,
                    "loader": "Load",
                    "loader_args": JsonValue::Object(loader_map),
                    "payload": payload,
                    "client_state": client_state,
                    "cross_origin_isolation": cross_origin_isolation,
                }));
            }
        }
        return Ok(json!({
            "kind": "action_error",
            "status": 404,
            "cross_origin_isolation": cross_origin_isolation,
            "payload": {
                "ok": false,
                "refused": false,
                "reason": "route_not_found",
                "diagnostic": format!("no route matched '{target_route_path}' for action '{action_name}'"),
            },
        }));
    }

    let req_segments: Vec<&str> = clean_path
        .trim_start_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();

    let query = request.get("query").cloned().unwrap_or_else(|| json!({}));
    let cookies = request.get("cookies").cloned().unwrap_or_else(|| json!({}));

    let mut matched: Option<(CompiledRoute, BTreeMap<String, String>, u16)> = None;
    for route in routes {
        if let Some(params) = route.match_path(&req_segments) {
            matched = Some((route, params, 200));
            break;
        }
    }
    if matched.is_none()
        && let Some(nf) = not_found_route
    {
        matched = Some((nf, BTreeMap::new(), 404));
    }

    if let Some((route, params, status)) = matched {
        let mut loader_map = Map::new();
        for (k, v) in &params {
            loader_map.insert(k.clone(), JsonValue::String(v.clone()));
        }
        loader_map.insert("params".to_string(), json!(params));
        loader_map.insert("query".to_string(), query);
        loader_map.insert("cookies".to_string(), cookies);
        loader_map.insert("path".to_string(), JsonValue::String(clean_path.clone()));

        let site_title = context
            .get("config")
            .and_then(|c| c.get("title"))
            .and_then(JsonValue::as_str)
            .map(str::to_string);

        return Ok(json!({
            "kind": "route",
            "status": status,
            "route_rel": route.rel_path,
            "route_path": route.full_path,
            "url_path": clean_path,
            "params": params,
            "loader": "Load",
            "loader_args": JsonValue::Object(loader_map),
            "hydrate_pkg": hydrate_pkg,
            "hmr_path": hmr_path,
            "cross_origin_isolation": cross_origin_isolation,
            "client_scripts": client_scripts,
            "meta": {
                "title": site_title,
            }
        }));
    }

    Ok(json!({
        "kind": "not_found",
        "status": 404,
        "title": "404 — Not Found",
        "message": format!("No route matched '{clean_path}'."),
        "hmr_path": hmr_path,
        "cross_origin_isolation": cross_origin_isolation,
    }))
}

fn validate_action_csrf(request: &JsonValue) -> Result<(), (&'static str, String)> {
    let headers = request.get("headers").and_then(JsonValue::as_object);
    let get_header = |name: &str| -> Option<&str> {
        headers?.iter().find_map(|(k, v)| {
            if k.eq_ignore_ascii_case(name) {
                v.as_str()
            } else {
                None
            }
        })
    };

    let mut has_same_origin_proof = false;

    if let Some(fetch_site) = get_header("sec-fetch-site").map(str::trim) {
        if fetch_site.eq_ignore_ascii_case("same-origin") {
            has_same_origin_proof = true;
        } else if !fetch_site.eq_ignore_ascii_case("none") {
            return Err((
                "csrf_cross_site",
                format!(
                    "non-same-origin server action requests are forbidden (Sec-Fetch-Site: {fetch_site})"
                ),
            ));
        }
    }

    if let Some(origin) = get_header("origin")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let Some(host) = get_header("host").map(str::trim).filter(|s| !s.is_empty()) else {
            return Err((
                "csrf_origin_mismatch",
                "missing Host header for Origin validation".to_string(),
            ));
        };
        let origin_host = origin
            .strip_prefix("https://")
            .or_else(|| origin.strip_prefix("http://"))
            .and_then(|rest| rest.split('/').next())
            .unwrap_or("");
        if origin_host.is_empty() || !origin_host.eq_ignore_ascii_case(host) {
            return Err((
                "csrf_origin_mismatch",
                format!("Origin '{origin}' does not match Host '{host}'"),
            ));
        }
        has_same_origin_proof = true;
    }

    if let Some(action_hdr) = get_header("x-gr-action").map(str::trim)
        && action_hdr == "1"
    {
        has_same_origin_proof = true;
    }

    if !has_same_origin_proof {
        return Err((
            "csrf_missing_origin",
            "server action requires a same-origin Origin, Sec-Fetch-Site: same-origin, or X-Gr-Action: 1 header"
                .to_string(),
        ));
    }

    Ok(())
}

fn seed_artifact_state(
    artifact: &mut grapheme_artifact::ArtifactEnvelope,
    target_store: Option<&str>,
    state: &Map<String, JsonValue>,
) {
    let mut mutated = false;
    for store in &mut artifact.payload.mir.stores {
        if let Some(wanted) = target_store
            && store.name != wanted
        {
            continue;
        }
        for field in &mut store.fields {
            if matches!(
                field.kind,
                grapheme_artifact::MirStoreFieldKind::Plain
                    | grapheme_artifact::MirStoreFieldKind::Transient
            ) && let Some(val) = state.get(&field.name)
            {
                field.value = val.clone();
                mutated = true;
            }
        }
    }
    if mutated
        && let Ok(rebuilt) = grapheme_artifact::build_artifact_from_mir(
            &artifact.payload.mir,
            Some(&artifact.entrypoint),
        )
    {
        artifact.integrity_hash = rebuilt.integrity_hash;
    }
}

fn op_render_page(args: &JsonValue) -> Result<JsonValue, String> {
    let source = args
        .get("source")
        .and_then(JsonValue::as_str)
        .ok_or("render_page requires 'source'")?;
    let glyph = args
        .get("glyph")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty());
    let store_name = args
        .get("store")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty());
    let pre_evaluated_state = args.get("state").and_then(JsonValue::as_object);
    let loader = args
        .get("loader")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty());
    let loader_args = args.get("loader_args").cloned().filter(|v| !v.is_null());
    let status = args
        .get("status")
        .and_then(JsonValue::as_u64)
        .unwrap_or(200) as u16;
    let hydrate_pkg = args
        .get("hydrate_pkg")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty());
    let hmr_path = args
        .get("hmr_path")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty());
    let cross_origin_isolation = args
        .get("cross_origin_isolation")
        .and_then(parse_isolation_value);

    let mut meta = PageMeta::default();
    if let Some(meta_obj) = args.get("meta").and_then(JsonValue::as_object) {
        if let Some(title) = meta_obj.get("title").and_then(JsonValue::as_str) {
            meta.title = Some(title.to_string());
        }
        if let Some(desc) = meta_obj.get("description").and_then(JsonValue::as_str) {
            meta.description = Some(desc.to_string());
        }
        if let Some(canonical) = meta_obj.get("canonical").and_then(JsonValue::as_str) {
            meta.canonical = Some(canonical.to_string());
        }
        if let Some(favicon) = meta_obj.get("favicon").and_then(JsonValue::as_str) {
            meta.favicon = Some(favicon.to_string());
        }
        if let Some(head) = meta_obj.get("head").and_then(JsonValue::as_array) {
            for link in head {
                if let Some(s) = link.as_str() {
                    meta.head.push(s.to_string());
                }
            }
        }
    }

    let options = RenderOptions::new(meta.clone());
    let Some(artifact_val) = args.get("artifact").filter(|v| v.is_object()) else {
        return op_render_error(&json!({
            "status": 500,
            "title": "Missing Compiled Artifact",
            "message": "serve_ssr.render_page requires a pre-compiled 'artifact' from compiler.eval_store(include_artifact: true)",
            "hmr_path": hmr_path,
            "cross_origin_isolation": cross_origin_isolation,
        }));
    };
    let mut artifact: grapheme_artifact::ArtifactEnvelope =
        match serde_json::from_value(artifact_val.clone()) {
            Ok(a) => a,
            Err(err) => {
                return op_render_error(&json!({
                    "status": 500,
                    "title": "Artifact Decode Error",
                    "message": err.to_string(),
                    "hmr_path": hmr_path,
                    "cross_origin_isolation": cross_origin_isolation,
                }));
            }
        };

    // Single-pass Load: when `compiler.eval_store` already ran `Load` on the host
    // and passed `state`, seed those evaluated values directly into the MIR
    // artifact so neither SSR nor the browser hydrator runs `Load` twice.
    let seeded_from_host = if let Some(state_obj) = pre_evaluated_state {
        seed_artifact_state(&mut artifact, store_name, state_obj);
        true
    } else {
        false
    };

    let embedded_artifact_json = serde_json::to_string(&artifact).unwrap_or_default();
    let mut session = match HtmlSession::open_artifact(artifact, glyph, &options) {
        Ok(s) => s,
        Err(err) => {
            return op_render_error(&json!({
                "status": 500,
                "title": "Artifact Mount Error",
                "message": err.to_string(),
                "hmr_path": hmr_path,
                "cross_origin_isolation": cross_origin_isolation,
            }));
        }
    };

    let mut used_loader: Option<&str> = None;
    if !seeded_from_host && let Some(loader_name) = loader {
        match session.invoke_if_present(loader_name, loader_args.clone()) {
            Ok(_) => {
                used_loader = Some(loader_name);
            }
            Err(err) => {
                return op_render_error(&json!({
                    "status": 500,
                    "title": format!("Loader '{loader_name}' Error"),
                    "message": err.to_string(),
                    "hmr_path": hmr_path,
                    "cross_origin_isolation": cross_origin_isolation,
                }));
            }
        }
    }

    let page = match session.render_document(&meta) {
        Ok(p) => p,
        Err(err) => {
            return op_render_error(&json!({
                "status": 500,
                "title": "Document Render Error",
                "message": err.to_string(),
                "hmr_path": hmr_path,
                "cross_origin_isolation": cross_origin_isolation,
            }));
        }
    };

    let mut scripts = String::new();
    scripts.push_str("\n<script type=\"text/grapheme\" id=\"gr-program\">");
    scripts.push_str(&escape_script_body(source));
    scripts.push_str("</script>");

    if !embedded_artifact_json.is_empty() {
        scripts.push_str("\n<script type=\"application/json\" id=\"gr-artifact\">");
        scripts.push_str(&escape_json_script_body(&embedded_artifact_json));
        scripts.push_str("</script>");
    }

    if let Some(loader_name) = used_loader {
        let payload = json!({
            "loader": loader_name,
            "args": loader_args.unwrap_or_else(|| json!({})),
        });
        scripts.push_str("\n<script type=\"application/json\" id=\"gr-load\">");
        scripts.push_str(&escape_json_script_body(&payload.to_string()));
        scripts.push_str("</script>");
    }

    if let Some(client_scripts) = args.get("client_scripts").and_then(JsonValue::as_array) {
        for script_url in client_scripts
            .iter()
            .filter_map(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let valid = validate_client_script_url(script_url)?;
            let escaped = escape_html(&valid);
            scripts.push_str(&format!(
                "\n<script type=\"module\" src=\"{escaped}\"></script>"
            ));
        }
    }

    if let Some(pkg) = hydrate_pkg {
        let escaped_pkg = escape_js_string(pkg);
        scripts.push_str(&format!(
            "\n<script type=\"module\">import init, {{ hydrate }} from \"{escaped_pkg}\";(async()=>{{try{{await init();hydrate(\"\");}}catch(err){{console.error(\"grapheme hydrate failed:\",err);}}}})();</script>"
        ));
    }

    if let Some(hmr) = hmr_path {
        let escaped_hmr = escape_js_string(hmr);
        scripts.push_str(&format!(
            "\n<script>(function(){{try{{var es=new EventSource(\"{escaped_hmr}\");es.addEventListener(\"reload\",function(){{location.reload();}});}}catch(_){{}}}})();</script>"
        ));
    }

    let html = if let Some(idx) = page.html.rfind("</body>") {
        let mut out = String::with_capacity(page.html.len() + scripts.len() + 1);
        out.push_str(&page.html[..idx]);
        out.push_str(&scripts);
        out.push('\n');
        out.push_str(&page.html[idx..]);
        out
    } else {
        format!("{}{scripts}", page.html)
    };

    let mut headers = serde_json::Map::new();
    headers.insert(
        "content-type".to_string(),
        JsonValue::String("text/html; charset=utf-8".to_string()),
    );
    headers.insert(
        "cache-control".to_string(),
        JsonValue::String("no-store".to_string()),
    );
    apply_isolation_headers(&mut headers, cross_origin_isolation.as_deref(), false);

    Ok(json!({
        "status": status,
        "headers": JsonValue::Object(headers),
        "body": html,
    }))
}

fn op_render_error(args: &JsonValue) -> Result<JsonValue, String> {
    let status = args
        .get("status")
        .and_then(JsonValue::as_u64)
        .unwrap_or(500) as u16;
    let title = args
        .get("title")
        .and_then(JsonValue::as_str)
        .unwrap_or("Error");
    let message = args
        .get("message")
        .and_then(JsonValue::as_str)
        .unwrap_or("An error occurred while rendering this route.");
    let hmr_path = args
        .get("hmr_path")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty());
    let cross_origin_isolation = args
        .get("cross_origin_isolation")
        .and_then(parse_isolation_value);

    let hmr_script = match hmr_path {
        Some(hmr) => format!(
            "<script>(function(){{try{{var es=new EventSource(\"{}\");es.addEventListener(\"reload\",function(){{location.reload();}});}}catch(_){{}}}})();</script>",
            escape_js_string(hmr)
        ),
        None => String::new(),
    };

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title_esc}</title>
<style>
  :root {{ color-scheme: light dark; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }}
  body {{ margin: 0; padding: 2rem; background: Canvas; color: CanvasText; line-height: 1.5; }}
  .card {{ max-width: 820px; margin: 0 auto; border: 1px solid color-mix(in srgb, CanvasText 18%, transparent); border-radius: 10px; padding: 1.5rem; }}
  h1 {{ margin: 0 0 0.75rem; font-size: 1.25rem; }}
  .badge {{ display: inline-block; padding: 0.15rem 0.5rem; border-radius: 6px; background: #b91c1c; color: #fff; font-size: 0.85rem; margin-right: 0.5rem; }}
  pre {{ white-space: pre-wrap; word-break: break-word; padding: 1rem; border-radius: 8px; background: color-mix(in srgb, CanvasText 7%, transparent); overflow-x: auto; }}
</style>
</head>
<body>
<main class="card">
  <h1><span class="badge">{status}</span>{title_esc}</h1>
  <pre>{msg_esc}</pre>
</main>
{hmr_script}
</body>
</html>"#,
        title_esc = escape_html(title),
        msg_esc = escape_html(message),
    );

    let mut headers = serde_json::Map::new();
    headers.insert(
        "content-type".to_string(),
        JsonValue::String("text/html; charset=utf-8".to_string()),
    );
    headers.insert(
        "cache-control".to_string(),
        JsonValue::String("no-store".to_string()),
    );
    apply_isolation_headers(&mut headers, cross_origin_isolation.as_deref(), false);

    Ok(json!({
        "status": status,
        "headers": JsonValue::Object(headers),
        "body": html,
    }))
}

fn op_static_response(args: &JsonValue) -> Result<JsonValue, String> {
    let path = args
        .get("path")
        .and_then(JsonValue::as_str)
        .ok_or("static_response requires 'path'")?;
    let content_base64 = args
        .get("content_base64")
        .and_then(JsonValue::as_str)
        .ok_or("static_response requires 'content_base64'")?;
    let cross_origin_isolation = args
        .get("cross_origin_isolation")
        .and_then(parse_isolation_value);

    let mime = mime_for_path(path);
    let mut headers = serde_json::Map::new();
    headers.insert(
        "content-type".to_string(),
        JsonValue::String(mime.to_string()),
    );
    headers.insert(
        "cache-control".to_string(),
        JsonValue::String("no-cache".to_string()),
    );
    apply_isolation_headers(&mut headers, cross_origin_isolation.as_deref(), true);

    Ok(json!({
        "status": 200,
        "headers": JsonValue::Object(headers),
        "body_base64": content_base64,
    }))
}

fn op_json_response(args: &JsonValue) -> Result<JsonValue, String> {
    let status = args
        .get("status")
        .and_then(JsonValue::as_u64)
        .unwrap_or(200) as u16;
    let payload = args.get("payload").cloned().unwrap_or_else(|| json!({}));
    let cross_origin_isolation = args
        .get("cross_origin_isolation")
        .and_then(parse_isolation_value);
    let body = serde_json::to_string(&payload).map_err(|e| format!("serialize json: {e}"))?;
    let mut headers = serde_json::Map::new();
    headers.insert(
        "content-type".to_string(),
        JsonValue::String("application/json; charset=utf-8".to_string()),
    );
    headers.insert(
        "cache-control".to_string(),
        JsonValue::String("no-store".to_string()),
    );
    apply_isolation_headers(&mut headers, cross_origin_isolation.as_deref(), false);

    Ok(json!({
        "status": status,
        "headers": JsonValue::Object(headers),
        "body": body,
    }))
}

fn mime_for_path(path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "wasm" => "application/wasm",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "txt" => "text/plain; charset=utf-8",
        "xml" => "application/xml; charset=utf-8",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        _ => "application/octet-stream",
    }
}

/// Escape JSON embedded inside `<script type="application/json">` so no HTML
/// parser sequence (`</script>`, `<!--`, `-->`, `<script`) in any case can
/// break out of the script element while preserving 100% valid JSON.
fn escape_json_script_body(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            _ => out.push(ch),
        }
    }
    out
}

/// Case-insensitively neutralize `</script` and `<!--` inside raw text
/// `<script type="text/grapheme">` blocks.
fn escape_script_body(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if bytes.len().saturating_sub(i) >= 8
                && bytes[i + 1] == b'/'
                && bytes[i + 2..i + 8].eq_ignore_ascii_case(b"script")
            {
                out.push_str("<\\/");
                i += 2;
                continue;
            }
            if bytes.len().saturating_sub(i) >= 4 && &bytes[i..i + 4] == b"<!--" {
                out.push_str("<\\!--");
                i += 4;
                continue;
            }
        }
        let ch = raw[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn escape_js_string(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\'' => out.push_str("\\'"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            _ => out.push(ch),
        }
    }
    out
}

fn escape_html(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_static_dynamic_catchall_and_404_routes() {
        let route_entries = json!([
            { "rel_path": "index.gr", "path": "/site/routes/index.gr", "is_file": true },
            { "rel_path": "about.gr", "path": "/site/routes/about.gr", "is_file": true },
            { "rel_path": "posts/[slug].gr", "path": "/site/routes/posts/[slug].gr", "is_file": true },
            { "rel_path": "docs/[...slug].gr", "path": "/site/routes/docs/[...slug].gr", "is_file": true },
            { "rel_path": "404.gr", "path": "/site/routes/404.gr", "is_file": true },
        ]);
        let public_entries = json!([
            { "rel_path": "pkg/hydrate_web.js", "path": "/site/public/pkg/hydrate_web.js", "is_file": true },
        ]);

        let home = op_resolve_plan(&json!({
            "request": { "path": "/", "query": {}, "cookies": {} },
            "route_entries": route_entries,
            "public_entries": public_entries,
        }))
        .expect("home");
        assert_eq!(home["kind"], "route");
        assert_eq!(home["route_rel"], "index.gr");

        let post = op_resolve_plan(&json!({
            "request": { "path": "/posts/hello-world", "query": { "tab": "code" }, "cookies": {} },
            "route_entries": route_entries,
            "public_entries": public_entries,
        }))
        .expect("post");
        assert_eq!(post["kind"], "route");
        assert_eq!(post["route_rel"], "posts/[slug].gr");
        assert_eq!(post["params"]["slug"], "hello-world");
        assert_eq!(post["loader_args"]["slug"], "hello-world");
        assert_eq!(post["loader_args"]["query"]["tab"], "code");

        let docs = op_resolve_plan(&json!({
            "request": { "path": "/docs/guides/serve", "query": {}, "cookies": {} },
            "route_entries": route_entries,
            "public_entries": public_entries,
        }))
        .expect("docs");
        assert_eq!(docs["kind"], "route");
        assert_eq!(docs["params"]["slug"], "guides/serve");

        let asset = op_resolve_plan(&json!({
            "request": { "path": "/pkg/hydrate_web.js", "query": {}, "cookies": {} },
            "route_entries": route_entries,
            "public_entries": public_entries,
        }))
        .expect("asset");
        assert_eq!(asset["kind"], "static");

        let missing = op_resolve_plan(&json!({
            "request": { "path": "/nope", "query": {}, "cookies": {} },
            "route_entries": route_entries,
            "public_entries": public_entries,
        }))
        .expect("missing");
        assert_eq!(missing["kind"], "route");
        assert_eq!(missing["route_rel"], "404.gr");
        assert_eq!(missing["status"], 404);
    }

    #[test]
    fn renders_ssr_page_with_loader_state_and_hmr() {
        let source = r#"
state PostState {
    current_slug: String = "unset"
}

mutation Load($slug: String) on PostState {
    apply { current_slug: $slug }
}

view PostView on PostState {
    Column {
        heading: Text("Post: {$current_slug}")
    }
}

glyph PostApp on PostState {
    PostView
}
"#;
        let engine = grapheme_sdk::GraphemeEngine::builder().build();
        let artifact = engine.compile_artifact(source).expect("compile");
        let resp = op_render_page(&json!({
            "source": source,
            "artifact": serde_json::to_value(&artifact).expect("artifact json"),
            "loader": "Load",
            "loader_args": { "slug": "hello-world" },
            "hydrate_pkg": "/pkg/hydrate_slim.js",
            "hmr_path": "/_gr/hmr",
            "status": 200,
        }))
        .expect("render");
        assert_eq!(resp["status"], 200, "resp={resp}");
        let body = resp["body"].as_str().expect("body");
        assert!(body.contains("Post: hello-world"), "{body}");
        assert!(body.contains("id=\"gr-load\""), "{body}");
        assert!(body.contains("id=\"gr-program\""), "{body}");
        assert!(body.contains("id=\"gr-artifact\""), "{body}");
        assert!(body.contains("/_gr/hmr"), "{body}");
    }

    #[test]
    fn resolves_post_server_action_and_rejects_get() {
        let route_entries = json!([
            { "rel_path": "index.gr", "path": "/site/routes/index.gr", "is_file": true },
            { "rel_path": "posts/[slug].gr", "path": "/site/routes/posts/[slug].gr", "is_file": true },
        ]);

        let post = op_resolve_plan(&json!({
            "request": {
                "method": "POST",
                "path": "/_gr/action/SaveNote",
                "headers": { "x-gr-action": "1" },
                "query": {},
                "cookies": {},
                "body": "{\"route\":\"/posts/hello\",\"payload\":{\"text\":\"hi\"}}",
            },
            "route_entries": route_entries,
            "public_entries": [],
        }))
        .expect("post action");
        assert_eq!(post["kind"], "action", "{post}");
        assert_eq!(post["action"], "SaveNote", "{post}");
        assert_eq!(post["route_rel"], "posts/[slug].gr", "{post}");
        assert_eq!(post["loader_args"]["slug"], "hello", "{post}");
        assert_eq!(post["payload"]["text"], "hi", "{post}");

        let get = op_resolve_plan(&json!({
            "request": {
                "method": "GET",
                "path": "/_gr/action/SaveNote",
                "query": {},
                "cookies": {},
            },
            "route_entries": route_entries,
            "public_entries": [],
        }))
        .expect("get action");
        assert_eq!(get["kind"], "action_error", "{get}");
        assert_eq!(get["status"], 405, "{get}");
        assert_eq!(get["payload"]["reason"], "method_not_allowed", "{get}");
    }

    #[test]
    fn parse_cli_defaults_to_slim_hydrator_hmr_off_and_rejects_unknown_flags() {
        let prod = op_parse_cli(&json!({
            "cli_args": [],
            "config": {},
        }))
        .expect("prod defaults");
        assert_eq!(prod["dev"], false);
        assert!(prod["hmr_path"].is_null());
        assert_eq!(prod["hydrate_pkg"], "/_gr/pkg/hydrate_slim.js");
        assert_eq!(prod["watch_paths"], json!([]));
        assert_eq!(prod["scan_dirs"], json!(["routes", "public"]));

        let dev = op_parse_cli(&json!({
            "cli_args": ["--dev", "--port", "4200"],
            "config": {},
        }))
        .expect("dev flags");
        assert_eq!(dev["dev"], true);
        assert_eq!(dev["hmr_path"], "/_gr/hmr");
        assert_eq!(dev["bind"], "127.0.0.1:4200");
        assert_eq!(dev["watch_paths"], json!(["routes", "public"]));

        let err = op_parse_cli(&json!({
            "cli_args": ["--bogus-flag"],
            "config": {},
        }))
        .expect_err("unknown flag must fail cleanly");
        assert!(err.contains("unknown flag '--bogus-flag'"), "{err}");

        let typo_dir = op_parse_cli(&json!({
            "cli_args": ["typo-dir"],
            "config": {},
        }))
        .expect_err("unconsumed positional dir must fail cleanly");
        assert!(
            typo_dir.contains("project directory 'typo-dir' does not exist"),
            "{typo_dir}"
        );
    }

    #[test]
    fn resolves_bundled_pkg_assets_and_enforces_csrf_on_actions() {
        let route_entries = json!([
            { "rel_path": "posts/[slug].gr", "path": "/site/routes/posts/[slug].gr", "is_file": true },
        ]);

        let pkg = op_resolve_plan(&json!({
            "request": { "path": "/_gr/pkg/hydrate_slim.js", "query": {}, "cookies": {} },
            "route_entries": route_entries,
            "public_entries": [],
        }))
        .expect("pkg asset");
        assert_eq!(pkg["kind"], "static", "{pkg}");
        assert_eq!(pkg["file_path"], "package:assets/pkg/hydrate_slim.js");

        let traversal = op_resolve_plan(&json!({
            "request": { "path": "/_gr/pkg/../capability.json", "query": {}, "cookies": {} },
            "route_entries": route_entries,
            "public_entries": [],
        }))
        .expect("traversal blocked");
        assert_ne!(traversal["kind"], "static", "{traversal}");

        let bare_post = op_resolve_plan(&json!({
            "request": {
                "method": "POST",
                "path": "/_gr/action/SaveNote",
                "headers": { "host": "127.0.0.1:4173" },
                "query": {},
                "cookies": {},
                "body": "{\"route\":\"/posts/hello\",\"payload\":{}}",
            },
            "route_entries": route_entries,
            "public_entries": [],
        }))
        .expect("bare post without csrf header");
        assert_eq!(bare_post["kind"], "action_error", "{bare_post}");
        assert_eq!(bare_post["status"], 403, "{bare_post}");
        assert_eq!(bare_post["payload"]["reason"], "csrf_missing_origin");

        let evil_origin = op_resolve_plan(&json!({
            "request": {
                "method": "POST",
                "path": "/_gr/action/SaveNote",
                "headers": {
                    "host": "127.0.0.1:4173",
                    "origin": "https://evil.example",
                    "x-gr-action": "1"
                },
                "query": {},
                "cookies": {},
                "body": "{\"route\":\"/posts/hello\",\"payload\":{}}",
            },
            "route_entries": route_entries,
            "public_entries": [],
        }))
        .expect("evil origin");
        assert_eq!(evil_origin["kind"], "action_error", "{evil_origin}");
        assert_eq!(evil_origin["status"], 403, "{evil_origin}");
        assert_eq!(evil_origin["payload"]["reason"], "csrf_origin_mismatch");

        let cross_site = op_resolve_plan(&json!({
            "request": {
                "method": "POST",
                "path": "/_gr/action/SaveNote",
                "headers": {
                    "host": "127.0.0.1:4173",
                    "sec-fetch-site": "cross-site",
                    "x-gr-action": "1"
                },
                "query": {},
                "cookies": {},
                "body": "{\"route\":\"/posts/hello\",\"payload\":{}}",
            },
            "route_entries": route_entries,
            "public_entries": [],
        }))
        .expect("cross-site");
        assert_eq!(cross_site["kind"], "action_error", "{cross_site}");
        assert_eq!(cross_site["status"], 403, "{cross_site}");
        assert_eq!(cross_site["payload"]["reason"], "csrf_cross_site");

        let same_origin = op_resolve_plan(&json!({
            "request": {
                "method": "POST",
                "path": "/_gr/action/SaveNote",
                "headers": {
                    "host": "127.0.0.1:4173",
                    "origin": "http://127.0.0.1:4173",
                    "sec-fetch-site": "same-origin"
                },
                "query": {},
                "cookies": {},
                "body": "{\"route\":\"/posts/hello\",\"payload\":{},\"state\":{\"likes\":3}}",
            },
            "route_entries": route_entries,
            "public_entries": [],
        }))
        .expect("same origin");
        assert_eq!(same_origin["kind"], "action", "{same_origin}");
        assert_eq!(same_origin["client_state"]["likes"], 3, "{same_origin}");
    }

    #[test]
    fn renders_single_pass_host_seeded_state_without_gr_load_and_without_hmr() {
        let source = r#"
state PostState {
    current_slug: String = "unset"
    likes: Int = 0
}

mutation Load($slug: String) on PostState {
    apply { current_slug: $slug }
}

view PostView on PostState {
    Column {
        heading: Text("Post: {$current_slug} ({$likes})")
    }
}

glyph PostApp on PostState {
    PostView
}
"#;
        let engine = grapheme_sdk::GraphemeEngine::builder().build();
        let artifact = engine.compile_artifact(source).expect("compile");
        let resp = op_render_page(&json!({
            "source": source,
            "artifact": serde_json::to_value(&artifact).expect("artifact json"),
            "store": "PostState",
            "state": { "current_slug": "seeded-once", "likes": 7 },
            "loader": "Load",
            "loader_args": { "slug": "should-not-overwrite" },
            "hydrate_pkg": "/_gr/pkg/hydrate_slim.js",
            "hmr_path": "",
            "status": 200,
        }))
        .expect("render");
        assert_eq!(resp["status"], 200, "resp={resp}");
        let body = resp["body"].as_str().expect("body");
        assert!(body.contains("Post: seeded-once (7)"), "{body}");
        assert!(
            !body.contains("id=\"gr-load\""),
            "single-pass seeded SSR must not emit #gr-load replay script: {body}"
        );
        assert!(
            !body.contains("/_gr/hmr"),
            "production render must not emit HMR EventSource script: {body}"
        );
        assert!(body.contains("/_gr/pkg/hydrate_slim.js"), "{body}");
    }

    #[test]
    fn bundled_catalog_matches_grapheme_ui_catalog() {
        let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let bundled: JsonValue = serde_json::from_str(
            &std::fs::read_to_string(manifest_dir.join("../catalog/v2.json"))
                .expect("read capabilities/serve/catalog/v2.json"),
        )
        .expect("parse bundled catalog");
        let canonical: JsonValue = serde_json::from_str(
            &std::fs::read_to_string(
                manifest_dir.join("../../../crates/grapheme-ui/catalog/v2.json"),
            )
            .expect("read crates/grapheme-ui/catalog/v2.json"),
        )
        .expect("parse canonical catalog");
        assert_eq!(bundled["$catalog"], canonical["$catalog"]);
        let bundled_elements = bundled["elements"].as_array().expect("bundled elements");
        let canonical_elements = canonical["elements"]
            .as_array()
            .expect("canonical elements");
        for elem in canonical_elements {
            let name = elem["name"].as_str().expect("element name");
            assert!(
                bundled_elements
                    .iter()
                    .any(|b| b["name"].as_str() == Some(name)),
                "capabilities/serve/catalog/v2.json missing canonical element '{name}'"
            );
        }
        assert!(
            bundled_elements
                .iter()
                .any(|b| b["name"].as_str() == Some("Divider")),
            "capabilities/serve/catalog/v2.json must include merged rndr_view widgets such as Divider"
        );
    }

    #[test]
    fn cross_origin_isolation_and_client_scripts_are_emitted() {
        let parsed = op_parse_cli(&json!({
            "context": {
                "config": {
                    "cross_origin_isolation": true,
                    "client_scripts": ["/unkernel-bridge.mjs"]
                },
                "cli_args": []
            }
        }))
        .expect("parse_cli");
        assert_eq!(parsed["cross_origin_isolation"], "credentialless");
        assert_eq!(parsed["client_scripts"], json!(["/unkernel-bridge.mjs"]));

        let static_resp = op_static_response(&json!({
            "path": "unkernel-bridge.mjs",
            "content_base64": "Y29uc29sZS5sb2coMSk=",
            "cross_origin_isolation": "credentialless",
        }))
        .expect("static_response");
        assert_eq!(
            static_resp["headers"]["cross-origin-opener-policy"],
            "same-origin"
        );
        assert_eq!(
            static_resp["headers"]["cross-origin-embedder-policy"],
            "credentialless"
        );
        assert_eq!(
            static_resp["headers"]["cross-origin-resource-policy"],
            "same-origin"
        );

        let source = r#"
state S { msg: String = "hi" }
mutation Noop on S { apply { msg: $msg } }
view V on S { Text($msg) }
glyph P on S { V }
"#;
        let catalog = include_str!("../../catalog/v2.json");
        let engine = grapheme_sdk::GraphemeEngine::builder()
            .element_catalog(catalog)
            .expect("catalog")
            .build();
        let artifact = engine.compile_artifact(source).expect("compile");
        let page_resp = op_render_page(&json!({
            "source": source,
            "artifact": artifact,
            "hydrate_pkg": "/_gr/pkg/hydrate_slim.js",
            "cross_origin_isolation": true,
            "client_scripts": ["/unkernel-bridge.mjs"],
            "status": 200,
        }))
        .expect("render_page");
        assert_eq!(
            page_resp["headers"]["cross-origin-opener-policy"],
            "same-origin"
        );
        assert_eq!(
            page_resp["headers"]["cross-origin-embedder-policy"],
            "credentialless"
        );
        let body = page_resp["body"].as_str().expect("body");
        assert!(
            body.contains("<script type=\"module\" src=\"/unkernel-bridge.mjs\"></script>"),
            "{body}"
        );
    }

    #[test]
    fn rejects_external_and_javascript_client_scripts() {
        for bad in [
            "https://evil.example/pwn.js",
            "//evil.example/pwn.js",
            "javascript:alert(1)",
            "/ok.js\" onload=\"alert(1)",
            "/\\evil.example/a.js",
        ] {
            let err = op_parse_cli(&json!({
                "context": {
                    "config": { "client_scripts": [bad] },
                    "cli_args": []
                }
            }))
            .expect_err(&format!("client_scripts '{bad}' must be rejected"));
            assert!(err.contains("client_scripts"), "{err}");
        }
    }

    #[test]
    fn escapes_mixed_case_script_close_and_rejects_same_site_csrf() {
        let escaped_raw = escape_script_body("hello </ScRiPt><img src=x><!--comment");
        assert!(
            !escaped_raw.to_ascii_lowercase().contains("</script"),
            "{escaped_raw}"
        );
        assert!(!escaped_raw.contains("<!--"), "{escaped_raw}");

        let escaped_json = escape_json_script_body("{\"a\":\"</ScRiPt><script>\"}");
        assert!(!escaped_json.contains('<'), "{escaped_json}");
        assert!(!escaped_json.contains('>'), "{escaped_json}");
        let parsed: JsonValue = serde_json::from_str(&escaped_json).expect("still valid json");
        assert_eq!(parsed["a"], "</ScRiPt><script>");

        let escaped_js = escape_js_string("/pkg/</script>");
        assert!(!escaped_js.contains('<'), "{escaped_js}");

        let route_entries = json!([
            { "rel_path": "index.gr", "path": "/site/routes/index.gr", "is_file": true },
        ]);
        let same_site = op_resolve_plan(&json!({
            "request": {
                "method": "POST",
                "path": "/_gr/action/SaveNote",
                "headers": {
                    "host": "app.example.com",
                    "sec-fetch-site": "same-site",
                    "x-gr-action": "1"
                },
                "query": {},
                "cookies": {},
                "body": "{\"route\":\"/\",\"payload\":{}}",
            },
            "route_entries": route_entries,
            "public_entries": [],
        }))
        .expect("same-site plan");
        assert_eq!(same_site["kind"], "action_error", "{same_site}");
        assert_eq!(same_site["status"], 403, "{same_site}");
        assert_eq!(same_site["payload"]["reason"], "csrf_cross_site");
    }
}
