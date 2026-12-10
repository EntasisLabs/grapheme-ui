//! Guest mount: manifest checks, budgets, capability refusal, reload, action log.

use std::sync::Arc;
use std::time::Duration;

use grapheme_ui::guest::{
    AllowList, Budgets, CapabilityGrant, DataGrant, DerivedEdges, GuestCode, GuestError,
    GuestManifest, GuestSeverity, ThemeGrant, mount_guest, with_guest,
};
use grapheme_ui::{ERROR_OVERLAY_KEY, GraphemeSurface, install};
use rndr_core::{App, Entity, Label, Layout, World};
use serde_json::json;

const COUNTER: &str = r#"
state S { n: Int = 0 }
mutation Inc on S { apply { n: $n + 1 } }
view V on S { Text("{$n}") }
glyph App on S { expose Inc V }
"#;

const TWO_OPS: &str = r#"
state S { n: Int = 0 }
mutation Inc on S { apply { n: $n + 1 } }
mutation Dec on S { apply { n: $n - 1 } }
view V on S { Text("{$n}") }
glyph App on S { expose Inc, Dec V }
"#;

const SECRET: &str = r#"
state S { n: Int = 0 secret: String = "x" }
mutation Inc on S { apply { n: $n + 1 } }
view V on S { Text($secret) }
glyph App on S { expose Inc V }
"#;

const SLIDER: &str = r#"
state S { level: Float = 1.0 }
view V on S {
  Slider(label: "Level", value: $level, min: 0.0, max: 10.0)
}
glyph App on S { V }
"#;

const HTTP: &str = r#"
state S { text: String = "ready" }
task Load on S {
  http.get(url: "https://example.com/feed")
  apply { text: "ok" }
}
view V on S { Text($text) }
glyph App on S { expose Load V }
"#;

const LITERAL: &str = r#"
state S { n: Int = 0 }
mutation Nop on S { apply { n: $n } }
view V on S {
  Column {
    for $item in ["a", "b", "c", "d", "e", "f", "g", "h"] key $item { Text($item) }
  }
}
glyph App on S { expose Nop V }
"#;

const STORE_LIST: &str = r#"
state S {
  items: [String] = ["a", "b", "c", "d", "e", "f", "g", "h"]
}
mutation Keep on S { apply { items: $items } }
view V on S {
  Column {
    for $item in $items key $item { Text($item) }
  }
}
glyph App on S { expose Keep V }
"#;

const GROW: &str = r#"
state S { show: Bool = false }
mutation Open on S { apply { show: true } }
view V on S {
  Column {
    if $show {
      for $n in ["a", "b", "c", "d", "e", "f", "g", "h"] key $n { Text($n) }
    } else {
      ready: Text("ready")
    }
  }
}
glyph App on S { expose Open V }
"#;

const SPIN: &str = r#"
state S { n: Int = 0 }
mutation Inc on S { apply { n: $n + 1 } }
task Spin on S { call Loop }
iterator Loop on S @loop(merge: "replace") {
  apply { n: $n }
}
view V on S { Text("{$n}") }
glyph App on S { expose Spin, Inc V }
"#;

const DIVE: &str = r#"
state S { n: Int = 0 }
mutation Inc on S { apply { n: $n + 1 } }
task Dive on S { call Nest }
iterator Nest on S @recursive(max_depth: 80) {
  call Nest
}
view V on S { Text("{$n}") }
glyph App on S { expose Dive, Inc V }
"#;

const LOOP_VIEW: &str = r#"
state S { n: Int = 0 }
mutation Inc on S { apply { n: $n + 1 } }
view V on S {
  Column {
    Text("{$n}")
    again: V
  }
}
glyph App on S { expose Inc V }
"#;

const PHASE: &str = r#"
enum Mode { idle, busy }
state_machine Work on Mode {
  transition idle -> busy
  terminal busy
}
state S { mode: Mode = idle }
mutation Go on S { transition $mode -> busy }
view V on S { Text("go") }
glyph App on S { expose Go V }
"#;

fn host() -> (App, Entity) {
    let mut app = App::new();
    install(&mut app);
    let parent = app
        .world_mut()
        .spawn((Label::new("host"), Layout::column()));
    (app, parent)
}

fn counter_manifest() -> GuestManifest {
    GuestManifest {
        ops: AllowList::only(["Inc".into()]),
        data: DataGrant {
            read: AllowList::only(["S.n".into()]),
            write: AllowList::only(["S.n".into()]),
        },
        ..GuestManifest::standalone()
    }
}

