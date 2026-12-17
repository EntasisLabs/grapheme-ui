//! Fr weights for a `Grid`.
//!
//! [`column_weights`] is the only read of the track list. Today that list is
//! the `columns` prop. A later `below()` override replaces the weights here,
//! before the HTML emitter or the rndr projector lays the tracks out.

use grapheme_runtime::{EvalNode, EvalTree, PropValue};
use rndr_core::{Entity, Grid, Layout, Track, World};

/// Read the column tracks for `node`.
///
/// Each weight is a finite `fr` greater than zero. An `Int` is accepted where
/// the catalog says `Float`. An empty list, a non-number, or a non-positive
/// weight is an error; callers fall back to one `1fr` column.
pub(crate) fn column_weights(tree: &EvalTree, node: &EvalNode) -> Result<Vec<f64>, String> {
    weights_of(node.prop(tree, "columns"))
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
    match column_weights(tree, node) {
        Ok(weights) => {
            write_grid(world, entity, &weights, gap);
            Ok(())
        }
        Err(message) => {
            write_grid(world, entity, &[1.0], gap);
            Err(message)
        }
    }
}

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
