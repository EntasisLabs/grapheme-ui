//! Project an evaluated view tree onto rndr entities.
//!
//! Every element is an [`rndr_view::ElementAdapter`] in the surface registry.
//! The built-ins live there beside the rndr_view v0 widgets. The hot
//! path borrows each [`EvalNode`] as a [`rndr_view::ViewNode`]; it does not
//! build JSON.
//!
//! Button clicks are routed by entity (`EventRoute` source `ActionIntent`).
//! [`HostIntent::Command`] tokens are still written so a host that reads
//! `host_intent` keeps working. That token map is a compatibility shim.

use std::collections::{HashMap, HashSet};

use grapheme_runtime::{EvalNode, EvalTree, ViewAction};
use rndr_core::{
    AccessRole, Axis, Border, CapturesKeys, Children, CollectionAccess, Color, Entity, Focusable,
    Label, Layout, Parent, Placeholder, Semantics, Size, TextChanged, TextField, TextOverflow,
    World, children_of, despawn, events, set_parent,
};
use rndr_ui::controls::{Button, ButtonProps, ButtonVariant, HostIntent, host_intent};
use rndr_ui::{Token, Typography, UiPlugin, UiRecipe, UiStyle};
use rndr_view::{
    Diagnostic as ViewDiagnostic, ElementAdapter, EventRoute, PayloadField, PayloadValue,
    ProjectCtx, Projected, PropSlot, RoutedEvent, ViewError, ViewNode,
};

use crate::error::GraphemeUiError;
use crate::eval_view::EvalView;
use crate::registry::{self, AdapterRegistry};
use crate::style;
use crate::surface::{GraphemeNode, ProjectedNode};

/// Bookkeeping for one projected tree under a surface root.
pub(crate) struct Projection {
    /// Node key → widget root.
    pub entities: HashMap<String, Entity>,
    /// Node key → slot children are parented under. Equal to the root for leaves.
    content: HashMap<String, Entity>,
    /// Node key → stable UiId (unique under its parent for Button::mount).
    ui_ids: HashMap<String, u64>,
    /// Node key → catalog element projected there (`Button`, `Spacer`, …).
    /// View IR keys are positional, so a reload that inserts or removes an
    /// element can move a different kind of element onto a key.
    kinds: HashMap<String, String>,
    next_ui: u64,
    /// Deprecated compatibility shim: `HostIntent::Command` token → action id.
    ///
    /// Clicks are routed by entity. This map remains so a host that still
    /// reads the token keeps working until every built-in has migrated.
    pub commands: HashMap<u64, String>,
    next_cmd: u64,
    /// Host-chosen tokens from [`crate::GraphemeSurface::set_command`].
    preset_commands: HashMap<String, u64>,
    /// Widget root → (catalog event, action id) for this sync.
    event_actions: HashMap<Entity, Vec<(String, String)>>,
    /// Warnings from the latest projection. Fatal errors are returned.
    diagnostics: Vec<ViewDiagnostic>,
}

impl Projection {
    pub fn new() -> Self {
        Self {
            entities: HashMap::new(),
            content: HashMap::new(),
            ui_ids: HashMap::new(),
            kinds: HashMap::new(),
            next_ui: 1,
            commands: HashMap::new(),
            next_cmd: 1,
            preset_commands: HashMap::new(),
            event_actions: HashMap::new(),
            diagnostics: Vec::new(),
        }
    }

    /// Action id bound to `event` on `entity`, when this sync mounted one.
    pub(crate) fn action_for(&self, entity: Entity, event: &str) -> Option<String> {
        self.event_actions
            .get(&entity)?
            .iter()
            .find(|(name, _)| name == event)
            .map(|(_, id)| id.clone())
    }

    /// Remember a command token for `key`. The next sync writes it onto that
    /// button instead of allocating one. Clicks still route by entity.
    pub(crate) fn preset_command(&mut self, key: impl Into<String>, token: u64) {
        self.preset_commands.insert(key.into(), token);
    }

    /// Allocate the next shim token and remember which action it stands for.
    fn command_for(&mut self, action_id: &str) -> u64 {
        let cmd = self.next_cmd;
        self.next_cmd += 1;
        self.commands.insert(cmd, action_id.to_string());
        cmd
    }

    /// Token placed on the button at `key`. A preset wins; otherwise the next
    /// allocated token is recorded against `action_id`. `0` means no click.
    fn token_for(&mut self, key: &str, action_id: Option<&str>) -> u64 {
        if let Some(token) = self.preset_commands.get(key).copied() {
            if let Some(id) = action_id {
                self.commands.insert(token, id.to_string());
            }
            return token;
        }
        match action_id {
            Some(id) => self.command_for(id),
            None => 0,
        }
    }

