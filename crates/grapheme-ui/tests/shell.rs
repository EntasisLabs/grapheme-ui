//! The standalone shell: guest-path mount, default manifest, dev reload.

use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use grapheme_ui::guest::{
    Budgets, CapabilityGrant, DerivedEdges, GuestCode, GuestManifest, with_guest,
};
use grapheme_ui::shell::Shell;
use grapheme_ui::testing::Harness;
use grapheme_ui::{ERROR_OVERLAY_KEY, PolicyGuard, SurfaceBuilder};
use rndr_core::{Input, Layout, PointerButton, Rect, Size, send};
use rndr_ui::SwitchChanged;
use rndr_ui::inputs::SliderChange;

const PANEL: &str = include_str!("../../../examples/glass-panel.gr");

const COUNTER: &str = r#"
state S { n: Int = 0 }
mutation Inc on S { apply { n: $n + 1 } }
view V on S { Text("{$n}") }
glyph App on S { expose Inc V }
"#;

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

// WIDE with `n` retyped, so the migration resets it.
const WIDE_RETYPED: &str = r#"
state S {
  n: String = "x"
  items: [String] = ["a", "b", "c", "d", "e", "f", "g", "h"]
}
mutation Inc on S { apply { n: "y" } }
view V on S {
  Column {
    Text($n)
    for $item in $items key $item { Text($item) }
  }
}
glyph App on S { expose Inc V }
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

fn prop(ui: &mut Harness, suffix: &str, name: &str) -> serde_json::Value {
    fn find(node: &serde_json::Value, suffix: &str) -> Option<serde_json::Value> {
        if node["key"]
            .as_str()
            .is_some_and(|key| key.ends_with(suffix))
        {
            return Some(node["props"].clone());
        }
        node["children"]
            .as_array()?
            .iter()
            .find_map(|child| find(child, suffix))
    }
    let ir = ui.ir().unwrap();
    find(&ir, suffix).unwrap_or_else(|| panic!("no node {suffix} in {ir}"))[name].clone()
}

fn overlay(ui: &mut Harness) -> Option<String> {
    ui.access()
        .unwrap()
        .into_iter()
        .find(|entry| entry.key == ERROR_OVERLAY_KEY)
        .map(|entry| entry.name)
}

fn entity(ui: &mut Harness, suffix: &str) -> rndr_core::Entity {
    ui.with_surface(|surface, world| {
        surface
            .projected_nodes(world)
            .into_iter()
            .find(|node| node.key.ends_with(suffix))
            .unwrap_or_else(|| panic!("no projected node {suffix}"))
            .entity
    })
    .unwrap()
}

#[test]
fn the_shell_runs_rndr_view_elements_with_no_catalog_flag() {
    let mut ui =
        Harness::mount_shell(Shell::new(), PANEL, Some(Path::new("glass-panel.gr")), None).unwrap();
    assert!(ui.guest_diagnostics().unwrap().is_empty());
    let keys: Vec<String> = ui.access().unwrap().into_iter().map(|e| e.key).collect();
    for suffix in ["/card", "/power", "/level"] {
        assert!(
            keys.iter().any(|key| key.ends_with(suffix)),
            "{suffix} missing from {keys:?}"
        );
    }
    assert_eq!(prop(&mut ui, "/power", "value"), false);

    let power = entity(&mut ui, "/power");
    ui.with_surface(|_, world| {
        send(
            world,
            SwitchChanged {
                entity: power,
                checked: true,
            },
        )
    })
    .unwrap();
    ui.settle().unwrap();
    assert_eq!(prop(&mut ui, "/power", "value"), true);

    let level = entity(&mut ui, "/level");
    ui.with_surface(|_, world| {
        send(
            world,
            SliderChange {
                control: level,
                value: 25.0,
            },
        )
    })
    .unwrap();
    ui.settle().unwrap();
    assert_eq!(prop(&mut ui, "/level", "value"), 25.0);
    assert!(overlay(&mut ui).is_none());
}

#[test]
fn the_glass_card_fills_its_column_instead_of_laying_out_zero_wide() {
    let mut ui =
        Harness::mount_shell(Shell::new(), PANEL, Some(Path::new("glass-panel.gr")), None).unwrap();
    let rects = ui.rects().unwrap();
    let width = |suffix: &str| {
        rects
            .iter()
            .find(|r| r.key.ends_with(suffix))
            .unwrap_or_else(|| panic!("{suffix} missing from {rects:?}"))
            .w
    };
    assert!(width("PanelView") > 200.0, "{rects:?}");
    assert!(width("/card") > 200.0, "{rects:?}");
    assert!(width("/level") > 100.0, "{rects:?}");
}