fn budgets(max_nodes: usize, eval_time: Duration) -> GuestManifest {
    GuestManifest {
        budgets: Budgets {
            eval_time,
            max_nodes,
            ..Budgets::default()
        },
        ..GuestManifest::standalone()
    }
}

fn content(guest: &grapheme_ui::guest::GuestHandle) -> String {
    let snapshot = guest.snapshot().expect("accepted snapshot");
    let tree = &snapshot.tree;
    tree.nodes()
        .iter()
        .find_map(|node| node.prop_str(tree, "content").map(str::to_string))
        .unwrap_or_default()
}

fn program_nodes(guest: &grapheme_ui::guest::GuestHandle, world: &World) -> Vec<String> {
    guest
        .projected_nodes(world)
        .into_iter()
        .filter(|node| node.key != ERROR_OVERLAY_KEY)
        .map(|node| node.key)
        .collect()
}

fn overlay(guest: &grapheme_ui::guest::GuestHandle, world: &World) -> Option<String> {
    let node = guest
        .projected_nodes(world)
        .into_iter()
        .find(|node| node.key == ERROR_OVERLAY_KEY)?;
    world
        .get::<Label>(node.entity)
        .map(|label| label.text.clone())
}

fn expose_id(guest: &grapheme_ui::guest::GuestHandle, op: &str) -> String {
    guest
        .actions()
        .iter()
        .find(|action| action.target == op)
        .unwrap_or_else(|| panic!("no action {op}"))
        .id
        .clone()
}

#[test]
fn an_allowed_script_mounts_runs_and_records_the_action_log() {
    let (mut app, parent) = host();
    let host_label = app.world().get::<Label>(parent).unwrap().text.clone();
    let mut guest = mount_guest(
        app.world_mut(),
        parent,
        COUNTER,
        &counter_manifest(),
        Some("App"),
    )
    .unwrap();
    assert_eq!(guest.glyph(), "App");
    assert_eq!(
        app.world().get::<Label>(parent).unwrap().text,
        host_label,
        "the guest does not rewrite the parent"
    );
    assert_eq!(content(&guest), "0");
    let id = expose_id(&guest, "Inc");
    guest.invoke_action(app.world_mut(), &id).unwrap();
    assert_eq!(content(&guest), "1");
    let log = guest.action_log();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].action, "Inc");
    assert_eq!(log[0].revision, Some(1));
    assert_eq!(log[0].diff["n"], json!([0, 1]));
    assert_eq!(
        log[0].diff.len(),
        1,
        "only changed fields: {:?}",
        log[0].diff
    );

    guest.set_action_log_capacity(2);
    for _ in 0..4 {
        let id = expose_id(&guest, "Inc");
        guest.invoke_action(app.world_mut(), &id).unwrap();
    }
    let log = guest.action_log();
    assert_eq!(log.len(), 2, "the ring keeps the latest");
    assert_eq!(log[0].diff["n"], json!([3, 4]));
    assert_eq!(log[1].diff["n"], json!([4, 5]));

    let stale = guest
        .invoke_action(app.world_mut(), "not-an-action")
        .unwrap_err();
    assert_eq!(stale.diagnostics[0].code, GuestCode::StaleAction);
    assert!(stale.to_string().contains("help:"), "{stale}");
    assert_eq!(content(&guest), "5");
}

#[test]
fn a_disallowed_component_op_or_field_is_a_compile_error_with_help() {
    let (mut app, parent) = host();
    let component = mount_guest(
        app.world_mut(),
        parent,
        SLIDER,
        &GuestManifest {
            components: AllowList::only(["text".into(), "layout".into()]),
            ..GuestManifest::standalone()
        },
        None,
    )
    .unwrap_err();
    assert_eq!(component.diagnostics[0].code, GuestCode::Component);
    let shown = component.to_string();
    assert!(shown.contains("help:"), "{shown}");
    assert!(shown.contains("allowed components"), "{shown}");

    let op = mount_guest(
        app.world_mut(),
        parent,
        TWO_OPS,
        &GuestManifest {
            ops: AllowList::only(["Inc".into()]),
            ..GuestManifest::standalone()
        },
        None,
    )
    .unwrap_err();
    assert!(
        op.diagnostics.iter().any(|diag| diag.code == GuestCode::Op),
        "{op:?}"
    );
    let shown = op.to_string();
    assert!(shown.contains("Dec"), "{shown}");
    assert!(shown.contains("help:"), "{shown}");
    assert!(shown.contains("Inc"), "{shown}");

    let field = mount_guest(
        app.world_mut(),
        parent,
        SECRET,
        &GuestManifest {
            data: DataGrant {
                read: AllowList::only(["S.n".into()]),
                write: AllowList::only(["S.n".into()]),
            },
            ..GuestManifest::standalone()
        },
        None,
    )
    .unwrap_err();
    assert!(
        field
            .diagnostics
            .iter()
            .any(|diag| diag.code == GuestCode::Field && diag.message.contains("secret")),
        "{field:?}"
    );
    let shown = field.to_string();
    assert!(shown.contains("help:"), "{shown}");
    assert!(shown.contains("S.n"), "{shown}");
}

