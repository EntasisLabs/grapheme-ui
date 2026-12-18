//! `grapheme-ui run|dev|html <file.gr>`
//!
//! `run` and `dev` compile a Grapheme UI glyph and open it in an rndr window
//! titled with the glyph name, through [`grapheme_ui::shell::Shell`]. `dev`
//! also reloads the window when the file is saved. Compile failures print
//! diagnostics and exit non-zero. The window itself needs the `desktop`
//! feature and a display.
//!
//! `html` writes the same glyph as one HTML document. It does not open a
//! window. The `html` feature is on by default.
//!
//! ```text
//! cargo run -p grapheme-ui-cli --features desktop -- run examples/feed-view.gr
//! cargo run -p grapheme-ui-cli --features desktop -- dev examples/glass-panel.gr
//! cargo run -p grapheme-ui-cli -- html examples/counter/counter.gr --out counter.html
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
    Html,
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
        "html" => Command::Html,
        other => {
            return Err(CliError::Usage(format!(
                "unknown command '{other}'\n{}",
                usage()
            )));
        }
    };
    match command {
        Command::Run | Command::Dev => {
            let parsed = parse_run_args(&args[1..])?;
            launch(command, &parsed.file, parsed.glyph.as_deref())
        }
        Command::Html => render_html(&args[1..]),
    }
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
  grapheme-ui html <file.gr> [--glyph NAME] [--out FILE | --stdout]
      [--title TEXT] [--description TEXT] [--canonical URL] [--lang LANG]
      [--og-title TEXT] [--og-description TEXT] [--og-image URL]
      [--og-image-width PX] [--og-image-height PX] [--og-image-alt TEXT]
      [--og-url URL] [--og-type TYPE] [--site-name TEXT]
      [--twitter-card CARD] [--twitter-title TEXT]
      [--twitter-description TEXT] [--twitter-image URL]
      [--theme-color COLOR] [--theme-color-dark COLOR]
      [--favicon HREF]
      [--head LINK]

`run` and `dev` compile the file and open its UI glyph in a window titled
with the glyph name. With no --glyph, the file must contain exactly one.
Compile errors print a message and a line and column when the compiler
reports them. `dev` reloads the window on save. A save that fails keeps the
last good UI and shows the diagnostics in an overlay.

The shell allows every registered element (including Card, Switch, Slider),
every op, every store field, and style roles. It grants no host I/O, so no
network. An app that needs http embeds grapheme_ui::shell::Shell with a
manifest grant and a policy guard.

The window needs a display build:
  cargo run -p grapheme-ui-cli --features desktop -- run <file.gr>

`html` writes that glyph as one HTML document. The default file is the
input path with a .html extension. `--stdout` prints the document instead.
`--title` defaults to the glyph name. Description, canonical URL, and
Open Graph tags are omitted until the matching flag is set, except
og:title (the title), og:type (website), and og:url when a canonical URL
is set. `--og-image-width`, `--og-image-height`, and `--og-image-alt` are
written only when `--og-image` is set. `--twitter-card` is `summary`,
`summary_large_image`, `app`, or `player`; title, description, and image
default to the Open Graph values. `--theme-color` and `--theme-color-dark`
are `#rgb` or `#rrggbb`. `--favicon` is an http(s) URL or a relative path.
`--head` is repeatable. Each value is one `<link>` element written
into `<head>` before the stylesheet (a font stylesheet or a preconnect).
`font` in a style block only names a family; this flag is what loads it.
Text that does not set `font` tries IBM Plex Sans, then Inter."
        .to_string()
}

#[cfg(feature = "html")]
struct HtmlArgs {
    file: PathBuf,
    glyph: Option<String>,
    out: Option<PathBuf>,
    stdout: bool,
    meta: grapheme_ui::html::PageMeta,
}

