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
        .and_then(|c| c.get("hmr"))
        .and_then(JsonValue::as_bool)
        .unwrap_or(true);
    let mut hydrate_pkg = cfg
        .and_then(|c| c.get("hydrate_pkg"))
        .and_then(JsonValue::as_str)
        .unwrap_or("/pkg/hydrate_web.js")
        .to_string();
    let mut max_requests = cfg
        .and_then(|c| c.get("max_requests"))
        .and_then(JsonValue::as_u64);

    if let Some(cli_args) = ctx.get("cli_args").and_then(JsonValue::as_array) {
        let strs: Vec<&str> = cli_args.iter().filter_map(JsonValue::as_str).collect();
        let mut i = 0;
        while i < strs.len() {
            match strs[i] {
                "--bind" | "-b" if i + 1 < strs.len() => {
                    bind_override = Some(strs[i + 1].to_string());
                    i += 2;
                }
                "--host" if i + 1 < strs.len() => {
                    host = strs[i + 1].to_string();
                    bind_override = None;
                    i += 2;
                }
                "--port" | "-p" if i + 1 < strs.len() => {
                    port = strs[i + 1]
                        .parse::<u16>()
                        .map_err(|_| format!("invalid --port '{}'", strs[i + 1]))?;
                    bind_override = None;
                    i += 2;
                }
                "--routes" if i + 1 < strs.len() => {
                    routes_dir = strs[i + 1].to_string();
                    i += 2;
                }
                "--public" if i + 1 < strs.len() => {
                    public_dir = strs[i + 1].to_string();
                    i += 2;
                }
                "--hydrate-pkg" if i + 1 < strs.len() => {
                    hydrate_pkg = strs[i + 1].to_string();
                    i += 2;
                }
                "--no-hmr" => {
                    hmr_enabled = false;
                    i += 1;
                }
                "--max-requests" if i + 1 < strs.len() => {
                    let n = strs[i + 1]
                        .parse::<u64>()
                        .map_err(|_| format!("invalid --max-requests '{}'", strs[i + 1]))?;
                    max_requests = Some(n);
                    i += 2;
                }
                _ => {
                    i += 1;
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
    let watch_paths = if hmr_enabled {
        json!([routes_dir.clone(), public_dir.clone()])
    } else {
        json!([])
    };

    Ok(json!({
        "bind": bind,
        "routes_dir": routes_dir,
        "public_dir": public_dir,
        "hmr_path": hmr_path,
        "watch_paths": watch_paths,
        "hydrate_pkg": hydrate_pkg,
        "max_requests": max_requests,
    }))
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

    // 2a. Typed server actions: `POST /_gr/action/<name>` with JSON `{ route, payload }`.
    if let Some(action_raw) = clean_path.strip_prefix("/_gr/action/") {
        let method = request
            .get("method")
            .and_then(JsonValue::as_str)
            .unwrap_or("GET");
        if !method.eq_ignore_ascii_case("POST") {
            return Ok(json!({
                "kind": "action_error",
                "status": 405,
                "payload": {
                    "ok": false,
                    "refused": true,
                    "reason": "method_not_allowed",
                    "diagnostic": "server actions require HTTP POST",
                },
            }));
        }
        let action_name = action_raw.trim_matches('/');
        if action_name.is_empty() || action_name.contains('/') {
            return Ok(json!({
                "kind": "action_error",
                "status": 400,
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
                }));
            }
        }
        return Ok(json!({
            "kind": "action_error",
            "status": 404,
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
    }))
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
        }));
    };
    let artifact = match serde_json::from_value(artifact_val.clone()) {
        Ok(a) => a,
        Err(err) => {
            return op_render_error(&json!({
                "status": 500,
                "title": "Artifact Decode Error",
                "message": err.to_string(),
                "hmr_path": hmr_path,
            }));
        }
    };
    let mut session = match HtmlSession::open_artifact(artifact, glyph, &options) {
        Ok(s) => s,
        Err(err) => {
            return op_render_error(&json!({
                "status": 500,
                "title": "Artifact Mount Error",
                "message": err.to_string(),
                "hmr_path": hmr_path,
            }));
        }
    };

    let mut used_loader: Option<&str> = None;
    if let Some(loader_name) = loader {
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
            }));
        }
    };

    let mut scripts = String::new();
    scripts.push_str("\n<script type=\"text/grapheme\" id=\"gr-program\">");
    scripts.push_str(&escape_script_body(source));
    scripts.push_str("</script>");

    if let Some(artifact) = args.get("artifact").filter(|v| v.is_object()) {
        scripts.push_str("\n<script type=\"application/json\" id=\"gr-artifact\">");
        scripts.push_str(&escape_script_body(&artifact.to_string()));
        scripts.push_str("</script>");
    }

    if let Some(loader_name) = used_loader {
        let payload = json!({
            "loader": loader_name,
            "args": loader_args.unwrap_or_else(|| json!({})),
        });
        scripts.push_str("\n<script type=\"application/json\" id=\"gr-load\">");
        scripts.push_str(&escape_script_body(&payload.to_string()));
        scripts.push_str("</script>");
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

    Ok(json!({
        "status": status,
        "headers": {
            "content-type": "text/html; charset=utf-8",
            "cache-control": "no-store",
        },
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

    Ok(json!({
        "status": status,
        "headers": {
            "content-type": "text/html; charset=utf-8",
            "cache-control": "no-store",
        },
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

    let mime = mime_for_path(path);
    Ok(json!({
        "status": 200,
        "headers": {
            "content-type": mime,
            "cache-control": "no-cache",
        },
        "body_base64": content_base64,
    }))
}

fn op_json_response(args: &JsonValue) -> Result<JsonValue, String> {
    let status = args
        .get("status")
        .and_then(JsonValue::as_u64)
        .unwrap_or(200) as u16;
    let payload = args.get("payload").cloned().unwrap_or_else(|| json!({}));
    let body = serde_json::to_string(&payload).map_err(|e| format!("serialize json: {e}"))?;
    Ok(json!({
        "status": status,
        "headers": {
            "content-type": "application/json; charset=utf-8",
            "cache-control": "no-store",
        },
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

fn escape_script_body(raw: &str) -> String {
    raw.replace("</script", "<\\/script")
        .replace("</SCRIPT", "<\\/SCRIPT")
}

fn escape_js_string(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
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
}
