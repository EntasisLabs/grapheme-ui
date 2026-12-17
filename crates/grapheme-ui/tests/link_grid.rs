//! Rich `Link` hit targets and `Grid` tracks on the native projector.

use grapheme_ui::{GraphemeSurface, install};
use rndr_core::{
    App, Entity, Grid, Input, Layout, PointerButton, Rect, Size, Track, take_url_requests,
};

const RICH: &str = r#"
state S { n: Int = 0 }
mutation Nop on S { apply { n: $n } }
view V on S {
  brand: Link(href: "https://grapheme-lang.org/", label: "grapheme home") {
    row: Row {
      mark: Text(content: "|>", role: "code")
      name: Text(content: "grapheme", role: "label")
    }
  }
}
glyph App on S { V }
"#;

const TRACKS: &str = r#"
state S { n: Int = 0 }
mutation Nop on S { apply { n: $n } }
view V on S {
  cols: Grid(columns: [1, 3]) {
    style { width: 440, gap: 0 }
    a: Column { style { width: fill, height: 20 } }
    b: Column { style { width: fill, height: 20 } }
    c: Column { style { width: fill, height: 20 } }
  }
}
glyph App on S { V }
"#;

const BAD: &str = r#"
state S { n: Int = 0 }
mutation Nop on S { apply { n: $n } }
view V on S {
  cols: Grid(columns: [-1, 2]) {
    Text(content: "A")
  }
}
glyph App on S { V }
"#;

fn mount(source: &str) -> (App, GraphemeSurface) {
    let mut app = App::new();
    install(&mut app);
    let parent = app.world_mut().spawn((Layout {
        width: Size::Px(480.0),
        height: Size::Px(320.0),
        ..Layout::column()
    },));
    let surface =
        GraphemeSurface::mount(app.world_mut(), parent, source, Some("App")).expect("mount");
    app.update();
    (app, surface)
}

fn entity_ending(surface: &GraphemeSurface, world: &rndr_core::World, suffix: &str) -> Entity {
    let nodes = surface.projected_nodes(world);
    nodes
        .iter()
        .find(|node| node.key.ends_with(suffix))
        .unwrap_or_else(|| panic!("missing {suffix} in {nodes:?}"))
        .entity
}

fn grid_entity(surface: &GraphemeSurface, world: &rndr_core::World) -> Entity {
    surface
        .projected_nodes(world)
        .into_iter()
        .find(|node| world.get::<Grid>(node.entity).is_some())
        .unwrap_or_else(|| panic!("no Grid was projected"))
        .entity
}

fn click(app: &mut App, at: [f32; 2]) {
    {
        let pointer = &mut app.world_mut().resource_mut::<Input>().unwrap().pointer;
        pointer.position = at;
        pointer.press_at = Some(at);
        pointer.button = PointerButton::Left;
        pointer.pressed = true;
        pointer.down = true;
        pointer.released = false;
    }
    app.update();
    {
        let pointer = &mut app.world_mut().resource_mut::<Input>().unwrap().pointer;
        pointer.position = at;
        pointer.pressed = false;
        pointer.down = false;
        pointer.released = true;
    }
    app.update();
}

#[test]
fn a_child_of_a_link_is_the_click_target() {
    let (mut app, surface) = mount(RICH);
    let world = app.world();
    let word = entity_ending(&surface, world, "/name");
    let rect = world.get::<Rect>(word).copied().expect("word rect");
    assert!(rect.w > 0.0 && rect.h > 0.0, "{rect:?}");
    let at = [rect.x + rect.w * 0.5, rect.y + rect.h * 0.5];
    click(&mut app, at);
    assert_eq!(
        take_url_requests(app.world_mut()),
        vec!["https://grapheme-lang.org/".to_string()]
    );
}

#[test]
fn grid_columns_share_width_and_the_next_child_wraps() {
    let (app, surface) = mount(TRACKS);
    let world = app.world();
    let grid = grid_entity(&surface, world);
    let tracks = world.get::<Grid>(grid).expect("grid tracks");
    assert_eq!(tracks.columns, vec![Track::Fr(1.0), Track::Fr(3.0)]);
    assert_eq!(tracks.column_gap, 0.0);
    assert_eq!(tracks.row_gap, 0.0);

    let rect = |suffix: &str| {
        let entity = entity_ending(&surface, world, suffix);
        world
            .get::<Rect>(entity)
            .copied()
            .unwrap_or_else(|| panic!("missing rect {suffix}"))
    };
    let a = rect("/a");
    let b = rect("/b");
    let c = rect("/c");
    assert!((a.w - 110.0).abs() < 1.0, "first track {a:?}");
    assert!((b.w - 330.0).abs() < 1.0, "second track {b:?}");
    assert!(
        (a.y - b.y).abs() < 1.0,
        "the first two children share a row: {a:?} {b:?}"
    );
    assert!(c.y > a.y + 10.0, "the third child wraps: {c:?} {a:?}");
    assert!(
        (c.w - 110.0).abs() < 1.0,
        "wrapped child uses the first track {c:?}"
    );
}

#[test]
fn a_bad_column_weight_falls_back_to_one_track() {
    let (app, surface) = mount(BAD);
    let world = app.world();
    let grid = grid_entity(&surface, world);
    let tracks = world.get::<Grid>(grid).expect("grid");
    assert_eq!(tracks.columns, vec![Track::Fr(1.0)]);
}