#[test]
fn a_capability_violation_keeps_the_last_good_tree() {
    let (mut app, parent) = host();
    let mut guest = mount_guest(
        app.world_mut(),
        parent,
        HTTP,
        &GuestManifest::standalone(),
        None,
    )
    .expect("http is a runtime refusal, not a compile error");
    assert_eq!(content(&guest), "ready");
    let before = program_nodes(&guest, app.world());
    let err = guest
        .invoke_action(app.world_mut(), &expose_id(&guest, "Load"))
        .unwrap_err();
    assert_eq!(err.diagnostics[0].code, GuestCode::Capability);
    assert_eq!(err.diagnostics[0].severity, GuestSeverity::Refuse);
    let shown = err.to_string();
    assert!(shown.contains("http"), "{shown}");
    assert!(shown.contains("help:"), "{shown}");
    assert_eq!(content(&guest), "ready");
    assert_eq!(program_nodes(&guest, app.world()), before);
}

#[test]
fn a_literal_over_max_nodes_is_a_compile_error() {
    let (mut app, parent) = host();
    let err = mount_guest(
        app.world_mut(),
        parent,
        LITERAL,
        &budgets(3, Duration::from_secs(1)),
        None,
    )
    .unwrap_err();
    assert_eq!(err.diagnostics[0].code, GuestCode::Budget);
    let shown = err.to_string();
    assert!(shown.contains("max_nodes"), "{shown}");
    assert!(shown.contains("help:"), "{shown}");
    assert!(shown.contains("at least"), "{shown}");
}

#[test]
fn a_first_mount_overrun_shows_only_the_overlay() {
    let (mut app, parent) = host();
    let guest = mount_guest(
        app.world_mut(),
        parent,
        STORE_LIST,
        &budgets(3, Duration::from_secs(1)),
        None,
    )
    .unwrap();
    assert!(guest.snapshot().is_none(), "no accepted tree");
    assert!(
        program_nodes(&guest, app.world()).is_empty(),
        "program nodes: {:?}",
        program_nodes(&guest, app.world())
    );
    let banner = overlay(&guest, app.world()).expect("overlay");
    assert!(banner.contains("max_nodes"), "{banner}");
    assert!(banner.contains("help:"), "{banner}");
    assert!(
        banner.contains("overlay") || banner.contains("no partial"),
        "{banner}"
    );
    assert_eq!(guest.diagnostics()[0].code, GuestCode::Budget);
    assert_eq!(guest.diagnostics()[0].severity, GuestSeverity::Nudge);
}

#[test]
fn intern_bytes_measures_the_trees_own_strings() {
    let manifest = |limit| GuestManifest {
        budgets: Budgets {
            intern_bytes: Some(limit),
            ..Budgets::default()
        },
        ..GuestManifest::standalone()
    };
    let (mut app, parent) = host();
    let roomy = mount_guest(app.world_mut(), parent, COUNTER, &manifest(1 << 20), None).unwrap();
    let own = roomy
        .snapshot()
        .expect("accepted")
        .tree
        .interner()
        .heap_bytes();
    assert!(own > 0, "the tree computes strings");

    let (mut app, parent) = host();
    let tight = mount_guest(app.world_mut(), parent, COUNTER, &manifest(own - 1), None).unwrap();
    assert!(tight.snapshot().is_none());
    let banner = overlay(&tight, app.world()).unwrap();
    assert!(banner.contains("intern_bytes"), "{banner}");
    assert!(banner.contains(&own.to_string()), "{banner}");
}

