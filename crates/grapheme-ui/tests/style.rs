//! Layout, theme roles, interaction states, Spacer and Stack.

#[path = "support/mod.rs"]
mod support;

use grapheme_ui::testing::Harness;

fn near(actual: [f32; 4], expected: [f32; 4]) {
    for (got, want) in actual.iter().zip(expected) {
        assert!(
            (got - want).abs() < 0.02,
            "channel {got} != {want} in {actual:?} vs {expected:?}"
        );
    }
}

const STATES: &str = r#"
state S { n: Int = 0 }
mutation Go on S { apply { n: $n + 1 } }
view V on S {
  Column {
    style { width: fill, height: fill, padding: 16, gap: 8, fill: bg }
    go: Button(label: "Go") {
      on click: Go
      style {
        fill: accent
        hover { fill: hover }
        pressed { fill: pressed }
        focused { fill: selection }
      }
    }
    stop: Button(label: "Stop", enabled: false) {
      on click: Go
      style { fill: accent, disabled { fill: disabled } }
    }
  }
}
glyph App on S { V }
"#;

#[test]
fn spacer_and_stack_lay_out() {
    let mut ui = support::settings();
    let label = ui
        .rects()
        .unwrap()
        .into_iter()
        .find(|r| r.key.ends_with("/label"))
        .unwrap();
    let gap = ui
        .rects()
        .unwrap()
        .into_iter()
        .find(|r| r.key.ends_with("/gap"))
        .unwrap();
    let save = ui
        .rects()
        .unwrap()
        .into_iter()
        .find(|r| r.key.ends_with("/save"))
        .unwrap();
    assert!(
        gap.x >= label.x + label.w - 1.0,
        "spacer {gap:?} label {label:?}"
    );
    assert!(
        save.x >= gap.x + gap.w - 1.0,
        "save {save:?} spacer {gap:?}"
    );
    assert!(
        save.x > label.x + label.w + 24.0,
        "spacer did not push Save"
    );

    let plate = ui
        .rects()
        .unwrap()
        .into_iter()
        .find(|r| r.key.ends_with("/plate"))
        .unwrap();
    let caption = ui
        .rects()
        .unwrap()
        .into_iter()
        .find(|r| r.key.ends_with("/caption"))
        .unwrap();
    assert!(plate.w > 100.0 && plate.h > 20.0, "{plate:?}");
    assert!(
        (plate.x - caption.x).abs() < 2.0,
        "stack x {plate:?} {caption:?}"
    );
    assert!(
        (plate.y - caption.y).abs() < 2.0,
        "stack y {plate:?} {caption:?}"
    );
    assert!(
        (plate.w - caption.w).abs() < 2.0,
        "stack w {plate:?} {caption:?}"
    );
    assert!(
        (plate.h - caption.h).abs() < 2.0,
        "stack h {plate:?} {caption:?}"
    );
}

#[test]
fn theme_follows_the_os_and_can_be_forced() {
    let mut ui = support::settings();
    let light_bg = Harness::theme_rgba("bg", false).unwrap();
    let dark_bg = Harness::theme_rgba("bg", true).unwrap();
    let light_ink = Harness::theme_rgba("text_secondary", false).unwrap();
    let dark_ink = Harness::theme_rgba("text_secondary", true).unwrap();
    assert_ne!(light_bg, dark_bg);

    near(ui.fill_rgba("SettingsView").unwrap(), light_bg);
    near(ui.ink_rgba("/hint").unwrap(), light_ink);

    ui.os_dark(Some(true)).unwrap();
    near(ui.fill_rgba("SettingsView").unwrap(), dark_bg);
    near(ui.ink_rgba("/hint").unwrap(), dark_ink);

    ui.force_theme(false).unwrap();
    near(ui.fill_rgba("SettingsView").unwrap(), light_bg);
    near(ui.ink_rgba("/hint").unwrap(), light_ink);
}

#[test]
fn button_interaction_states_recolor_the_face() {
    let mut ui = Harness::mount(STATES, Some("App")).unwrap();
    ui.force_theme(false).unwrap();
    let accent = Harness::theme_rgba("accent", false).unwrap();
    let hover = Harness::theme_rgba("hover", false).unwrap();
    let pressed = Harness::theme_rgba("pressed", false).unwrap();
    let selection = Harness::theme_rgba("selection", false).unwrap();
    let disabled = Harness::theme_rgba("disabled", false).unwrap();

    near(ui.fill_rgba("/go").unwrap(), accent);
    ui.hover("/go").unwrap();
    near(ui.fill_rgba("/go").unwrap(), hover);
    ui.hold("/go").unwrap();
    near(ui.fill_rgba("/go").unwrap(), pressed);

    let mut ui = Harness::mount(STATES, Some("App")).unwrap();
    ui.force_theme(false).unwrap();
    ui.focus_node("/go").unwrap();
    near(ui.fill_rgba("/go").unwrap(), selection);
    near(ui.fill_rgba("/stop").unwrap(), disabled);
}

