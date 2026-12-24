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

#[test]
fn fluid_viewport_units_resolve_and_update_on_resize() {
    let program = r#"
        state S { n: Int = 0 }
        mutation Keep on S { apply { n: $n } }
        view V on S {
            page: Column {
                style {
                    width: 50vw
                    min: { height: 100vh - 3.5rem - 5rem }
                    padding: { x: clamp(1rem, 4vw, 3rem) }
                }
                title: Text(content: "Fluid", role: "title") {
                    style {
                        size: clamp(1.75rem, 3vw, 2.5rem)
                    }
                }
            }
        }
        glyph App on S { V }
    "#;
    let mut ui = Harness::mount_in(
        program,
        Some("App"),
        rndr_core::Viewport::new(1280.0, 800.0),
    )
    .unwrap();
    ui.settle().unwrap();

    let inspect = |ui: &mut Harness| {
        ui.with_surface(|surface, world| {
            let nodes = surface.projected_nodes(world);
            let page = nodes
                .iter()
                .find(|node| node.key == "V")
                .expect("page root")
                .entity;
            let title = nodes
                .iter()
                .find(|node| node.key.ends_with("/title"))
                .expect("title")
                .entity;
            let layout = *world.get::<rndr_core::Layout>(page).unwrap();
            let padding = world.get::<rndr_core::Padding>(page).copied();
            let text = world.get::<rndr_core::TextStyle>(title).cloned().unwrap();
            (layout, padding, text.size)
        })
        .unwrap()
    };

    let (layout, padding, font_size) = inspect(&mut ui);
    assert_eq!(layout.width, rndr_core::Size::Px(640.0));
    assert!((layout.min_height - 664.0).abs() < 0.01, "{layout:?}");
    let padding = padding.expect("non-uniform fluid padding");
    assert!((padding.left - 48.0).abs() < 0.01, "{padding:?}");
    assert!((padding.right - 48.0).abs() < 0.01, "{padding:?}");
    assert!((font_size - 38.4).abs() < 0.01, "font_size={font_size}");

    ui.with_surface(|_, world| {
        world.insert_resource(rndr_core::Viewport::new(1000.0, 1000.0));
    })
    .unwrap();
    ui.settle().unwrap();

    let (layout, padding, font_size) = inspect(&mut ui);
    assert_eq!(layout.width, rndr_core::Size::Px(500.0));
    assert!((layout.min_height - 864.0).abs() < 0.01, "{layout:?}");
    let padding = padding.expect("non-uniform fluid padding");
    assert!((padding.left - 40.0).abs() < 0.01, "{padding:?}");
    assert!((font_size - 30.0).abs() < 0.01, "font_size={font_size}");

    ui.with_surface(|_, world| {
        world.insert_resource(rndr_core::Viewport::new(400.0, 500.0));
    })
    .unwrap();
    ui.settle().unwrap();

    let (layout, padding, font_size) = inspect(&mut ui);
    assert_eq!(layout.width, rndr_core::Size::Px(200.0));
    assert!((layout.min_height - 364.0).abs() < 0.01, "{layout:?}");
    let padding = padding.expect("non-uniform fluid padding");
    assert!((padding.left - 16.0).abs() < 0.01, "{padding:?}");
    assert!((font_size - 28.0).abs() < 0.01, "font_size={font_size}");
}

