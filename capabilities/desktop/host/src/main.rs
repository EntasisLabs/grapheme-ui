//! Native host for the `desktop` external capability.
//!
//! `grapheme desktop [dir] [flags]` spawns this binary once the project grants
//! `exec.native`, with the mount context (`project_root`, `config`) as JSON in
//! `GRAPHEME_MOUNT_CONTEXT` and the remaining flags as arguments.
//!
//! The program is mounted through [`grapheme_ui::shell::Shell`], so the `.gr`
//! app itself gets no host I/O and no network. `exec.native` is trust in this
//! binary, not a grant passed on to the app.

use std::num::NonZeroU32;
use std::path::PathBuf;
use std::process::ExitCode;

use grapheme_ui::shell::Shell;
use rndr_core::{App, Layout};
use serde::Deserialize;

const CONTEXT_ENV: &str = "GRAPHEME_MOUNT_CONTEXT";
const DEFAULT_MAIN: &str = "app.gr";
#[cfg(feature = "desktop")]
const DEFAULT_SIZE: (u32, u32) = (1200, 820);

const USAGE: &str = "\
usage:
  grapheme desktop [dir] [--dev] [--main FILE] [--glyph NAME]
  grapheme desktop [dir] --check
  grapheme desktop init <dir> [--template app|panel]

  --dev         reload the window when the file is saved
  --main FILE   .gr file to open, relative to the project (default app.gr)
  --glyph NAME  UI glyph to mount; needed only when the file has several
  --check       compile and mount without opening a window

[capabilities.desktop.config] in grapheme.toml sets main, glyph, title,
width and height. A flag wins over the config.";

/// The fields this host reads from the CLI's mount context.
#[derive(Debug, Deserialize)]
struct MountContext {
    project_root: PathBuf,
    #[serde(default)]
    config: Config,
}

/// `[capabilities.desktop.config]`.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Config {
    main: Option<String>,
    glyph: Option<String>,
    title: Option<String>,
    width: Option<NonZeroU32>,
    height: Option<NonZeroU32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Run,
    Dev,
    Check,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Flags {
    dev: bool,
    check: bool,
    help: bool,
    main: Option<String>,
    glyph: Option<String>,
}

#[derive(Debug)]
struct Plan {
    mode: Mode,
    file: PathBuf,
    glyph: Option<String>,
    // Read by the window loop, which a headless build leaves out.
    #[cfg_attr(not(feature = "desktop"), allow(dead_code))]
    title: Option<String>,
    #[cfg_attr(not(feature = "desktop"), allow(dead_code))]
    size: (Option<NonZeroU32>, Option<NonZeroU32>),
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flags = parse_flags(&args)?;
    if flags.help {
        println!("{USAGE}");
        return Ok(());
    }
    let context = std::env::var(CONTEXT_ENV).map_err(|_| {
        format!("{CONTEXT_ENV} is not set; run this through `grapheme desktop`\n{USAGE}")
    })?;
    let plan = plan(flags, &context)?;
    match plan.mode {
        Mode::Check => check(&plan),
        Mode::Run | Mode::Dev => open(plan),
    }
}

fn parse_flags(args: &[String]) -> Result<Flags, String> {
    let mut flags = Flags::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = |what: &str| {
            args.next()
                .filter(|next| !next.starts_with('-'))
                .cloned()
                .ok_or_else(|| format!("{arg} requires {what}\n{USAGE}"))
        };
        match arg.as_str() {
            "--dev" => flags.dev = true,
            "--check" => flags.check = true,
            "--help" | "-h" => flags.help = true,
            "--main" => flags.main = Some(value("a .gr file")?),
            "--glyph" => flags.glyph = Some(value("a glyph name")?),
            other if other.starts_with('-') => {
                return Err(format!("unknown flag '{other}'\n{USAGE}"));
            }
            // The CLI consumes a directory that exists before spawning this.
            other => return Err(format!("project directory '{other}' does not exist")),
        }
    }
    if flags.dev && flags.check {
        return Err(format!("--dev and --check cannot be combined\n{USAGE}"));
    }
    Ok(flags)
}

fn plan(flags: Flags, context: &str) -> Result<Plan, String> {
    let context: MountContext =
        serde_json::from_str(context).map_err(|err| format!("read desktop config: {err}"))?;
    let config = context.config;
    let main = flags
        .main
        .or(config.main)
        .unwrap_or_else(|| DEFAULT_MAIN.to_string());
    let file = context.project_root.join(&main);
    if !file.is_file() {
        return Err(format!(
            "'{}' does not exist; set `main` under [capabilities.desktop.config] or pass --main",
            file.display()
        ));
    }
    Ok(Plan {
        mode: match (flags.dev, flags.check) {
            (true, _) => Mode::Dev,
            (_, true) => Mode::Check,
            _ => Mode::Run,
        },
        file,
        glyph: flags.glyph.or(config.glyph),
        title: config.title,
        size: (config.width, config.height),
    })
}

/// Compile and mount through the same shell as the window, without a display.
fn check(plan: &Plan) -> Result<(), String> {
    let source = std::fs::read_to_string(&plan.file)
        .map_err(|err| format!("failed to read {}: {err}", plan.file.display()))?;
    let mut app = App::new();
    grapheme_ui::install(&mut app);
    let parent = app.world_mut().spawn((Layout::column(),));
    let guest = Shell::new()
        .mount(
            app.world_mut(),
            parent,
            &source,
            Some(&plan.file),
            plan.glyph.as_deref(),
        )
        .map_err(|err| err.to_string())?;
    println!("ok: {} ({})", guest.glyph(), plan.file.display());
    Ok(())
}