fn render_html(args: &[String]) -> Result<(), CliError> {
    #[cfg(not(feature = "html"))]
    {
        let _ = args;
        return Err(CliError::Message(
            "grapheme-ui html needs the html feature. Rebuild without --no-default-features."
                .to_string(),
        ));
    }
    #[cfg(feature = "html")]
    {
        let parsed = parse_html_args(args)?;
        let page =
            grapheme_ui::html::render_path(&parsed.file, parsed.glyph.as_deref(), &parsed.meta)
                .map_err(map_html)?;
        for warning in &page.warnings {
            eprintln!(
                "warning: {}: {}: {}",
                warning.element, warning.key, warning.message
            );
        }
        if parsed.stdout {
            print!("{}", page.html);
            if !page.html.ends_with('\n') {
                println!();
            }
        } else {
            let path = parsed
                .out
                .unwrap_or_else(|| parsed.file.with_extension("html"));
            page.write(&path).map_err(map_html)?;
            eprintln!("wrote {}", path.display());
        }
        Ok(())
    }
}

#[cfg(feature = "html")]
fn map_html(err: grapheme_ui::html::HtmlError) -> CliError {
    match err {
        grapheme_ui::html::HtmlError::Load(err) => CliError::Load(err),
        other => CliError::Message(other.to_string()),
    }
}

#[cfg(feature = "html")]
fn parse_px(flag: &str, raw: &str) -> Result<u32, CliError> {
    let value: u32 = raw.parse().map_err(|_| {
        CliError::Usage(format!(
            "{flag} expects a positive pixel count\n{}",
            usage()
        ))
    })?;
    if value == 0 {
        return Err(CliError::Usage(format!(
            "{flag} expects a positive pixel count\n{}",
            usage()
        )));
    }
    Ok(value)
}