#[test]
fn integer_line_height_uses_resolved_fluid_font_size() {
    let program = r#"
        state S { n: Int = 0 }
        mutation Keep on S { apply { n: $n } }
        view V on S {
            Column {
                rem_int: Text(content: "Rem int", role: "label") {
                    style { size: 2rem, line_height: 40 }
                }
                rem_ratio: Text(content: "Rem ratio", role: "label") {
                    style { size: 2rem, line_height: 1.5 }
                }
                vw_int: Text(content: "Vw int", role: "label") {
                    style { size: 4vw, line_height: 40 }
                }
            }
        }
        glyph App on S { V }
    "#;
    let mut ui = Harness::mount_in(
        program,
        Some("App"),
        rndr_core::Viewport::new(1000.0, 600.0),
    )
    .unwrap();
    ui.settle().unwrap();

    let text_style = |ui: &mut Harness, suffix: &str| {
        ui.with_surface(|surface, world| {
            let entity = surface
                .projected_nodes(world)
                .into_iter()
                .find(|node| node.key.ends_with(suffix))
                .expect(suffix)
                .entity;
            world.get::<rndr_core::TextStyle>(entity).cloned().unwrap()
        })
        .unwrap()
    };

    let rem_int = text_style(&mut ui, "/rem_int");
    assert!((rem_int.size - 32.0).abs() < 0.01, "{rem_int:?}");
    assert!(
        (rem_int.line_height.unwrap() - 1.25).abs() < 0.01,
        "expected 40 / 32 = 1.25, got {:?}",
        rem_int.line_height
    );

    let rem_ratio = text_style(&mut ui, "/rem_ratio");
    assert!((rem_ratio.size - 32.0).abs() < 0.01, "{rem_ratio:?}");
    assert!(
        (rem_ratio.line_height.unwrap() - 1.5).abs() < 0.01,
        "float ratio stays unchanged: {:?}",
        rem_ratio.line_height
    );

    let vw_int = text_style(&mut ui, "/vw_int");
    assert!((vw_int.size - 40.0).abs() < 0.01, "{vw_int:?}");
    assert!(
        (vw_int.line_height.unwrap() - 1.0).abs() < 0.01,
        "expected 40 / 40 = 1.0, got {:?}",
        vw_int.line_height
    );

    ui.with_surface(|_, world| {
        world.insert_resource(rndr_core::Viewport::new(500.0, 600.0));
    })
    .unwrap();
    ui.settle().unwrap();

    let vw_int = text_style(&mut ui, "/vw_int");
    assert!((vw_int.size - 20.0).abs() < 0.01, "{vw_int:?}");
    assert!(
        (vw_int.line_height.unwrap() - 2.0).abs() < 0.01,
        "expected 40 / 20 = 2.0 after resize, got {:?}",
        vw_int.line_height
    );
}

#[test]
fn non_auto_margins_apply_to_unfilled_elements() {
    let program = r##"
        state S { n: Int = 0 }
        mutation Keep on S { apply { n: $n } }
        view V on S {
            Column {
                plain: Text(content: "Plain")
                spaced: Text(content: "Spaced") {
                    style { margin: { top: 18, bottom: 6 } }
                }
                after: Text(content: "After")
                filled: Column {
                    style { fill: "#112233", padding: 8, margin: { top: 20 } }
                    Text(content: "Inside")
                }
            }
        }
        glyph App on S { V }
    "##;
    let mut ui = Harness::mount(program, Some("App")).unwrap();
    ui.settle().unwrap();

    ui.with_surface(|surface, world| {
        let find = |suffix: &str| {
            surface
                .projected_nodes(world)
                .into_iter()
                .find(|node| node.key.ends_with(suffix))
                .expect(suffix)
                .entity
        };
        let plain = find("/plain");
        let spaced = find("/spaced");
        let after = find("/after");
        let pad = world
            .get::<rndr_core::Padding>(spaced)
            .copied()
            .expect("margin padding");
        assert!((pad.top - 18.0).abs() < 0.01, "{pad:?}");
        assert!((pad.bottom - 6.0).abs() < 0.01, "{pad:?}");

        let plain_rect = world.get::<rndr_core::Rect>(plain).copied().unwrap();
        let spaced_rect = world.get::<rndr_core::Rect>(spaced).copied().unwrap();
        let after_rect = world.get::<rndr_core::Rect>(after).copied().unwrap();
        assert!(
            spaced_rect.h >= plain_rect.h + 23.0,
            "vertical margin grows Text height: plain={plain_rect:?} spaced={spaced_rect:?}"
        );
        assert!(
            after_rect.y >= spaced_rect.y + plain_rect.h + 23.0,
            "vertical margin shifts sibling down: spaced={spaced_rect:?} after={after_rect:?}"
        );

        let filled = find("/filled");
        let layout = world.get::<rndr_core::Layout>(filled).copied().unwrap();
        assert!(
            (layout.padding - 8.0).abs() < 0.01,
            "filled box keeps authored padding only: {layout:?}"
        );
    })
    .unwrap();
}

