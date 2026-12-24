//! Native `CodeEditor` projection: multiline [`Buffer`] + [`Editor`],
//! synced line-number [`Gutter`], live syntax-highlighted [`Spans`], and
//! `Ctrl+Enter` / `Cmd+Enter` submit routing.

use rndr_core::{
    App, Border, Buffer, CapturesKeys, CodePalette, Color, Component, Editor, Entity, Focus,
    Focusable, Gutter, Input, Key, Label, Layout, LogicalKey, NamedKey, Placeholder, Schedule,
    Semantics, Size, Spans, Submitted, TextChanged, TextStyle, World, despawn, events, send,
    set_parent,
};
use rndr_ui::{Appearance, Token, UiTheme};
use rndr_view::{ProjectCtx, Projected, PropSlot, RoutedEvent, ViewError, ViewNode};

const EDITOR_FONT_SIZE: f32 = 13.0;

struct CodeEditorInstalled;

/// Projected root marker for a `CodeEditor` node.
///
/// Tracks the child [`Editor`] body and [`Gutter`] entities plus the last
/// synced document text and theme colors so edits in `Buffer` emit
/// [`TextChanged`] and refresh syntax [`Spans`] without clobbering caret state.
#[derive(Clone, Debug)]
pub(crate) struct CodeEditorHost {
    pub(crate) body: Entity,
    pub(crate) gutter: Entity,
    language: String,
    last_text: String,
    theme_key: (Color, Color, Color),
}
impl Component for CodeEditorHost {}

/// Marker on the focusable [`Editor`] body child pointing back to the projected root.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CodeEditorBody {
    pub(crate) root: Entity,
}
impl Component for CodeEditorBody {}

/// Register `CodeEditor` submit-chord and buffer-sync systems. Idempotent.
pub(crate) fn install(app: &mut App) {
    if app.world().has_resource::<CodeEditorInstalled>() {
        return;
    }
    app.world_mut().insert_resource(CodeEditorInstalled);
    app.add_system_front(Schedule::Input, capture_code_editor_submit);
    app.add_system(Schedule::PostUpdate, sync_code_editors);
}

pub(crate) fn project_code_editor(
    ctx: &mut ProjectCtx<'_>,
    parent: Entity,
    node: &dyn ViewNode,
) -> Result<Projected, ViewError> {
    let value = prop_text(node, "value");
    let language = prop_text(node, "language");
    let colors = editor_colors(ctx.world);
    let theme_key = colors.key();

    let root = ctx.world.spawn((
        Layout {
            width: Size::Fill,
            height: Size::Hug,
            min_width: 240.0,
            min_height: 160.0,
            padding: 0.0,
            gap: 0.0,
            ..Layout::row()
        },
        colors.bg,
        Border {
            color: colors.border,
            width: 1.0,
        },
    ));
    set_parent(ctx.world, root, parent);

    let gutter = ctx.world.spawn((
        Layout {
            width: Size::Hug,
            height: Size::Fill,
            min_width: 40.0,
            min_height: 120.0,
            padding: 10.0,
            ..Layout::column()
        },
        Gutter,
        Label::new("1").with_color(colors.gutter),
        mono_style(),
    ));
    set_parent(ctx.world, gutter, root);

    let spans = crate::syntax::spans(&value, &language, &colors.syntax);
    let body = spawn_body(ctx.world, root, &value, colors.ink, spans);

    ctx.world.insert(
        root,
        CodeEditorHost {
            body,
            gutter,
            language,
            last_text: value,
            theme_key,
        },
    );
    finish_body(ctx.world, body, node);
    Ok(Projected {
        root,
        content: root,
    })
}

