//! grapheme-lang.org's landing page drawn by rndr.
//!
//! The program is `examples/site/landing.gr`, the same one the site build
//! renders to HTML. The HTML page is what loads first and what stays when
//! this can't run; see `site.js` for when it steps in.
//!
//! The browser keeps scrolling: the canvas is fixed to the window and
//! [`Page::scroll`] follows the document. Links leave through [`Page::go`].

mod flap;
mod text;

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use flap::{Cards, Flap};
use grapheme_ui::{DrainStatus, GraphemeSurface, install, with_driven_surface};
use rndr_core::filter::{Wipe, WipePattern};
use rndr_core::motion::{Curve, Easing, Transition, enter};
use rndr_core::{
    AccessMark, AccessRole, Align, AlignSelf, App, Axis, Button, Color, Component, Entity, Items,
    Justify, Label, LabelBox, Layout, Opacity, Padding, Parent, Rect, RetainLabelBox, Schedule,
    Scroll, Size, Spans, TextEngine, TextOverflow, TextSpan, TextStyle, Time, Viewport, Wake,
    WindowConfig, World, children_of, frame_wake, set_parent, take_url_requests,
};
use rndr_ui::collections::NoScrollIndicator;
pub use text::{Ask, PageText, Sheet};

const PROGRAM: &str = include_str!("../../site/landing.gr");

/// Nodes whose text turns over when it changes, by the end of their key.
const FLAPS: &[&str] = &["/syntax_code", "/bar/origin", "/head/status", "/head/meta"];
/// Rows that also turn when their program is run again.
const TRACES: &[&str] = &["/trace/", "/head/"];
/// Panels that open like blinds when they are first scrolled to.
const PANELS: &[&str] = &["section_release/panel", "body/run", "body/showcase"];
/// The theme's `panel_line`, a step up from the panels the flaps are on.
const CARDS: Cards = Cards(Color::rgb(0.173, 0.165, 0.153));
const SLATS: u32 = 9;
const SETTLE: u8 = 4;
/// Code size in points, and its line height in ems.
const PARAGRAPH: (f32, Option<f32>) = (14.0, Some(20.0 / 14.0));
const CODE: (f32, Option<f32>) = (13.0, Some(20.0 / 13.0));
/// Points of a panel above the window's lower edge before it opens.
const PEEK: f32 = 48.0;

fn blinds(seconds: f32) -> Transition {
    Transition::blinds(SLATS).with_anim(Curve::tween(seconds, Easing::EaseOut).into())
}

/// What the page and the app tell each other.
#[derive(Default)]
pub struct Page {
    /// Points the document is scrolled by, as `f32` bits.
    scroll: AtomicU32,
    /// Height of the whole page in points, as `f32` bits.
    height: AtomicU32,
    /// Frames painted, and characters turning in the last one.
    paints: AtomicU32,
    moving: AtomicU32,
    /// The page asked for the next syntax.
    next: AtomicBool,
    /// Links followed and not yet taken.
    go: Mutex<Vec<String>>,
    /// The app on the canvas, not one measuring for it.
    wake: Mutex<Option<Arc<dyn Wake>>>,
}

/// One page per module, because rndr's canvas runner is one per module.
pub static PAGE: Page = Page {
    scroll: AtomicU32::new(0),
    height: AtomicU32::new(0),
    paints: AtomicU32::new(0),
    moving: AtomicU32::new(0),
    next: AtomicBool::new(false),
    go: Mutex::new(Vec::new()),
    wake: Mutex::new(None),
};

fn points(bits: &AtomicU32) -> f32 {
    f32::from_bits(bits.load(Ordering::Relaxed))
}

/// What is behind the page while it opens.
struct Paper;
impl Component for Paper {}

/// What this app keeps between frames.
#[derive(Default)]
struct Site {
    engine: Option<Arc<PageText>>,
    /// Panels that have opened.
    opened: HashSet<Entity>,
    /// The reader picked a syntax, so the board stops changing on its own.
    picked: bool,
    syntax: String,
    /// The window size and scroll last seen, and frames left to lay them out
    /// in: styles read the size of the frame before, text the width of the
    /// one before that, and panels open by where the last frame put them.
    view: Option<[f32; 3]>,
    settle: u8,
}

/// The program as this app mounts it. Links become absolute, the only kind
/// rndr opens. Markdown becomes text: rndr's markdown is a scrollport with no
/// height of its own, and this page only uses it for paragraphs with
/// `code`, which [`mark_code`] draws.
fn program(origin: &str) -> String {
    PROGRAM
        .replace("href: \"/", &format!("href: \"{origin}/"))
        .replace("Markdown(content:", "Text(content:")
}