#[test]
fn authored_button_chrome_overrides_default_face_padding_border_radius_and_font() {
    let program = r##"
        state S { n: Int = 0 }
        mutation Inc on S { apply { n: $n + 1 } }
        view V on S {
            Column {
                btn: Button(label: "run") {
                    on click: Inc
                    style {
                        padding: 0
                        radius: 2
                        border: { width: 0, color: "#000000" }
                        fill: "#1e1d1a"
                        color: "#ece8df"
                        font: "IBM Plex Mono"
                        transform: uppercase
                    }
                }
            }
        }
        glyph App on S { expose Inc V }
    "##;
    let mut ui = Harness::mount(program, Some("App")).unwrap();
    ui.settle().unwrap();

    ui.with_surface(|surface, world| {
        let root = surface
            .projected_nodes(world)
            .into_iter()
            .find(|node| node.key.ends_with("/btn"))
            .expect("btn")
            .entity;
        let mut stack = vec![root];
        let mut label = None;
        while let Some(cur) = stack.pop() {
            if world.get::<rndr_core::Label>(cur).is_some() {
                label = Some(cur);
                break;
            }
            stack.extend(rndr_core::children_of(world, cur));
        }
        let label = label.expect("button label");
        let face = world
            .get::<rndr_core::Parent>(label)
            .expect("button face")
            .entity;

        let face_layout = world.get::<rndr_core::Layout>(face).copied().unwrap();
        assert!((face_layout.padding - 0.0).abs() < 0.01, "{face_layout:?}");
        assert!(
            !world.has::<rndr_core::Border>(face),
            "zero-width border strips default face border"
        );
        assert_eq!(world.get::<rndr_core::Radius>(face).map(|r| r.0), Some(2.0));

        let ts = world.get::<rndr_core::TextStyle>(label).cloned().unwrap();
        assert_eq!(ts.family, "IBM Plex Mono");
        let lbl = world.get::<rndr_core::Label>(label).unwrap();
        assert_eq!(lbl.text, "RUN");
    })
    .unwrap();
}

#[test]
fn link_hover_updates_fill_and_span_ink() {
    let program = r##"
        state S { n: Int = 0 }
        mutation Keep on S { apply { n: $n } }
        view V on S {
            Column {
                cta: Link(label: "Docs", href: "https://grapheme-lang.org") {
                    style {
                        decoration: none
                        fill: "#1f3528"
                        color: "#f5f2ea"
                        hover { fill: "#172a1f", color: "#a8d5b3" }
                    }
                }
            }
        }
        glyph App on S { V }
    "##;
    let mut ui = Harness::mount(program, Some("App")).unwrap();
    ui.settle().unwrap();

    let (rect, before_fill, before_span_color) = ui
        .with_surface(|surface, world| {
            let e = surface
                .projected_nodes(world)
                .into_iter()
                .find(|node| node.key.ends_with("/cta"))
                .expect("cta")
                .entity;
            (
                world.get::<rndr_core::Rect>(e).copied().expect("cta rect"),
                world.get::<rndr_core::Color>(e).copied().unwrap(),
                world.get::<rndr_core::Spans>(e).unwrap().runs[0].color,
            )
        })
        .unwrap();

    ui.with_surface(|_, world| {
        world
            .resource_mut::<rndr_core::Input>()
            .unwrap()
            .pointer
            .position = [rect.x + rect.w * 0.5, rect.y + rect.h * 0.5];
    })
    .unwrap();
    ui.settle().unwrap();

    let (after_fill, after_span_color) = ui
        .with_surface(|surface, world| {
            let e = surface
                .projected_nodes(world)
                .into_iter()
                .find(|node| node.key.ends_with("/cta"))
                .expect("cta")
                .entity;
            (
                world.get::<rndr_core::Color>(e).copied().unwrap(),
                world.get::<rndr_core::Spans>(e).unwrap().runs[0].color,
            )
        })
        .unwrap();

    assert_ne!(
        before_span_color, after_span_color,
        "hover updated Link span ink"
    );
    assert_ne!(before_fill, after_fill, "hover updated Link fill");
}

#[test]
fn link_pressed_state_activates_on_pointer_press() {
    let program = r##"
        state S { n: Int = 0 }
        mutation Keep on S { apply { n: $n } }
        view V on S {
            Column {
                cta: Link(label: "Docs", href: "https://grapheme-lang.org") {
                    style {
                        decoration: none
                        fill: "#1f3528"
                        color: "#f5f2ea"
                        hover { fill: "#172a1f", color: "#a8d5b3" }
                        pressed { fill: "#0e1a13", color: "#ffffff" }
                    }
                }
            }
        }
        glyph App on S { V }
    "##;
    let mut ui = Harness::mount(program, Some("App")).unwrap();
    ui.settle().unwrap();

    let rect = ui
        .with_surface(|surface, world| {
            let e = surface
                .projected_nodes(world)
                .into_iter()
                .find(|node| node.key.ends_with("/cta"))
                .expect("cta")
                .entity;
            world.get::<rndr_core::Rect>(e).copied().expect("cta rect")
        })
        .unwrap();

    ui.with_surface(|_, world| {
        let input = world.resource_mut::<rndr_core::Input>().unwrap();
        input.pointer.position = [rect.x + rect.w * 0.5, rect.y + rect.h * 0.5];
        input.pointer.pressed = true;
        input.pointer.button = rndr_core::PointerButton::Left;
    })
    .unwrap();
    ui.settle().unwrap();

    let pressed_fill = ui
        .with_surface(|surface, world| {
            let e = surface
                .projected_nodes(world)
                .into_iter()
                .find(|node| node.key.ends_with("/cta"))
                .expect("cta")
                .entity;
            world.get::<rndr_core::Color>(e).copied().unwrap()
        })
        .unwrap();

    assert!(
        (pressed_fill.r - (0x0e as f32 / 255.0)).abs() < 0.01,
        "expected pressed fill #0e1a13, got {pressed_fill:?}"
    );
}

