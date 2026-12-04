//! Project an evaluated view tree onto rndr entities.

use std::collections::{HashMap, HashSet};

use grapheme_runtime::{EvalNode, EvalTree, PropValue, ViewAction};
use rndr_core::{
    AccessRole, Axis, Border, CapturesKeys, Children, CollectionAccess, Color, Entity, Focusable,
    Label, Layout, Placeholder, Semantics, Size, TextField, TextOverflow, World, children_of,
    despawn, set_parent,
};
use rndr_ui::controls::{Button, ButtonProps, HostIntent, host_intent};
use rndr_ui::{UiId, UiPlugin};

use crate::error::GraphemeUiError;
use crate::style;
use crate::surface::{GraphemeNode, ProjectedNode};

/// Bookkeeping for one projected tree under a surface root.
pub(crate) struct Projection {
    /// Node key → entity.
    pub entities: HashMap<String, Entity>,
    /// Node key → stable UiId (unique under its parent for Button::mount).
    ui_ids: HashMap<String, u64>,
    /// Node key → catalog element projected there (`Button`, `Spacer`, …).
    /// View IR keys are positional, so a reload that inserts or removes an
    /// element can move a different kind of element onto a key.
    kinds: HashMap<String, String>,
    next_ui: u64,
    /// HostIntent::Command token → Grapheme action id for this sync.
    pub commands: HashMap<u64, String>,
    next_cmd: u64,
    /// TextField entity → `change` action id for this sync.
    pub text_changes: HashMap<Entity, String>,
}

impl Projection {
    pub fn new() -> Self {
        Self {
            entities: HashMap::new(),
            ui_ids: HashMap::new(),
            kinds: HashMap::new(),
            next_ui: 1,
            commands: HashMap::new(),
            next_cmd: 1,
            text_changes: HashMap::new(),
        }
    }

    fn ui_id_for(&mut self, key: &str) -> UiId {
        let id = *self.ui_ids.entry(key.to_string()).or_insert_with(|| {
            let id = self.next_ui;
            self.next_ui += 1;
            id
        });
        UiId(id)
    }

    /// Forget `key` and every key under it, despawning their entities.
    ///
    /// Used when the element at `key` changes kind: the old widget (and its
    /// children) cannot be updated into the new one, so the next projection
    /// spawns fresh entities and a fresh UiId.
    fn evict_subtree(&mut self, world: &mut World, key: &str) {
        let prefix = format!("{key}/");
        let keys: Vec<String> = self
            .entities
            .keys()
            .chain(self.ui_ids.keys())
            .chain(self.kinds.keys())
            .filter(|k| k.as_str() == key || k.starts_with(&prefix))
            .cloned()
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        for k in keys {
            if let Some(entity) = self.entities.remove(&k)
                && world.is_alive(entity)
            {
                despawn(world, entity);
            }
            self.ui_ids.remove(&k);
            self.kinds.remove(&k);
        }
    }

    fn command_for(&mut self, action_id: &str) -> u64 {
        let cmd = self.next_cmd;
        self.next_cmd += 1;
        self.commands.insert(cmd, action_id.to_string());
        cmd
    }
}

/// Ensure `UiPlugin` is installed once on the app world.
pub fn ensure_ui_plugin(app: &mut rndr_core::App) {
    app.add_plugin(UiPlugin);
}

/// Project `tree` under `parent`. Returns the projected root entity.
pub(crate) fn project_tree(
    world: &mut World,
    parent: Entity,
    tree: &EvalTree,
    actions: &[ViewAction],
    proj: &mut Projection,
) -> Result<Entity, GraphemeUiError> {
    proj.commands.clear();
    proj.next_cmd = 1;
    proj.text_changes.clear();
    let mut seen = HashSet::new();
    let entity = project_node(world, parent, tree, tree.root(), actions, proj, &mut seen)?;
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
            // Cascade despawn is a no-op for dead ids (parent may have taken them).
            if world.is_alive(entity) {
                despawn(world, entity);
            }
        }
        proj.ui_ids.remove(&key);
        proj.kinds.remove(&key);
    }
    Ok(entity)
}