pub(crate) fn update_code_editor(
    ctx: &mut ProjectCtx<'_>,
    entity: Entity,
    node: &dyn ViewNode,
) -> Result<(), ViewError> {
    let Some(host) = ctx.world.get::<CodeEditorHost>(entity).cloned() else {
        return Ok(());
    };
    let value = prop_text(node, "value");
    let language = prop_text(node, "language");
    let current = ctx
        .world
        .get::<Buffer>(host.body)
        .map(Buffer::text)
        .unwrap_or_default();
    let text_changed = value != current;
    let language_changed = language != host.language;

    let mut body = host.body;
    if text_changed {
        let colors = editor_colors(ctx.world);
        let spans = crate::syntax::spans(&value, &language, &colors.syntax);
        let was_focused =
            ctx.world.resource::<Focus>().and_then(|focus| focus.entity) == Some(host.body);
        // Despawning the body clears rndr_core's private EditHistory so undo
        // cannot replay byte ranges from the previous document.
        despawn(ctx.world, host.body);
        body = spawn_body(ctx.world, entity, &value, colors.ink, spans);
        if was_focused {
            ctx.world.insert_resource(Focus { entity: Some(body) });
        }
        if let Some(host_mut) = ctx.world.get_mut::<CodeEditorHost>(entity) {
            host_mut.body = body;
            host_mut.language = language;
            host_mut.last_text = value;
            host_mut.theme_key = colors.key();
        }
    } else if language_changed {
        let colors = editor_colors(ctx.world);
        let spans = crate::syntax::spans(&value, &language, &colors.syntax);
        ctx.world.insert(body, Spans { runs: spans });
        if let Some(host_mut) = ctx.world.get_mut::<CodeEditorHost>(entity) {
            host_mut.language = language;
            host_mut.last_text = value;
            host_mut.theme_key = colors.key();
        }
    }
    finish_body(ctx.world, body, node);
    Ok(())
}

fn spawn_body(
    world: &mut World,
    root: Entity,
    value: &str,
    ink: Color,
    spans: Vec<rndr_core::TextSpan>,
) -> Entity {
    let body = world.spawn((
        Layout {
            width: Size::Fill,
            height: Size::Fill,
            min_width: 180.0,
            min_height: 120.0,
            padding: 10.0,
            ..Layout::column()
        },
        Buffer::from_str(value),
        Editor::default(),
        Label::new("").with_color(ink),
        Spans { runs: spans },
        mono_style(),
    ));
    world.insert(body, Focusable);
    world.insert(body, CapturesKeys);
    world.insert(body, CodeEditorBody { root });
    set_parent(world, body, root);
    body
}

/// Drain [`Submitted`] events for `CodeEditor`'s `on submit` handler.
pub(crate) fn drain_submitted(world: &World) -> Vec<RoutedEvent> {
    events::<Submitted>(world)
        .iter()
        .map(|event| RoutedEvent {
            source: "Submitted",
            event: "submit",
            entity: event.entity,
            payload: Vec::new(),
        })
        .collect()
}

/// Resolve a projected entity to its focusable body if it is a `CodeEditor`.
pub(crate) fn focus_target(world: &World, entity: Entity) -> Entity {
    world
        .get::<CodeEditorHost>(entity)
        .map_or(entity, |host| host.body)
}

fn finish_body(world: &mut World, body: Entity, node: &dyn ViewNode) {
    let placeholder = prop_text(node, "placeholder");
    if placeholder.is_empty() {
        world.remove::<Placeholder>(body);
    } else {
        world.insert(body, Placeholder::new(placeholder));
    }
    let label = prop_text(node, "label");
    let name = if label.trim().is_empty() {
        "Code editor".to_string()
    } else {
        label
    };
    world.insert(
        body,
        Semantics {
            name: Some(name),
            description: String::new(),
            readonly: false,
        },
    );
}

fn capture_code_editor_submit(world: &mut World) {
    let Some(focused) = world.resource::<Focus>().and_then(|focus| focus.entity) else {
        return;
    };
    let Some(root) = world.get::<CodeEditorBody>(focused).map(|body| body.root) else {
        return;
    };
    let mut submitted = false;
    if let Some(input) = world.resource_mut::<Input>() {
        input.keys.retain(|key| {
            let is_submit = !key.released
                && !key.repeat
                && key.logical == LogicalKey::Named(NamedKey::Enter)
                && (key.modifiers.ctrl || key.modifiers.super_key);
            if is_submit {
                submitted = true;
                false
            } else {
                true
            }
        });
        if submitted && input.key == Some(Key::Enter) {
            input.key = None;
        }
    }
    if submitted {
        let text = world
            .get::<Buffer>(focused)
            .map(Buffer::text)
            .unwrap_or_default();
        send(world, Submitted { entity: root, text });
    }
}

