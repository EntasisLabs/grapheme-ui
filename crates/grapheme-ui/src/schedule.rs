//! When a wasm frame may run a task body.
//!
//! Native sessions run that body on a worker and block the worker until the
//! UI has presented. `wasm32-unknown-unknown` has one thread, so the frame
//! loop queues the body and lets the browser paint the current view first.

/// `true` when a frame-loop invoke on wasm should wait until after paint.
///
/// A synchronous invoke (`frame_dispatch == false`) still runs immediately:
/// the caller is waiting, and there is no frame to present. Native frames
/// stay on the worker thread.
#[cfg(any(test, target_arch = "wasm32"))]
pub(crate) fn defer_until_after_paint(wasm: bool, frame_dispatch: bool) -> bool {
    wasm && frame_dispatch
}

/// Bodies queued during a frame, run only after that frame's paint.
#[cfg(test)]
#[derive(Default)]
struct PaintThen {
    queued: Vec<&'static str>,
}

#[cfg(test)]
impl PaintThen {
    fn schedule(&mut self, label: &'static str) {
        self.queued.push(label);
    }

    /// Record `paint`, then the bodies queued before it.
    fn end_frame(&mut self, order: &mut Vec<&'static str>, paint: &'static str) {
        order.push(paint);
        order.append(&mut self.queued);
    }
}

/// Queue `body` to run after the browser paints the current frame.
///
/// Returns `false` when there is no window, so the caller runs `body` itself.
/// A callback registered with `requestAnimationFrame` during a frame runs on
/// the next frame, which is after this frame's paint.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub(crate) fn after_next_paint(body: impl FnOnce() + 'static) -> bool {
    use wasm_bindgen::JsCast;

    let Some(window) = web_sys::window() else {
        return false;
    };
    let closure = wasm_bindgen::closure::Closure::once(body);
    if window
        .request_animation_frame(closure.as_ref().unchecked_ref())
        .is_err()
    {
        return false;
    }
    // `Closure::once` drops itself after the browser calls it.
    closure.forget();
    true
}

#[cfg(all(target_arch = "wasm32", not(target_os = "unknown")))]
pub(crate) fn after_next_paint(_body: impl FnOnce() + 'static) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::{PaintThen, defer_until_after_paint};

    #[test]
    fn wasm_frame_paints_before_the_task_body() {
        assert!(defer_until_after_paint(true, true));
        assert!(
            !defer_until_after_paint(false, true),
            "native frames stay on the worker"
        );
        assert!(
            !defer_until_after_paint(true, false),
            "a synchronous invoke still runs now"
        );

        let mut frame = PaintThen::default();
        frame.schedule("task");
        let mut order = Vec::new();
        frame.end_frame(&mut order, "paint");
        assert_eq!(order, ["paint", "task"]);
    }
}
