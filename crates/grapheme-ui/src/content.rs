//! Catalog elements for reading surfaces: scroll, links, markdown, code, images.
//!
//! These wrap widgets rndr 0.9.0 already ships. `rndr_view` does not catalog
//! them, so the adapters live here beside `Divider`. No new `.gr` syntax and
//! no new `style { }` properties.

use rndr_core::{
    AccessMark, AccessRole, Axis, Color, Entity, Focus, Focusable, ImageView, Input, Key, KeyEvent,
    Label, Layout, LinkActivated, LogicalKey, MarkdownPlugin, MarkdownTheme, MarkdownView,
    NamedKey, PointerButton, Scroll, Selectable, SelectablePlugin, Semantics, Size, Spans,
    TextOverflow, TextSpan, TextStyle, Theme, World, ancestor_with, check_url, children_of,
    despawn, events, hit_test, markdown_view, request_open_url, set_parent, theme_of,
};

use crate::media::{self, ImageLoc};
use rndr_view::{
    CatalogElement, Diagnostic as ViewDiagnostic, ElementAdapter, ProjectCtx, Projected, PropSlot,
    ViewError, ViewNode,
};

use crate::registry;

/// Href stored on a projected `Link`. A press or Enter asks rndr to open it.
struct OpenUrl {
    href: String,
}
impl rndr_core::Component for OpenUrl {}

/// Title row inside a `CodeBlock`. Absent when `title` is blank.
struct CodeTitle;
impl rndr_core::Component for CodeTitle {}

/// Highlighted source row inside a `CodeBlock`.
struct CodeBody;
impl rndr_core::Component for CodeBody {}

/// `src` last applied to an `Image`, so a resync does not decode it again.
struct ImageState {
    src: String,
    id: u64,
}
impl rndr_core::Component for ImageState {}

/// Caption shown when `src` is an `http` or `https` URL. The native renderer
/// does not fetch the bytes; the label is the placeholder.
struct ImagePlaceholder;
impl rndr_core::Component for ImagePlaceholder {}

/// Press that started on a [`OpenUrl`], remembered until release.
#[derive(Clone, Copy, Default)]
struct LinkPress {
    entity: Option<Entity>,
}

/// Currently pressed `Link` entity, if a left-button press started on one.
pub(crate) fn pressed_link(world: &World) -> Option<Entity> {
    world.resource::<LinkPress>().and_then(|press| press.entity)
}

struct ContentInstalled;

/// `MarkdownPlugin`, selectable text, and the link opener. Once per app.
pub(crate) fn install(app: &mut rndr_core::App) {
    if app.world().has_resource::<ContentInstalled>() {
        return;
    }
    app.world_mut().insert_resource(ContentInstalled);
    app.add_plugin(MarkdownPlugin);
    app.add_plugin(SelectablePlugin);
    app.add_system(rndr_core::Schedule::Update, open_activated_links);
}

/// Scroll, Link, Markdown, CodeBlock, and Image.
pub(crate) fn adapters() -> Vec<ElementAdapter> {
    vec![
        adapter(
            registry::layout_element("Scroll"),
            project_scroll,
            update_scroll,
        ),
        adapter(registry::layout_element("Link"), project_link, update_link),
        adapter(
            registry::layout_element("Markdown"),
            project_markdown,
            update_markdown,
        ),
        adapter(
            registry::layout_element("CodeBlock"),
            project_code,
            update_code,
        ),
        adapter(
            registry::layout_element("Image"),
            project_image,
            update_image,
        ),
    ]
}

fn adapter(
    catalog: CatalogElement,
    project: rndr_view::ProjectFn,
    update: rndr_view::UpdateFn,
) -> ElementAdapter {
    ElementAdapter {
        catalog,
        project,
        update,
        events: Vec::new(),
        on_evict: evict_noop,
    }
}