/// The page as an app that shapes text with `engine`.
///
/// # Errors
///
/// The compiler's or the projector's message when the program does not mount.
pub fn app(engine: Arc<PageText>, origin: &str) -> Result<App, String> {
    let mut app = App::new();
    install(&mut app);
    let world = app.world_mut();
    world.insert_resource(Arc::clone(&engine) as Arc<dyn TextEngine>);
    world.insert_resource(WindowConfig {
        title: "Grapheme".into(),
        ..WindowConfig::default()
    });
    world.insert_resource(Site {
        engine: Some(engine),
        ..Site::default()
    });
    let column = || Layout {
        width: Size::Fill,
        height: Size::Fill,
        ..Layout::column()
    };
    // The page opens over a sheet of its own paper. A WebGL2 canvas is never
    // see-through, so the HTML can't be what shows between the slats.
    let sheet = world.spawn((Paper, column()));
    let root = world.spawn((column(),));
    set_parent(world, root, sheet);
    GraphemeSurface::builder()
        .browser_effects(grapheme_ui::browser::headless_effects())
        .mount(app.world_mut(), root, &program(origin), Some("LandingApp"))
        .and_then(|surface| surface.drive(&mut app))
        .map_err(|error| error.to_string())?;
    enter(app.world_mut(), root, blinds(0.7));
    app.add_system(Schedule::Update, follow_links);
    app.add_system(Schedule::Update, next_syntax);
    app.add_system(Schedule::PostUpdate, track);
    // After grapheme-ui's own, which are in place since `install`.
    app.add_system(Schedule::Layout, fit);
    app.add_system(Schedule::Render, |_| {
        PAGE.paints.fetch_add(1, Ordering::Relaxed);
    });
    Ok(app)
}

/// Lay the page out at each of `widths` and list the glyphs it needs.
///
/// # Errors
///
/// As [`app`].
pub fn asks(widths: &[f32], height: f32) -> Result<Vec<Ask>, String> {
    let engine = Arc::new(PageText::recording());
    for width in widths {
        let mut app = app(Arc::clone(&engine), "")?;
        app.world_mut().insert_resource(Viewport {
            width: *width,
            height,
            ..Viewport::default()
        });
        // The styles read the viewport of the frame before.
        app.update();
        app.update();
    }
    Ok(engine.asks())
}

fn follow_links(world: &mut World) {
    let urls = take_url_requests(world);
    if let (false, Ok(mut go)) = (urls.is_empty(), PAGE.go.lock()) {
        go.extend(urls);
    }
}

/// Show the syntax after the current one, if the page asked and the board is
/// in view.
fn next_syntax(world: &mut World) {
    if !PAGE.next.swap(false, Ordering::Relaxed)
        || world.resource::<Site>().is_none_or(|s| s.picked)
    {
        return;
    }
    let height = world.resource::<Viewport>().map_or(0.0, |v| v.height);
    let result = with_driven_surface(world, |surface, world| {
        let board = surface
            .projected_nodes(world)
            .into_iter()
            .find(|n| n.key.ends_with("/syntax_code"))?;
        let rect = world.get::<Rect>(board.entity)?;
        if rect.y + rect.h < 0.0 || rect.y > height {
            return None;
        }
        let shown = shown_syntax(surface, world)?;
        let ids: Vec<(String, String)> = surface
            .actions()
            .iter()
            .filter(|a| a.target == "ShowSyntax")
            .filter_map(|a| Some((a.bound_args.get("id")?.as_str()?.to_owned(), a.id.clone())))
            .collect();
        let at = ids.iter().position(|(name, _)| *name == shown)?;
        let (name, id) = &ids[(at + 1) % ids.len()];
        surface.invoke_action(world, id).ok()?;
        Some(name.clone())
    });
    if let (Ok(Some(name)), Some(site)) = (result, world.resource_mut::<Site>()) {
        site.syntax = name;
    }
}

/// Which syntax the board's text is.
fn shown_syntax(surface: &GraphemeSurface, world: &World) -> Option<String> {
    let nodes = surface.projected_nodes(world);
    let board = nodes
        .iter()
        .find(|n| n.key.ends_with("/syntax_code"))?
        .entity;
    let shown = labels(world, board)
        .into_iter()
        .find_map(|l| world.get::<Label>(l))?;
    let card = surface.actions().iter().find(|a| {
        a.target == "ShowSyntax"
            && a.bound_args.get("code").and_then(|c| c.as_str()) == Some(&shown.text)
    })?;
    Some(card.bound_args.get("id")?.as_str()?.to_owned())
}