#[test]
fn link_hover_without_base_colors_clears_on_pointer_leave() {
    let program = r##"
        state S { n: Int = 0 }
        mutation Keep on S { apply { n: $n } }
        view V on S {
            Column {
                cta: Link(label: "Docs", href: "https://grapheme-lang.org") {
                    style {
                        hover { fill: "#172a1f", color: "#a8d5b3" }
                    }
                }
            }
        }
        glyph App on S { V }
    "##;
    let mut ui = Harness::mount(program, Some("App")).unwrap();
    ui.settle().unwrap();

    let (rect, initial_ink) = ui
        .with_surface(|surface, world| {
            let e = surface
                .projected_nodes(world)
                .into_iter()
                .find(|node| node.key.ends_with("/cta"))
                .expect("cta")
                .entity;
            assert!(!world.has::<rndr_core::Color>(e));
            (
                world.get::<rndr_core::Rect>(e).copied().expect("cta rect"),
                world.get::<rndr_core::Spans>(e).unwrap().runs[0].color,
            )
        })
        .unwrap();

    ui.with_surface(|_, world| {
        world
            .resource_mut::<rndr_core::Input>()
            .unwrap()
            .pointer
            .position = [rect.x + rect.w * 0.5, rect.y + rect.h * 0.5];
    })
    .unwrap();
    ui.settle().unwrap();

    ui.with_surface(|surface, world| {
        let e = surface
            .projected_nodes(world)
            .into_iter()
            .find(|node| node.key.ends_with("/cta"))
            .expect("cta")
            .entity;
        assert!(world.has::<rndr_core::Color>(e), "hover inserted fill");
        assert_ne!(
            world.get::<rndr_core::Spans>(e).unwrap().runs[0].color,
            initial_ink
        );
    })
    .unwrap();

    ui.with_surface(|_, world| {
        world
            .resource_mut::<rndr_core::Input>()
            .unwrap()
            .pointer
            .position = [rect.x + rect.w + 50.0, rect.y + rect.h + 50.0];
    })
    .unwrap();
    ui.settle().unwrap();

    ui.with_surface(|surface, world| {
        let e = surface
            .projected_nodes(world)
            .into_iter()
            .find(|node| node.key.ends_with("/cta"))
            .expect("cta")
            .entity;
        assert!(
            !world.has::<rndr_core::Color>(e),
            "hover fill cleared after pointer leaves"
        );
        assert_eq!(
            world.get::<rndr_core::Spans>(e).unwrap().runs[0].color,
            initial_ink,
            "hover ink restored to default link color"
        );
    })
    .unwrap();
}

#[test]
fn stateful_link_updates_typography_across_breakpoints() {
    let program = r##"
        state S { n: Int = 0 }
        mutation Keep on S { apply { n: $n } }
        view V on S {
            Column {
                cta: Link(label: "Docs", href: "https://grapheme-lang.org") {
                    style {
                        font: "IBM Plex Sans"
                        hover { fill: "#172a1f" }
                        below(500) {
                            font: "IBM Plex Mono"
                            letter_spacing: 0.1
                        }
                    }
                }
            }
        }
        glyph App on S { V }
    "##;
    let mut ui =
        Harness::mount_in(program, Some("App"), rndr_core::Viewport::new(800.0, 600.0)).unwrap();
    ui.settle().unwrap();

    let read_style = |ui: &mut Harness| {
        ui.with_surface(|surface, world| {
            let e = surface
                .projected_nodes(world)
                .into_iter()
                .find(|node| node.key.ends_with("/cta"))
                .expect("cta")
                .entity;
            world.get::<rndr_core::TextStyle>(e).cloned().unwrap()
        })
        .unwrap()
    };

    let wide = read_style(&mut ui);
    assert_eq!(wide.family, "IBM Plex Sans");

    ui.with_surface(|_, world| {
        world.insert_resource(rndr_core::Viewport::new(400.0, 600.0));
    })
    .unwrap();
    ui.settle().unwrap();

    let narrow = read_style(&mut ui);
    assert_eq!(narrow.family, "IBM Plex Mono");
    assert!(narrow.letter_spacing > 0.0, "{narrow:?}");
}
