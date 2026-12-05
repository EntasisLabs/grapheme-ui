//! Headless by default. With `--features desktop`, opens a window instead.
//!
//! ```text
//! cargo run -p guest-panel
//! cargo run -p guest-panel --features desktop
//! ```
//!
//! The desktop build needs a display. `cargo test -p guest-panel` does not open one.

fn main() {
    let mut app = guest_panel::boot();
    #[cfg(feature = "desktop")]
    {
        use rndr_core::{LogicalSize, WindowConfig};
        app.world_mut().insert_resource(WindowConfig {
            title: "Host region + Grapheme guest".into(),
            size: LogicalSize::new(480.0, 420.0),
            min_size: Some(LogicalSize::new(320.0, 240.0)),
            ..WindowConfig::default()
        });
        grapheme_ui::desktop::run(app);
    }
    #[cfg(not(feature = "desktop"))]
    guest_panel::run_headless(&mut app);
}
