//! Static manifest checks over the compiled MIR, and the runtime admission of
//! one capability call.
//!
//! The compiler already rejected programs that are not Grapheme. These checks
//! are the guest manifest: components were applied by filtering the catalog
//! before compile; ops, fields, and an obvious node-count are checked here.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use grapheme_artifact::ArtifactEnvelope;
use grapheme_artifact::mir::{MirFunction, MirInst, MirProgram, MirView, MirViewNode};
use grapheme_runtime::{AppSnapshot, CapabilityCall, EvalTree, FuelExhausted, FuelStop};
use serde_json::Value as JsonValue;

use super::{
    AllowList, Budgets, CapabilityGrant, DataGrant, GuestCode, GuestDiagnostic, GuestManifest,
    GuestSeverity,
};

/// Named component sets a manifest may use instead of element names.
///
/// A name that is both a group and an element is the group. Element names are
/// intersected with the host's registered catalog. Groups that the host did
/// not register any members of contribute nothing.
pub const COMPONENT_GROUPS: &[(&str, &[&str])] = &[
    ("layout", &["Column", "Row", "Stack", "Spacer", "Divider"]),
    ("text", &["Text", "TextField"]),
    ("controls", &["Button", "Switch", "Checkbox", "Slider"]),
    (
        "surfaces",
        &["Card", "Surface", "Callout", "Badge", "Glow", "Avatar"],
    ),
    ("feedback", &["ProgressBar", "ProgressRing", "Spinner"]),
];

pub(super) fn resolve_components(
    allow: &AllowList<String>,
    host: &[String],
) -> Result<Vec<String>, GuestDiagnostic> {
    let host_set: HashSet<&str> = host.iter().map(String::as_str).collect();
    match allow {
        AllowList::All => Ok(host.to_vec()),
        AllowList::Only(names) => {
            let mut out = Vec::new();
            let mut unknown = Vec::new();
            for name in names {
                if let Some((_, members)) =
                    COMPONENT_GROUPS.iter().find(|(group, _)| *group == name)
                {
                    for member in *members {
                        if host_set.contains(member) && !out.iter().any(|have| have == member) {
                            out.push((*member).to_string());
                        }
                    }
                } else if host_set.contains(name.as_str()) {
                    if !out.iter().any(|have| have == name) {
                        out.push(name.clone());
                    }
                } else {
                    unknown.push(name.as_str());
                }
            }
            if unknown.is_empty() {
                Ok(out)
            } else {
                Err(diag(
                    GuestCode::Usage,
                    GuestSeverity::Nudge,
                    format!(
                        "component allow-list names {} which are not host elements or groups",
                        unknown.join(", ")
                    ),
                    Some(group_help()),
                    None,
                    None,
                ))
            }
        }
    }
}

pub(super) fn from_sdk(
    err: &grapheme_sdk::GraphemeSdkError,
    file: Option<&str>,
    allowed: &[String],
) -> Vec<GuestDiagnostic> {
    let found = err.diagnostics();
    if found.is_empty() {
        return vec![diag(
            GuestCode::Usage,
            GuestSeverity::Nudge,
            err.to_string(),
            None,
            file,
            None,
        )];
    }
    found
        .into_iter()
        .map(|item| {
            let component = item.kind != "parse" && mentions_element(&item.message);
            let code = if component {
                GuestCode::Component
            } else if item.kind == "parse" {
                GuestCode::Parse
            } else {
                GuestCode::Type
            };
            let help = component.then(|| component_help(allowed));
            let at = item.span.map(|span| (span.line, span.column));
            diag(code, GuestSeverity::Nudge, item.message, help, file, at)
        })
        .collect()
}

