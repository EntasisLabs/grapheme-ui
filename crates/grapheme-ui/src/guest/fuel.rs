//! Seam for a preemptive interpreter fuel budget.
//!
//! `eval_time` is enforced after the eval returns: [`super::check::assess_budget`]
//! discards the snapshot when the wall clock already ran long. EntasisLabs/grapheme
//! is adding a step/fuel budget that can abort an eval before it finishes.
//! This module is the call site for that hook. The grapheme pin stays
//! `6995db5`, which has no such API, so [`fuel_steps_for`] returns `None`
//! and [`arm_eval_fuel`] does nothing.
//!
//! When the fuel commit is pinned, `fuel_steps_for` should map `eval_time`
//! onto the runtime's step unit and `arm_eval_fuel` should install that limit
//! on the checked-out [`grapheme_sdk::GraphemeStoreSession`] immediately
//! before `mount`, `app_snapshot`, and `invoke_action`. A fuel miss then
//! produces no snapshot, and the post-eval discard stays as the backstop.

use std::time::Duration;

/// Step budget for `eval_time`, once the runtime can preempt.
///
/// `None` on the current grapheme pin.
pub(super) fn fuel_steps_for(_eval_time: Duration) -> Option<u64> {
    // TODO(grapheme-fuel): return Some(steps) from the runtime's fuel unit.
    None
}

/// Install the fuel limit for the next interpreter eval.
///
/// No-op until [`fuel_steps_for`] returns a step count. Callers still invoke
/// this before every guest eval so the preemptive path has one place to land.
pub(super) fn arm_eval_fuel(eval_time: Duration) {
    let _steps = fuel_steps_for(eval_time);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pinned_runtime_has_no_fuel_steps_yet() {
        assert_eq!(fuel_steps_for(Duration::from_millis(10)), None);
        assert_eq!(fuel_steps_for(Duration::ZERO), None);
        arm_eval_fuel(Duration::from_secs(1));
    }
}