fn evict_noop(_ctx: &mut ProjectCtx<'_>, _entity: Entity) {}

fn project_scroll(
    ctx: &mut ProjectCtx<'_>,
    parent: Entity,
    _node: &dyn ViewNode,
) -> Result<Projected, ViewError> {
    let entity = ctx.world.spawn((scroll_layout(), Scroll::default()));
    set_parent(ctx.world, entity, parent);
    Ok(Projected {
        root: entity,
        content: entity,
    })
}

fn update_scroll(
    ctx: &mut ProjectCtx<'_>,
    entity: Entity,
    node: &dyn ViewNode,
) -> Result<(), ViewError> {
    if !ctx.world.is_alive(entity) {
        return Err(view_error(node, None, "the scroll entity is stale"));
    }
    if !ctx.world.has::<Scroll>(entity) {
        ctx.world.insert(entity, Scroll::default());
    }
    let offset = ctx
        .world
        .get::<Scroll>(entity)
        .map(|scroll| scroll.offset)
        .unwrap_or([0.0, 0.0]);
    ctx.world.insert(entity, scroll_layout());
    if let Some(scroll) = ctx.world.get_mut::<Scroll>(entity) {
        scroll.offset = offset;
    }
    Ok(())
}

fn scroll_layout() -> Layout {
    Layout {
        axis: Axis::Column,
        gap: 0.0,
        padding: 0.0,
        width: Size::Fill,
        height: Size::Fill,
        min_width: 0.0,
        min_height: 0.0,
    }
}

fn project_link(
    ctx: &mut ProjectCtx<'_>,
    parent: Entity,
    node: &dyn ViewNode,
) -> Result<Projected, ViewError> {
    let label = text_prop(node, "label");
    let href = text_prop(node, "href");
    note_href(ctx, node, &href);
    let rich = node.child_count() > 0;
    let entity = ctx.world.spawn((
        link_layout(),
        Focusable,
        OpenUrl { href },
        AccessMark(AccessRole::Link),
        link_semantics(&label),
    ));
    set_parent(ctx.world, entity, parent);
    sync_link_face(ctx.world, entity, &label, rich);
    Ok(Projected {
        root: entity,
        content: entity,
    })
}

fn update_link(
    ctx: &mut ProjectCtx<'_>,
    entity: Entity,
    node: &dyn ViewNode,
) -> Result<(), ViewError> {
    let label = text_prop(node, "label");
    let href = text_prop(node, "href");
    note_href(ctx, node, &href);
    if let Some(link) = ctx.world.get_mut::<OpenUrl>(entity) {
        link.href = href;
    }
    ctx.world.insert(entity, link_semantics(&label));
    ctx.world.insert(entity, AccessMark(AccessRole::Link));
    ctx.world.insert(entity, Focusable);
    sync_link_face(ctx.world, entity, &label, node.child_count() > 0);
    Ok(())
}

/// Accessible name. In the rich form this is the `aria-label`; the visible
/// text is the children. The short form paints the same string.
fn link_semantics(label: &str) -> Semantics {
    Semantics {
        name: Some(if label.is_empty() {
            "Link".to_string()
        } else {
            label.to_string()
        }),
        description: String::new(),
        readonly: true,
    }
}

/// Short form keeps a label. Rich form drops it so the child subtree is the
/// only painted content and the whole link is the hit target (`OpenUrl` sits
/// on this entity; a press walks up from the child).
fn sync_link_face(world: &mut World, entity: Entity, label: &str, rich: bool) {
    if rich {
        let _ = world.remove::<Label>(entity);
        let _ = world.remove::<Spans>(entity);
        return;
    }
    if let Some(text) = world.get_mut::<Label>(entity) {
        text.text = label.to_string();
    } else {
        world.insert(
            entity,
            Label::new(label.to_string()).overflow(TextOverflow::Visible),
        );
    }
    paint_link(world, entity);
}

/// Underline the link in its current ink. `apply_style` may replace the ink
/// first; this keeps the underline on whatever color that left.
pub(crate) fn refresh_link_ink(world: &mut World, entity: Entity) {
    let Some(label) = world.get::<Label>(entity) else {
        return;
    };
    let color = label.color.unwrap_or_else(|| link_color(world));
    let end = label.text.len();
    let underline = world
        .get::<crate::style::LinkUnderline>(entity)
        .map(|flag| flag.0)
        .unwrap_or(true);
    let mut span = TextSpan::new(0, end, color);
    if underline {
        span = span.underline();
    }
    world.insert(entity, Spans { runs: vec![span] });
}

/// Restore a `Link` to its theme default ink and refresh its underline spans.
pub(crate) fn reset_link_ink(world: &mut World, entity: Entity) {
    let color = link_color(world);
    if let Some(label) = world.get_mut::<Label>(entity) {
        label.color = Some(color);
    }
    refresh_link_ink(world, entity);
}

fn paint_link(world: &mut World, entity: Entity) {
    let color = link_color(world);
    if let Some(label) = world.get_mut::<Label>(entity)
        && label.color.is_none()
    {
        label.color = Some(color);
    }
    refresh_link_ink(world, entity);
}

fn link_color(world: &World) -> Color {
    reading_theme(world).link
}

fn link_layout() -> Layout {
    Layout {
        width: Size::Hug,
        height: Size::Hug,
        ..Layout::column()
    }
}

fn project_markdown(
    ctx: &mut ProjectCtx<'_>,
    parent: Entity,
    node: &dyn ViewNode,
) -> Result<Projected, ViewError> {
    let source = text_prop(node, "content");
    let entity = markdown_view(ctx.world, source);
    if let Some(view) = ctx.world.get_mut::<MarkdownView>(entity) {
        // A document starts at the top. Bottom-follow is for a live log.
        view.set_follow(false);
    }
    set_parent(ctx.world, entity, parent);
    Ok(Projected {
        root: entity,
        content: entity,
    })
}

fn update_markdown(
    ctx: &mut ProjectCtx<'_>,
    entity: Entity,
    node: &dyn ViewNode,
) -> Result<(), ViewError> {
    let source = text_prop(node, "content");
    let Some(view) = ctx.world.get_mut::<MarkdownView>(entity) else {
        return Err(view_error(node, None, "the markdown entity is stale"));
    };
    if view.source() != source {
        view.set_markdown(source);
        view.set_follow(false);
    }
    Ok(())
}

fn project_code(
    ctx: &mut ProjectCtx<'_>,
    parent: Entity,
    node: &dyn ViewNode,
) -> Result<Projected, ViewError> {
    let fill = code_fill(ctx.world);
    let entity = ctx.world.spawn((code_layout(), fill));
    set_parent(ctx.world, entity, parent);
    sync_code(ctx, entity, node);
    Ok(Projected {
        root: entity,
        content: entity,
    })
}

fn update_code(
    ctx: &mut ProjectCtx<'_>,
    entity: Entity,
    node: &dyn ViewNode,
) -> Result<(), ViewError> {
    if !ctx.world.is_alive(entity) {
        return Err(view_error(node, None, "the code block entity is stale"));
    }
    let fill = code_fill(ctx.world);
    ctx.world.insert(entity, fill);
    sync_code(ctx, entity, node);
    Ok(())
}

fn sync_code(ctx: &mut ProjectCtx<'_>, entity: Entity, node: &dyn ViewNode) {
    let title = text_prop(node, "title");
    let code = text_prop(node, "code");
    let language = text_prop(node, "language");
    let show_title = !title.trim().is_empty();
    let has_title = child_with::<CodeTitle>(ctx.world, entity).is_some();
    if show_title != has_title {
        for child in children_of(ctx.world, entity) {
            despawn(ctx.world, child);
        }
    }
    let theme = reading_theme(ctx.world);
    let muted = theme.muted;
    if show_title {
        let title_entity = match child_with::<CodeTitle>(ctx.world, entity) {
            Some(title_entity) => title_entity,
            None => spawn_title(ctx.world, entity),
        };
        if let Some(label) = ctx.world.get_mut::<Label>(title_entity) {
            label.text = title;
            label.color = Some(muted);
        }
    }
    let body = match child_with::<CodeBody>(ctx.world, entity) {
        Some(body) => body,
        None => spawn_body(ctx.world, entity),
    };
    let code_color = theme.code;
    let spans = crate::syntax::spans(&code, &language, &theme.code_palette());
    if let Some(label) = ctx.world.get_mut::<Label>(body) {
        label.text = code;
        label.color = Some(code_color);
    }
    ctx.world.insert(body, Spans { runs: spans });
    let name = if show_title {
        text_prop(node, "title")
    } else {
        "Code".to_string()
    };
    ctx.world.insert(
        body,
        Semantics {
            name: Some(name),
            description: String::new(),
            readonly: true,
        },
    );
}

fn spawn_title(world: &mut World, parent: Entity) -> Entity {
    let entity = world.spawn((
        CodeTitle,
        Label::new("").overflow(TextOverflow::Visible),
        text_layout(),
        TextStyle {
            size: 12.0,
            ..TextStyle::default()
        },
    ));
    set_parent(world, entity, parent);
    entity
}

fn spawn_body(world: &mut World, parent: Entity) -> Entity {
    let entity = world.spawn((
        CodeBody,
        Label::new("").overflow(TextOverflow::Visible),
        text_layout(),
        TextStyle {
            family: "monospace".to_string(),
            ..TextStyle::default()
        },
        Selectable::default(),
        AccessMark(AccessRole::Code),
    ));
    set_parent(world, entity, parent);
    entity
}

fn code_layout() -> Layout {
    Layout {
        axis: Axis::Column,
        gap: 6.0,
        padding: 12.0,
        width: Size::Fill,
        height: Size::Hug,
        min_width: 0.0,
        min_height: 0.0,
    }
}

fn text_layout() -> Layout {
    Layout {
        width: Size::Fill,
        height: Size::Hug,
        ..Layout::column()
    }
}

fn code_fill(world: &World) -> Color {
    reading_theme(world).code_bg
}

fn project_image(
    ctx: &mut ProjectCtx<'_>,
    parent: Entity,
    node: &dyn ViewNode,
) -> Result<Projected, ViewError> {
    let entity = ctx.world.spawn((image_layout(),));
    set_parent(ctx.world, entity, parent);
    sync_image(ctx, entity, node);
    Ok(Projected {
        root: entity,
        content: entity,
    })
}

fn update_image(
    ctx: &mut ProjectCtx<'_>,
    entity: Entity,
    node: &dyn ViewNode,
) -> Result<(), ViewError> {
    if !ctx.world.is_alive(entity) {
        return Err(view_error(node, None, "the image entity is stale"));
    }
    sync_image(ctx, entity, node);
    Ok(())
}

fn sync_image(ctx: &mut ProjectCtx<'_>, entity: Entity, node: &dyn ViewNode) {
    let src = text_prop(node, "src");
    let alt = text_prop(node, "alt");
    let id = image_id(node.key());
    let changed = ctx
        .world
        .get::<ImageState>(entity)
        .is_none_or(|state| state.src != src || state.id != id);
    ctx.world.insert(
        entity,
        ImageState {
            src: src.clone(),
            id,
        },
    );
    ctx.world.insert(entity, ImageView::new(id));
    ctx.world.insert(entity, AccessMark(AccessRole::Image));
    let name = if !alt.is_empty() {
        alt.clone()
    } else if !src.is_empty() {
        src.clone()
    } else {
        "Image".to_string()
    };
    ctx.world.insert(
        entity,
        Semantics {
            name: Some(name),
            description: src.clone(),
            readonly: true,
        },
    );
    sync_image_source(ctx, node, entity, id, &src, &alt, changed);
}

fn sync_image_source(
    ctx: &mut ProjectCtx<'_>,
    node: &dyn ViewNode,
    entity: Entity,
    id: u64,
    src: &str,
    alt: &str,
    changed: bool,
) {
    match media::locate_image(src) {
        ImageLoc::Empty => {
            clear_placeholder(ctx.world, entity);
            if changed {
                warn(ctx, node, "src", "empty image source");
            }
        }
        ImageLoc::Remote(_) => show_placeholder(ctx.world, entity, alt),
        ImageLoc::Path(path) => {
            clear_placeholder(ctx.world, entity);
            if changed {
                #[cfg(any(feature = "desktop", feature = "capture"))]
                load_image_file(ctx, node, id, path);
                #[cfg(not(any(feature = "desktop", feature = "capture")))]
                {
                    let _ = (id, path);
                }
            }
        }
        ImageLoc::Rejected(message) => {
            clear_placeholder(ctx.world, entity);
            if changed {
                warn(ctx, node, "src", message);
            }
        }
    }
}

fn show_placeholder(world: &mut World, entity: Entity, alt: &str) {
    let fill = reading_theme(world).inline_bg;
    world.insert(entity, fill);
    let caption = if alt.is_empty() {
        "Image".to_string()
    } else {
        alt.to_string()
    };
    let child = match child_with::<ImagePlaceholder>(world, entity) {
        Some(child) => child,
        None => {
            let child = world.spawn((
                ImagePlaceholder,
                Label::new("").overflow(TextOverflow::Visible),
                text_layout(),
            ));
            set_parent(world, child, entity);
            child
        }
    };
    if let Some(label) = world.get_mut::<Label>(child) {
        label.text = caption;
    }
}

fn clear_placeholder(world: &mut World, entity: Entity) {
    if let Some(child) = child_with::<ImagePlaceholder>(world, entity) {
        despawn(world, child);
        world.remove::<Color>(entity);
    }
}

fn image_layout() -> Layout {
    Layout {
        width: Size::Hug,
        height: Size::Hug,
        min_width: 16.0,
        min_height: 16.0,
        ..Layout::column()
    }
}

/// Stable texture id for `key`. Zero is reserved, so the low bit stays set.
fn image_id(key: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in key.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash | 1
}

#[cfg(any(feature = "desktop", feature = "capture"))]
fn load_image_file(ctx: &mut ProjectCtx<'_>, node: &dyn ViewNode, id: u64, src: &str) {
    match std::fs::read(src) {
        Ok(bytes) => rndr_render::load_image(ctx.world, id, bytes),
        Err(err) => warn(
            ctx,
            node,
            "src",
            format!("could not read image '{src}': {err}"),
        ),
    }
}

fn open_activated_links(world: &mut World) {
    let markdown: Vec<String> = events::<LinkActivated>(world)
        .iter()
        .map(|event| event.href.clone())
        .collect();
    let pointer = pointer_href(world);
    let keyboard = keyboard_href(world);
    for href in markdown.into_iter().chain(pointer).chain(keyboard) {
        let _ = request_open_url(world, &href);
    }
}

fn pointer_href(world: &mut World) -> Option<String> {
    let (pressed, released, position) = {
        let input = world.resource::<Input>()?;
        (
            input.pointer.pressed && input.pointer.button == PointerButton::Left,
            input.pointer.released,
            input.pointer.position,
        )
    };
    let mut press = world.resource::<LinkPress>().copied().unwrap_or_default();
    if pressed {
        press.entity = link_at(world, position);
    }
    let href = if released {
        let current = link_at(world, position);
        let href = if press.entity.is_some() && press.entity == current {
            press.entity.and_then(|entity| href_of(world, entity))
        } else {
            None
        };
        press.entity = None;
        href
    } else {
        None
    };
    world.insert_resource(press);
    href
}

fn keyboard_href(world: &mut World) -> Option<String> {
    let activates = world.resource::<Input>().is_some_and(activates_link);
    if !activates {
        return None;
    }
    let entity = world.resource::<Focus>()?.entity?;
    if !world.has::<OpenUrl>(entity) {
        return None;
    }
    let href = href_of(world, entity)?;
    if let Some(input) = world.resource_mut::<Input>() {
        if input.key == Some(Key::Enter) {
            input.key = None;
        }
        input.keys.retain(|event| !is_activate_key(event));
    }
    Some(href)
}

fn activates_link(input: &Input) -> bool {
    input.key == Some(Key::Enter) || input.keys.iter().any(is_activate_key)
}

fn is_activate_key(event: &KeyEvent) -> bool {
    !event.released
        && !event.synthetic
        && matches!(
            event.logical,
            LogicalKey::Named(NamedKey::Enter | NamedKey::Space)
        )
}

fn link_at(world: &World, at: [f32; 2]) -> Option<Entity> {
    let hit = hit_test(world, at[0], at[1])?;
    ancestor_with::<OpenUrl>(world, hit)
}

fn href_of(world: &World, entity: Entity) -> Option<String> {
    world.get::<OpenUrl>(entity).map(|link| link.href.clone())
}

fn reading_theme(world: &World) -> MarkdownTheme {
    let theme: Theme = theme_of(world);
    MarkdownTheme::from_theme(&theme)
}

fn child_with<T: rndr_core::Component>(world: &World, parent: Entity) -> Option<Entity> {
    children_of(world, parent)
        .into_iter()
        .find(|child| world.has::<T>(*child))
}

fn text_prop(node: &dyn ViewNode, name: &str) -> String {
    match node.prop(name) {
        Some(PropSlot::Text(text)) => text.to_string(),
        Some(PropSlot::Unit) => String::new(),
        Some(other) => other.display().into_owned(),
        None => String::new(),
    }
}

fn note_href(ctx: &mut ProjectCtx<'_>, node: &dyn ViewNode, href: &str) {
    if href.is_empty() {
        warn(ctx, node, "href", "empty link");
        return;
    }
    if let Err(err) = check_url(href) {
        warn(ctx, node, "href", err.to_string());
    }
}

fn warn(ctx: &mut ProjectCtx<'_>, node: &dyn ViewNode, prop: &str, message: impl Into<String>) {
    ctx.diagnostics
        .push(view_error(node, Some(prop), message).diagnostic);
}

fn view_error(node: &dyn ViewNode, prop: Option<&str>, message: impl Into<String>) -> ViewError {
    ViewError {
        diagnostic: ViewDiagnostic {
            element: node.kind().to_string(),
            key: node.key().to_string(),
            prop: prop.map(str::to_string),
            message: message.into(),
        },
    }
}