#[test]
fn a_spacer_in_a_card_column_does_not_hide_its_neighbours() {
    let source = PANEL
        .replace(
            r#"level: Slider(label: "Level", value: $level, min: 0.0, max: 100.0) { on change: SetLevel }"#,
            r#"stack: Column { go: Button(label: "Go") { on click: Go } Spacer() }"#,
        )
        .replace(
            "view PanelView",
            "mutation Go on Panel {\n  apply { on: true }\n}\n\nview PanelView",
        );
    let mut ui = Harness::mount_shell(
        Shell::new(),
        &source,
        Some(Path::new("glass-panel.gr")),
        None,
    )
    .unwrap();
    let rects = ui.rects().unwrap();
    let height = |suffix: &str| {
        rects
            .iter()
            .find(|r| r.key.ends_with(suffix))
            .unwrap_or_else(|| panic!("{suffix} missing from {rects:?}"))
            .h
    };
    assert!(height("/go") > 0.0, "{rects:?}");
    assert!(height("/stack") >= height("/go"), "{rects:?}");
}

#[test]
fn a_broken_dev_save_keeps_the_last_good_tree_and_overlays_the_report() {
    let file = Path::new("app.gr");
    let mut ui = Harness::mount_shell(Shell::new(), COUNTER, Some(file), None).unwrap();
    ui.invoke("expose:Inc").unwrap();
    ui.assert_ir_str("/props/content", "1");

    let report = ui.save("state S { n: Int = \n").unwrap();
    assert!(!report.applied, "{report:?}");
    assert!(!report.diagnostics.is_empty());
    ui.assert_ir_str("/props/content", "1");
    let shown = overlay(&mut ui).expect("error overlay");
    assert!(shown.contains("app.gr:2:1"), "{shown}");

    let report = ui.save(COUNTER).unwrap();
    assert!(report.applied, "{report:?}");
    assert!(overlay(&mut ui).is_none(), "a good save clears the overlay");
    ui.assert_ir_str("/props/content", "1");
}

#[test]
fn a_dev_save_that_misses_a_budget_rolls_back_to_the_last_good_tree() {
    let shell = Shell::new().manifest(GuestManifest {
        budgets: Budgets {
            max_nodes: 6,
            eval_time: Duration::from_secs(1),
            ..Budgets::default()
        },
        ..GuestManifest::standalone()
    });
    let mut ui = Harness::mount_shell(shell, COUNTER, Some(Path::new("app.gr")), None).unwrap();
    ui.invoke("expose:Inc").unwrap();
    ui.assert_ir_str("/props/content", "1");

    let report = ui.save(WIDE).unwrap();
    assert!(!report.applied);
    assert!(report.rolled_back, "{report:?}");
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.code == GuestCode::Budget),
        "{report:?}"
    );
    ui.assert_ir_str("/props/content", "1");
    let shown = overlay(&mut ui).expect("error overlay");
    assert!(shown.contains("max_nodes"), "{shown}");
    assert!(shown.contains("rolled back"), "{shown}");

    ui.invoke("expose:Inc").unwrap();
    ui.assert_ir_str("/props/content", "2");
}

#[test]
fn a_rolled_back_save_that_retyped_a_field_restores_its_value() {
    let shell = Shell::new().manifest(GuestManifest {
        budgets: Budgets {
            max_nodes: 6,
            eval_time: Duration::from_secs(1),
            ..Budgets::default()
        },
        ..GuestManifest::standalone()
    });
    let mut ui = Harness::mount_shell(shell, COUNTER, Some(Path::new("app.gr")), None).unwrap();
    ui.invoke("expose:Inc").unwrap();
    ui.invoke("expose:Inc").unwrap();
    ui.assert_ir_str("/props/content", "2");

    let report = ui.save(WIDE_RETYPED).unwrap();
    assert!(report.rolled_back, "{report:?}");
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.message.contains("field values are restored")),
        "{report:?}"
    );
    ui.assert_ir_str("/props/content", "2");

    ui.invoke("expose:Inc").unwrap();
    ui.assert_ir_str("/props/content", "3");
}

#[test]
fn the_default_shell_grants_no_network_and_says_so() {
    let shell = Shell::new();
    assert_eq!(shell.allows(), &GuestManifest::standalone());
    let described = shell.describe();
    assert!(
        described.contains("host I/O: none (no network)"),
        "{described}"
    );
    assert!(described.contains("policy guard: none"), "{described}");

    let mut ui = Harness::mount_shell(Shell::new(), HTTP, None, None).unwrap();
    let err = ui.invoke("expose:Load").unwrap_err().to_string();
    assert!(err.contains("capability_denied"), "{err}");
    assert!(err.contains("http"), "{err}");
    ui.assert_ir_str("/props/content", "ready");
}