#[test]
fn a_role_in_a_size_slot_fails_to_mount() {
    let source = r#"
state S { n: Int = 0 }
view V on S { Text("a") { style { width: bg } } }
glyph App on S { V }
"#;
    let err = match Harness::mount(source, Some("App")) {
        Ok(_) => panic!("width: bg should not mount"),
        Err(err) => err.to_string(),
    };
    assert!(err.contains("theme role 'bg'"), "{err}");
}

#[test]
fn author_theme_follows_appearance_and_below_tracks_the_viewport() {
    let source = r##"
theme Ink {
  paper: "#ffffff"
  dark { paper: "#000000" }
}
state S { n: Int = 0 }
mutation Go on S { apply { n: $n + 1 } }
view V on S {
  shell: Column {
    page: Column {
      style { width: fill, fill: Ink.paper, position: sticky, top: 4 }
      row: Row {
        style { below(400) { direction: column } }
        a: Text(content: "A", role: "label")
        b: Text(content: "B", role: "label")
      }
    }
  }
}
glyph App on S theme Ink { V }
"##;
    let mut ui = Harness::mount(source, Some("App")).unwrap();
    ui.force_theme(false).unwrap();
    let light = ui.fill_rgba("/page").unwrap();
    assert!(light[0] > 0.9 && light[1] > 0.9, "light paper {light:?}");
    ui.force_theme(true).unwrap();
    let dark = ui.fill_rgba("/page").unwrap();
    assert!(dark[0] < 0.05 && dark[1] < 0.05, "dark paper {dark:?}");

    let sticky = ui
        .with_surface(|_, world| world.entities_with::<rndr_core::Sticky>().len())
        .unwrap();
    assert!(sticky >= 1, "position: sticky installs rndr Sticky");

    let side_by_side = |ui: &mut Harness| {
        let rects = ui.rects().unwrap();
        let a = rects.iter().find(|rect| rect.key.ends_with("/a")).unwrap();
        let b = rects.iter().find(|rect| rect.key.ends_with("/b")).unwrap();
        (b.x > a.x + 1.0, b.y > a.y + 1.0)
    };
    let (row, _) = side_by_side(&mut ui);
    assert!(row, "default viewport keeps the row");
    ui.with_surface(|_, world| {
        world.insert_resource(rndr_core::Viewport::new(320.0, 800.0));
    })
    .unwrap();
    ui.settle().unwrap();
    let (_, stacked) = side_by_side(&mut ui);
    assert!(stacked, "below(400) stacks the row under 320px");
}

#[test]
fn responsive_visible_toggles_hidden_on_native() {
    let program = r#"
        state S { n: Int = 0 }
        mutation Keep on S { apply { n: $n } }
        view V on S {
            bar: Row {
                menu: Button(label: "Menu") {
                    on click: Keep
                    style {
                        visible: false
                        below(720) { visible: true }
                    }
                }
                nav: Row {
                    style {
                        below(720) { visible: false }
                    }
                    Text(content: "Docs")
                }
            }
        }
        glyph App on S { V }
    "#;
    let mut ui =
        Harness::mount_in(program, Some("App"), rndr_core::Viewport::new(900.0, 800.0)).unwrap();
    ui.settle().unwrap();
    let hidden_state = |ui: &mut Harness| {
        ui.with_surface(|surface, world| {
            let nodes = surface.projected_nodes(world);
            let menu = nodes
                .iter()
                .find(|node| node.key.ends_with("/menu"))
                .unwrap()
                .entity;
            let nav = nodes
                .iter()
                .find(|node| node.key.ends_with("/nav"))
                .unwrap()
                .entity;
            (
                world.has::<rndr_core::Hidden>(menu),
                world.has::<rndr_core::Hidden>(nav),
            )
        })
        .unwrap()
    };
    assert_eq!(
        hidden_state(&mut ui),
        (true, false),
        "900px hides menu and shows nav"
    );
    ui.with_surface(|_, world| {
        world.insert_resource(rndr_core::Viewport::new(600.0, 800.0));
    })
    .unwrap();
    ui.settle().unwrap();
    assert_eq!(
        hidden_state(&mut ui),
        (false, true),
        "below(720) shows menu and hides nav"
    );
}