#[cfg(not(feature = "desktop"))]
fn open(_plan: Plan) -> Result<(), String> {
    Err(
        "this grapheme-desktop was built without the `desktop` feature; \
         build it with ./capabilities/desktop/build.sh"
            .to_string(),
    )
}

#[cfg(feature = "desktop")]
fn open(plan: Plan) -> Result<(), String> {
    use grapheme_ui::desktop::{dev_file_with, run_file_with};

    require_display()?;
    let width = plan.size.0.map_or(DEFAULT_SIZE.0, NonZeroU32::get);
    let height = plan.size.1.map_or(DEFAULT_SIZE.1, NonZeroU32::get);
    let mut shell = Shell::new().window_size(width as f32, height as f32);
    if let Some(title) = plan.title {
        shell = shell.title(title);
    }
    let glyph = plan.glyph.as_deref();
    match plan.mode {
        Mode::Dev => dev_file_with(shell, &plan.file, glyph),
        Mode::Run | Mode::Check => run_file_with(shell, &plan.file, glyph),
    }
    .map_err(|err| err.to_string())
}

/// rndr panics when it cannot create an event loop. On Linux and the BSDs the
/// usual cause is a session with no display server, so say that instead.
/// winit also panics when a backend library it dlopens is missing.
#[cfg(feature = "desktop")]
fn require_display() -> Result<(), String> {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
        let wayland = ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"].into_iter().any(set);
        let x11 = set("DISPLAY");
        if !wayland && !x11 {
            return Err("no display: neither WAYLAND_DISPLAY nor DISPLAY is set. \
                 `grapheme desktop --check` works without one"
                .to_string());
        }
        if x11 {
            require_linux_lib(
                &["libxkbcommon-x11.so.0", "libxkbcommon-x11.so"],
                "libxkbcommon-x11",
                "On Debian/Ubuntu: sudo apt-get install libxkbcommon-x11-0",
            )?;
            require_linux_lib(
                &["libxcb.so.1", "libxcb.so"],
                "libxcb",
                "On Debian/Ubuntu: sudo apt-get install libxcb1",
            )?;
        }
        if wayland {
            require_linux_lib(
                &["libwayland-client.so.0", "libwayland-client.so"],
                "libwayland-client",
                "On Debian/Ubuntu: sudo apt-get install libwayland-client0",
            )?;
        }
    }
    Ok(())
}

#[cfg(all(feature = "desktop", unix, not(target_os = "macos")))]
fn require_linux_lib(sonames: &[&str], label: &str, hint: &str) -> Result<(), String> {
    for name in sonames {
        if unsafe { libloading::Library::new(*name) }.is_ok() {
            return Ok(());
        }
    }
    Err(format!(
        "this Linux desktop build needs {label} to open a window. {hint}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| arg.to_string()).collect()
    }

    fn template_context(config: &str) -> String {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../templates/app");
        format!(
            r#"{{"project_root":{},"config":{config},"cli_args":[]}}"#,
            serde_json::to_string(root).unwrap()
        )
    }

    #[test]
    fn flags_win_over_config() {
        let flags = parse_flags(&args(&["--dev", "--glyph", "FromFlag"])).unwrap();
        let context = template_context(
            r#"{"main":"app.gr","glyph":"FromConfig","title":"T","width":400,"height":300}"#,
        );
        let plan = plan(flags, &context).unwrap();
        assert_eq!(plan.mode, Mode::Dev);
        assert_eq!(plan.glyph.as_deref(), Some("FromFlag"));
        assert_eq!(plan.title.as_deref(), Some("T"));
        assert_eq!(plan.size, (NonZeroU32::new(400), NonZeroU32::new(300)));
    }

    #[test]
    fn main_defaults_to_app_gr_and_a_missing_file_names_the_setting() {
        let default = plan(Flags::default(), &template_context("{}")).unwrap();
        assert_eq!(default.mode, Mode::Run);
        assert!(default.file.ends_with("app.gr"));

        let flags = parse_flags(&args(&["--main", "nope.gr"])).unwrap();
        let err = plan(flags, &template_context("{}")).unwrap_err();
        assert!(err.contains("nope.gr") && err.contains("--main"), "{err}");
    }

    #[test]
    fn mistakes_are_refused() {
        for (list, want) in [
            (&["--bogus"][..], "unknown flag '--bogus'"),
            (&["typo-dir"][..], "'typo-dir' does not exist"),
            (&["--glyph"][..], "--glyph requires"),
            (&["--main", "--dev"][..], "--main requires"),
            (&["--dev", "--check"][..], "cannot be combined"),
        ] {
            let err = parse_flags(&args(list)).unwrap_err();
            assert!(err.contains(want), "{list:?}: {err}");
        }
        for (config, want) in [(r#"{"titel":"x"}"#, "titel"), (r#"{"width":0}"#, "nonzero")] {
            let err = plan(Flags::default(), &template_context(config)).unwrap_err();
            assert!(err.contains(want), "{config}: {err}");
        }
    }
}