type ProjectFn = fn(
    &mut World,
    Entity,
    &EvalTree,
    &EvalNode,
    &str,
    Option<String>,
    &[ViewAction],
    &mut Projection,
    &mut HashSet<String>,
) -> Result<Entity, GraphemeUiError>;

struct CatalogWidget {
    name: &'static str,
    project: ProjectFn,
}

/// Widgets this crate can draw, keyed by the element name in the catalog.
///
/// `Divider` is not in `catalog/v1.json`. A host that adds it to a catalog
/// document gets a separator label without a compiler change. `Spacer` and
/// `Stack` are in the v1 document; the compiler does not know them by name.
const WIDGETS: &[CatalogWidget] = &[
    CatalogWidget {
        name: "Column",
        project: project_column,
    },
    CatalogWidget {
        name: "Row",
        project: project_row,
    },
    CatalogWidget {
        name: "Stack",
        project: project_stack,
    },
    CatalogWidget {
        name: "Spacer",
        project: project_spacer,
    },
    CatalogWidget {
        name: "Text",
        project: project_text_widget,
    },
    CatalogWidget {
        name: "Button",
        project: project_button_widget,
    },
    CatalogWidget {
        name: "TextField",
        project: project_text_field_widget,
    },
    CatalogWidget {
        name: "Divider",
        project: project_divider,
    },
];

#[allow(clippy::too_many_arguments)]
fn project_column(
    world: &mut World,
    parent: Entity,
    tree: &EvalTree,
    node: &EvalNode,
    key: &str,
    role: Option<String>,
    actions: &[ViewAction],
    proj: &mut Projection,
    seen: &mut HashSet<String>,
) -> Result<Entity, GraphemeUiError> {
    project_group(
        world, parent, tree, node, key, role, "Column", actions, proj, seen, false,
    )
}

#[allow(clippy::too_many_arguments)]
fn project_row(
    world: &mut World,
    parent: Entity,
    tree: &EvalTree,
    node: &EvalNode,
    key: &str,
    role: Option<String>,
    actions: &[ViewAction],
    proj: &mut Projection,
    seen: &mut HashSet<String>,
) -> Result<Entity, GraphemeUiError> {
    project_group(
        world, parent, tree, node, key, role, "Row", actions, proj, seen, false,
    )
}

#[allow(clippy::too_many_arguments)]
fn project_text_widget(
    world: &mut World,
    parent: Entity,
    tree: &EvalTree,
    node: &EvalNode,
    key: &str,
    role: Option<String>,
    _actions: &[ViewAction],
    proj: &mut Projection,
    _seen: &mut HashSet<String>,
) -> Result<Entity, GraphemeUiError> {
    project_text(world, parent, tree, node, key, role, proj)
}

#[allow(clippy::too_many_arguments)]
fn project_button_widget(
    world: &mut World,
    parent: Entity,
    tree: &EvalTree,
    node: &EvalNode,
    key: &str,
    role: Option<String>,
    actions: &[ViewAction],
    proj: &mut Projection,
    _seen: &mut HashSet<String>,
) -> Result<Entity, GraphemeUiError> {
    project_button(world, parent, tree, node, key, role, actions, proj)
}

#[allow(clippy::too_many_arguments)]
fn project_text_field_widget(
    world: &mut World,
    parent: Entity,
    tree: &EvalTree,
    node: &EvalNode,
    key: &str,
    role: Option<String>,
    actions: &[ViewAction],
    proj: &mut Projection,
    _seen: &mut HashSet<String>,
) -> Result<Entity, GraphemeUiError> {
    project_text_field(world, parent, tree, node, key, role, actions, proj)
}