    /// Forget `key` and every key under it, despawning their entities.
    fn evict_subtree(&mut self, world: &mut World, registry: &AdapterRegistry, key: &str) {
        let prefix = format!("{key}/");
        let keys: Vec<String> = self
            .entities
            .keys()
            .chain(self.ui_ids.keys())
            .chain(self.kinds.keys())
            .chain(self.content.keys())
            .filter(|k| k.as_str() == key || k.starts_with(&prefix))
            .cloned()
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        for k in keys {
            if let Some(entity) = self.entities.remove(&k) {
                self.fire_evict(world, registry, &k, entity);
            }
            self.content.remove(&k);
            self.ui_ids.remove(&k);
            self.kinds.remove(&k);
        }
    }

    fn fire_evict(
        &mut self,
        world: &mut World,
        registry: &AdapterRegistry,
        key: &str,
        entity: Entity,
    ) {
        if world.is_alive(entity)
            && let Some(kind) = self.kinds.get(key).cloned()
            && let Some(adapter) = registry.get(&kind)
        {
            let mut ctx = self.ctx(world, HostIntent::Command(0));
            (adapter.on_evict)(&mut ctx, entity);
        }
        if world.is_alive(entity) {
            despawn(world, entity);
        }
    }

    fn ctx<'a>(&'a mut self, world: &'a mut World, intent: HostIntent) -> ProjectCtx<'a> {
        ProjectCtx::new(
            world,
            &mut self.diagnostics,
            &mut self.ui_ids,
            &mut self.next_ui,
            intent,
        )
    }
}

/// Ensure `UiPlugin` is installed once on the app world.
pub fn ensure_ui_plugin(app: &mut rndr_core::App) {
    app.add_plugin(UiPlugin);
    crate::content::install(app);
}

/// Project `tree` under `parent`. Returns the projected root entity.
pub(crate) fn project_tree(
    world: &mut World,
    parent: Entity,
    tree: &EvalTree,
    actions: &[ViewAction],
    proj: &mut Projection,
    registry: &AdapterRegistry,
) -> Result<Entity, GraphemeUiError> {
    proj.commands.clear();
    proj.next_cmd = 1;
    proj.event_actions.clear();
    proj.diagnostics.clear();
    let mut seen = HashSet::new();
    let entity = {
        let mut walk = Walk {
            tree,
            actions,
            proj,
            registry,
            seen: &mut seen,
        };
        walk.node(world, parent, tree.root())?
    };
    // A Hug host slot (the surface root) would otherwise give `height: fill`
    // nothing to fill, and the clip would be empty. Pass fill up one level
    // so it reaches the viewport. Hug roots stay hug, which keeps an
    // unstyled counter the same size.
    if let (Some(child), Some(host)) = (
        world.get::<Layout>(entity).copied(),
        world.get::<Layout>(parent).copied(),
    ) {
        let mut host = host;
        if matches!(child.height, Size::Fill) {
            host.height = Size::Fill;
        }
        if matches!(child.width, Size::Fill) {
            host.width = Size::Fill;
        }
        world.insert(parent, host);
    }
    // Drop entities whose keys disappeared this revision.
    let stale: Vec<_> = proj
        .entities
        .keys()
        .filter(|k| !seen.contains(k.as_str()))
        .cloned()
        .collect();
    for key in stale {
        if let Some(entity) = proj.entities.remove(&key) {
            proj.fire_evict(world, registry, &key, entity);
        }
        proj.content.remove(&key);
        proj.ui_ids.remove(&key);
        proj.kinds.remove(&key);
    }
    Ok(entity)
}

struct Walk<'a> {
    tree: &'a EvalTree,
    actions: &'a [ViewAction],
    proj: &'a mut Projection,
    registry: &'a AdapterRegistry,
    seen: &'a mut HashSet<String>,
}

