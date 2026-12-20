//! Fr weights for a `Grid`.
//!
//! [`column_plan`] is the only read of the track list. The resting list is
//! `style.columns` when that key is set, otherwise the `columns` prop.
//! Each `below(px) { columns }` entry replaces that list at that max width.
//! HTML writes one `grid-template-columns` rule per entry. The native
//! projector picks the entry for the current viewport width.

use grapheme_runtime::eval_tree::StyleNumber;
use grapheme_runtime::{EvalNode, EvalTree, PropValue};
#[cfg(feature = "compiler")]
use rndr_core::{Entity, Grid, Layout, Track, World};

/// Resting tracks and the `below(px)` replacements, narrowest last.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ColumnPlan {
    pub base: Vec<f64>,
    pub below: Vec<(i64, Vec<f64>)>,
}

#[cfg(feature = "compiler")]
impl ColumnPlan {
    /// Tracks for a viewport `width` in px. The narrowest matching `below` wins.
    pub(crate) fn at(&self, width: f32) -> Vec<f64> {
        let mut chosen = self.base.clone();
        let mut best: Option<i64> = None;
        for (px, weights) in &self.below {
            if width <= *px as f32 && best.is_none_or(|current| *px < current) {
                best = Some(*px);
                chosen = weights.clone();
            }
        }
        chosen
    }
}

/// Read the column tracks for `node`.
///
/// Each weight is a finite `fr` greater than zero. An `Int` is accepted where
/// the catalog says `Float`. An empty list, a non-number, or a non-positive
/// weight is an error; callers fall back to one `1fr` column.
pub(crate) fn column_weights(tree: &EvalTree, node: &EvalNode) -> Result<Vec<f64>, String> {
    Ok(column_plan(tree, node)?.base)
}

/// Resting tracks plus every `below()` replacement.
pub(crate) fn column_plan(tree: &EvalTree, node: &EvalNode) -> Result<ColumnPlan, String> {
    let slots = node.prop(tree, "style").and_then(PropValue::as_style);
    let base = if let Some(columns) = slots.and_then(|slots| slots.columns.as_ref()) {
        weights_from_style(columns)?
    } else {
        weights_of(node.prop(tree, "columns"))?
    };
    let mut below = Vec::new();
    if let Some(slots) = slots {
        for item in &slots.below {
            if let Some(columns) = &item.style.columns {
                below.push((item.px, weights_from_style(columns)?));
            }
        }
    }
    Ok(ColumnPlan { base, below })
}

pub(crate) fn weights_from_style(columns: &[StyleNumber]) -> Result<Vec<f64>, String> {
    if columns.is_empty() {
        return Err("columns is empty".to_string());
    }
    let mut weights = Vec::with_capacity(columns.len());
    for (index, item) in columns.iter().enumerate() {
        let weight = item.as_f64();
        if !weight.is_finite() || weight <= 0.0 {
            return Err(format!(
                "columns[{index}] must be a finite fr weight greater than 0, found {weight}"
            ));
        }
        weights.push(weight);
    }
    Ok(weights)
}

fn weights_of(value: Option<&PropValue>) -> Result<Vec<f64>, String> {
    let Some(value) = value else {
        return Err("columns is missing".to_string());
    };
    let PropValue::List(items) = value else {
        return Err("columns must be a list of fr weights".to_string());
    };
    if items.is_empty() {
        return Err("columns is empty".to_string());
    }
    let mut weights = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let Some(weight) = item.as_f64() else {
            return Err(format!("columns[{index}] is not a number"));
        };
        if !weight.is_finite() || weight <= 0.0 {
            return Err(format!(
                "columns[{index}] must be a finite fr weight greater than 0, found {weight}"
            ));
        }
        weights.push(weight);
    }
    Ok(weights)
}

/// Write rndr's column grid for `entity`.
///
/// `Layout.gap` (already applied from `style`) is the column gap and the row
/// gap, so a wrapped row keeps the same spacing. A bad `columns` value becomes
/// one `1fr` track and the error is returned for a diagnostic.
#[cfg(feature = "compiler")]
pub(crate) fn install(
    world: &mut World,
    tree: &EvalTree,
    node: &EvalNode,
    entity: Entity,
) -> Result<(), String> {
    let gap = world
        .get::<Layout>(entity)
        .map(|layout| layout.gap)
        .unwrap_or(0.0);
    match column_plan(tree, node) {
        Ok(plan) => {
            let width = world
                .resource::<rndr_core::Viewport>()
                .map(|viewport| viewport.width)
                .unwrap_or(800.0);
            write_grid(world, entity, &plan.at(width), gap);
            world.insert(entity, plan);
            Ok(())
        }
        Err(message) => {
            write_grid(world, entity, &[1.0], gap);
            Err(message)
        }
    }
}

#[cfg(feature = "compiler")]
impl rndr_core::Component for ColumnPlan {}

/// Re-pick tracks after the viewport width changes.
#[cfg(feature = "compiler")]
pub(crate) fn refresh(world: &mut World, width: f32) {
    let entities = world.entities_with::<ColumnPlan>();
    for entity in entities {
        let Some(plan) = world.get::<ColumnPlan>(entity).cloned() else {
            continue;
        };
        let gap = world
            .get::<Layout>(entity)
            .map(|layout| layout.gap)
            .unwrap_or(0.0);
        write_grid(world, entity, &plan.at(width), gap);
    }
}

#[cfg(feature = "compiler")]
fn write_grid(world: &mut World, entity: Entity, weights: &[f64], gap: f32) {
    world.insert(
        entity,
        Grid {
            columns: weights
                .iter()
                .map(|weight| Track::Fr(*weight as f32))
                .collect(),
            column_gap: gap,
            row_gap: gap,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weights_accept_ints_and_reject_a_bad_list() {
        let ok = PropValue::List(vec![
            PropValue::Float(1.4),
            PropValue::Int(1),
            PropValue::Int(1),
        ]);
        assert_eq!(weights_of(Some(&ok)).unwrap(), vec![1.4, 1.0, 1.0]);
        assert!(weights_of(None).unwrap_err().contains("missing"));
        assert!(
            weights_of(Some(&PropValue::List(vec![])))
                .unwrap_err()
                .contains("empty")
        );
        let negative = PropValue::List(vec![PropValue::Float(-1.0), PropValue::Int(1)]);
        assert!(
            weights_of(Some(&negative))
                .unwrap_err()
                .contains("columns[0]")
        );
        assert!(
            weights_of(Some(&PropValue::Bool(true)))
                .unwrap_err()
                .contains("list")
        );
    }
}