fn project_node(
    world: &mut World,
    parent: Entity,
    tree: &EvalTree,
    node: &EvalNode,
    actions: &[ViewAction],
    proj: &mut Projection,
    seen: &mut HashSet<String>,
) -> Result<Entity, GraphemeUiError> {
    let key = node.key(tree);
    if key.is_empty() {
        return Err(GraphemeUiError::Unsupported(
            "View IR node missing key".into(),
        ));
    }
    let key_owned = key.to_string();
    seen.insert(key_owned.clone());
    let role = node.role(tree).map(str::to_string);

    if let Some(prim) = node.prim(tree) {
        let Some(widget) = WIDGETS.iter().find(|widget| widget.name == prim) else {
            return Err(GraphemeUiError::Unsupported(format!(
                "primitive '{prim}' is not in the GraphemeUI v1 catalog"
            )));
        };
        if proj.kinds.get(&key_owned).is_some_and(|kind| kind != prim) {
            proj.evict_subtree(world, &key_owned);
        }
        proj.kinds.insert(key_owned.clone(), prim.to_string());
        (widget.project)(
            world, parent, tree, node, &key_owned, role, actions, proj, seen,
        )
    } else if node.view_name(tree).is_some() {
        // Inlined view reference: the evaluated tree already has a prim on the
        // same node (see StoreSession). If only the view name remains, treat
        // children as a column.
        project_group(
            world, parent, tree, node, &key_owned, role, "Column", actions, proj, seen, false,
        )
    } else {
        Err(GraphemeUiError::Unsupported(format!(
            "node '{key_owned}' has neither $prim nor $view"
        )))
    }
}

#[allow(clippy::too_many_arguments)]
fn project_stack(
    world: &mut World,
    parent: Entity,
    tree: &EvalTree,
    node: &EvalNode,
    key: &str,
    role: Option<String>,
    actions: &[ViewAction],
    proj: &mut Projection,
    seen: &mut HashSet<String>,
) -> Result<Entity, GraphemeUiError> {
    project_group(
        world, parent, tree, node, key, role, "Stack", actions, proj, seen, true,
    )
}

#[allow(clippy::too_many_arguments)]
fn project_spacer(
    world: &mut World,
    parent: Entity,
    tree: &EvalTree,
    node: &EvalNode,
    key: &str,
    role: Option<String>,
    _actions: &[ViewAction],
    proj: &mut Projection,
    _seen: &mut HashSet<String>,
) -> Result<Entity, GraphemeUiError> {
    let axis = style::parent_axis(world, parent);
    let layout = match axis {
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
    };
    let entity = if let Some(&existing) = proj.entities.get(key) {
        world.insert(existing, layout);
        existing
    } else {
        let entity = world.spawn((layout,));
        set_parent(world, entity, parent);
        proj.entities.insert(key.to_string(), entity);
        entity
    };
    let authored = style::read(tree, node.prop(tree, "style"))?;
    style::sync_box(world, entity, &authored);
    style::sync_paint(world, entity, &authored);
    world.insert(
        entity,
        GraphemeNode {
            key: key.to_string(),
            role: role.or_else(|| Some("presentation".into())),
        },
    );
    Ok(entity)
}

