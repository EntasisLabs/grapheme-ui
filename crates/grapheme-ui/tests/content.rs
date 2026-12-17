//! Scroll, Link, Markdown, CodeBlock, and Image compile and project.
//!
//! A native link click and a markdown `LinkActivated` both queue rndr's
//! checked URL. A scheme rndr refuses is not queued.

use grapheme_ui::guest::COMPONENT_GROUPS;
use grapheme_ui::{GraphemeSurface, install};
use rndr_core::{
    AccessRole, App, Entity, Focus, ImageView, Input, Key, Layout, LinkActivated, MarkdownView,
    PointerButton, Rect, Scroll, Size, Spans, access_tree, send, take_url_requests,
};
use serde_json::Value as JsonValue;

const SOURCE: &str = include_str!("../../../examples/content-page.gr");

fn mount() -> (App, GraphemeSurface) {
    let mut app = App::new();
    install(&mut app);
    let parent = app.world_mut().spawn((Layout {
        width: Size::Px(480.0),
        height: Size::Px(640.0),
        ..Layout::column()
    },));
    let surface = GraphemeSurface::mount(app.world_mut(), parent, SOURCE, Some("PageApp"))
        .expect("content page compiles");
    app.update();
    (app, surface)
}

fn find_prim<'a>(node: &'a JsonValue, prim: &str) -> &'a JsonValue {
    if node.get("$prim").and_then(JsonValue::as_str) == Some(prim) {
        return node;
    }
    for child in node
        .get("children")
        .and_then(JsonValue::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(found) = find_prim_opt(child, prim) {
            return found;
        }
    }
    panic!("missing {prim} in {node}");
}

fn find_prim_opt<'a>(node: &'a JsonValue, prim: &str) -> Option<&'a JsonValue> {
    if node.get("$prim").and_then(JsonValue::as_str) == Some(prim) {
        return Some(node);
    }
    for child in node
        .get("children")
        .and_then(JsonValue::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(found) = find_prim_opt(child, prim) {
            return Some(found);
        }
    }
    None
}

fn entity_key(surface: &GraphemeSurface, world: &rndr_core::World, key: &str) -> Entity {
    surface
        .projected_nodes(world)
        .into_iter()
        .find(|node| node.key == key)
        .unwrap_or_else(|| panic!("missing projected node {key}"))
        .entity
}

fn entity_ending(surface: &GraphemeSurface, world: &rndr_core::World, suffix: &str) -> Entity {
    surface
        .projected_nodes(world)
        .into_iter()
        .find(|node| node.key.ends_with(suffix))
        .unwrap_or_else(|| {
            let keys: Vec<_> = surface
                .projected_nodes(world)
                .into_iter()
                .map(|node| node.key)
                .collect();
            panic!("missing projected node {suffix} in {keys:?}")
        })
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
    app.world_mut()
        .resource_mut::<Input>()
        .unwrap()
        .pointer
        .released = false;
}

#[test]
fn content_group_names_the_reading_elements() {
    let members = COMPONENT_GROUPS
        .iter()
        .find(|(name, _)| *name == "content")
        .map(|(_, members)| *members)
        .expect("content group");
    assert_eq!(
        members,
        ["Scroll", "Link", "Markdown", "CodeBlock", "Image"]
    );
    let layout = COMPONENT_GROUPS
        .iter()
        .find(|(name, _)| *name == "layout")
        .map(|(_, members)| *members)
        .unwrap();
    assert!(layout.contains(&"Scroll"));
}