#[test]
fn an_eval_time_overrun_on_first_mount_shows_only_the_overlay() {
    let (mut app, parent) = host();
    let guest = mount_guest(
        app.world_mut(),
        parent,
        COUNTER,
        &budgets(10_000, Duration::ZERO),
        None,
    )
    .unwrap();
    assert!(guest.snapshot().is_none());
    assert!(program_nodes(&guest, app.world()).is_empty());
    let banner = overlay(&guest, app.world()).unwrap();
    assert!(banner.contains("eval_time"), "{banner}");
    assert!(banner.contains("help:"), "{banner}");
}

#[test]
fn a_runtime_budget_miss_keeps_the_last_good_tree_and_does_not_escalate() {
    let (mut app, parent) = host();
    let mut guest = mount_guest(
        app.world_mut(),
        parent,
        GROW,
        &budgets(6, Duration::from_secs(1)),
        None,
    )
    .unwrap();
    assert_eq!(content(&guest), "ready");
    guest
        .invoke_action(app.world_mut(), &expose_id(&guest, "Open"))
        .unwrap();
    assert_eq!(content(&guest), "ready");
    assert_eq!(guest.diagnostics()[0].code, GuestCode::Budget);
    assert_eq!(guest.diagnostics()[0].severity, GuestSeverity::Nudge);
    let shown = guest.diagnostics()[0].to_string();
    assert!(shown.contains("max_nodes"), "{shown}");
    assert!(shown.contains("help:"), "{shown}");
    assert!(overlay(&guest, app.world()).is_some());

    guest.sync(app.world_mut()).unwrap();
    assert_eq!(content(&guest), "ready");
    assert_eq!(guest.diagnostics()[0].severity, GuestSeverity::Nudge);
    assert_ne!(guest.diagnostics()[0].severity, GuestSeverity::Refuse);

    guest.set_budgets(Budgets {
        eval_time: Duration::ZERO,
        max_nodes: 10_000,
        ..Budgets::default()
    });
    // Fresh small program so the node budget is not also firing.
    let mut timed = mount_guest(
        app.world_mut(),
        parent,
        COUNTER,
        &GuestManifest::standalone(),
        None,
    )
    .unwrap();
    assert_eq!(content(&timed), "0");
    timed.set_budgets(Budgets {
        eval_time: Duration::ZERO,
        ..Budgets::default()
    });
    timed.sync(app.world_mut()).unwrap();
    assert_eq!(content(&timed), "0");
    assert_eq!(timed.diagnostics()[0].code, GuestCode::Budget);
    assert!(
        timed.diagnostics()[0].message.contains("eval_time"),
        "{:?}",
        timed.diagnostics()
    );
    timed.sync(app.world_mut()).unwrap();
    assert_eq!(timed.diagnostics()[0].severity, GuestSeverity::Nudge);
    assert_eq!(content(&timed), "0");
}

#[test]
fn a_failing_hot_reload_keeps_the_last_good_tree() {
    let (mut app, parent) = host();
    let mut guest =
        mount_guest(app.world_mut(), parent, COUNTER, &counter_manifest(), None).unwrap();
    let id = expose_id(&guest, "Inc");
    guest.invoke_action(app.world_mut(), &id).unwrap();
    assert_eq!(content(&guest), "1");

    let broken = guest.reload(app.world_mut(), "this is not grapheme", None);
    assert!(!broken.applied);
    assert!(!broken.rolled_back);
    assert!(!broken.diagnostics.is_empty());
    assert!(!broken.diagnostics[0].message.is_empty());
    assert_eq!(content(&guest), "1");
    assert!(overlay(&guest, app.world()).is_some());

    let denied = guest.reload(app.world_mut(), TWO_OPS, None);
    assert!(!denied.applied, "Dec is not in the op grant");
    assert!(!denied.rolled_back);
    assert!(
        denied
            .diagnostics
            .iter()
            .any(|diag| diag.code == GuestCode::Op),
        "{denied:?}"
    );
    assert!(denied.diagnostics[0].to_string().contains("help:"));
    assert_eq!(content(&guest), "1");
    let id = expose_id(&guest, "Inc");
    guest.invoke_action(app.world_mut(), &id).unwrap();
    assert_eq!(content(&guest), "2");
}

