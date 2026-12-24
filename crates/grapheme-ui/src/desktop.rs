//! Native window loop. Enable the crate feature `desktop`.
//!
//! Headless tests never call [`run`]. Opening a window needs a display.
//!
//! [`run_file`], [`dev_file`] and [`run_program`] are the standalone shell:
//! they mount the program through [`crate::shell::Shell`], the same guest
//! path an rndr host uses, under a padded full-window column.

use std::fmt;
use std::path::Path;

use rndr_core::{
    App, Color, Entity, Layout, LogicalSize, Padding, Parent, Scroll, Size, WindowConfig, World,
};
use rndr_ui::{Appearance, Token, UiTheme};

use crate::guest::GuestError;
use crate::shell::{Shell, install_dev_reload};
use crate::style::ForcedAppearance;
use crate::{Diagnostic, GraphemeUiError, LoadError, LoadedProgram, install};

/// Extra window, for a host that outgrows the single [`run`] loop.
///
/// Re-exported so the `desktop` feature's direct `rndr_render` dependency is
/// the winit/wgpu crate, not only a transitive edge through the `rndr` facade.
pub use rndr_render::Session;

/// Open the window described by [`rndr_core::WindowConfig`] and block until it closes.
///
/// Drain Grapheme actions with [`crate::GraphemeSurface::drive`] or
/// [`crate::guest::GuestHandle::drive`] before calling this, so a click is
/// applied on the Update of the frame that activated the button.
/// [`crate::install`] must already have run.
pub fn run(app: App) {
    rndr::run(app);
}

/// Failure from [`run_file`], [`dev_file`] or [`run_program`].
#[derive(Debug)]
pub enum RunFileError {
    /// The file could not be read.
    Load(LoadError),
    /// The shell did not mount or drive the program. A compile error or a
    /// manifest refusal is [`GraphemeUiError::Guest`], with every diagnostic.
    Surface(GraphemeUiError),
}

impl fmt::Display for RunFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Load(error) => write!(f, "{error}"),
            Self::Surface(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for RunFileError {}

impl From<GuestError> for RunFileError {
    fn from(error: GuestError) -> Self {
        Self::Surface(GraphemeUiError::Guest(error))
    }
}

/// Open a loaded program's glyph in the default [`Shell`] and block until
/// the window closes.
pub fn run_program(loaded: &LoadedProgram) -> Result<(), RunFileError> {
    run_program_with(Shell::new(), loaded)
}

/// [`run_program`] with explicit shell hooks and manifest.
pub fn run_program_with(shell: Shell, loaded: &LoadedProgram) -> Result<(), RunFileError> {
    let (app, _) = open(shell, "", &loaded.source, None, Some(&loaded.glyph))?;
    run(app);
    Ok(())
}

/// Open `path` in the default [`Shell`] and block until the window closes.
/// With no `glyph`, the file must contain exactly one UI glyph.
pub fn run_file(path: &Path, glyph: Option<&str>) -> Result<(), RunFileError> {
    run_file_with(Shell::new(), path, glyph)
}

/// [`run_file`] with explicit shell hooks and manifest.
pub fn run_file_with(shell: Shell, path: &Path, glyph: Option<&str>) -> Result<(), RunFileError> {
    let source = read(path)?;
    let (app, _) = open(shell, "", &source, Some(path), glyph)?;
    run(app);
    Ok(())
}

/// Open `path` in the default [`Shell`] and reload it in place when the file is saved.
///
/// A save that still compiles migrates the session (plain fields kept,
/// transient fields reset). A save that does not compile, or that misses a
/// budget and rolls back, leaves the last good tree up and shows every
/// [`crate::guest::ReloadReport`] diagnostic in the error overlay.
/// The window loop wakes within one file-watch event of the save.
pub fn dev_file(path: &Path, glyph: Option<&str>) -> Result<(), RunFileError> {
    dev_file_with(Shell::new(), path, glyph)
}

/// [`dev_file`] with explicit shell hooks and manifest.
pub fn dev_file_with(shell: Shell, path: &Path, glyph: Option<&str>) -> Result<(), RunFileError> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (shell, path, glyph);
        return Err(RunFileError::Surface(GraphemeUiError::Usage(
            "the file watcher is native-only".into(),
        )));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::thread;
        use std::time::Duration;

        use rndr_core::frame_wake;

        use crate::watch::FileWatch;

        let source = read(path)?;
        let (mut app, root) = open(shell, " — dev", &source, Some(path), glyph)?;
        let tx = install_dev_reload(&mut app, root, Some(path));

        let wake = frame_wake(app.world());
        let watch_path = path.to_path_buf();
        thread::Builder::new()
            .name("grapheme-ui-dev".into())
            .spawn(move || {
                let Ok(mut watch) = FileWatch::open(&watch_path) else {
                    return;
                };
                loop {
                    if let Some(text) = watch.wait_change(Duration::from_secs(60)) {
                        if tx.send(text).is_err() {
                            break;
                        }
                        wake.wake();
                    }
                }
            })
            .map_err(|err| {
                RunFileError::Surface(GraphemeUiError::Usage(format!("start file watcher: {err}")))
            })?;
        run(app);
        Ok(())
    }
}