/// Ops, fields, and a compile-time node lower bound. Empty means the program
/// may mount.
pub(super) fn check_program(
    source: &str,
    file: Option<&str>,
    artifact: &ArtifactEnvelope,
    manifest: &GuestManifest,
    allowed_components: &[String],
) -> Vec<GuestDiagnostic> {
    let _ = allowed_components;
    let mir = &artifact.payload.mir;
    let mut out = Vec::new();
    out.extend(check_ops(source, file, mir, manifest));
    out.extend(check_fields(source, file, mir, &manifest.data));
    out.extend(check_theme(source, file, mir, manifest.theme));
    if let Some(found) = check_static_nodes(source, file, mir, manifest.budgets.max_nodes) {
        out.push(found);
    }
    out
}

pub(super) fn assess_budget(
    snapshot: &AppSnapshot,
    eval_time: Duration,
    budgets: &Budgets,
    revisions: &mut VecDeque<Instant>,
    had_tree: bool,
    file: Option<&str>,
) -> Vec<GuestDiagnostic> {
    // Post-eval backstop. Fuel ([`super::fuel`]) already stopped a loop, call,
    // or recursive entry that passed the step cap or the deadline. This check
    // still discards a finished snapshot that is over the node, intern, or
    // revision budget, and a zero `eval_time` on a view that charged no step.
    let mut out = Vec::new();
    if over_time(eval_time, budgets.eval_time) {
        out.push(budget_diag(
            "eval_time",
            format_duration(eval_time),
            format_duration(budgets.eval_time),
            had_tree,
            file,
        ));
    }
    let nodes = snapshot.tree.len();
    if nodes > budgets.max_nodes {
        out.push(budget_diag(
            "max_nodes",
            nodes.to_string(),
            budgets.max_nodes.to_string(),
            had_tree,
            file,
        ));
    }
    if let Some(limit) = budgets.intern_bytes {
        let observed = estimate_intern_bytes(&snapshot.tree);
        if observed > limit {
            out.push(budget_diag(
                "intern_bytes",
                observed.to_string(),
                limit.to_string(),
                had_tree,
                file,
            ));
        }
    }
    if let Some(limit) = budgets.revisions_per_second {
        let now = Instant::now();
        let cutoff = now.checked_sub(Duration::from_secs(1)).unwrap_or(now);
        while revisions.front().is_some_and(|at| *at < cutoff) {
            revisions.pop_front();
        }
        revisions.push_back(now);
        let observed = revisions.len();
        if observed > usize::try_from(limit).unwrap_or(usize::MAX) {
            out.push(budget_diag(
                "revisions_per_second",
                observed.to_string(),
                limit.to_string(),
                had_tree,
                file,
            ));
        }
    }
    out
}

/// `None` lets the call through. `Some` is a hard refusal for this invoke.
pub(super) fn admit_call(
    call: &CapabilityCall,
    capabilities: &CapabilityGrant,
    write: &AllowList<String>,
    stores: &[(String, Vec<String>)],
    file: Option<&str>,
) -> Option<GuestDiagnostic> {
    if is_set_fields(call) {
        let fields = call.args.get("fields").and_then(JsonValue::as_object)?;
        for name in fields.keys() {
            if !write_granted_anywhere(write, stores, name) {
                return Some(diag(
                    GuestCode::Field,
                    GuestSeverity::Refuse,
                    format!("write_denied: field '{name}' is not granted for write"),
                    Some(format!(
                        "writable fields: {}. this invoke is refused and the last good tree stays",
                        grant_list(write)
                    )),
                    file,
                    None,
                ));
            }
        }
        return None;
    }
    let module = call
        .module
        .as_deref()
        .or_else(|| call.capability.split('.').next());
    if capability_allowed(capabilities, module) {
        return None;
    }
    let module = module.unwrap_or("?");
    Some(diag(
        GuestCode::Capability,
        GuestSeverity::Refuse,
        format!("capability_denied: module '{module}' is not granted"),
        Some(format!(
            "granted capabilities: {}. this invoke is refused and the last good tree stays",
            capability_list(capabilities)
        )),
        file,
        None,
    ))
}

pub(super) fn component_help(allowed: &[String]) -> String {
    format!("allowed components: {}", joined(allowed))
}