impl Walk<'_> {
    fn node(
        &mut self,
        world: &mut World,
        parent: Entity,
        node: &EvalNode,
    ) -> Result<Entity, GraphemeUiError> {
        let key = node.key(self.tree);
        if key.is_empty() {
            return Err(GraphemeUiError::Unsupported(
                "View IR node missing key".into(),
            ));
        }
        let key = key.to_string();
        self.seen.insert(key.clone());

        let kind = if let Some(prim) = node.prim(self.tree) {
            prim.to_string()
        } else if node.view_name(self.tree).is_some() {
            "Column".to_string()
        } else {
            return Err(GraphemeUiError::Unsupported(format!(
                "node '{key}' has neither $prim nor $view"
            )));
        };

        let Some(adapter) = self.registry.get(&kind) else {
            let names = self
                .registry
                .iter()
                .map(|adapter| adapter.catalog.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            return Err(GraphemeUiError::Unsupported(format!(
                "primitive '{kind}' is not registered. Known elements: {names}"
            )));
        };
        // Copy the bits the walker needs after the adapter borrow ends.
        let children_allowed = adapter.catalog.children;
        let project = adapter.project;
        let update = adapter.update;

        if self.proj.kinds.get(&key).is_some_and(|old| old != &kind) {
            self.proj.evict_subtree(world, self.registry, &key);
        }

        let click_id = event_action_id(self.tree, node, self.actions, &key, "click");
        let token = self.proj.token_for(&key, click_id.as_deref());
        let intent = HostIntent::Command(token);
        let existing = self
            .proj
            .entities
            .get(&key)
            .copied()
            .filter(|entity| world.is_alive(*entity));
        let existing_content = self.proj.content.get(&key).copied();

        let mounted = {
            let view = EvalView::new(self.tree, node);
            if let Some(root) = existing {
                let mut ctx = self.proj.ctx(world, intent);
                update(&mut ctx, root, &view).map_err(fail)?;
                let content = existing_content
                    .filter(|entity| ctx.world.is_alive(*entity))
                    .unwrap_or(root);
                Mounted { root, content }
            } else {
                let mut ctx = self.proj.ctx(world, intent);
                let projected = project(&mut ctx, parent, &view).map_err(fail)?;
                Mounted {
                    root: projected.root,
                    content: projected.content,
                }
            }
        };

        apply_style(world, self.tree, node, mounted.root, &kind)?;
        if kind == "Grid"
            && let Err(message) = crate::grid::install(world, self.tree, node, mounted.root)
        {
            self.proj.diagnostics.push(ViewDiagnostic {
                element: kind.clone(),
                key: node.key(self.tree).to_string(),
                prop: Some("columns".into()),
                message,
            });
        }
        let role = node
            .role(self.tree)
            .map(str::to_string)
            .or_else(|| Some(fallback_role(&kind).to_string()));
        world.insert(
            mounted.root,
            GraphemeNode {
                key: key.clone(),
                role,
            },
        );
        record_events(self.proj, mounted.root, self.tree, node);
        self.proj.entities.insert(key.clone(), mounted.root);
        self.proj.content.insert(key.clone(), mounted.content);
        self.proj.kinds.insert(key, kind.clone());

        if children_allowed {
            let child_ids: Vec<_> = node.children().to_vec();
            if !child_ids.is_empty() {
                let mut order = Vec::with_capacity(child_ids.len());
                for id in child_ids {
                    order.push(self.node(world, mounted.content, self.tree.node(id))?);
                }
                // `set_parent` appends a new child and leaves an existing one
                // where it is. An `if` that turns on, or a `for` whose keys
                // reorder, would otherwise paint in insertion order.
                order_children(world, mounted.content, &order);
                if kind == "Stack" {
                    style::pin_overlay(world, &order);
                }
                if kind == "Column" || kind == "Row" {
                    let themes = world
                        .resource::<crate::theme::ThemeBook>()
                        .cloned()
                        .unwrap_or_default();
                    let authored = style::read(
                        self.tree,
                        node.prop(self.tree, "style"),
                        &themes,
                        node.prop_str(self.tree, "role"),
                    )?;
                    fill_for_children(world, mounted.root, &order, authored.sizes());
                }
            }
        }
        Ok(mounted.root)
    }
}

/// A hugging Column or Row measures a `Fill` child as 0, so a Card alone in a
/// plain Column would lay out 0 wide. Let the group fill an axis when every
/// child fills it, unless `style` set that axis. A child with a size of its own
/// (a Button beside a Spacer) keeps the group hugging, so a hugging parent such
/// as a Card still measures it.
fn fill_for_children(
    world: &mut World,
    group: Entity,
    children: &[Entity],
    authored: (bool, bool),
) {
    let Some(mut layout) = world.get::<Layout>(group).copied() else {
        return;
    };
    let fills = |pick: fn(&Layout) -> Size| {
        !children.is_empty()
            && children.iter().all(|child| {
                world
                    .get::<Layout>(*child)
                    .is_some_and(|l| pick(l) == Size::Fill)
            })
    };
    let width = !authored.0 && layout.width == Size::Hug && fills(|l| l.width);
    let height = !authored.1 && layout.height == Size::Hug && fills(|l| l.height);
    if width {
        layout.width = Size::Fill;
    }
    if height {
        layout.height = Size::Fill;
    }
    if width || height {
        world.insert(group, layout);
    }
}

