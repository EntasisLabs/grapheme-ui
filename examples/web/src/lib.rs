//! Counter in the browser.
//!
//! The host build mounts `CounterApp` and invokes Increment with no window.
//! The wasm build with `--features web` starts that same app in rndr's WebGPU
//! canvas (`<canvas id="rndr">`).
//!
//! ```text
//! cargo test -p counter-web
//! scripts/web-build.sh
//! python3 -m http.server -d examples/web 8000
//! ```

use grapheme_ui::{GraphemeSurface, install};
use rndr_core::{App, Layout, LogicalSize, Size, WindowConfig};

/// The app the browser runs, and the app the headless check drives.
pub fn app() -> App {
    let source = include_str!("../../counter/counter.gr");
    let mut app = App::new();
    install(&mut app);
    app.world_mut().insert_resource(WindowConfig {
        title: "GraphemeUI — Counter".into(),
        size: LogicalSize::new(420.0, 280.0),
        min_size: Some(LogicalSize::new(320.0, 200.0)),
        ..WindowConfig::default()
    });
    let parent = app.world_mut().spawn((Layout {
        padding: 24.0,
        gap: 8.0,
        width: Size::Fill,
        height: Size::Fill,
        ..Layout::column()
    },));
    let surface = GraphemeSurface::mount(app.world_mut(), parent, source, Some("CounterApp"))
        .expect("mount CounterApp");
    surface.drive(&mut app).expect("park CounterApp");
    app
}

/// Mount the counter and run Increment. The label is the text node.
pub fn label_after_increment() -> String {
    let mut app = app();
    grapheme_ui::with_driven_surface(app.world_mut(), |surface, world| {
        let id = surface
            .actions()
            .iter()
            .find(|action| action.key.ends_with("/increment"))
            .expect("increment action")
            .id
            .clone();
        surface.invoke_action(world, &id).expect("invoke Increment");
        surface.ir_root().expect("view")["children"][0]["props"]["content"]
            .as_str()
            .expect("label")
            .to_string()
    })
    .expect("driven surface")
}

/// Headless wasm entry. Node calls this; it does not open a canvas.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn mounted_counter_label() -> String {
    label_after_increment()
}

/// Browser entry. The page calls this after loading the module.
#[cfg(all(target_arch = "wasm32", feature = "web"))]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn start() {
    console_error_panic_hook::set_once();
    rndr_render::run(app());
}

#[cfg(test)]
mod tests {
    #[test]
    fn increment_updates_the_label() {
        assert_eq!(super::label_after_increment(), "Count: 1 (doubled: 2)");
    }
}