/// Take off a shutter that has opened. Left on, it still has its whole panel
/// drawn into a layer of its own in every frame.
fn drop_opened(world: &mut World) {
    for entity in world.entities_with::<Wipe>() {
        if world.get::<Wipe>(entity).is_some_and(|w| w.amount <= 0.0) {
            world.remove::<Wipe>(entity);
            if world.get::<Opacity>(entity).is_some_and(|o| o.0 >= 1.0) {
                world.remove::<Opacity>(entity);
            }
        }
    }
}

/// Everything that follows the program's own update: scroll, flaps, panels.
fn track(world: &mut World) {
    if let Ok(mut wake) = PAGE.wake.lock() {
        *wake = Some(frame_wake(world));
    }
    let Some(mut site) = world.resource_mut::<Site>().map(std::mem::take) else {
        return;
    };
    let seen = with_driven_surface(world, |surface, world| {
        (
            surface.projected_nodes(world),
            shown_syntax(surface, world).unwrap_or_default(),
        )
    });
    drop_opened(world);
    let mut busy = PAGE.paints.load(Ordering::Relaxed) < 2;
    let view = world
        .resource::<Viewport>()
        .map(|v| [v.width, v.height, points(&PAGE.scroll)]);
    if site.view != view {
        site.view = view;
        site.settle = SETTLE;
    }
    busy |= site.settle > 0;
    site.settle = site.settle.saturating_sub(1);
    if let Ok((nodes, syntax)) = seen {
        site.picked |= !site.syntax.is_empty() && site.syntax != syntax;
        site.syntax = syntax;
        let ran = just_ran(world);
        for node in &nodes {
            let traced = TRACES.iter().any(|part| node.key.contains(part));
            if traced || FLAPS.iter().any(|end| node.key.ends_with(end)) {
                let rolls = traced && ran.iter().any(|section| node.key.contains(section));
                for label in labels(world, node.entity) {
                    // grapheme-ui resets it with the text, and the flap needs it.
                    size_text(world, label);
                    if !world.has::<Flap>(label) {
                        world.insert(label, Flap::new(CARDS));
                    }
                    if let (true, Some(flap)) = (rolls, world.get_mut::<Flap>(label)) {
                        flap.roll();
                    }
                }
            }
            if PANELS.iter().any(|end| node.key.ends_with(end)) {
                open(world, node.entity, &mut site.opened);
            }
        }
        let paper = nodes
            .iter()
            .find(|n| n.key.ends_with("LandingView/shell"))
            .and_then(|n| world.get::<Color>(n.entity).copied());
        if let Some(paper) = paper {
            for sheet in world.entities_with::<Paper>() {
                world.insert(sheet, paper);
            }
        }
        if let Some(page) = nodes.iter().find(|n| world.has::<Scroll>(n.entity)) {
            // The document has a scrollbar already.
            world.insert(page.entity, NoScrollIndicator);
            follow_scroll(world, page.entity);
        }
    }
    let now = world
        .resource::<Time>()
        .map_or(0.0, |t| t.now.as_secs_f64());
    if let Some(engine) = &site.engine {
        busy |= flap::drive(world, engine, now);
    }
    let moving: usize = world
        .entities_with::<Flap>()
        .into_iter()
        .filter_map(|e| world.get::<Flap>(e))
        .map(|f| f.moving(now))
        .sum();
    PAGE.moving.store(moving as u32, Ordering::Relaxed);
    world.insert_resource(site);
    if busy {
        frame_wake(world).wake();
    }
}