#[test]
fn two_guests_in_one_world_keep_their_own_stores() {
    let (mut app, parent) = host();
    let other = app.world_mut().spawn((Layout::column(),));
    rndr_core::set_parent(app.world_mut(), other, parent);
    let mut first = mount_guest(
        app.world_mut(),
        parent,
        COUNTER,
        &GuestManifest::standalone(),
        None,
    )
    .unwrap();
    let second_source = COUNTER.replace("n: Int = 0", "n: Int = 4");
    let second = mount_guest(
        app.world_mut(),
        other,
        &second_source,
        &GuestManifest::standalone(),
        None,
    )
    .unwrap();
    first
        .invoke_action(app.world_mut(), &expose_id(&first, "Inc"))
        .unwrap();
    assert_eq!(content(&first), "1");
    assert_eq!(content(&second), "4");
    let first_root = first.root();
    let second_root = second.root();
    first.drive(&mut app).unwrap();
    second.drive(&mut app).unwrap();
    with_guest(app.world_mut(), second_root, |guest, world| {
        let id = expose_id(guest, "Inc");
        guest.invoke_action(world, &id).unwrap();
    })
    .unwrap();
    with_guest(app.world_mut(), first_root, |guest, _| {
        assert_eq!(content(guest), "1");
    })
    .unwrap();
    with_guest(app.world_mut(), second_root, |guest, _| {
        assert_eq!(content(guest), "5");
    })
    .unwrap();
}

#[test]
fn setting_the_host_theme_is_refused_and_roles_still_mount() {
    let (mut app, parent) = host();
    let err = mount_guest(
        app.world_mut(),
        parent,
        COUNTER,
        &GuestManifest {
            theme: ThemeGrant::Set,
            ..GuestManifest::standalone()
        },
        None,
    )
    .unwrap_err();
    assert_eq!(err.diagnostics[0].code, GuestCode::Theme);
    let shown = err.to_string();
    assert!(shown.contains("UiTheme"), "{shown}");
    assert!(shown.contains("help:"), "{shown}");

    let source = include_str!("support/settings.gr");
    let guest = mount_guest(
        app.world_mut(),
        parent,
        source,
        &GuestManifest::standalone(),
        Some("SettingsApp"),
    )
    .expect("role styles mount against the host theme");
    assert!(guest.snapshot().is_some());
}

#[test]
fn a_lifecycle_miss_and_a_derived_edge_are_wrong_state_nudges() {
    let (mut app, parent) = host();
    let mut guest = mount_guest(
        app.world_mut(),
        parent,
        PHASE,
        &GuestManifest::standalone(),
        None,
    )
    .expect("lifecycle syntax compiles");
    guest
        .invoke_action(app.world_mut(), &expose_id(&guest, "Go"))
        .unwrap();
    let again = guest
        .invoke_action(app.world_mut(), &expose_id(&guest, "Go"))
        .unwrap_err();
    assert_eq!(again.diagnostics[0].code, GuestCode::WrongState);
    assert_eq!(again.diagnostics[0].severity, GuestSeverity::Nudge);
    assert!(again.to_string().contains("help:"), "{again}");
    assert!(
        again
            .to_string()
            .contains("'Go' cannot run while 'mode' is 'busy'; it runs from idle"),
        "the compiler's inferred edge refuses it before it runs: {again}"
    );
    assert_eq!(content(&guest), "go");

    let (mut app, parent) = host();
    let mut guest = mount_guest(
        app.world_mut(),
        parent,
        COUNTER,
        &GuestManifest::standalone(),
        None,
    )
    .unwrap();
    guest.set_derived_edges(Arc::new(DenyInc));
    let denied = guest
        .invoke_action(app.world_mut(), &expose_id(&guest, "Inc"))
        .unwrap_err();
    assert_eq!(denied.diagnostics[0].code, GuestCode::WrongState);
    assert_eq!(content(&guest), "0");
}

const EMPTY_BATCH: &str = r#"
enum Mode { idle, busy }
state_machine Work on Mode {
  transition idle -> busy
  terminal busy
}
state S {
  mode: Mode = idle
  pending: [String] = []
  finished: Bool = false
}
iterator Mark on S @loop(each: "$state.pending") {
  transition $mode -> busy
}
task Finish on S {
  call Mark
  apply { finished: true }
}
view V on S { Text("{$mode} {$finished}") }
glyph App on S { expose Finish V }
"#;