fn check_ops(
    source: &str,
    file: Option<&str>,
    mir: &MirProgram,
    manifest: &GuestManifest,
) -> Vec<GuestDiagnostic> {
    if matches!(manifest.ops, AllowList::All) {
        return Vec::new();
    }
    let functions: HashSet<&str> = mir
        .functions
        .iter()
        .map(|func| func.name.as_str())
        .collect();
    let mut required = BTreeSet::new();
    for glyph in &mir.ui_glyphs {
        for name in &glyph.expose {
            if functions.contains(name.as_str()) {
                required.insert(name.clone());
            }
        }
    }
    for view in &mir.views {
        collect_bindings(&view.root, &mut required);
    }
    let mut stack: Vec<String> = required.iter().cloned().collect();
    let mut seen = required.clone();
    while let Some(name) = stack.pop() {
        let Some(func) = mir.functions.iter().find(|func| func.name == name) else {
            continue;
        };
        for callee in callees(func, &functions) {
            if seen.insert(callee.clone()) {
                required.insert(callee.clone());
                stack.push(callee);
            }
        }
    }
    let mut out = Vec::new();
    for name in required {
        if !op_granted(&manifest.ops, &name) {
            out.push(diag(
                GuestCode::Op,
                GuestSeverity::Nudge,
                format!("op '{name}' is not granted"),
                Some(format!("allowed ops: {}", grant_list(&manifest.ops))),
                file,
                locate_word(source, &name),
            ));
        }
    }
    out
}

fn check_fields(
    source: &str,
    file: Option<&str>,
    mir: &MirProgram,
    data: &DataGrant,
) -> Vec<GuestDiagnostic> {
    if matches!(data.read, AllowList::All) && matches!(data.write, AllowList::All) {
        return Vec::new();
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    let report = FieldReport { source, file, data };
    for view in &mir.views {
        let store = view.store.clone().unwrap_or_default();
        let mut reads = BTreeSet::new();
        collect_node_reads(&view.root, &mut reads);
        for field in reads {
            consider(&mut seen, &mut out, &report, &store, &field, false);
        }
    }
    for func in &mir.functions {
        let store = func.store.clone().unwrap_or_default();
        let (reads, writes) = function_touches(func);
        for field in reads {
            consider(&mut seen, &mut out, &report, &store, &field, false);
        }
        for field in writes {
            consider(&mut seen, &mut out, &report, &store, &field, true);
        }
    }
    out
}

fn check_theme(
    source: &str,
    file: Option<&str>,
    mir: &MirProgram,
    theme: super::ThemeGrant,
) -> Vec<GuestDiagnostic> {
    if theme != super::ThemeGrant::None {
        return Vec::new();
    }
    let uses_style = mir.views.iter().any(|view| node_uses_style(&view.root));
    if !uses_style {
        return Vec::new();
    }
    vec![diag(
        GuestCode::Theme,
        GuestSeverity::Nudge,
        "style is not granted",
        Some(
            "GuestManifest::grant_theme_roles allows host theme roles. Replacing UiTheme stays refused."
                .into(),
        ),
        file,
        locate_word(source, "style"),
    )]
}

fn node_uses_style(node: &MirViewNode) -> bool {
    if node.props.contains_key("style") {
        return true;
    }
    node.children.iter().any(node_uses_style) || node.else_children.iter().any(node_uses_style)
}

struct FieldReport<'a> {
    source: &'a str,
    file: Option<&'a str>,
    data: &'a DataGrant,
}

fn consider(
    seen: &mut BTreeSet<(bool, String, String)>,
    out: &mut Vec<GuestDiagnostic>,
    report: &FieldReport<'_>,
    store: &str,
    field: &str,
    write: bool,
) {
    if !seen.insert((write, store.to_string(), field.to_string())) {
        return;
    }
    let allowed = if write {
        field_granted(&report.data.write, store, field)
    } else {
        field_granted(&report.data.read, store, field)
            || field_granted(&report.data.write, store, field)
    };
    if allowed {
        return;
    }
    let qualified = qualify(store, field);
    let kind = if write { "write" } else { "read" };
    out.push(diag(
        GuestCode::Field,
        GuestSeverity::Nudge,
        format!("field '{qualified}' is not granted for {kind}"),
        Some(format!(
            "readable fields: {}; writable fields: {}",
            grant_list(&report.data.read),
            grant_list(&report.data.write)
        )),
        report.file,
        locate_word(report.source, field),
    ));
}