/// Fit labels the way the HTML does. rndr insets every label like a list row;
/// here the program's own padding and margins are the spacing. A link also
/// keeps its own width in a column that stretches what is in it.
fn fit(world: &mut World) {
    center_buttons(world);
    for label in world.entities_with::<Label>() {
        mark_code(world, label);
        size_text(world, label);
        // grapheme-ui keeps both on the label, where rndr lays out neither.
        let even = world.get::<Layout>(label).map_or(0.0, |l| l.padding);
        let [inset_x, inset_y] = world.get::<Padding>(label).map_or([even; 2], |p| {
            [(p.left + p.right) * 0.5, (p.top + p.bottom) * 0.5]
        });
        world.insert(
            label,
            LabelBox {
                inset_x,
                inset_y,
                min_height: 0.0,
            },
        );
        world.insert(label, RetainLabelBox);
        let stretched = world
            .get::<AccessMark>(label)
            .is_some_and(|mark| mark.0 == AccessRole::Link)
            && world.get::<Parent>(label).is_some_and(|parent| {
                world
                    .get::<Layout>(parent.entity)
                    .is_some_and(|l| l.axis == Axis::Column)
                    && world
                        .get::<Align>(parent.entity)
                        .is_none_or(|a| a.items == Items::Stretch)
            });
        if stretched {
            world.insert(label, AlignSelf(Items::Start));
        }
    }
    for root in world.entities_with::<Layout>() {
        if !world.has::<Parent>(root) {
            fill_stretched(world, root);
        }
    }
}

/// Put a button's face in the middle of its hit target, which is taller.
fn center_buttons(world: &mut World) {
    for entity in world.entities_with::<Button>() {
        world.insert(
            entity,
            Align {
                justify: Justify::Center,
                items: Items::Center,
            },
        );
    }
}

/// A node that fills only because its parent stretches it.
struct Stretched;
impl Component for Stretched {}

/// Make what a column stretches fill it, from `entity` down. rndr sizes a
/// stretched node before it knows the width it will get, so text that wraps
/// inside one is given too little height.
fn fill_stretched(world: &mut World, entity: Entity) {
    let stretches = world
        .get::<Layout>(entity)
        .is_some_and(|l| l.axis == Axis::Column && l.width != Size::Hug)
        && world
            .get::<Align>(entity)
            .is_some_and(|a| a.items == Items::Stretch);
    for child in children_of(world, entity) {
        let fills = stretches && !world.has::<AlignSelf>(child);
        let was = world.has::<Stretched>(child);
        if let Some(layout) = world.get_mut::<Layout>(child) {
            if fills && layout.width == Size::Hug {
                layout.width = Size::Fill;
                world.insert(child, Stretched);
            } else if was && !fills {
                if layout.width == Size::Fill {
                    layout.width = Size::Hug;
                }
                world.remove::<Stretched>(child);
            }
        }
        fill_stretched(world, child);
    }
}

/// Byte ranges of the `code` in a label.
struct Marked(Vec<(usize, usize)>);
impl Component for Marked {}

/// Set the text between backticks in the code face, without the backticks.
fn mark_code(world: &mut World, label: Entity) {
    let Some(text) = world.get::<Label>(label) else {
        return;
    };
    let ink = text.color.unwrap_or(Color::rgb(0.5, 0.5, 0.5));
    if text.text.contains('`') {
        let mut plain = String::new();
        let mut code = Vec::new();
        for (i, part) in text.text.split('`').enumerate() {
            if i % 2 == 1 {
                code.push((plain.len(), plain.len() + part.len()));
            }
            plain.push_str(part);
        }
        if let Some(label) = world.get_mut::<Label>(label) {
            label.text = plain;
        }
        if !world.has::<TextStyle>(label) {
            world.insert(label, TextStyle::default());
        }
        world.insert(label, Marked(code));
    }
    // Every frame: the ink follows the theme, and grapheme-ui writes a link's
    // spans over any it finds when it repaints.
    let runs = world.get::<Marked>(label).map(|Marked(code)| {
        code.iter()
            .map(|&(start, end)| TextSpan {
                family: Some("monospace".into()),
                highlight: Some(ink.with_alpha(0.12)),
                ..TextSpan::new(start, end, ink)
            })
            .collect()
    });
    if let Some(runs) = runs {
        world.insert(label, Spans { runs });
    }
}

/// Code blocks and the paragraphs with `code` in them at the HTML's sizes,
/// and wrapped as it wraps them.
fn size_text(world: &mut World, label: Entity) {
    let code = world
        .get::<AccessMark>(label)
        .is_some_and(|mark| mark.0 == AccessRole::Code);
    let size = match (code, world.has::<Marked>(label)) {
        (true, _) => CODE,
        (_, true) => PARAGRAPH,
        _ => return,
    };
    if let Some(style) = world.get_mut::<TextStyle>(label) {
        (style.size, style.line_height) = size;
    }
    if let Some(label) = world.get_mut::<Label>(label) {
        label.overflow = TextOverflow::Wrap;
    }
}