#[allow(clippy::too_many_arguments)]
fn project_group(
    world: &mut World,
    parent: Entity,
    tree: &EvalTree,
    node: &EvalNode,
    key: &str,
    role: Option<String>,
    prim: &str,
    actions: &[ViewAction],
    proj: &mut Projection,
    seen: &mut HashSet<String>,
    overlay: bool,
) -> Result<Entity, GraphemeUiError> {
    let gap = node.prop_f64(tree, "gap").unwrap_or(0.0) as f32;
    let axis = if prim == "Row" {
        Axis::Row
    } else {
        Axis::Column
    };
    let layout = Layout {
        axis,
        gap,
        padding: 0.0,
        width: Size::Hug,
        height: Size::Hug,
        min_width: 0.0,
        min_height: 0.0,
    };
    let entity = if let Some(&existing) = proj.entities.get(key) {
        world.insert(existing, layout);
        existing
    } else {
        let entity = world.spawn((layout,));
        set_parent(world, entity, parent);
        proj.entities.insert(key.to_string(), entity);
        entity
    };
    let authored = style::read(tree, node.prop(tree, "style"))?;
    style::sync_box(world, entity, &authored);
    style::sync_paint(world, entity, &authored);
    world.insert(
        entity,
        GraphemeNode {
            key: key.to_string(),
            role: role.or_else(|| Some("group".into())),
        },
    );
    // Layout groups are not focusable. CollectionAccess publishes
    // AccessRole::Group without adding a tab stop.
    world.insert(
        entity,
        CollectionAccess {
            role: AccessRole::Group,
            expanded: None,
            level: None,
            parent: None,
            // Groups do not publish a sibling index or a multi-select.
            position: None,
            set_size: None,
            multiselect: false,
        },
    );
    let child_ids: Vec<_> = node.children().to_vec();
    if !child_ids.is_empty() {
        let mut order = Vec::with_capacity(child_ids.len());
        for id in child_ids {
            order.push(project_node(
                world,
                entity,
                tree,
                tree.node(id),
                actions,
                proj,
                seen,
            )?);
        }
        // `set_parent` appends a new child and leaves an existing one where it
        // is. An `if` that turns on, or a `for` whose keys reorder, would
        // otherwise paint in insertion order rather than source order.
        order_children(world, entity, &order);
        if overlay {
            style::pin_overlay(world, &order);
        }
    }
    Ok(entity)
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

#[allow(clippy::too_many_arguments)]
fn project_divider(
    world: &mut World,
    parent: Entity,
    tree: &EvalTree,
    node: &EvalNode,
    key: &str,
    role: Option<String>,
    _actions: &[ViewAction],
    proj: &mut Projection,
    _seen: &mut HashSet<String>,
) -> Result<Entity, GraphemeUiError> {
    let text = node
        .prop_str(tree, "label")
        .filter(|label| !label.is_empty())
        .unwrap_or("Divider")
        .to_string();
    let entity = if let Some(&existing) = proj.entities.get(key) {
        if let Some(label) = world.get_mut::<Label>(existing) {
            label.text = text;
        }
        existing
    } else {
        let layout = Layout {
            width: Size::Fill,
            height: Size::Hug,
            min_height: 1.0,
            ..Layout::column()
        };
        let e = world.spawn((Label::new(text), layout));
        set_parent(world, e, parent);
        proj.entities.insert(key.to_string(), e);
        e
    };
    let authored = style::read(tree, node.prop(tree, "style"))?;
    style::sync_box(world, entity, &authored);
    style::sync_paint(world, entity, &authored);
    world.insert(
        entity,
        GraphemeNode {
            key: key.to_string(),
            role: role.or_else(|| Some("separator".into())),
        },
    );
    Ok(entity)
}

fn project_text(
    world: &mut World,
    parent: Entity,
    tree: &EvalTree,
    node: &EvalNode,
    key: &str,
    role: Option<String>,
    proj: &mut Projection,
) -> Result<Entity, GraphemeUiError> {
    let content = prop_label(tree, node, "content").unwrap_or_default();
    let entity = if let Some(&existing) = proj.entities.get(key) {
        if let Some(label) = world.get_mut::<Label>(existing) {
            label.text = content.clone();
        }
        existing
    } else {
        let e = world.spawn((Label::new(content), text_layout()));
        set_parent(world, e, parent);
        proj.entities.insert(key.to_string(), e);
        e
    };
    // A bare label is not measured, so the Count line never receives a rect.
    world.insert(entity, text_layout());
    let authored = style::read(tree, node.prop(tree, "style"))?;
    style::sync_box(world, entity, &authored);
    style::sync_paint(world, entity, &authored);
    world.insert(
        entity,
        GraphemeNode {
            key: key.to_string(),
            role: role.or_else(|| Some("text".into())),
        },
    );
    Ok(entity)
}

#[allow(clippy::too_many_arguments)]
fn project_button(
    world: &mut World,
    parent: Entity,
    tree: &EvalTree,
    node: &EvalNode,
    key: &str,
    role: Option<String>,
    actions: &[ViewAction],
    proj: &mut Projection,
) -> Result<Entity, GraphemeUiError> {
    let label = node.prop_str(tree, "label").unwrap_or("Button").to_string();
    let enabled = node.prop_bool(tree, "enabled").unwrap_or(true);
    let action_id = event_action_id(tree, node, actions, key, "click").ok_or_else(|| {
        GraphemeUiError::Unsupported(format!(
            "button '{key}' has no click action id in IR or action list"
        ))
    })?;
    let cmd = proj.command_for(&action_id);
    let mut props = ButtonProps::new(label, HostIntent::Command(cmd));
    props.enabled = enabled;
    let ui_id = proj.ui_id_for(key);
    let handle = Button::mount(world, parent, ui_id, props)?;
    // The control mounts at Fill width. Inside a Hug row that width measures
    // as padding only, so the label wraps down a few dozen pixels ("In",
    // "A 5"). Hug the whole control so it sizes to the label.
    hug_width(world, handle.root);
    let authored = style::read(tree, node.prop(tree, "style"))?;
    if let Some(face) = style::button_face(world, handle.label) {
        style::sync_button(world, handle.root, face, handle.label, enabled, &authored);
    }
    proj.entities.insert(key.to_string(), handle.root);
    world.insert(
        handle.root,
        GraphemeNode {
            key: key.to_string(),
            role: role.or_else(|| Some("button".into())),
        },
    );
    Ok(handle.root)
}

#[allow(clippy::too_many_arguments)]
fn project_text_field(
    world: &mut World,
    parent: Entity,
    tree: &EvalTree,
    node: &EvalNode,
    key: &str,
    role: Option<String>,
    actions: &[ViewAction],
    proj: &mut Projection,
) -> Result<Entity, GraphemeUiError> {
    let value = prop_label(tree, node, "value").unwrap_or_default();
    let placeholder = node.prop_str(tree, "placeholder").unwrap_or("").to_string();
    let name = node
        .prop_str(tree, "label")
        .filter(|label| !label.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| "Text field".to_string());
    let entity = if let Some(&existing) = proj.entities.get(key) {
        if let Some(label) = world.get_mut::<Label>(existing) {
            label.text = value;
        }
        existing
    } else {
        let layout = Layout {
            width: Size::Hug,
            height: Size::Hug,
            min_width: 180.0,
            min_height: 36.0,
            padding: 4.0,
            ..Layout::column()
        };
        let e = world.spawn((
            layout,
            Label::new(value),
            TextField,
            Focusable,
            CapturesKeys,
            Border {
                color: Color::rgb(0.45, 0.48, 0.55),
                width: 1.0,
            },
        ));
        set_parent(world, e, parent);
        proj.entities.insert(key.to_string(), e);
        e
    };
    if placeholder.is_empty() {
        world.remove::<Placeholder>(entity);
    } else {
        world.insert(entity, Placeholder::new(placeholder));
    }
    world.insert(
        entity,
        Semantics {
            name: Some(name),
            description: String::new(),
            readonly: false,
        },
    );
    world.insert(
        entity,
        GraphemeNode {
            key: key.to_string(),
            role: role.or_else(|| Some("textbox".into())),
        },
    );
    if let Some(action_id) = event_action_id(tree, node, actions, key, "change") {
        proj.text_changes.insert(entity, action_id);
    }
    let authored = style::read(tree, node.prop(tree, "style"))?;
    style::sync_box(world, entity, &authored);
    style::sync_paint(world, entity, &authored);
    Ok(entity)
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

/// Label text for a prop: strings unquoted, null empty, everything else compact JSON.
fn prop_label(tree: &EvalTree, node: &EvalNode, name: &str) -> Option<String> {
    match node.prop(tree, name)? {
        PropValue::Unit => Some(String::new()),
        _ => node.prop_display(tree, name),
    }
}

fn text_layout() -> Layout {
    Layout {
        width: Size::Hug,
        height: Size::Hug,
        ..Layout::column()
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

/// Resolve a drained rndr action intent to a Grapheme action id, if this
/// projection owns the command token.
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