fn check_static_nodes(
    source: &str,
    file: Option<&str>,
    mir: &MirProgram,
    max_nodes: usize,
) -> Option<GuestDiagnostic> {
    let views: HashMap<&str, &MirView> = mir
        .views
        .iter()
        .map(|view| (view.name.as_str(), view))
        .collect();
    let mut worst = 0usize;
    for glyph in &mir.ui_glyphs {
        let Some(view) = views.get(glyph.root.as_str()) else {
            continue;
        };
        let mut stack = Vec::new();
        worst = worst.max(lower_bound(&view.root, &views, &mut stack));
    }
    if worst > max_nodes {
        Some(diag(
            GuestCode::Budget,
            GuestSeverity::Nudge,
            format!("budget max_nodes: at least {worst} nodes, limit {max_nodes}"),
            Some(format!(
                "this view realizes at least {worst} nodes and max_nodes is {max_nodes}. shrink the literal tree or raise the budget"
            )),
            file,
            locate_word(source, "for").or_else(|| locate_word(source, "view")),
        ))
    } else {
        None
    }
}

fn lower_bound(
    node: &MirViewNode,
    views: &HashMap<&str, &MirView>,
    stack: &mut Vec<String>,
) -> usize {
    if let Some(name) = &node.view {
        if stack.iter().any(|seen| seen == name) {
            return 0;
        }
        let Some(view) = views.get(name.as_str()) else {
            return 0;
        };
        stack.push(name.clone());
        let bound = lower_bound(&view.root, views, stack);
        stack.pop();
        return bound;
    }
    if let Some(repeat) = &node.repeat {
        let body: usize = node
            .children
            .iter()
            .map(|child| lower_bound(child, views, stack))
            .sum();
        let Some(count) = literal_len(&repeat.source) else {
            return 0;
        };
        return count.saturating_mul(body);
    }
    if node.when.is_some() {
        let then_bound: usize = node
            .children
            .iter()
            .map(|child| lower_bound(child, views, stack))
            .sum();
        let else_bound: usize = node
            .else_children
            .iter()
            .map(|child| lower_bound(child, views, stack))
            .sum();
        return then_bound.min(else_bound);
    }
    let self_node = usize::from(node.prim.is_some());
    self_node
        + node
            .children
            .iter()
            .map(|child| lower_bound(child, views, stack))
            .sum::<usize>()
}

fn literal_len(source: &JsonValue) -> Option<usize> {
    source.as_array().map(Vec::len)
}

fn collect_bindings(node: &MirViewNode, ops: &mut BTreeSet<String>) {
    for binding in node.events.values() {
        ops.insert(binding.target.clone());
    }
    for child in &node.children {
        collect_bindings(child, ops);
    }
    for child in &node.else_children {
        collect_bindings(child, ops);
    }
}

fn collect_node_reads(node: &MirViewNode, reads: &mut BTreeSet<String>) {
    if let Some(repeat) = &node.repeat {
        collect_reads(&repeat.source, reads);
        collect_reads(&repeat.key, reads);
    }
    if let Some(when) = &node.when {
        collect_reads(when, reads);
    }
    for value in node.props.values() {
        collect_reads(value, reads);
    }
    for binding in node.events.values() {
        for value in binding.args.values() {
            collect_reads(value, reads);
        }
    }
    for child in &node.children {
        collect_node_reads(child, reads);
    }
    for child in &node.else_children {
        collect_node_reads(child, reads);
    }
}