/// The sections whose program finished a run in this frame.
fn just_ran(world: &World) -> Vec<&'static str> {
    let commits = world
        .resource::<DrainStatus>()
        .map_or(&[][..], |status| &status.commits);
    [
        ("hero_runs", "section_release"),
        ("refusal_runs", "section_refusal"),
    ]
    .into_iter()
    .filter(|(count, _)| {
        commits
            .iter()
            .filter_map(|c| c.committed.as_ref())
            .any(|r| r.diff.contains_key(*count))
    })
    .map(|(_, section)| section)
    .collect()
}

/// Every label at or under `entity`.
fn labels(world: &World, entity: Entity) -> Vec<Entity> {
    let mut out = Vec::new();
    let mut left = vec![entity];
    while let Some(entity) = left.pop() {
        if world.has::<Label>(entity) {
            out.push(entity);
        }
        left.extend(children_of(world, entity));
    }
    out
}

/// Keep a panel shut until it is in view, then open its slats.
fn open(world: &mut World, panel: Entity, opened: &mut HashSet<Entity>) {
    if opened.contains(&panel) {
        return;
    }
    let edge = world.resource::<Viewport>().map_or(0.0, |v| v.height) - PEEK;
    match world.get::<Rect>(panel).copied() {
        Some(rect) if rect.h > 0.0 && rect.y < edge => {
            opened.insert(panel);
            enter(world, panel, blinds(0.6));
        }
        _ if !world.has::<Wipe>(panel) => world.insert(
            panel,
            Wipe::new(
                WipePattern::Blinds {
                    count: SLATS,
                    angle: std::f32::consts::FRAC_PI_2,
                },
                1.0,
            ),
        ),
        _ => {}
    }
}