#[test]
fn granting_http_needs_an_explicit_policy_guard() {
    let http = GuestManifest {
        capabilities: CapabilityGrant::Only(vec!["http".into()]),
        ..GuestManifest::standalone()
    };
    let err = Harness::mount_shell(Shell::new().manifest(http.clone()), HTTP, None, None)
        .err()
        .expect("unguarded http is refused at mount")
        .to_string();
    assert!(err.contains("shell_unguarded_network"), "{err}");
    assert!(err.contains("policy_guard"), "{err}");

    let guard = PolicyGuard {
        allowed_http_domains: vec!["example.com".into()],
        ..PolicyGuard::default()
    };
    let shell = Shell::with_builder(SurfaceBuilder::new().policy_guard(guard)).manifest(http);
    assert!(shell.describe().contains("policy guard: set"));
    let mut ui = Harness::mount_shell(shell, HTTP, None, None).unwrap();
    ui.assert_ir_str("/props/content", "ready");
}

#[test]
fn a_task_through_the_shell_reaches_its_final_tree() {
    const FEED: &str = include_str!("../../../examples/feed-view.gr");
    let mut ui = Harness::mount_shell(Shell::new(), FEED, None, None).unwrap();
    ui.click_labeled("Load feed").unwrap();
    for _ in 0..50 {
        let ir = ui.ir().unwrap().to_string();
        if ir.contains("Hello Grapheme") {
            return;
        }
        ui.settle().unwrap();
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("feed stuck: {}", ui.ir().unwrap());
}

const GATED: &str = r#"
state S { status: String = "idle" }
task Go on S {
  apply { status: "pending" }
  core.value(value: 1)
  apply { status: "ready" }
}
view V on S {
  Column {
    label: Text("old {$status}")
    go: Button(label: "Go") { on click: Go }
  }
}
glyph App on S { V }
"#;

fn press(app: &mut rndr_core::App, at: [f32; 2], down: bool) {
    let pointer = &mut app.world_mut().resource_mut::<Input>().unwrap().pointer;
    pointer.position = at;
    pointer.press_at = Some(at);
    pointer.button = PointerButton::Left;
    pointer.pressed = down;
    pointer.down = down;
    pointer.released = !down;
}

#[test]
fn a_save_that_waits_out_a_task_keeps_the_new_view() {
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let wait = Arc::clone(&gate);
    let builder = SurfaceBuilder::new().capability_interceptor(move |call| {
        if call.op != "value" {
            return None;
        }
        let (open, cv) = &*wait;
        let mut open = open.lock().unwrap();
        while !*open {
            open = cv.wait(open).unwrap();
        }
        Some(Ok(serde_json::json!(1)))
    });
    let mut app = rndr_core::App::new();
    grapheme_ui::install(&mut app);
    let parent = app.world_mut().spawn((Layout {
        width: Size::Fill,
        height: Size::Fill,
        ..Layout::column()
    },));
    let guest = Shell::with_builder(builder)
        .mount(app.world_mut(), parent, GATED, None, Some("App"))
        .unwrap();
    let root = guest.root();
    guest.drive(&mut app).unwrap();
    app.update();

    let go = with_guest(app.world_mut(), root, |guest, world| {
        guest
            .projected_nodes(world)
            .into_iter()
            .find(|node| node.key.ends_with("/go"))
            .unwrap()
            .entity
    })
    .unwrap();
    let rect = app.world().get::<Rect>(go).copied().unwrap();
    let at = [rect.x + rect.w * 0.5, rect.y + rect.h * 0.5];
    press(&mut app, at, true);
    app.update();
    press(&mut app, at, false);
    app.update();
    app.update();

    let opener = Arc::clone(&gate);
    let open = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        let (open, cv) = &*opener;
        *open.lock().unwrap() = true;
        cv.notify_all();
    });
    let saved = GATED.replace("old {$status}", "new {$status}");
    let report = with_guest(app.world_mut(), root, |guest, world| {
        guest.reload(world, &saved, None)
    })
    .unwrap();
    open.join().unwrap();
    assert!(report.applied, "{report:?}");
    for _ in 0..5 {
        app.update();
    }
    let ir = with_guest(app.world_mut(), root, |guest, _| {
        format!("{:?}", guest.snapshot().unwrap())
    })
    .unwrap();
    assert!(ir.contains("new ready"), "{ir}");
}

struct GoFromIdle;

impl DerivedEdges for GoFromIdle {
    fn allow(&self, op: &str, state: &serde_json::Value) -> Result<(), String> {
        if op == "Go" && !state.to_string().contains("\"idle\"") {
            return Err("Go only runs from idle".into());
        }
        Ok(())
    }
}