struct Mounted {
    root: Entity,
    content: Entity,
}

fn fail(err: ViewError) -> GraphemeUiError {
    GraphemeUiError::Unsupported(err.to_string())
}

fn fallback_role(kind: &str) -> &'static str {
    match kind {
        "Button" => "button",
        "Text" => "text",
        "TextField" | "CodeEditor" => "textbox",
        "Spacer" => "presentation",
        "Divider" => "separator",
        "Link" => "link",
        "Image" => "image",
        "Markdown" | "CodeBlock" => "text",
        _ => "group",
    }
}

fn record_events(proj: &mut Projection, entity: Entity, tree: &EvalTree, node: &EvalNode) {
    let mut bound = Vec::new();
    for (name, binding) in node.events.iter() {
        if let Some(id) = binding.action_id(tree) {
            bound.push((tree.resolve(name).to_string(), id.to_string()));
        }
    }
    if !bound.is_empty() {
        proj.event_actions.insert(entity, bound);
    }
}

fn apply_style(
    world: &mut World,
    tree: &EvalTree,
    node: &EvalNode,
    entity: Entity,
    kind: &str,
) -> Result<(), GraphemeUiError> {
    let themes = world
        .resource::<crate::theme::ThemeBook>()
        .cloned()
        .unwrap_or_default();
    let authored = style::read(
        tree,
        node.prop(tree, "style"),
        &themes,
        node.prop_str(tree, "role"),
    )?;
    if kind == "Button" {
        let enabled = node.prop_bool(tree, "enabled").unwrap_or(true);
        if let Some(label) = find_label(world, entity)
            && let Some(face) = style::button_face(world, label)
        {
            style::sync_button(world, entity, face, label, enabled, &authored);
        }
        return Ok(());
    }
    if kind == "Link" {
        style::sync_box(world, entity, &authored);
        style::sync_paint(world, entity, &authored);
        style::sync_text(world, entity, &authored);
        crate::content::refresh_link_ink(world, entity);
        return Ok(());
    }
    if matches!(
        kind,
        "Column"
            | "Row"
            | "Stack"
            | "Spacer"
            | "Text"
            | "TextField"
            | "CodeEditor"
            | "Divider"
            | "Scroll"
            | "Markdown"
            | "CodeBlock"
            | "Image"
            | "Grid"
    ) {
        style::sync_box(world, entity, &authored);
        style::sync_paint(world, entity, &authored);
        style::sync_text(world, entity, &authored);
    }
    Ok(())
}

fn find_label(world: &World, entity: Entity) -> Option<Entity> {
    for child in children_of(world, entity) {
        if world.get::<Label>(child).is_some() {
            return Some(child);
        }
        if let Some(found) = find_label(world, child) {
            return Some(found);
        }
    }
    None
}

/// Built-in adapters. `Text` and `Button` use the rndr-view v0
/// catalog entries and these projectors, so a screen that does not set `role`
/// or `variant` keeps its previous look. `Scroll`, `Link`, `Markdown`,
/// `CodeBlock`, and `Image` are appended from [`crate::content`].
///
/// These two projectors will be removed once rndr_view's projectors match
/// that look. Until then, last registration wins: `register_all` of the v0
/// bundle again replaces them.
pub(crate) fn builtin_adapters() -> Vec<ElementAdapter> {
    vec![
        adapter(
            registry::layout_element("Column"),
            project_group,
            update_group,
            vec![],
            evict_noop,
        ),
        adapter(
            registry::layout_element("Row"),
            project_group,
            update_group,
            vec![],
            evict_noop,
        ),
        adapter(
            registry::layout_element("Grid"),
            project_group,
            update_group,
            vec![],
            evict_noop,
        ),
        adapter(
            registry::layout_element("Stack"),
            project_group,
            update_group,
            vec![],
            evict_noop,
        ),
        adapter(
            registry::layout_element("Spacer"),
            project_spacer,
            update_spacer,
            vec![],
            evict_noop,
        ),
        adapter(
            registry::v0_element("Text"),
            project_text,
            update_text,
            vec![],
            evict_noop,
        ),
        adapter(
            registry::v0_element("Button"),
            project_button,
            update_button,
            vec![registry::route(
                "ActionIntent",
                "click",
                drain_button_clicks,
            )],
            evict_noop,
        ),
        adapter(
            registry::layout_element("TextField"),
            project_text_field,
            update_text_field,
            vec![registry::route("TextChanged", "change", drain_text_changed)],
            evict_noop,
        ),
        adapter(
            registry::layout_element("CodeEditor"),
            project_code_editor,
            update_code_editor,
            vec![registry::route("TextChanged", "change", drain_text_changed)],
            evict_noop,
        ),
        adapter(
            registry::divider_element(),
            project_divider,
            update_divider,
            vec![],
            evict_noop,
        ),
    ]
    .into_iter()
    .chain(crate::content::adapters())
    .collect()
}

