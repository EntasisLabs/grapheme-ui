//! rndr_view adapters compile, project, and feed change events back into the store.

use grapheme_ui::{GraphemeSurface, install, load_str};
use rndr_core::light::Elevation;
use rndr_core::{App, Entity, Layout, Material, Size, send};
use rndr_ui::inputs::SliderChange;
use rndr_ui::selection::{SelectionChange, SelectionValue};
use rndr_ui::{SwitchChanged, SwitchHandle};
use serde_json::json;

const PANEL: &str = include_str!("../../../examples/glass-panel.gr");

fn mount(source: &str) -> (App, GraphemeSurface) {
    let mut app = App::new();
    install(&mut app);
    let parent = app.world_mut().spawn((Layout {
        width: Size::Px(360.0),
        height: Size::Px(280.0),
        ..Layout::column()
    },));
    let surface = GraphemeSurface::mount(app.world_mut(), parent, source, None).unwrap();
    (app, surface)
}

fn entity_ending(surface: &GraphemeSurface, world: &rndr_core::World, suffix: &str) -> Entity {
    let projected = surface.projected_nodes(world);
    projected
        .iter()
        .find(|node| node.key.ends_with(suffix))
        .unwrap_or_else(|| panic!("missing projected node {suffix} in {projected:?}"))
        .entity
}

fn prop_bool(surface: &GraphemeSurface, suffix: &str) -> bool {
    let tree = &surface.snapshot().unwrap().tree;
    tree.nodes()
        .iter()
        .find(|node| node.key(tree).ends_with(suffix))
        .unwrap_or_else(|| panic!("missing node {suffix}"))
        .prop_bool(tree, "value")
        .unwrap_or_else(|| panic!("{suffix} has no bool value"))
}

fn prop_f64(surface: &GraphemeSurface, suffix: &str) -> f64 {
    let tree = &surface.snapshot().unwrap().tree;
    tree.nodes()
        .iter()
        .find(|node| node.key(tree).ends_with(suffix))
        .unwrap()
        .prop_f64(tree, "value")
        .unwrap()
}

#[test]
fn glass_card_switch_and_slider_update_the_store_and_reproject() {
    let (mut app, mut surface) = mount(PANEL);
    app.update();

    let card = entity_ending(&surface, app.world(), "/card");
    assert!(
        app.world().get::<Material>(card).is_some(),
        "glass card should carry a material"
    );
    assert_eq!(
        app.world().get::<Elevation>(card).map(|height| height.0),
        Some(12.0)
    );
    assert!(!prop_bool(&surface, "/power"));
    assert_eq!(prop_f64(&surface, "/level"), 40.0);

    let power = entity_ending(&surface, app.world(), "/power");
    assert!(!SwitchHandle { root: power }.checked(app.world()).unwrap());
    send(
        app.world_mut(),
        SwitchChanged {
            entity: power,
            checked: true,
        },
    );
    // `send` lands in the writer buffer. The next frame flip publishes it.
    app.update();
    let commits = surface.drain_actions(app.world_mut()).unwrap();
    assert_eq!(commits.len(), 1, "{commits:?}");
    assert_eq!(
        commits[0].committed.as_ref().unwrap().diff["on"],
        json!([false, true])
    );
    assert!(
        prop_bool(&surface, "/power"),
        "the tree re-projected the switch value"
    );
    let power = entity_ending(&surface, app.world(), "/power");
    assert!(
        SwitchHandle { root: power }.checked(app.world()).unwrap(),
        "the switch shows the value the store accepted"
    );

    let level = entity_ending(&surface, app.world(), "/level");
    send(
        app.world_mut(),
        SliderChange {
            control: level,
            value: 25.0,
        },
    );
    app.update();
    let commits = surface.drain_actions(app.world_mut()).unwrap();
    assert_eq!(
        commits[0].committed.as_ref().unwrap().diff["level"],
        json!([40.0, 25.0])
    );
    assert_eq!(prop_f64(&surface, "/level"), 25.0);
    let level = entity_ending(&surface, app.world(), "/level");
    assert_eq!(rndr_view::slider_value(app.world(), level), Some(25.0));
}

#[test]
fn checkbox_change_uses_the_same_event_route() {
    let source = r#"
state S { on: Bool = false }
mutation Set($value: Bool) on S { apply { on: $value } }
view V on S {
  Column {
    box: Checkbox(label: "Agree", value: $on) { on change: Set }
  }
}
glyph App on S { V }
"#;
    let (mut app, mut surface) = mount(source);
    let box_entity = entity_ending(&surface, app.world(), "/box");
    send(
        app.world_mut(),
        SelectionChange {
            control: box_entity,
            value: SelectionValue::Checked(true),
        },
    );
    app.update();
    let commits = surface.drain_actions(app.world_mut()).unwrap();
    assert_eq!(
        commits[0].committed.as_ref().unwrap().diff["on"],
        json!([false, true])
    );
    assert!(prop_bool(&surface, "/box"));
}

