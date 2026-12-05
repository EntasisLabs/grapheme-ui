//! Preemptive fuel for one guest evaluation.
//!
//! [`Budgets::eval_time`](super::Budgets::eval_time) is the deadline.
//! [`Budgets::max_steps`](super::Budgets::max_steps), or [`DEFAULT_MAX_STEPS`]
//! when that is unset, is the step cap. Both are installed on the guest
//! session with [`grapheme_sdk::GraphemeStoreSession::set_fuel`] before the
//! eval. Each mount, snapshot, and invoke starts a fresh meter from that
//! budget. Unset fuel is not used here: on `wasm32-unknown-unknown` the
//! deadline is not enforced, and the step cap is what still stops a runaway
//! loop. A normal [`crate::GraphemeSurface`] leaves fuel unset, so its worker
//! does not count steps or read a clock.
//!
//! The post-eval check in [`super::check::assess_budget`] stays. It still
//! discards a snapshot for node count, intern bytes, revisions, and a zero
//! `eval_time` on a view that charged no loop, call, or recursive entry.

use grapheme_sdk::{FuelBudget, GraphemeStoreSession};

use super::Budgets;

/// Step cap installed when [`Budgets::max_steps`](super::Budgets::max_steps) is `None`.
///
/// A view that fits the default node budget charges far fewer steps than this
/// (one step per `for` iteration, call, and recursive entry). A runaway loop
/// still stops. The cap is always present so wasm, which ignores the deadline,
/// has a limit too.
pub const DEFAULT_MAX_STEPS: u64 = 1_000_000;

/// Fuel for `budgets`. The step cap is always `Some`.
pub(super) fn fuel_budget(budgets: &Budgets) -> FuelBudget {
    FuelBudget::steps(step_cap(budgets)).with_timeout(budgets.eval_time)
}

/// Install [`fuel_budget`] on `session` so the next eval starts from it.
pub(super) fn install_fuel(session: &mut GraphemeStoreSession, budgets: &Budgets) {
    session.set_fuel(fuel_budget(budgets));
}

fn step_cap(budgets: &Budgets) -> u64 {
    if let Some(steps) = budgets.max_steps {
        return steps;
    }
    // Headroom over the node budget: a `for` charges one step per item, and a
    // tree that is still under `max_nodes` should not stop for steps.
    let from_nodes = (budgets.max_nodes as u64)
        .saturating_mul(8)
        .saturating_add(1_024);
    from_nodes.max(DEFAULT_MAX_STEPS)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn the_step_cap_is_always_set_and_eval_time_is_the_deadline() {
        let budget = fuel_budget(&Budgets::default());
        assert_eq!(budget.timeout, Some(Duration::from_secs(1)));
        assert_eq!(budget.max_steps, Some(DEFAULT_MAX_STEPS));
        assert!(!budget.is_unset());

        let tight = fuel_budget(&Budgets {
            eval_time: Duration::from_millis(50),
            max_steps: Some(8),
            ..Budgets::default()
        });
        assert_eq!(tight.timeout, Some(Duration::from_millis(50)));
        assert_eq!(tight.max_steps, Some(8));

        let wide = fuel_budget(&Budgets {
            max_nodes: 500_000,
            ..Budgets::default()
        });
        assert!(wide.max_steps.unwrap() >= 500_000 * 8);

        let zero_steps = fuel_budget(&Budgets {
            max_steps: Some(0),
            ..Budgets::default()
        });
        assert_eq!(zero_steps.max_steps, Some(0));
        assert_eq!(zero_steps.timeout, Some(Duration::from_secs(1)));
    }
}
