//! Borrowed [`ViewNode`] over a typed [`EvalNode`].
//!
//! The hot path passes this to an adapter. Scalars are [`PropSlot`]s borrowed
//! from the interner. Style blocks and other non-scalars are omitted so a
//! projector never builds JSON for them.

use grapheme_runtime::{EvalNode, EvalTree, PropValue};
use rndr_view::{PropSlot, ViewNode};

/// One evaluated node, borrowed from its tree.
pub(crate) struct EvalView<'a> {
    tree: &'a EvalTree,
    node: &'a EvalNode,
}

impl<'a> EvalView<'a> {
    pub(crate) fn new(tree: &'a EvalTree, node: &'a EvalNode) -> Self {
        Self { tree, node }
    }
}

impl ViewNode for EvalView<'_> {
    fn kind(&self) -> &str {
        self.node.prim(self.tree).unwrap_or("")
    }

    fn key(&self) -> &str {
        self.node.key(self.tree)
    }

    fn prop<'a>(&'a self, name: &str) -> Option<PropSlot<'a>> {
        slot(self.tree, self.node.prop(self.tree, name)?)
    }

    fn for_props<'a>(&'a self, visit: &mut dyn FnMut(&str, PropSlot<'a>)) {
        for (name, value) in self.node.props.iter() {
            if let Some(value) = slot(self.tree, value) {
                visit(self.tree.resolve(name), value);
            }
        }
    }

    fn child_count(&self) -> usize {
        self.node.children().len()
    }

    fn with_child(&self, index: usize, visit: &mut dyn FnMut(&dyn ViewNode)) {
        if let Some(id) = self.node.children().get(index).copied() {
            let child = EvalView::new(self.tree, self.tree.node(id));
            visit(&child);
        }
    }
}

/// Scalar props only. `None` for style blocks, colours, lists, and records.
fn slot<'a>(tree: &'a EvalTree, value: &'a PropValue) -> Option<PropSlot<'a>> {
    Some(match value {
        PropValue::Unit => PropSlot::Unit,
        PropValue::Bool(value) => PropSlot::Bool(*value),
        PropValue::Int(value) => PropSlot::Int(*value),
        PropValue::Float(value) => PropSlot::Float(*value),
        PropValue::String(id) => PropSlot::Text(tree.resolve(*id)),
        PropValue::Color(_)
        | PropValue::Enum(_, _)
        | PropValue::List(_)
        | PropValue::Style(_)
        | PropValue::Record(_) => return None,
    })
}