#[test]
fn an_empty_each_loop_does_not_refuse_the_write_after_it() {
    let run = |mode: &str, pending: &str| {
        let source = EMPTY_BATCH
            .replace("mode: Mode = idle", &format!("mode: Mode = {mode}"))
            .replace(
                "pending: [String] = []",
                &format!("pending: [String] = {pending}"),
            );
        let (mut app, parent) = host();
        let mut guest = mount_guest(
            app.world_mut(),
            parent,
            &source,
            &GuestManifest::standalone(),
            None,
        )
        .unwrap_or_else(|err| panic!("compile {mode} {pending}: {err}"));
        let result = guest.invoke_action(app.world_mut(), &expose_id(&guest, "Finish"));
        (
            result.map(|_| ()).map_err(|err| err.to_string()),
            content(&guest),
        )
    };

    let (result, after) = run("busy", "[]");
    assert!(
        result.is_ok(),
        "an empty batch must not refuse Finish: after={after} err={result:?}"
    );
    assert_eq!(
        after, "busy true",
        "the skipped body leaves mode, and finished is set: {after}"
    );

    let (result, after) = run("idle", "[]");
    assert!(result.is_ok(), "idle empty: after={after} err={result:?}");
    assert_eq!(
        after, "idle true",
        "zero iterations do not transition: {after}"
    );

    let (result, after) = run("idle", "[\"a\"]");
    assert!(result.is_ok(), "one item: after={after} err={result:?}");
    assert_eq!(
        after, "busy true",
        "a non-empty list still runs the body: {after}"
    );
}

const WIDE: &str = r#"
state S {
  n: Int = 0
  items: [String] = ["a", "b", "c", "d", "e", "f", "g", "h"]
}
mutation Inc on S { apply { n: $n + 1 } }
view V on S {
  Column {
    Text("{$n}")
    for $item in $items key $item { Text($item) }
  }
}
glyph App on S { expose Inc V }
"#;

const STYLED: &str = r#"
state S { n: Int = 0 }
mutation Inc on S { apply { n: $n + 1 } }
view V on S {
  Text("{$n}") { style { color: text } }
}
glyph App on S { expose Inc V }
"#;