fn function_touches(func: &MirFunction) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut reads = BTreeSet::new();
    let mut writes = BTreeSet::new();
    for block in &func.blocks {
        for inst in &block.instructions {
            if let MirInst::Call { op, args, .. } = inst {
                collect_reads(args, &mut reads);
                if op == "set_fields"
                    && let Some(fields) = args.get("fields").and_then(JsonValue::as_object)
                {
                    writes.extend(fields.keys().cloned());
                }
            } else if let MirInst::BranchCall { value, .. } = inst {
                collect_reads(value, &mut reads);
            }
        }
    }
    (reads, writes)
}

fn callees(func: &MirFunction, functions: &HashSet<&str>) -> Vec<String> {
    let mut out = Vec::new();
    for block in &func.blocks {
        for inst in &block.instructions {
            match inst {
                MirInst::Call { module, op, .. }
                    if module.as_deref() == Some("call") || module.is_none() =>
                {
                    if functions.contains(op.as_str()) || module.as_deref() == Some("call") {
                        out.push(op.clone());
                    }
                }
                MirInst::BranchCall {
                    then_target,
                    else_target,
                    ..
                } => {
                    if functions.contains(then_target.as_str()) {
                        out.push(then_target.clone());
                    }
                    if let Some(else_target) = else_target
                        && functions.contains(else_target.as_str())
                    {
                        out.push(else_target.clone());
                    }
                }
                _ => {}
            }
        }
    }
    out
}

fn collect_reads(value: &JsonValue, out: &mut BTreeSet<String>) {
    match value {
        JsonValue::Array(items) => {
            for item in items {
                collect_reads(item, out);
            }
        }
        JsonValue::Object(map) => {
            if map.len() == 1
                && let Some(path) = map.get("$var").and_then(JsonValue::as_str)
                && let Some(field) = store_field(path)
            {
                out.insert(field);
            }
            for child in map.values() {
                collect_reads(child, out);
            }
        }
        JsonValue::String(text) => collect_interpolation(text, out),
        _ => {}
    }
}

fn store_field(path: &str) -> Option<String> {
    let path = path.strip_prefix("state.")?;
    let head = path.split('.').next().unwrap_or("");
    if head.is_empty() {
        None
    } else {
        Some(head.to_string())
    }
}

fn collect_interpolation(text: &str, out: &mut BTreeSet<String>) {
    let mut rest = text;
    while let Some(pos) = rest.find("{$") {
        rest = &rest[pos + 2..];
        let end = rest.find('}').unwrap_or(rest.len());
        if let Some(field) = store_field(&rest[..end]) {
            out.insert(field);
        }
        rest = rest.get(end + 1..).unwrap_or("");
    }
}

fn field_granted(allow: &AllowList<String>, store: &str, field: &str) -> bool {
    match allow {
        AllowList::All => true,
        AllowList::Only(items) => items.iter().any(|item| {
            item == field
                || item == "*"
                || item == &format!("{store}.{field}")
                || item == &format!("{store}.*")
        }),
    }
}

fn write_granted_anywhere(
    allow: &AllowList<String>,
    stores: &[(String, Vec<String>)],
    field: &str,
) -> bool {
    if matches!(allow, AllowList::All) {
        return true;
    }
    let owners: Vec<_> = stores
        .iter()
        .filter(|(_, fields)| fields.iter().any(|name| name == field))
        .collect();
    if owners.is_empty() {
        return field_granted(allow, "", field);
    }
    owners
        .iter()
        .all(|(store, _)| field_granted(allow, store, field))
}

fn op_granted(allow: &AllowList<String>, name: &str) -> bool {
    match allow {
        AllowList::All => true,
        AllowList::Only(items) => items.iter().any(|item| item == name),
    }
}

fn capability_allowed(grant: &CapabilityGrant, module: Option<&str>) -> bool {
    let Some(module) = module else {
        return true;
    };
    if matches!(module, "core" | "call" | "flow" | "runtime" | "") {
        return true;
    }
    match grant {
        CapabilityGrant::None => false,
        CapabilityGrant::Only(names) => names.iter().any(|name| name == module),
    }
}

fn is_set_fields(call: &CapabilityCall) -> bool {
    call.op == "set_fields" || call.capability == "core.set_fields"
}