fn sync_code_editors(world: &mut World) {
    let hosts = world.entities_with::<CodeEditorHost>();
    if hosts.is_empty() {
        return;
    }
    let colors = editor_colors(world);
    let theme_key = colors.key();

    for root in hosts {
        let Some(host) = world.get::<CodeEditorHost>(root).cloned() else {
            continue;
        };
        if !world.is_alive(host.body) {
            continue;
        }
        let current = world
            .get::<Buffer>(host.body)
            .map(Buffer::text)
            .unwrap_or_default();
        let text_changed = current != host.last_text;
        let theme_changed = theme_key != host.theme_key;

        if text_changed || theme_changed {
            let spans = crate::syntax::spans(&current, &host.language, &colors.syntax);
            world.insert(host.body, Spans { runs: spans });
        }
        if theme_changed {
            if !world.has::<crate::style::ThemedFill>(root) {
                world.insert(root, colors.bg);
            }
            if !crate::style::has_authored_border(world, root) {
                world.insert(
                    root,
                    Border {
                        color: colors.border,
                        width: 1.0,
                    },
                );
            }
            if let Some(label) = world.get_mut::<Label>(host.body) {
                label.color = Some(colors.ink);
            }
            if let Some(label) = world.get_mut::<Label>(host.gutter) {
                label.color = Some(colors.gutter);
            }
        }
        if text_changed {
            send(
                world,
                TextChanged {
                    entity: root,
                    text: current.clone(),
                },
            );
        }
        if (text_changed || theme_changed)
            && let Some(host_mut) = world.get_mut::<CodeEditorHost>(root)
        {
            host_mut.last_text = current;
            host_mut.theme_key = theme_key;
        }
    }
}

struct EditorColors {
    bg: Color,
    border: Color,
    ink: Color,
    gutter: Color,
    syntax: CodePalette,
}

impl EditorColors {
    fn key(&self) -> (Color, Color, Color) {
        (self.bg, self.ink, self.gutter)
    }
}

fn editor_colors(world: &World) -> EditorColors {
    let theme = world.resource::<UiTheme>().cloned().unwrap_or_default();
    let dark = theme.appearance == Appearance::Dark;
    let syntax = if dark {
        CodePalette {
            keyword: Color::rgb(0.56, 0.78, 0.98),
            type_name: Color::rgb(0.49, 0.87, 0.74),
            function: Color::rgb(0.95, 0.82, 0.50),
            string: Color::rgb(0.66, 0.86, 0.56),
            number: Color::rgb(0.94, 0.67, 0.48),
            comment: Color::rgb(0.54, 0.59, 0.65),
            meta: Color::rgb(0.82, 0.64, 0.96),
            deleted: Color::rgb(0.95, 0.50, 0.52),
        }
    } else {
        CodePalette {
            keyword: Color::rgb(0.11, 0.36, 0.68),
            type_name: Color::rgb(0.09, 0.48, 0.42),
            function: Color::rgb(0.56, 0.34, 0.08),
            string: Color::rgb(0.16, 0.47, 0.22),
            number: Color::rgb(0.68, 0.25, 0.14),
            comment: Color::rgb(0.46, 0.50, 0.56),
            meta: Color::rgb(0.48, 0.22, 0.64),
            deleted: Color::rgb(0.75, 0.18, 0.20),
        }
    };
    EditorColors {
        bg: theme.color(Token::Content),
        border: theme.color(Token::SubtleStroke),
        ink: theme.color(Token::Text),
        gutter: theme.color(Token::Secondary),
        syntax,
    }
}

fn mono_style() -> TextStyle {
    TextStyle {
        family: "monospace".to_string(),
        size: EDITOR_FONT_SIZE,
        ..TextStyle::default()
    }
}

fn prop_text(node: &dyn ViewNode, name: &str) -> String {
    match node.prop(name) {
        Some(PropSlot::Text(text)) => text.to_string(),
        _ => String::new(),
    }
}