#[cfg(feature = "html")]
fn parse_html_args(args: &[String]) -> Result<HtmlArgs, CliError> {
    let mut file = None;
    let mut glyph = None;
    let mut out = None;
    let mut stdout = false;
    let mut meta = grapheme_ui::html::PageMeta::default();
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        let value = |flag: &str| -> Result<String, CliError> {
            let next = args
                .get(index + 1)
                .ok_or_else(|| CliError::Usage(format!("{flag} requires a value\n{}", usage())))?;
            if next.starts_with('-') && next != "-" {
                return Err(CliError::Usage(format!(
                    "{flag} requires a value\n{}",
                    usage()
                )));
            }
            Ok(next.clone())
        };
        match arg {
            "--glyph" => {
                glyph = Some(value("--glyph")?);
                index += 2;
            }
            "--out" => {
                let path = value("--out")?;
                if path == "-" {
                    stdout = true;
                } else {
                    out = Some(PathBuf::from(path));
                }
                index += 2;
            }
            "--stdout" => {
                stdout = true;
                index += 1;
            }
            "--title" => {
                meta.title = Some(value("--title")?);
                index += 2;
            }
            "--description" => {
                meta.description = Some(value("--description")?);
                index += 2;
            }
            "--canonical" => {
                meta.canonical = Some(value("--canonical")?);
                index += 2;
            }
            "--lang" => {
                meta.lang = Some(value("--lang")?);
                index += 2;
            }
            "--og-title" => {
                meta.og_title = Some(value("--og-title")?);
                index += 2;
            }
            "--og-description" => {
                meta.og_description = Some(value("--og-description")?);
                index += 2;
            }
            "--og-image" => {
                meta.og_image = Some(value("--og-image")?);
                index += 2;
            }
            "--og-image-width" => {
                meta.og_image_width =
                    Some(parse_px("--og-image-width", &value("--og-image-width")?)?);
                index += 2;
            }
            "--og-image-height" => {
                meta.og_image_height =
                    Some(parse_px("--og-image-height", &value("--og-image-height")?)?);
                index += 2;
            }
            "--og-image-alt" => {
                meta.og_image_alt = Some(value("--og-image-alt")?);
                index += 2;
            }
            "--og-url" => {
                meta.og_url = Some(value("--og-url")?);
                index += 2;
            }
            "--og-type" => {
                meta.og_type = Some(value("--og-type")?);
                index += 2;
            }
            "--site-name" => {
                meta.site_name = Some(value("--site-name")?);
                index += 2;
            }
            "--twitter-card" => {
                meta.twitter_card = Some(value("--twitter-card")?);
                index += 2;
            }
            "--twitter-title" => {
                meta.twitter_title = Some(value("--twitter-title")?);
                index += 2;
            }
            "--twitter-description" => {
                meta.twitter_description = Some(value("--twitter-description")?);
                index += 2;
            }
            "--twitter-image" => {
                meta.twitter_image = Some(value("--twitter-image")?);
                index += 2;
            }
            "--theme-color" => {
                meta.theme_color = Some(value("--theme-color")?);
                index += 2;
            }
            "--theme-color-dark" => {
                meta.theme_color_dark = Some(value("--theme-color-dark")?);
                index += 2;
            }
            "--favicon" => {
                meta.favicon = Some(value("--favicon")?);
                index += 2;
            }
            "--head" => {
                meta.head.push(value("--head")?);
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
    if stdout && out.is_some() {
        return Err(CliError::Usage(format!(
            "--stdout cannot be combined with --out\n{}",
            usage()
        )));
    }
    let file = file.ok_or_else(|| CliError::Usage(usage()))?;
    Ok(HtmlArgs {
        file,
        glyph,
        out,
        stdout,
        meta,
    })
}

/// Without a window, still report read and compile errors before the feature hint.
#[cfg(not(feature = "desktop"))]
fn launch(command: Command, file: &std::path::Path, glyph: Option<&str>) -> Result<(), CliError> {
    grapheme_ui::load_path(file, glyph).map_err(CliError::Load)?;
    let name = match command {
        Command::Run => "run",
        Command::Dev => "dev",
        Command::Html => {
            return Err(CliError::Message(
                "html is written before the window launcher".into(),
            ));
        }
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
        Command::Html => {
            return Err(CliError::Message(
                "html is written before the window launcher".into(),
            ));
        }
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

    #[cfg(feature = "html")]
    #[test]
    fn html_command_writes_the_counter() {
        let dir = std::env::temp_dir().join(format!("grapheme-ui-html-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("counter.html");
        let src =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/counter/counter.gr");
        render_html(&[
            src.display().to_string(),
            "--out".into(),
            out.display().to_string(),
            "--title".into(),
            "Counter".into(),
            "--description".into(),
            "A counter".into(),
            "--canonical".into(),
            "https://grapheme-lang.org/counter".into(),
        ])
        .unwrap();
        let html = std::fs::read_to_string(&out).unwrap();
        assert!(html.contains("<title>Counter</title>"), "{html}");
        assert!(html.contains("Increment"));
        assert!(html.contains("https://grapheme-lang.org/counter"));
        assert!(html.contains("data-gr-key=\"CounterView/actions/increment\""));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(feature = "html")]
    #[test]
    fn html_command_writes_a_font_stylesheet_link() {
        let dir = std::env::temp_dir().join(format!("grapheme-ui-head-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("counter.html");
        let src =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/counter/counter.gr");
        let href =
            "https://fonts.googleapis.com/css2?family=IBM+Plex+Sans:wght@400;500;600&display=swap";
        render_html(&[
            src.display().to_string(),
            "--out".into(),
            out.display().to_string(),
            "--head".into(),
            "<link rel=\"preconnect\" href=\"https://fonts.gstatic.com\" crossorigin>".into(),
            "--head".into(),
            format!("<link rel=\"stylesheet\" href=\"{href}\">"),
        ])
        .unwrap();
        let html = std::fs::read_to_string(&out).unwrap();
        let head = html.find("<head>").unwrap();
        let style = html.find("<style>").unwrap();
        let links = &html[head..style];
        assert!(
            links.contains(
                "<link rel=\"preconnect\" href=\"https://fonts.gstatic.com\" crossorigin>"
            ),
            "{links}"
        );
        assert!(links.contains("IBM+Plex+Sans:wght@400;500;600"), "{links}");
        assert!(links.contains("&amp;display=swap"), "{links}");
        let rejected = render_html(&[
            src.display().to_string(),
            "--stdout".into(),
            "--head".into(),
            "<script src=\"https://example.com/a.js\"></script>".into(),
        ]);
        assert!(rejected.is_err(), "a script is not a head link");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
