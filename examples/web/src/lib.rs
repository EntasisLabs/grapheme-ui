//! Counter in the browser.
//!
//! The host build mounts `CounterApp` and invokes Increment with no window.
//! The wasm build with `--features web` starts that same app in rndr's canvas
//! (`<canvas id="rndr">`) when a WebGPU adapter exists. Without one, `start`
//! returns `CanvasError` and does not call `rndr_render::run`, so a panic
//! in the renderer cannot take the page down. Static HTML outside the canvas
//! stays. The page shows a fallback in the canvas container.
//!
//! WebGL2 is not used. wgpu's `webgl` feature compiles `wgpu-core` into the
//! wasm binary and, on wasm, makes GPU resources `!Send` and `!Sync`. rndr's
//! effect traits require `Sync`, so that feature does not build. `start`
//! therefore treats a WebGL2 context as still unavailable and does not call
//! `run`.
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

/// Graphics backend the canvas runner can start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasBackend {
    /// `navigator.gpu.requestAdapter` returned an adapter.
    WebGpu,
    /// WebGPU was missing and this build links wgpu's WebGL2 backend.
    WebGl2,
}

/// The canvas runner did not start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasError {
    /// No usable graphics backend.
    ///
    /// `webgl2_present` means a throwaway canvas accepted a `webgl2` context.
    /// This build still does not call `rndr_render::run`. wgpu's WebGL2
    /// backend does not build inside rndr: on wasm it makes GPU resources
    /// `!Send` and `!Sync`, and it compiles `wgpu-core` into the binary.
    NoAdapter {
        /// A `webgl2` context could be created.
        webgl2_present: bool,
    },
}

impl std::fmt::Display for CanvasError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoAdapter {
                webgl2_present: false,
            } => f.write_str("no graphics adapter"),
            Self::NoAdapter {
                webgl2_present: true,
            } => {
                f.write_str("no graphics adapter; WebGL2 is present but this build does not use it")
            }
        }
    }
}

impl std::error::Error for CanvasError {}

/// WebGL2 is not a linked backend. See `CanvasError::NoAdapter`.
const WEBGL_FALLBACK_LINKED: bool = false;

/// Choose a backend from probe results.
///
/// WebGPU wins. WebGL2 is selected only when `WEBGL_FALLBACK_LINKED` is set.
/// It is not: calling `rndr_render::run` without a WebGPU adapter panics on
/// rndr 0.9.0, and the WebGL2 backend does not build in rndr.
pub fn startup_from_probe(webgpu: bool, webgl2: bool) -> Result<CanvasBackend, CanvasError> {
    if webgpu {
        return Ok(CanvasBackend::WebGpu);
    }
    if webgl2 && WEBGL_FALLBACK_LINKED {
        return Ok(CanvasBackend::WebGl2);
    }
    Err(CanvasError::NoAdapter {
        webgl2_present: webgl2,
    })
}

/// Headless wasm entry. Node calls this; it does not open a canvas.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn mounted_counter_label() -> String {
    label_after_increment()
}

/// Resolve the canvas backend, or reject with [`CanvasError`]'s message.
///
/// Node has no `window`, so this rejects with `no graphics adapter` and does
/// not touch rndr.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub async fn canvas_startup() -> Result<String, wasm_bindgen::JsValue> {
    let backend = probe_startup().await?;
    Ok(match backend {
        CanvasBackend::WebGpu => "webgpu",
        CanvasBackend::WebGl2 => "webgl2",
    }
    .to_string())
}

/// Browser entry. The page calls this after loading the module.
///
/// Returns [`CanvasError`] when no backend is usable and does not call
/// `rndr_render::run`, so the page's other HTML stays up.
#[cfg(all(target_arch = "wasm32", feature = "web"))]
#[wasm_bindgen::prelude::wasm_bindgen]
pub async fn start() -> Result<(), wasm_bindgen::JsValue> {
    console_error_panic_hook::set_once();
    let backend = probe_startup().await?;
    match backend {
        CanvasBackend::WebGpu | CanvasBackend::WebGl2 => {
            rndr_render::run(app());
            Ok(())
        }
    }
}

#[cfg(target_arch = "wasm32")]
async fn probe_startup() -> Result<CanvasBackend, wasm_bindgen::JsValue> {
    let webgpu = webgpu_adapter().await;
    let webgl2 = !webgpu && webgl2_context();
    startup_from_probe(webgpu, webgl2)
        .map_err(|err| wasm_bindgen::JsValue::from_str(&err.to_string()))
}

#[cfg(target_arch = "wasm32")]
async fn webgpu_adapter() -> bool {
    use wasm_bindgen::JsCast;

    let Some(window) = web_sys::window() else {
        return false;
    };
    let navigator = window.navigator();
    let Ok(gpu) = js_sys::Reflect::get(&navigator, &wasm_bindgen::JsValue::from_str("gpu")) else {
        return false;
    };
    if gpu.is_null() || gpu.is_undefined() {
        return false;
    }
    let Ok(request) =
        js_sys::Reflect::get(&gpu, &wasm_bindgen::JsValue::from_str("requestAdapter"))
    else {
        return false;
    };
    let Ok(request) = request.dyn_into::<js_sys::Function>() else {
        return false;
    };
    let Ok(promise) = request.call0(&gpu) else {
        return false;
    };
    let Ok(adapter) = wasm_bindgen_futures::JsFuture::from(js_sys::Promise::from(promise)).await
    else {
        return false;
    };
    !adapter.is_null() && !adapter.is_undefined()
}

#[cfg(target_arch = "wasm32")]
fn webgl2_context() -> bool {
    use wasm_bindgen::JsCast;

    let Some(window) = web_sys::window() else {
        return false;
    };
    let Some(document) = window.document() else {
        return false;
    };
    let Ok(element) = document.create_element("canvas") else {
        return false;
    };
    let Ok(canvas) = element.dyn_into::<web_sys::HtmlCanvasElement>() else {
        return false;
    };
    canvas.get_context("webgl2").ok().flatten().is_some()
}

#[cfg(test)]
mod tests {
    #[test]
    fn increment_updates_the_label() {
        assert_eq!(super::label_after_increment(), "Count: 1 (doubled: 2)");
    }

    #[test]
    fn missing_adapter_is_a_typed_error() {
        let err = super::startup_from_probe(false, false).unwrap_err();
        assert_eq!(
            err,
            super::CanvasError::NoAdapter {
                webgl2_present: false
            }
        );
        assert_eq!(err.to_string(), "no graphics adapter");
    }

    #[test]
    fn webgl2_is_not_used_until_the_fallback_is_linked() {
        let err = super::startup_from_probe(false, true).unwrap_err();
        assert_eq!(
            err,
            super::CanvasError::NoAdapter {
                webgl2_present: true
            }
        );
        assert!(err.to_string().contains("WebGL2"));
        assert_eq!(
            super::startup_from_probe(true, false).unwrap(),
            super::CanvasBackend::WebGpu
        );
    }
}