/// Window titled with [`Shell::title`] (the glyph name by default), a column
/// filling it (full-bleed when the mounted root scrolls or paints its own
/// surface, otherwise comfortably padded), and the program mounted and driven
/// under that column. Returns the guest root.
fn open(
    shell: Shell,
    title_suffix: &str,
    source: &str,
    file: Option<&Path>,
    glyph: Option<&str>,
) -> Result<(App, Entity), GuestError> {
    let (title, window_size) = shell.window();
    let (width, height) = window_size.unwrap_or((1200.0, 820.0));
    let mut app = App::new();
    install(&mut app);
    // rndr_render clears the swapchain to a dark colour (`tokens::CLEAR`)
    // regardless of OS appearance. `UiPlugin` inserts the light `UiTheme`,
    // so `rndr_view` labels (Slider, Card text) paint dark ink on that
    // canvas. Pin the dark palette before mount so those widgets match.
    pin_window_theme(app.world_mut());
    let canvas = app
        .world()
        .resource::<UiTheme>()
        .map(|theme| theme.color(Token::Canvas))
        .unwrap_or(Color::rgb(0.06, 0.07, 0.09));
    let parent = app.world_mut().spawn((
        Layout {
            padding: 16.0,
            gap: 8.0,
            width: Size::Fill,
            height: Size::Fill,
            ..Layout::column()
        },
        canvas,
    ));
    let guest = shell.mount(app.world_mut(), parent, source, file, glyph)?;
    let root = guest.root();
    if is_full_bleed_root(app.world(), root)
        && let Some(layout) = app.world_mut().get_mut::<Layout>(parent)
    {
        layout.padding = 0.0;
        layout.gap = 0.0;
    }
    app.world_mut().insert_resource(WindowConfig {
        title: format!(
            "{}{title_suffix}",
            title.as_deref().unwrap_or(guest.glyph())
        ),
        size: LogicalSize::new(width, height),
        // A window asked to open smaller than the usual floor keeps that size.
        min_size: Some(LogicalSize::new(width.min(640.0), height.min(480.0))),
        ..WindowConfig::default()
    });
    guest.drive(&mut app)?;
    Ok((app, root))
}

/// Dark `UiTheme` matching the window clear colour, held across layout so
/// `follow_appearance` cannot switch back to the light palette.
fn pin_window_theme(world: &mut World) {
    let mut theme = world
        .resource::<UiTheme>()
        .cloned()
        .unwrap_or_else(UiTheme::default);
    theme.appearance = Appearance::Dark;
    rndr_ui::apply_theme_bridge(world, theme);
    world.insert_resource(ForcedAppearance(Appearance::Dark));
}

fn is_full_bleed_root(world: &World, guest_root: Entity) -> bool {
    world.entities_with::<Parent>().into_iter().any(|entity| {
        world.get::<Parent>(entity).map(|p| p.entity) == Some(guest_root)
            && (world.has::<Scroll>(entity)
                || world.has::<Color>(entity)
                || world.has::<Padding>(entity))
    })
}

fn read(path: &Path) -> Result<String, RunFileError> {
    std::fs::read_to_string(path).map_err(|err| {
        RunFileError::Load(LoadError {
            diagnostics: vec![Diagnostic {
                message: format!("failed to read {}: {err}", path.display()),
                file: Some(path.display().to_string()),
                line: None,
                column: None,
            }],
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "state S { n: Int = 0 }
mutation Bump on S { apply { n: $n + 1 } }
view V on S { Column { label: Text(\"n {$n}\") } }
glyph Sample on S { expose Bump V }
";

    fn window(shell: Shell, suffix: &str) -> (String, LogicalSize, Option<LogicalSize>) {
        let (app, _) = open(shell, suffix, SOURCE, None, None).expect("mounts");
        let config = app.world().resource::<WindowConfig>().expect("window");
        (config.title.clone(), config.size, config.min_size)
    }

    #[test]
    fn window_defaults_to_the_glyph_name() {
        let (title, size, min) = window(Shell::new(), " — dev");
        assert_eq!(title, "Sample — dev");
        assert_eq!(size, LogicalSize::new(1200.0, 820.0));
        assert_eq!(min, Some(LogicalSize::new(640.0, 480.0)));
    }

    #[test]
    fn shell_sets_title_and_a_size_below_the_default_minimum() {
        let shell = Shell::new().title("Notes").window_size(400.0, 900.0);
        let (title, size, min) = window(shell, "");
        assert_eq!(title, "Notes");
        assert_eq!(size, LogicalSize::new(400.0, 900.0));
        assert_eq!(min, Some(LogicalSize::new(400.0, 480.0)));
    }

    #[test]
    fn window_pins_the_dark_theme_that_matches_the_canvas() {
        let (app, _) = open(Shell::new(), "", SOURCE, None, None).expect("mounts");
        let theme = app.world().resource::<UiTheme>().expect("theme");
        assert_eq!(theme.appearance, Appearance::Dark);
        assert!(
            app.world()
                .resource::<ForcedAppearance>()
                .is_some_and(|forced| forced.0 == Appearance::Dark)
        );
    }
}
