//! `grapheme-ui run|dev <file.gr> [--glyph NAME]`
//!
//! Compiles a Grapheme UI glyph and opens it in an rndr window titled with
//! the glyph name, through [`grapheme_ui::shell::Shell`]. `dev` also reloads
//! the window when the file is saved. Compile failures print diagnostics and
//! exit non-zero. The window itself needs the `desktop` feature and a display.
//!
//! ```text
//! cargo run -p grapheme-ui-cli --features desktop -- run examples/feed-view.gr
//! cargo run -p grapheme-ui-cli --features desktop -- dev examples/glass-panel.gr
//! ```

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use grapheme_ui::{LoadError, format_diagnostic};

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(CliError::Usage(message)) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
        Err(CliError::Load(error)) => {
            if error.diagnostics.is_empty() {
                eprintln!("error: {error}");
            } else {
                for diagnostic in &error.diagnostics {
                    eprintln!("error: {}", format_diagnostic(diagnostic));
                }
            }
            ExitCode::from(1)
        }
        Err(CliError::Message(message)) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}

#[derive(Debug)]
enum CliError {
    Usage(String),
    Load(LoadError),
    Message(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Run,
    Dev,
}

#[derive(Debug)]
struct RunArgs {
    file: PathBuf,
    glyph: Option<String>,
}

fn run(args: Vec<String>) -> Result<(), CliError> {
    if args.is_empty() || args.iter().any(|arg| arg == "--help" || arg == "-h") {
        return Err(CliError::Usage(usage()));
    }
    let command = match args[0].as_str() {
        "run" => Command::Run,
        "dev" => Command::Dev,
        other => {
            return Err(CliError::Usage(format!(
                "unknown command '{other}'\n{}",
                usage()
            )));
        }
    };
    let parsed = parse_run_args(&args[1..])?;
    launch(command, &parsed.file, parsed.glyph.as_deref())
}

fn parse_run_args(args: &[String]) -> Result<RunArgs, CliError> {
    let mut file = None;
    let mut glyph = None;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--glyph" => {
                let name = args.get(index + 1).ok_or_else(|| {
                    CliError::Usage("--glyph requires a glyph name\n".to_string() + &usage())
                })?;
                if name.starts_with('-') {
                    return Err(CliError::Usage(
                        "--glyph requires a glyph name\n".to_string() + &usage(),
                    ));
                }
                glyph = Some(name.clone());
                index += 2;
            }
            other if other.starts_with('-') => {
                return Err(CliError::Usage(format!(
                    "unknown flag '{other}'\n{}",
                    usage()
                )));
            }
            other => {
                if file.is_some() {
                    return Err(CliError::Usage(format!(
                        "unexpected argument '{other}'\n{}",
                        usage()
                    )));
                }
                file = Some(PathBuf::from(other));
                index += 1;
            }
        }
    }
    let file = file.ok_or_else(|| CliError::Usage(usage()))?;
    Ok(RunArgs { file, glyph })
}

fn usage() -> String {
    "\
usage:
  grapheme-ui run <file.gr> [--glyph NAME]
  grapheme-ui dev <file.gr> [--glyph NAME]

Compiles the file and opens its UI glyph in a window titled with the glyph
name. With no --glyph, the file must contain exactly one. Compile errors
print a message and a line and column when the compiler reports them.
`dev` reloads the window on save. A save that fails keeps the last good UI
and shows the diagnostics in an overlay.

The shell allows every registered element (including Card, Switch, Slider),
every op, every store field, and style roles. It grants no host I/O, so no
network. An app that needs http embeds grapheme_ui::shell::Shell with a
manifest grant and a policy guard.

The window needs a display build:
  cargo run -p grapheme-ui-cli --features desktop -- run <file.gr>"
        .to_string()
}

/// Without a window, still report read and compile errors before the feature hint.
#[cfg(not(feature = "desktop"))]
fn launch(command: Command, file: &std::path::Path, glyph: Option<&str>) -> Result<(), CliError> {
    grapheme_ui::load_path(file, glyph).map_err(CliError::Load)?;
    let name = match command {
        Command::Run => "run",
        Command::Dev => "dev",
    };
    Err(CliError::Message(format!(
        "grapheme-ui {name} needs the desktop feature to open a window. \
         Rebuild with: cargo run -p grapheme-ui-cli --features desktop -- {name} <file.gr>"
    )))
}

/// The shell compiles and evaluates the file under its budgets; nothing evaluates it first.
#[cfg(feature = "desktop")]
fn launch(command: Command, file: &std::path::Path, glyph: Option<&str>) -> Result<(), CliError> {
    use grapheme_ui::desktop::{RunFileError, dev_file, run_file};

    let result = match command {
        Command::Run => run_file(file, glyph),
        Command::Dev => dev_file(file, glyph),
    };
    result.map_err(|err| match err {
        RunFileError::Load(error) => CliError::Load(error),
        RunFileError::Surface(error) => CliError::Message(error.to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_run_args_accepts_glyph_before_or_after_the_file() {
        let args = vec![
            "examples/feed-view.gr".into(),
            "--glyph".into(),
            "FeedApp".into(),
        ];
        let parsed = parse_run_args(&args).unwrap();
        assert_eq!(parsed.file, PathBuf::from("examples/feed-view.gr"));
        assert_eq!(parsed.glyph.as_deref(), Some("FeedApp"));

        let args = vec!["--glyph".into(), "FeedApp".into(), "app.gr".into()];
        let parsed = parse_run_args(&args).unwrap();
        assert_eq!(parsed.file, PathBuf::from("app.gr"));
        assert_eq!(parsed.glyph.as_deref(), Some("FeedApp"));
    }

    #[test]
    fn missing_glyph_name_is_usage() {
        let err = parse_run_args(&["--glyph".into()]).unwrap_err();
        assert!(matches!(err, CliError::Usage(_)));
    }
}