fn over_time(elapsed: Duration, limit: Duration) -> bool {
    // A zero budget always misses, including when the clock reads 0.
    limit.is_zero() || elapsed > limit
}

/// A fuel stop is a budget nudge. Line and column come from the fuel span.
pub(super) fn fuel_diagnostic(fuel: &FuelExhausted, file: Option<&str>) -> GuestDiagnostic {
    let at = fuel.span.map(|span| (span.line, span.column));
    let (budget, observed, limit) = match fuel.stop {
        FuelStop::Steps => (
            "max_steps",
            fuel.steps.to_string(),
            fuel.max_steps.unwrap_or(fuel.steps).to_string(),
        ),
        FuelStop::Deadline => (
            "eval_time",
            fuel.elapsed
                .map(format_duration)
                .unwrap_or_else(|| "deadline".to_string()),
            format_duration(fuel.timeout.unwrap_or_default()),
        ),
    };
    let at_text = fuel
        .span
        .map(|span| format!(" at {span}"))
        .unwrap_or_default();
    diag(
        GuestCode::Budget,
        GuestSeverity::Nudge,
        format!("budget {budget} exceeded: observed {observed}, limit {limit}{at_text}"),
        Some(format!(
            "the {budget} budget missed ({fuel}), so this eval was discarded and the last good tree is unchanged. repeated misses stay a nudge and do not escalate"
        )),
        file,
        at,
    )
}

fn budget_diag(
    budget: &str,
    observed: String,
    limit: String,
    had_tree: bool,
    file: Option<&str>,
) -> GuestDiagnostic {
    let help = if had_tree {
        format!(
            "the {budget} budget missed (observed {observed}, limit {limit}), so this eval was discarded and the last good tree is unchanged. repeated misses stay a nudge and do not escalate"
        )
    } else {
        format!(
            "the {budget} budget missed on the first eval (observed {observed}, limit {limit}), so only the error overlay is shown and no partial tree was built. repeated misses stay a nudge and do not escalate"
        )
    };
    diag(
        GuestCode::Budget,
        GuestSeverity::Nudge,
        format!("budget {budget} exceeded: observed {observed}, limit {limit}"),
        Some(help),
        file,
        None,
    )
}

fn estimate_intern_bytes(tree: &EvalTree) -> usize {
    let mut total = 0usize;
    for node in tree.nodes() {
        total = total.saturating_add(node.key(tree).len());
        if let Some(role) = node.role(tree) {
            total = total.saturating_add(role.len());
        }
        if let Some(prim) = node.prim(tree) {
            total = total.saturating_add(prim.len());
        }
        for (name, value) in node.props.iter() {
            total = total.saturating_add(tree.resolve(name).len());
            if let Some(text) = value.as_str(tree) {
                total = total.saturating_add(text.len());
            }
        }
    }
    total
}

fn format_duration(duration: Duration) -> String {
    if duration.is_zero() {
        "0s".to_string()
    } else if duration.as_secs() >= 1 {
        format!("{:.3}s", duration.as_secs_f64())
    } else {
        format!("{:.3}ms", duration.as_secs_f64() * 1_000.0)
    }
}

fn qualify(store: &str, field: &str) -> String {
    if store.is_empty() {
        field.to_string()
    } else {
        format!("{store}.{field}")
    }
}

fn grant_list(allow: &AllowList<String>) -> String {
    match allow {
        AllowList::All => "every field".to_string(),
        AllowList::Only(items) => joined(items),
    }
}

fn capability_list(grant: &CapabilityGrant) -> String {
    match grant {
        CapabilityGrant::None => "(none)".to_string(),
        CapabilityGrant::Only(names) if names.is_empty() => "(none)".to_string(),
        CapabilityGrant::Only(names) => names.join(", "),
    }
}

fn group_help() -> String {
    let groups = COMPONENT_GROUPS
        .iter()
        .map(|(name, _)| *name)
        .collect::<Vec<_>>()
        .join(", ");
    format!("groups: {groups}. an element name must be registered on the host")
}