#[test]
fn a_v1_catalog_document_points_at_v2() {
    let mut app = App::new();
    install(&mut app);
    let parent = app.world_mut().spawn((Layout::column(),));
    let mounted = GraphemeSurface::builder()
        .element_catalog(r#"{"$catalog":"grapheme-ui/v1","elements":[]}"#)
        .mount(app.world_mut(), parent, "state S { n: Int = 0 }\n", None);
    let err = match mounted {
        Ok(_) => panic!("grapheme-ui/v1 should not mount"),
        Err(err) => err,
    };
    let message = err.to_string();
    assert!(message.contains("grapheme-ui/v1"), "{message}");
    assert!(message.contains("grapheme-ui/v2"), "{message}");
    assert!(
        message.contains("no longer accepts child elements"),
        "{message}"
    );
}

#[test]
fn removed_button_child_and_unknown_prop_are_compile_diagnostics() {
    let child = r#"
state S { n: Int = 0 }
mutation Nop on S { apply { n: $n } }
view V on S {
  go: Button(label: "Go") { Text("inside") }
}
glyph App on S { V }
"#;
    let err = load_str(child, None, None).unwrap_err();
    let message = &err.diagnostics[0].message;
    assert!(message.contains("cannot have children"), "{message}");
    assert!(
        message.contains("no longer accepts child elements"),
        "{message}"
    );
    assert!(message.contains("label"), "{message}");
    assert!(err.diagnostics[0].line.is_some(), "{err:?}");

    let renamed = r#"
state S { n: Int = 0 }
mutation Nop on S { apply { n: $n } }
view V on S { Button(text: "Go") }
glyph App on S { V }
"#;
    let err = load_str(renamed, None, None).unwrap_err();
    let message = &err.diagnostics[0].message;
    assert!(message.contains("has no prop 'text'"), "{message}");
    assert!(message.contains("No prop was renamed"), "{message}");
    assert!(message.contains("grapheme-ui/v2"), "{message}");
    assert!(message.contains("`label`"), "{message}");
    assert!(message.contains("`variant`"), "{message}");
}

fn catalog_program(body: &str) -> String {
    format!(
        "state S {{ n: Int = 0 }}\nmutation Nop on S {{ apply {{ n: $n }} }}\nview V on S {{\n{body}\n}}\nglyph App on S {{ V }}\n"
    )
}

#[test]
fn link_compiles_with_and_without_children() {
    load_str(
        &catalog_program(r#"  short: Link(label: "Docs", href: "https://grapheme-lang.org/docs")"#),
        None,
        None,
    )
    .expect("short form Link");
    load_str(
        &catalog_program(
            r#"  brand: Link(href: "https://grapheme-lang.org/", label: "grapheme home") {
    Text(content: "grapheme", role: "label")
  }"#,
        ),
        None,
        None,
    )
    .expect("Link with children");
}

#[test]
fn grid_rejects_a_columns_value_that_is_not_a_float_list() {
    let err = load_str(
        &catalog_program(
            r#"  cols: Grid(columns: "wide") {
    Text(content: "A")
  }"#,
        ),
        None,
        None,
    )
    .unwrap_err();
    let message = &err.diagnostics[0].message;
    assert!(message.contains("columns"), "{message}");
    assert!(message.contains("[Float]"), "{message}");
    assert!(err.diagnostics[0].line.is_some(), "{err:?}");
}

#[test]
fn serve_catalog_matches_standard_merged_catalog() {
    let expected: serde_json::Value =
        serde_json::from_str(&grapheme_ui::standard_catalog_json()).expect("parse standard");
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../capabilities/serve/catalog/v2.json");
    if std::env::var("UPDATE_CATALOG").as_deref() == Ok("1") {
        let pretty = serde_json::to_string_pretty(&expected).expect("format") + "\n";
        std::fs::write(&path, pretty).expect("write catalog");
    }
    let bundled: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(&path).expect("read capabilities/serve/catalog/v2.json"),
    )
    .expect("parse bundled");
    assert_eq!(
        bundled, expected,
        "capabilities/serve/catalog/v2.json drifted from grapheme_ui::standard_catalog_json() (rerun with UPDATE_CATALOG=1)"
    );
}

#[test]
fn desktop_catalog_matches_standard_merged_catalog() {
    let expected: serde_json::Value =
        serde_json::from_str(&grapheme_ui::standard_catalog_json()).expect("parse standard");
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../capabilities/desktop/catalog/v2.json");
    if std::env::var("UPDATE_CATALOG").as_deref() == Ok("1") {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).expect("create capabilities/desktop/catalog");
        }
        let pretty = serde_json::to_string_pretty(&expected).expect("format") + "\n";
        std::fs::write(&path, pretty).expect("write catalog");
    }
    let bundled: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(&path).expect("read capabilities/desktop/catalog/v2.json"),
    )
    .expect("parse bundled");
    assert_eq!(
        bundled, expected,
        "capabilities/desktop/catalog/v2.json drifted from grapheme_ui::standard_catalog_json() (rerun with UPDATE_CATALOG=1)"
    );
}