#[test]
fn a_budget_miss_on_reload_restores_the_previous_program() {
    let (mut app, parent) = host();
    let mut guest = mount_guest(
        app.world_mut(),
        parent,
        COUNTER,
        &budgets(6, Duration::from_secs(1)),
        None,
    )
    .unwrap();
    let id = expose_id(&guest, "Inc");
    guest.invoke_action(app.world_mut(), &id).unwrap();
    assert_eq!(content(&guest), "1");

    let report = guest.reload(app.world_mut(), WIDE, None);
    assert!(!report.applied);
    assert!(report.rolled_back, "{report:?}");
    let shown = report
        .diagnostics
        .iter()
        .map(|diag| diag.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(shown.contains("rolled back"), "{shown}");
    assert!(shown.contains("max_nodes"), "{shown}");
    assert_eq!(content(&guest), "1");
    assert!(
        program_nodes(&guest, app.world()).len() < 6,
        "the wide tree was not kept: {:?}",
        program_nodes(&guest, app.world())
    );
    let id = expose_id(&guest, "Inc");
    guest.invoke_action(app.world_mut(), &id).unwrap();
    assert_eq!(content(&guest), "2");
}

#[test]
fn default_mounts_a_standalone_script_and_locked_grants_nothing_until_asked() {
    let (mut app, parent) = host();
    let guest = mount_guest(
        app.world_mut(),
        parent,
        COUNTER,
        &GuestManifest::standalone(),
        None,
    )
    .expect("standalone allows the host catalog and the program's ops");
    assert_eq!(guest.glyph(), "App");
    assert_eq!(GuestManifest::deny_all(), GuestManifest::locked());
    assert_eq!(GuestManifest::default(), GuestManifest::locked());

    let err = mount_guest(
        app.world_mut(),
        parent,
        COUNTER,
        &GuestManifest::locked(),
        None,
    )
    .unwrap_err();
    let shown = err.to_string();
    assert!(
        err.diagnostics
            .iter()
            .any(|diag| diag.code == GuestCode::Component || diag.code == GuestCode::Op),
        "{err:?}"
    );
    assert!(shown.contains("help:"), "{shown}");

    let opened = GuestManifest::locked()
        .grant_components(["text"])
        .grant_ops(["Inc"])
        .grant_read(["S.n"])
        .grant_write(["S.n"]);
    let guest = mount_guest(app.world_mut(), parent, COUNTER, &opened, None).unwrap();
    assert_eq!(content(&guest), "0");

    let styled = mount_guest(app.world_mut(), parent, STYLED, &opened, None).unwrap_err();
    assert!(
        styled
            .diagnostics
            .iter()
            .any(|diag| diag.code == GuestCode::Theme),
        "{styled:?}"
    );
    assert!(styled.to_string().contains("help:"), "{styled}");

    let with_theme = opened.grant_theme_roles();
    mount_guest(app.world_mut(), parent, STYLED, &with_theme, None)
        .expect("theme roles are granted");

    let http = GuestManifest::locked().grant_capabilities(["http"]);
    assert!(matches!(
        http.capabilities,
        grapheme_ui::guest::CapabilityGrant::Only(ref names) if names == &["http".to_string()]
    ));
}

struct DenyInc;

impl DerivedEdges for DenyInc {
    fn allow(&self, op: &str, _state: &serde_json::Value) -> Result<(), String> {
        if op == "Inc" {
            Err("Inc has no derived edge from this state".into())
        } else {
            Ok(())
        }
    }
}

#[test]
fn glass_panel_mounts_under_a_narrow_manifest_and_logs_the_switch() {
    let source = include_str!("../../../examples/glass-panel.gr");
    let (mut app, parent) = host();
    let mut guest = mount_guest(
        app.world_mut(),
        parent,
        source,
        &GuestManifest {
            components: AllowList::only([
                "layout".into(),
                "surfaces".into(),
                "controls".into(),
                "text".into(),
            ]),
            ops: AllowList::only(["SetOn".into(), "SetLevel".into()]),
            data: DataGrant {
                read: AllowList::only(["Panel.on".into(), "Panel.level".into()]),
                write: AllowList::only(["Panel.on".into(), "Panel.level".into()]),
            },
            capabilities: CapabilityGrant::None,
            ..GuestManifest::standalone()
        },
        Some("PanelApp"),
    )
    .unwrap();
    app.world_mut().insert(
        parent,
        rndr_core::Layout {
            width: rndr_core::Size::Px(360.0),
            height: rndr_core::Size::Px(280.0),
            ..Layout::column()
        },
    );
    app.update();
    let power = guest
        .projected_nodes(app.world())
        .into_iter()
        .find(|node| node.key.ends_with("/power"))
        .expect("switch")
        .entity;
    rndr_core::send(
        app.world_mut(),
        rndr_ui::SwitchChanged {
            entity: power,
            checked: true,
        },
    );
    app.update();
    let commits = guest.drain_actions(app.world_mut()).unwrap();
    assert_eq!(commits.len(), 1, "{commits:?}");
    let log = guest.action_log();
    assert_eq!(log.len(), 1, "{log:?}");
    assert_eq!(log[0].action, "SetOn");
    assert_eq!(log[0].diff["on"], json!([false, true]));
}

fn fuel_manifest(max_steps: u64) -> GuestManifest {
    GuestManifest {
        budgets: Budgets {
            eval_time: Duration::from_secs(2),
            max_steps: Some(max_steps),
            ..Budgets::default()
        },
        ..GuestManifest::standalone()
    }
}

fn assert_step_stop(err: &GuestError, source: &str, marker: &str) {
    let diagnostic = err
        .diagnostics
        .iter()
        .find(|note| note.code == GuestCode::Budget)
        .unwrap_or_else(|| panic!("expected a budget diagnostic, got {err:?}"));
    assert_eq!(diagnostic.severity, GuestSeverity::Nudge);
    assert!(diagnostic.message.contains("max_steps"), "{diagnostic}");
    let line = source
        .lines()
        .position(|entry| entry.contains(marker))
        .unwrap_or_else(|| panic!("marker {marker} missing")) as u32
        + 1;
    assert_eq!(diagnostic.line, Some(line), "{diagnostic}");
    assert!(diagnostic.column.unwrap_or(0) >= 1, "{diagnostic}");
    let shown = diagnostic.to_string();
    assert!(shown.contains("help:"), "{shown}");
    assert!(shown.contains(&line.to_string()), "{shown}");
}

#[test]
fn an_infinite_loop_stops_and_the_host_keeps_running() {
    let (mut app, parent) = host();
    let mut guest = mount_guest(
        app.world_mut(),
        parent,
        SPIN,
        &fuel_manifest(20),
        Some("App"),
    )
    .unwrap();
    assert_eq!(content(&guest), "0");
    let err = guest
        .invoke_action(app.world_mut(), &expose_id(&guest, "Spin"))
        .unwrap_err();
    assert_step_stop(&err, SPIN, "iterator Loop");
    assert_eq!(content(&guest), "0");
    assert!(overlay(&guest, app.world()).is_some());
    assert_eq!(app.world().get::<Label>(parent).unwrap().text, "host");

    guest
        .invoke_action(app.world_mut(), &expose_id(&guest, "Inc"))
        .unwrap();
    assert_eq!(content(&guest), "1");
    let again = guest
        .invoke_action(app.world_mut(), &expose_id(&guest, "Spin"))
        .unwrap_err();
    assert_eq!(again.diagnostics[0].code, GuestCode::Budget);
    assert_eq!(again.diagnostics[0].severity, GuestSeverity::Nudge);
    assert_eq!(content(&guest), "1");
    assert_eq!(app.world().get::<Label>(parent).unwrap().text, "host");
}

#[test]
fn deep_recursion_stops_and_the_host_keeps_running() {
    let (mut app, parent) = host();
    let mut guest = mount_guest(
        app.world_mut(),
        parent,
        DIVE,
        &fuel_manifest(8),
        Some("App"),
    )
    .unwrap();
    assert_eq!(content(&guest), "0");
    let err = guest
        .invoke_action(app.world_mut(), &expose_id(&guest, "Dive"))
        .unwrap_err();
    assert_step_stop(&err, DIVE, "@recursive");
    assert_eq!(content(&guest), "0");
    assert!(overlay(&guest, app.world()).is_some());
    assert_eq!(app.world().get::<Label>(parent).unwrap().text, "host");

    guest
        .invoke_action(app.world_mut(), &expose_id(&guest, "Inc"))
        .unwrap();
    assert_eq!(content(&guest), "1");
    assert!(guest.diagnostics().is_empty(), "{:?}", guest.diagnostics());
}

#[test]
fn a_normal_guest_is_unaffected_by_the_default_fuel_budget() {
    let (mut app, parent) = host();
    let mut guest = mount_guest(
        app.world_mut(),
        parent,
        LITERAL,
        &GuestManifest::standalone(),
        None,
    )
    .unwrap();
    let nodes = guest.snapshot().unwrap().tree.len();
    assert!(
        nodes > 8,
        "a short list should not trip the step cap, got {nodes}"
    );
    assert!(guest.diagnostics().is_empty(), "{:?}", guest.diagnostics());
    guest
        .invoke_action(app.world_mut(), &expose_id(&guest, "Nop"))
        .unwrap();
    assert!(guest.diagnostics().is_empty(), "{:?}", guest.diagnostics());
    assert!(guest.snapshot().unwrap().tree.len() > 8);
}

#[test]
fn a_plain_surface_leaves_fuel_unset() {
    let mut app = App::new();
    install(&mut app);
    let parent = app.world_mut().spawn((Layout::column(),));
    let mut surface =
        GraphemeSurface::mount(app.world_mut(), parent, COUNTER, Some("App")).unwrap();
    assert!(surface.session().fuel().is_unset());
}

#[test]
fn a_fuel_miss_on_reload_restores_the_previous_program() {
    let (mut app, parent) = host();
    let mut guest = mount_guest(
        app.world_mut(),
        parent,
        COUNTER,
        &GuestManifest::standalone(),
        Some("App"),
    )
    .unwrap();
    guest
        .invoke_action(app.world_mut(), &expose_id(&guest, "Inc"))
        .unwrap();
    assert_eq!(content(&guest), "1");
    guest.set_budgets(Budgets {
        eval_time: Duration::from_secs(2),
        max_steps: Some(4),
        ..Budgets::default()
    });
    let report = guest.reload(app.world_mut(), LOOP_VIEW, None);
    assert!(
        report.rolled_back,
        "a fuel miss on the new view should roll back: {report:?}"
    );
    assert!(!report.applied);
    let shown = report
        .diagnostics
        .iter()
        .map(|diag| diag.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(shown.contains("rolled back"), "{shown}");
    assert!(shown.contains("max_steps"), "{shown}");
    assert!(
        report
            .diagnostics
            .iter()
            .any(|diag| diag.code == GuestCode::Budget && diag.line.is_some()),
        "{shown}"
    );
    assert_eq!(content(&guest), "1");
    guest
        .invoke_action(app.world_mut(), &expose_id(&guest, "Inc"))
        .unwrap();
    assert_eq!(content(&guest), "2");
}