fn joined(items: &[String]) -> String {
    if items.is_empty() {
        "(none)".to_string()
    } else {
        items.join(", ")
    }
}

fn mentions_element(message: &str) -> bool {
    // View diagnostics name the element as a location (`element 'V/$for': …`).
    // Only catalog rejections should grow the allowed-components help.
    message.contains("unknown element")
        || message.contains("catalog '")
        || message.contains("has no prop")
        || message.contains("cannot have children")
}

pub(super) fn diag(
    code: GuestCode,
    severity: GuestSeverity,
    message: impl Into<String>,
    help: Option<String>,
    file: Option<&str>,
    at: Option<(u32, u32)>,
) -> GuestDiagnostic {
    GuestDiagnostic {
        file: file.map(str::to_string),
        line: at.map(|(line, _)| line),
        column: at.map(|(_, column)| column),
        code,
        severity,
        message: message.into(),
        help,
    }
}

fn locate_word(source: &str, word: &str) -> Option<(u32, u32)> {
    if word.is_empty() {
        return None;
    }
    let bytes = source.as_bytes();
    let mut start = 0;
    while let Some(rel) = source[start..].find(word) {
        let at = start + rel;
        let before_ok = at == 0 || !is_ident_byte(bytes[at - 1]);
        let end = at + word.len();
        let after_ok = end >= bytes.len() || !is_ident_byte(bytes[end]);
        if before_ok && after_ok {
            return Some(line_col(source, at));
        }
        start = end;
    }
    None
}

fn is_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn line_col(source: &str, offset: usize) -> (u32, u32) {
    let mut line = 1u32;
    let mut column = 1u32;
    for ch in source[..offset].chars() {
        if ch == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    (line, column)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn call(module: &str, op: &str) -> CapabilityCall {
        CapabilityCall {
            module: Some(module.to_string()),
            op: op.to_string(),
            capability: format!("{module}.{op}"),
            arg_count: 1,
            args: json!({ "url": "https://example.com/feed" }),
            step_index: 0,
        }
    }

    #[test]
    fn http_is_refused_until_the_module_is_granted() {
        let stores = [];
        let refused = admit_call(
            &call("http", "get"),
            &CapabilityGrant::None,
            &AllowList::All,
            &stores,
            None,
        )
        .expect("http is not granted");
        assert_eq!(refused.code, GuestCode::Capability);
        assert_eq!(refused.severity, GuestSeverity::Refuse);
        assert!(refused.message.contains("http"), "{}", refused.message);
        let help = refused.help.expect("capability refusal names the grant");
        assert!(help.contains("(none)"), "{help}");

        assert!(
            admit_call(
                &call("http", "get"),
                &CapabilityGrant::Only(vec!["http".into()]),
                &AllowList::All,
                &stores,
                None,
            )
            .is_none()
        );
    }

    #[test]
    fn an_ungranted_set_fields_write_is_refused() {
        let stores = vec![("S".into(), vec!["on".into(), "secret".into()])];
        let call = CapabilityCall {
            module: Some("core".into()),
            op: "set_fields".into(),
            capability: "core.set_fields".into(),
            arg_count: 1,
            args: json!({ "fields": { "secret": "x" } }),
            step_index: 0,
        };
        let refused = admit_call(
            &call,
            &CapabilityGrant::None,
            &AllowList::Only(vec!["S.on".into()]),
            &stores,
            None,
        )
        .expect("secret is not writable");
        assert_eq!(refused.code, GuestCode::Field);
        assert_eq!(refused.severity, GuestSeverity::Refuse);
        assert!(refused.message.contains("secret"), "{}", refused.message);
        assert!(
            refused.message.contains("write_denied"),
            "{}",
            refused.message
        );
    }

    #[test]
    fn core_helpers_are_not_capabilities() {
        let stores = [];
        assert!(
            admit_call(
                &call("core", "value"),
                &CapabilityGrant::None,
                &AllowList::All,
                &stores,
                None,
            )
            .is_none()
        );
    }
}