fn follow_scroll(world: &mut World, page: Entity) {
    let tall: f32 = children_of(world, page)
        .into_iter()
        .filter_map(|child| world.get::<Rect>(child))
        .map(|rect| rect.h)
        .sum();
    PAGE.height.store(tall.to_bits(), Ordering::Relaxed);
    if let Some(scroll) = world.get_mut::<Scroll>(page) {
        scroll.offset = [0.0, -points(&PAGE.scroll)];
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use super::*;
    use wasm_bindgen::prelude::*;

    /// JSON of the faces and characters to rasterise for a window this size.
    #[wasm_bindgen]
    pub fn asks(widths: Vec<f32>, height: f32) -> Result<String, JsValue> {
        console_error_panic_hook::set_once();
        let asks = super::asks(&widths, height).map_err(|e| JsValue::from_str(&e))?;
        serde_json::to_string(&asks).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    /// Draw the page on `<canvas id="rndr">` with the glyphs of `sheet`.
    #[wasm_bindgen]
    pub fn start(sheet: &str, coverage: Vec<u8>, origin: &str) -> Result<(), JsValue> {
        let sheet: Sheet =
            serde_json::from_str(sheet).map_err(|e| JsValue::from_str(&e.to_string()))?;
        let engine = PageText::new(sheet, coverage)
            .ok_or_else(|| JsValue::from_str("the atlas is not the size it says"))?;
        // The recording ran frames of its own.
        PAGE.paints.store(0, Ordering::Relaxed);
        rndr_render::run(app(Arc::new(engine), origin).map_err(|e| JsValue::from_str(&e))?);
        Ok(())
    }

    fn wake() {
        if let Ok(wake) = PAGE.wake.lock()
            && let Some(wake) = &*wake
        {
            wake.wake();
        }
    }

    /// The document is scrolled to `y` points.
    #[wasm_bindgen]
    pub fn scroll_to(y: f32) {
        PAGE.scroll.store(y.to_bits(), Ordering::Relaxed);
        wake();
    }

    /// Show the next syntax, unless the reader picked one.
    #[wasm_bindgen]
    pub fn next_syntax() {
        PAGE.next.store(true, Ordering::Relaxed);
        wake();
    }

    /// Height of the whole page in points.
    #[wasm_bindgen]
    pub fn height() -> f32 {
        points(&PAGE.height)
    }

    /// The link followed since the last call, if any.
    #[wasm_bindgen]
    pub fn take_link() -> Option<String> {
        PAGE.go.lock().ok().and_then(|mut go| go.pop())
    }

    /// Frames painted so far.
    #[wasm_bindgen]
    pub fn paints() -> u32 {
        PAGE.paints.load(Ordering::Relaxed)
    }

    /// Characters turning in the last frame.
    #[wasm_bindgen]
    pub fn moving() -> u32 {
        PAGE.moving.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(width: f32) -> App {
        let mut app = app(Arc::new(PageText::recording()), "https://x.test").expect("mounts");
        app.world_mut().insert_resource(Viewport {
            width,
            height: 800.0,
            ..Viewport::default()
        });
        for _ in 0..4 {
            app.update();
        }
        app
    }

    fn rects(app: &mut App) -> Vec<(String, Option<Rect>, Entity)> {
        let nodes =
            with_driven_surface(app.world_mut(), |s, w| s.projected_nodes(w)).expect("driven");
        nodes
            .into_iter()
            .map(|n| (n.key, app.world().get::<Rect>(n.entity).copied(), n.entity))
            .collect()
    }

    fn rect(app: &mut App, end: &str) -> Rect {
        rects(app)
            .into_iter()
            .find(|(key, ..)| key.ends_with(end))
            .and_then(|(_, rect, _)| rect)
            .unwrap_or_else(|| panic!("no node ends with {end}"))
    }

    /// The host finds nodes by key, so a rename in the program must fail here.
    #[test]
    fn the_program_has_the_nodes_this_host_animates() {
        let mut app = page(1280.0);
        let nodes = rects(&mut app);
        for part in FLAPS.iter().chain(PANELS).chain(TRACES) {
            assert!(nodes.iter().any(|(key, ..)| key.contains(part)), "{part}");
        }
        assert!(points(&PAGE.height) > 2000.0);
    }

    #[test]
    fn long_text_wraps_and_markdown_has_height() {
        let mut app = page(1280.0);
        assert!(rect(&mut app, "section_hero/lede").h > 80.0);
        let detail = rects(&mut app)
            .into_iter()
            .find(|(key, ..)| key.ends_with("section_platform/content/body/copy/detail"))
            .expect("detail");
        assert!(detail.1.expect("laid out").h > 60.0);
        let world = app.world();
        let label = labels(world, detail.2)[0];
        assert!(!world.get::<Label>(label).expect("text").text.contains('`'));
        assert!(
            world
                .get::<Spans>(label)
                .expect("code")
                .runs
                .iter()
                .all(|r| r.highlight.is_some())
        );
    }

    /// Every node ends inside its parent, so nothing is cut or overlapped.
    #[test]
    fn wrapped_text_makes_its_parents_taller() {
        for width in [390.0, 1280.0] {
            let mut app = page(width);
            for (key, _, entity) in rects(&mut app) {
                let world = app.world();
                let mut left = vec![entity];
                while let Some(at) = left.pop() {
                    for child in children_of(world, at) {
                        let (Some(outer), Some(inner)) =
                            (world.get::<Rect>(at), world.get::<Rect>(child))
                        else {
                            continue;
                        };
                        if !world.has::<Scroll>(at) && inner.h > 0.0 {
                            assert!(
                                inner.y + inner.h <= outer.y + outer.h + 1.0,
                                "{width} {key} {outer:?} {inner:?}"
                            );
                        }
                        left.push(child);
                    }
                }
            }
        }
    }

    #[test]
    fn a_flip_starts_from_the_text_as_it_was_drawn() {
        for width in [390.0, 1280.0] {
            let mut app = page(width);
            let board = rects(&mut app)
                .into_iter()
                .find(|(key, ..)| key.ends_with("/syntax_code"))
                .expect("board")
                .2;
            let label = labels(app.world(), board)[0];
            let flap = app.world().get::<Flap>(label).expect("flap");
            assert_eq!(flap.fit()[0], CODE.0, "{width}");
            assert!(flap.fit()[2] < width, "wraps where the board does");
        }
    }

    #[test]
    fn an_open_shutter_leaves_nothing_to_draw() {
        let mut app = page(1280.0);
        let panel = rects(&mut app)
            .into_iter()
            .find(|(key, ..)| key.ends_with(PANELS[0]))
            .expect("panel")
            .2;
        let shut = |app: &App| {
            app.world()
                .entities_with::<Wipe>()
                .iter()
                .any(|e| *e == panel || !app.world().has::<Parent>(*e))
        };
        for _ in 0..80 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            app.update();
        }
        assert!(!shut(&app));
        // The panels below the window stay shut.
        assert_eq!(app.world().entities_with::<Wipe>().len(), 2);
    }

    #[test]
    fn nothing_is_wider_than_a_phone() {
        let mut app = page(375.0);
        for (key, rect, _) in rects(&mut app) {
            if let Some(rect) = rect {
                assert!(rect.x >= -0.5 && rect.x + rect.w <= 375.5, "{key} {rect:?}");
            }
        }
    }
}