fn adapter(
    catalog: rndr_view::CatalogElement,
    project: rndr_view::ProjectFn,
    update: rndr_view::UpdateFn,
    events: Vec<EventRoute>,
    on_evict: rndr_view::EvictFn,
) -> ElementAdapter {
    ElementAdapter {
        catalog,
        project,
        update,
        events,
        on_evict,
    }
}

fn evict_noop(_ctx: &mut ProjectCtx<'_>, _entity: Entity) {}

fn project_group(
    ctx: &mut ProjectCtx<'_>,
    parent: Entity,
    node: &dyn ViewNode,
) -> Result<Projected, ViewError> {
    let entity = ctx.world.spawn((group_layout(node),));
    set_parent(ctx.world, entity, parent);
    finish_group(ctx, entity, node);
    Ok(Projected {
        root: entity,
        content: entity,
    })
}

fn update_group(
    ctx: &mut ProjectCtx<'_>,
    entity: Entity,
    node: &dyn ViewNode,
) -> Result<(), ViewError> {
    if !ctx.world.is_alive(entity) {
        return Err(view_error(node, None, "the group entity is stale"));
    }
    finish_group(ctx, entity, node);
    Ok(())
}

fn finish_group(ctx: &mut ProjectCtx<'_>, entity: Entity, node: &dyn ViewNode) {
    ctx.world.insert(entity, group_layout(node));
    ctx.world.insert(
        entity,
        CollectionAccess {
            role: AccessRole::Group,
            expanded: None,
            level: None,
            parent: None,
            position: None,
            set_size: None,
            multiselect: false,
        },
    );
}

fn group_layout(node: &dyn ViewNode) -> Layout {
    let axis = if node.kind() == "Row" {
        Axis::Row
    } else {
        Axis::Column
    };
    Layout {
        axis,
        gap: gap_of(node),
        padding: 0.0,
        width: Size::Hug,
        height: Size::Hug,
        min_width: 0.0,
        min_height: 0.0,
    }
}

fn project_spacer(
    ctx: &mut ProjectCtx<'_>,
    parent: Entity,
    node: &dyn ViewNode,
) -> Result<Projected, ViewError> {
    let entity = ctx.world.spawn((spacer_layout(ctx.world, parent),));
    set_parent(ctx.world, entity, parent);
    let _ = node;
    Ok(leaf(entity))
}

fn update_spacer(
    ctx: &mut ProjectCtx<'_>,
    entity: Entity,
    node: &dyn ViewNode,
) -> Result<(), ViewError> {
    let parent = parent_of(ctx, node, entity)?;
    ctx.world.insert(entity, spacer_layout(ctx.world, parent));
    Ok(())
}

fn spacer_layout(world: &World, parent: Entity) -> Layout {
    match style::parent_axis(world, parent) {
        Axis::Row => Layout {
            width: Size::Fill,
            height: Size::Hug,
            ..Layout::row()
        },
        Axis::Column => Layout {
            width: Size::Hug,
            height: Size::Fill,
            ..Layout::column()
        },
    }
}

fn project_divider(
    ctx: &mut ProjectCtx<'_>,
    parent: Entity,
    node: &dyn ViewNode,
) -> Result<Projected, ViewError> {
    let layout = Layout {
        width: Size::Fill,
        height: Size::Hug,
        min_height: 1.0,
        ..Layout::column()
    };
    let entity = ctx.world.spawn((Label::new(divider_label(node)), layout));
    set_parent(ctx.world, entity, parent);
    Ok(leaf(entity))
}

fn update_divider(
    ctx: &mut ProjectCtx<'_>,
    entity: Entity,
    node: &dyn ViewNode,
) -> Result<(), ViewError> {
    if let Some(label) = ctx.world.get_mut::<Label>(entity) {
        label.text = divider_label(node);
    }
    Ok(())
}

fn project_text(
    ctx: &mut ProjectCtx<'_>,
    parent: Entity,
    node: &dyn ViewNode,
) -> Result<Projected, ViewError> {
    let entity = ctx
        .world
        .spawn((Label::new(text_content(node)), text_layout()));
    set_parent(ctx.world, entity, parent);
    ctx.world.insert(entity, text_layout());
    apply_text_role(ctx, entity, node);
    Ok(leaf(entity))
}

fn update_text(
    ctx: &mut ProjectCtx<'_>,
    entity: Entity,
    node: &dyn ViewNode,
) -> Result<(), ViewError> {
    if let Some(label) = ctx.world.get_mut::<Label>(entity) {
        label.text = text_content(node);
    }
    // A bare label is not measured, so the Count line never receives a rect.
    ctx.world.insert(entity, text_layout());
    apply_text_role(ctx, entity, node);
    Ok(())
}

fn project_button(
    ctx: &mut ProjectCtx<'_>,
    parent: Entity,
    node: &dyn ViewNode,
) -> Result<Projected, ViewError> {
    let handle = mount_button(ctx, parent, node)?;
    Ok(leaf(handle))
}

fn update_button(
    ctx: &mut ProjectCtx<'_>,
    entity: Entity,
    node: &dyn ViewNode,
) -> Result<(), ViewError> {
    let parent = parent_of(ctx, node, entity)?;
    let root = mount_button(ctx, parent, node)?;
    if root == entity {
        Ok(())
    } else {
        Err(view_error(node, None, "update replaced the button root"))
    }
}

fn mount_button(
    ctx: &mut ProjectCtx<'_>,
    parent: Entity,
    node: &dyn ViewNode,
) -> Result<Entity, ViewError> {
    if matches!(ctx.button_intent, HostIntent::Command(0)) {
        return Err(view_error(
            node,
            None,
            format!(
                "button '{}' has no click action id in IR or action list",
                node.key()
            ),
        ));
    }
    let label = label_of(node, "label").unwrap_or_else(|| "Button".to_string());
    let enabled = bool_of(node, "enabled", true);
    let mut props = ButtonProps::new(label, ctx.button_intent);
    props.enabled = enabled;
    apply_variant(ctx, node, &mut props);
    let ui_id = ctx.ui_id(node.key());
    let handle = Button::mount(ctx.world, parent, ui_id, props)
        .map_err(|err| view_error(node, None, format!("rndr ui error: {err:?}")))?;
    // The control mounts at Fill width. Inside a Hug row that width measures
    // as padding only, so the label wraps down a few dozen pixels ("In",
    // "A 5"). Hug the whole control so it sizes to the label.
    hug_width(ctx.world, handle.root);
    Ok(handle.root)
}

fn project_text_field(
    ctx: &mut ProjectCtx<'_>,
    parent: Entity,
    node: &dyn ViewNode,
) -> Result<Projected, ViewError> {
    let layout = text_field_layout();
    let entity = ctx.world.spawn((
        layout,
        Label::new(label_of(node, "value").unwrap_or_default()),
        TextField,
        Focusable,
        CapturesKeys,
        Border {
            color: Color::rgb(0.45, 0.48, 0.55),
            width: 1.0,
        },
    ));
    set_parent(ctx.world, entity, parent);
    finish_text_field(ctx, entity, node);
    Ok(leaf(entity))
}

fn update_text_field(
    ctx: &mut ProjectCtx<'_>,
    entity: Entity,
    node: &dyn ViewNode,
) -> Result<(), ViewError> {
    if let Some(label) = ctx.world.get_mut::<Label>(entity) {
        label.text = label_of(node, "value").unwrap_or_default();
    }
    finish_text_field(ctx, entity, node);
    Ok(())
}

fn finish_text_field(ctx: &mut ProjectCtx<'_>, entity: Entity, node: &dyn ViewNode) {
    let placeholder = match node.prop("placeholder") {
        Some(PropSlot::Text(text)) => text.to_string(),
        _ => String::new(),
    };
    if placeholder.is_empty() {
        ctx.world.remove::<Placeholder>(entity);
    } else {
        ctx.world.insert(entity, Placeholder::new(placeholder));
    }
    let name = match node.prop("label") {
        Some(PropSlot::Text(text)) if !text.trim().is_empty() => text.to_string(),
        _ => "Text field".to_string(),
    };
    ctx.world.insert(
        entity,
        Semantics {
            name: Some(name),
            description: String::new(),
            readonly: false,
        },
    );
}

fn text_field_layout() -> Layout {
    Layout {
        width: Size::Hug,
        height: Size::Hug,
        min_width: 180.0,
        min_height: 36.0,
        padding: 4.0,
        ..Layout::column()
    }
}

fn project_code_editor(
    ctx: &mut ProjectCtx<'_>,
    parent: Entity,
    node: &dyn ViewNode,
) -> Result<Projected, ViewError> {
    let layout = Layout {
        width: Size::Fill,
        height: Size::Hug,
        min_width: 240.0,
        min_height: 120.0,
        padding: 10.0,
        ..Layout::column()
    };
    let entity = ctx.world.spawn((
        layout,
        Label::new(label_of(node, "value").unwrap_or_default()),
        TextField,
        Focusable,
        CapturesKeys,
        Border {
            color: Color::rgb(0.45, 0.48, 0.55),
            width: 1.0,
        },
    ));
    set_parent(ctx.world, entity, parent);
    finish_code_editor(ctx, entity, node);
    Ok(leaf(entity))
}

fn update_code_editor(
    ctx: &mut ProjectCtx<'_>,
    entity: Entity,
    node: &dyn ViewNode,
) -> Result<(), ViewError> {
    if let Some(label) = ctx.world.get_mut::<Label>(entity) {
        label.text = label_of(node, "value").unwrap_or_default();
    }
    finish_code_editor(ctx, entity, node);
    Ok(())
}

fn finish_code_editor(ctx: &mut ProjectCtx<'_>, entity: Entity, node: &dyn ViewNode) {
    let placeholder = match node.prop("placeholder") {
        Some(PropSlot::Text(text)) => text.to_string(),
        _ => String::new(),
    };
    if placeholder.is_empty() {
        ctx.world.remove::<Placeholder>(entity);
    } else {
        ctx.world.insert(entity, Placeholder::new(placeholder));
    }
    let name = match node.prop("label") {
        Some(PropSlot::Text(text)) if !text.trim().is_empty() => text.to_string(),
        _ => "Code editor".to_string(),
    };
    ctx.world.insert(
        entity,
        Semantics {
            name: Some(name),
            description: String::new(),
            readonly: false,
        },
    );
}

/// Put `order` first in `parent`'s child list. Children not in `order`
/// (a branch that this sync is about to despawn) stay after them.
fn order_children(world: &mut World, parent: Entity, order: &[Entity]) {
    let Some(children) = world.get_mut::<Children>(parent) else {
        return;
    };
    let mut next = Vec::with_capacity(children.list.len());
    for entity in order {
        if children.list.contains(entity) && !next.contains(entity) {
            next.push(*entity);
        }
    }
    for entity in children.list.iter().copied() {
        if !next.contains(&entity) {
            next.push(entity);
        }
    }
    children.list = next;
}

fn event_action_id(
    tree: &EvalTree,
    node: &EvalNode,
    actions: &[ViewAction],
    key: &str,
    event: &str,
) -> Option<String> {
    node.event_id(tree, event).map(str::to_string).or_else(|| {
        actions
            .iter()
            .find(|action| action.key == key && action.event == event)
            .map(|action| action.id.clone())
    })
}

fn label_of(node: &dyn ViewNode, name: &str) -> Option<String> {
    match node.prop(name)? {
        PropSlot::Unit => Some(String::new()),
        PropSlot::Text(text) => Some(text.to_string()),
        other => Some(other.display().into_owned()),
    }
}

fn bool_of(node: &dyn ViewNode, name: &str, default: bool) -> bool {
    match node.prop(name) {
        Some(PropSlot::Bool(value)) => value,
        _ => default,
    }
}

fn gap_of(node: &dyn ViewNode) -> f32 {
    match node.prop("gap") {
        Some(PropSlot::Float(value)) => value as f32,
        Some(PropSlot::Int(value)) => value as f32,
        _ => 0.0,
    }
}

fn text_content(node: &dyn ViewNode) -> String {
    label_of(node, "content").unwrap_or_default()
}

fn divider_label(node: &dyn ViewNode) -> String {
    match node.prop("label") {
        Some(PropSlot::Text(text)) if !text.is_empty() => text.to_string(),
        _ => "Divider".to_string(),
    }
}

fn apply_variant(ctx: &mut ProjectCtx<'_>, node: &dyn ViewNode, props: &mut ButtonProps) {
    let Some(slot) = node.prop("variant") else {
        return;
    };
    let PropSlot::Text(text) = slot else {
        warn(
            ctx,
            node,
            "variant",
            format!(
                "expected text and received {}; leaving the button's variant unchanged",
                slot.display()
            ),
        );
        return;
    };
    props.variant = match text.trim().to_ascii_lowercase().as_str() {
        "primary" => ButtonVariant::Primary,
        "secondary" => ButtonVariant::Secondary,
        "quiet" => ButtonVariant::Quiet,
        "destructive" => ButtonVariant::Destructive,
        other => {
            warn(
                ctx,
                node,
                "variant",
                format!("unknown variant '{other}'; using secondary"),
            );
            ButtonVariant::Secondary
        }
    };
}

fn apply_text_role(ctx: &mut ProjectCtx<'_>, entity: Entity, node: &dyn ViewNode) {
    let Some(slot) = node.prop("role") else {
        return;
    };
    let PropSlot::Text(text) = slot else {
        warn(
            ctx,
            node,
            "role",
            format!(
                "expected text and received {}; leaving the text's role unchanged",
                slot.display()
            ),
        );
        return;
    };
    let role = match text.trim().to_ascii_lowercase().as_str() {
        "label" => Typography::Label,
        "emphasis" => Typography::Emphasis,
        "secondary" => Typography::Secondary,
        "caption" => Typography::Caption,
        "overline" => Typography::Overline,
        "reading" => Typography::Reading,
        "heading" => Typography::Heading,
        "title" => Typography::Title,
        "code" => Typography::Code,
        other => {
            warn(
                ctx,
                node,
                "role",
                format!("unknown typography role '{other}'; leaving the text's role unchanged"),
            );
            return;
        }
    };
    ctx.world.insert(entity, text_recipe(role));
}

fn text_recipe(role: Typography) -> UiRecipe {
    let foreground = if matches!(
        role,
        Typography::Secondary | Typography::Caption | Typography::Overline
    ) {
        Token::Secondary
    } else {
        Token::Text
    };
    UiRecipe(UiStyle {
        foreground: Some(foreground.into()),
        typography: Some(role),
        ..UiStyle::default()
    })
}

fn text_layout() -> Layout {
    Layout {
        width: Size::Hug,
        height: Size::Hug,
        ..Layout::column()
    }
}

fn leaf(root: Entity) -> Projected {
    Projected {
        root,
        content: root,
    }
}

fn parent_of(
    ctx: &ProjectCtx<'_>,
    node: &dyn ViewNode,
    entity: Entity,
) -> Result<Entity, ViewError> {
    ctx.world
        .get::<Parent>(entity)
        .map(|parent| parent.entity)
        .filter(|parent| ctx.world.is_alive(*parent))
        .ok_or_else(|| view_error(node, None, "the widget has no live parent"))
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

/// `set_parent` does not change width. Fill children of a Hug parent measure
/// as empty, so walk the subtree and hug each layout.
fn hug_width(world: &mut World, entity: Entity) {
    if let Some(layout) = world.get_mut::<Layout>(entity) {
        layout.width = Size::Hug;
    }
    // Wrap inside a width that is still being solved clips the second word
    // ("Load feed" paints as "Load"). The control is hugged to the label, so
    // the full string stays on one line.
    if let Some(label) = world.get_mut::<Label>(entity) {
        label.overflow = TextOverflow::Visible;
    }
    let children = children_of(world, entity);
    for child in children {
        hug_width(world, child);
    }
}

fn drain_button_clicks(world: &World) -> Vec<RoutedEvent> {
    world
        .resource::<rndr_core::ActionIntents>()
        .map(|queue| {
            queue
                .pending()
                .iter()
                .map(rndr_view::route_action_intent)
                .collect()
        })
        .unwrap_or_default()
}

fn drain_text_changed(world: &World) -> Vec<RoutedEvent> {
    events::<TextChanged>(world)
        .iter()
        .map(|event| RoutedEvent {
            source: "TextChanged",
            event: "change",
            entity: event.entity,
            payload: vec![PayloadField {
                name: "value",
                value: PayloadValue::String(event.text.clone()),
            }],
        })
        .collect()
}

/// Resolve a drained rndr action intent to a Grapheme action id, if this
/// projection owns the command token.
///
/// Deprecated compatibility shim. Button clicks are routed by entity through
/// [`rndr_view::EventRoute`]. This remains so a host that still matches
/// [`HostIntent::Command`] keeps working.
pub(crate) fn resolve_command(
    world: &World,
    proj: &Projection,
    request: &rndr_core::ActionIntent,
) -> Option<String> {
    let intent = host_intent(world, request)?;
    match intent {
        HostIntent::Command(cmd) => proj.commands.get(&cmd).cloned(),
        HostIntent::RevealSource(_) => None,
    }
}

/// Snapshot of projected nodes for tests / accessibility checks.
pub(crate) fn projected_nodes(proj: &Projection, world: &World) -> Vec<ProjectedNode> {
    let mut out: Vec<_> = proj
        .entities
        .iter()
        .filter_map(|(key, &entity)| {
            let node = world.get::<GraphemeNode>(entity)?;
            Some(ProjectedNode {
                key: key.clone(),
                role: node.role.clone(),
                entity,
            })
        })
        .collect();
    out.sort_by(|a, b| a.key.cmp(&b.key));
    out
}