#[test]
fn a_click_during_a_task_is_checked_against_the_state_after_it() {
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let calls = Arc::new(Mutex::new(0));
    let wait = Arc::clone(&gate);
    let count = Arc::clone(&calls);
    let builder = SurfaceBuilder::new().capability_interceptor(move |call| {
        if call.op != "value" {
            return None;
        }
        *count.lock().unwrap() += 1;
        let (open, cv) = &*wait;
        let mut open = open.lock().unwrap();
        while !*open {
            open = cv.wait(open).unwrap();
        }
        Some(Ok(serde_json::json!(1)))
    });
    let mut app = rndr_core::App::new();
    grapheme_ui::install(&mut app);
    let parent = app.world_mut().spawn((Layout {
        width: Size::Fill,
        height: Size::Fill,
        ..Layout::column()
    },));
    let mut guest = Shell::with_builder(builder)
        .mount(app.world_mut(), parent, GATED, None, Some("App"))
        .unwrap();
    guest.set_derived_edges(Arc::new(GoFromIdle));
    let root = guest.root();
    guest.drive(&mut app).unwrap();
    app.update();

    let go = with_guest(app.world_mut(), root, |guest, world| {
        guest
            .projected_nodes(world)
            .into_iter()
            .find(|node| node.key.ends_with("/go"))
            .unwrap()
            .entity
    })
    .unwrap();
    let rect = app.world().get::<Rect>(go).copied().unwrap();
    let at = [rect.x + rect.w * 0.5, rect.y + rect.h * 0.5];
    press(&mut app, at, true);
    app.update();
    press(&mut app, at, false);
    app.update();

    // The task now waits on the gate. Click again before it opens.
    let opener = Arc::clone(&gate);
    let open = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        let (open, cv) = &*opener;
        *open.lock().unwrap() = true;
        cv.notify_all();
    });
    press(&mut app, at, true);
    app.update();
    press(&mut app, at, false);
    app.update();
    open.join().unwrap();
    for _ in 0..5 {
        app.update();
    }
    assert_eq!(*calls.lock().unwrap(), 1, "the second Go ran from ready");
}

struct CountWakes(std::sync::atomic::AtomicUsize);

impl rndr_core::Wake for CountWakes {
    fn wake(&self) {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

#[test]
fn a_task_wakes_the_window_and_waiting_for_a_frame_is_not_eval_time() {
    let wakes = Arc::new(CountWakes(Default::default()));
    let mut app = rndr_core::App::new();
    app.set_wake(wakes.clone());
    grapheme_ui::install(&mut app);
    let parent = app.world_mut().spawn((Layout {
        width: Size::Fill,
        height: Size::Fill,
        ..Layout::column()
    },));
    let shell = Shell::new().manifest(GuestManifest {
        budgets: Budgets {
            eval_time: Duration::from_millis(150),
            ..Budgets::default()
        },
        ..GuestManifest::standalone()
    });
    let guest = shell
        .mount(app.world_mut(), parent, GATED, None, Some("App"))
        .unwrap();
    let root = guest.root();
    guest.drive(&mut app).unwrap();
    app.update();

    let go = with_guest(app.world_mut(), root, |guest, world| {
        guest
            .projected_nodes(world)
            .into_iter()
            .find(|node| node.key.ends_with("/go"))
            .unwrap()
            .entity
    })
    .unwrap();
    let rect = app.world().get::<Rect>(go).copied().unwrap();
    let at = [rect.x + rect.w * 0.5, rect.y + rect.h * 0.5];
    let idle = wakes.0.load(std::sync::atomic::Ordering::SeqCst);
    for _ in 0..5 {
        app.update();
    }
    let before = wakes.0.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(before, idle, "idle frames woke the window");
    press(&mut app, at, true);
    app.update();
    press(&mut app, at, false);
    app.update();

    // No input arrives. Each worker event must ask for the frame that drains it.
    let mut seen = before;
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(200));
        let now = wakes.0.load(std::sync::atomic::Ordering::SeqCst);
        if now == seen {
            break;
        }
        seen = now;
        app.update();
    }
    assert!(seen > before, "the worker never woke the window");
    for _ in 0..3 {
        app.update();
    }
    let ir = with_guest(app.world_mut(), root, |guest, _| {
        format!("{:?}", guest.snapshot().unwrap())
    })
    .unwrap();
    assert!(ir.contains("old ready"), "{ir}");
    let missed: Vec<String> = app
        .world()
        .query::<rndr_core::Semantics>()
        .into_iter()
        .filter_map(|(_, semantics)| semantics.name.clone())
        .filter(|name| name.contains("eval_time"))
        .collect();
    assert!(missed.is_empty(), "{missed:?}");
}
