//! The standalone shell: guest-path mount, default manifest, dev reload.

use std::path::Path;
use std::time::Duration;

use grapheme_ui::guest::{Budgets, CapabilityGrant, GuestCode, GuestManifest};
use grapheme_ui::shell::Shell;
use grapheme_ui::testing::Harness;
use grapheme_ui::{ERROR_OVERLAY_KEY, PolicyGuard, SurfaceBuilder};
use rndr_core::send;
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
        ..GuestManifest::default()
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
fn the_default_shell_grants_no_network_and_says_so() {
    let shell = Shell::new();
    assert_eq!(shell.allows(), &GuestManifest::default());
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
        ..GuestManifest::default()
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