#[test]
fn content_page_projects_each_element() {
    let (mut app, mut surface) = mount();
    let ir = surface.ir_root().expect("ir").clone();
    let scroll = find_prim(&ir, "Scroll");
    assert_eq!(scroll["role"], "group");
    assert!(!scroll["children"].as_array().unwrap().is_empty());

    let link = find_prim(&ir, "Link");
    assert_eq!(link["role"], "link");
    assert_eq!(link["props"]["label"], "Quickstart");
    assert_eq!(
        link["props"]["href"],
        "https://grapheme-lang.org/docs/quickstart"
    );

    let markdown = find_prim(&ir, "Markdown");
    assert_eq!(
        markdown["props"]["content"],
        "# Hello\n\nA typed workflow language."
    );

    let code = find_prim(&ir, "CodeBlock");
    assert_eq!(code["props"]["title"], "release.gr");
    assert_eq!(code["props"]["language"], "rust");
    assert_eq!(code["props"]["code"], "fn main() {}");

    let image = find_prim(&ir, "Image");
    assert_eq!(image["role"], "image");
    assert_eq!(image["props"]["src"], "mark.png");
    assert_eq!(image["props"]["alt"], "Grapheme mark");

    let world = app.world();
    let scroll_entity = entity_key(&surface, world, "PageView");
    assert!(world.get::<Scroll>(scroll_entity).is_some());

    let markdown_entity = entity_ending(&surface, world, "/copy");
    let view = world
        .get::<MarkdownView>(markdown_entity)
        .expect("markdown view");
    assert!(view.source().contains("# Hello"));
    assert!(
        view.blocks().iter().any(|block| block.text == "Hello"),
        "markdown sync parsed the heading: {:?}",
        view.blocks()
    );

    let code_entity = entity_ending(&surface, world, "/sample");
    let spans = spans_under(world, code_entity).expect("code spans");
    let source = "fn main() {}";
    assert!(
        spans
            .runs
            .iter()
            .any(|span| &source[span.start..span.end] == "fn"),
        "code palette colored fn: {:?}",
        spans.runs
    );

    let image_entity = entity_ending(&surface, world, "/mark");
    assert!(world.get::<ImageView>(image_entity).is_some());

    let tree = access_tree(world);
    let link_access = tree
        .nodes
        .iter()
        .find(|node| node.role == AccessRole::Link)
        .expect("link in the access tree");
    assert_eq!(link_access.name, "Quickstart");
    let image_access = tree
        .nodes
        .iter()
        .find(|node| node.role == AccessRole::Image)
        .expect("image in the access tree");
    assert_eq!(image_access.name, "Grapheme mark");
    let code_access = tree
        .nodes
        .iter()
        .find(|node| node.role == AccessRole::Code)
        .expect("code in the access tree");
    assert_eq!(code_access.name, "release.gr");

    let link_entity = entity_ending(&surface, world, "/docs");
    let rect = world.get::<Rect>(link_entity).copied().expect("link rect");
    assert!(rect.w > 0.0 && rect.h > 0.0, "link rect {rect:?}");
    let at = [rect.x + rect.w * 0.5, rect.y + rect.h * 0.5];
    click(&mut app, at);
    assert_eq!(
        take_url_requests(app.world_mut()),
        vec!["https://grapheme-lang.org/docs/quickstart".to_string()]
    );

    send(
        app.world_mut(),
        LinkActivated {
            view: markdown_entity,
            href: "javascript:alert(1)".into(),
        },
    );
    app.update();
    assert!(
        take_url_requests(app.world_mut()).is_empty(),
        "javascript: is refused before it is queued"
    );

    send(
        app.world_mut(),
        LinkActivated {
            view: markdown_entity,
            href: "https://grapheme-lang.org/docs".into(),
        },
    );
    app.update();
    assert_eq!(
        take_url_requests(app.world_mut()),
        vec!["https://grapheme-lang.org/docs".to_string()]
    );
}

#[test]
fn enter_on_a_focused_link_queues_its_href() {
    let (mut app, surface) = mount();
    let link = entity_ending(&surface, app.world(), "/docs");
    app.world_mut()
        .insert_resource(Focus { entity: Some(link) });
    app.world_mut().resource_mut::<Input>().unwrap().key = Some(Key::Enter);
    app.update();
    assert_eq!(
        take_url_requests(app.world_mut()),
        vec!["https://grapheme-lang.org/docs/quickstart".to_string()]
    );
}

#[test]
fn grapheme_code_is_highlighted_and_a_remote_image_is_a_placeholder() {
    const SOURCE: &str = r#"
state Page { n: Int = 0 }
mutation Keep on Page { apply { n: $n } }
view PageView on Page {
  Column {
    sample: CodeBlock(language: "gr", code: "view Page on Store {\n  Text(content: $n)\n}")
    mark: Image(src: "https://grapheme-lang.org/mark.png", alt: "Mark")
  }
}
glyph PageApp on Page { PageView }
"#;
    let mut app = App::new();
    install(&mut app);
    let parent = app.world_mut().spawn((Layout {
        width: Size::Px(480.0),
        height: Size::Px(320.0),
        ..Layout::column()
    },));
    let surface = GraphemeSurface::mount(app.world_mut(), parent, SOURCE, Some("PageApp"))
        .expect("remote image and gr code compile");
    app.update();
    let world = app.world();
    let code = entity_ending(&surface, world, "/sample");
    let source = "view Page on Store {\n  Text(content: $n)\n}";
    let spans = spans_under(world, code).expect("gr spans");
    assert!(
        spans
            .runs
            .iter()
            .any(|span| &source[span.start..span.end] == "view"),
        "view is a grapheme keyword: {:?}",
        spans.runs
    );
    assert!(
        spans
            .runs
            .iter()
            .any(|span| &source[span.start..span.end] == "$n"),
        "a store variable is a token: {:?}",
        spans.runs
    );
    let image = entity_ending(&surface, world, "/mark");
    assert!(world.get::<ImageView>(image).is_some());
    assert!(
        world.get::<rndr_core::Color>(image).is_some(),
        "a remote image paints a placeholder fill"
    );
    let caption = rndr_core::children_of(world, image)
        .into_iter()
        .find_map(|child| {
            world
                .get::<rndr_core::Label>(child)
                .map(|label| label.text.clone())
        });
    assert_eq!(caption.as_deref(), Some("Mark"));
}

fn spans_under(world: &rndr_core::World, entity: Entity) -> Option<Spans> {
    if let Some(spans) = world.get::<Spans>(entity) {
        return Some(spans.clone());
    }
    for child in rndr_core::children_of(world, entity) {
        if let Some(spans) = spans_under(world, child) {
            return Some(spans);
        }
    }
    None
}
