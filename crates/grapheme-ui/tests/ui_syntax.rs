//! HTML for themes, breakpoints, slots, named styles, and line-height scale.
//!
//! `HtmlDom` is the stand-in for a browser document: it parses the page and
//! reads text and the stylesheet the same way a jsdom check would.

use grapheme_ui::html::{HtmlDom, render_str};
use rndr_ui::{Typography, UiTheme};

const PROGRAM: &str = r##"
struct Item {
  label: String
  href: String
}

const FONT = "IBM Plex Sans"

theme SiteTheme {
  paper: "#f5f2ea"
  ink: "#1f3528"
  dark { paper: "#141a16", ink: "#ece8df" }
}

style NavLink {
  size: 14
  weight: medium
  color: SiteTheme.ink
  decoration: none
  hover { color: SiteTheme.paper }
}

view LinkList(heading: String, items: [Item]) {
  col: Column {
    title: Text(content: heading, role: "overline")
    for item in items key item.label {
      Link(label: item.label, href: item.href) { style NavLink }
    }
  }
}

view PageSection(eyebrow: String = "") {
  slot body
  section: Column {
    if eyebrow != "" {
      label: Text(content: eyebrow, role: "overline")
    }
    body
  }
}

state Site {
  learn: [Item] = [
    { label: "Quickstart", href: "https://grapheme-lang.org/docs/quickstart" }
  ]
}

query Ping on Site -> String { "ok" }

view Page on Site {
  shell: Column {
    style { width: fill, fill: SiteTheme.paper, position: sticky, top: 0 }
    title: Text(content: "Scaled title", role: "title") {
      style { font: FONT, size: 40, color: SiteTheme.ink }
    }
    links: Row {
      style { gap: 24, wrap: true, below(760) { direction: column } }
      list: LinkList(heading: "Learn", items: learn)
    }
    section: PageSection(eyebrow: "Fails closed") {
      body: Text(content: "Slot body", role: "reading")
    }
    cols: Grid(columns: [1.4, 1, 1]) {
      style {
        width: fill
        below(900) { columns: [1, 1] }
        below(560) { columns: [1] }
      }
      a: Text(content: "A", role: "label")
      b: Text(content: "B", role: "label")
      c: Text(content: "C", role: "label")
    }
  }
}

glyph App on Site theme SiteTheme { Page }
"##;

#[test]
fn themes_breakpoints_slots_named_styles_and_line_height() {
    let page = render_str(PROGRAM, None, Some("App"), &Default::default()).expect("render");
    assert!(page.warnings.is_empty(), "{:?}", page.warnings);
    let html = &page.html;
    let dom = HtmlDom::parse(html).expect("parse");
    let css = dom.style_text();

    assert!(
        css.contains("--gr-theme-SiteTheme-ink: #1f3528;"),
        "light token\n{css}"
    );
    assert!(
        css.contains("--gr-theme-SiteTheme-paper: #f5f2ea;"),
        "light paper"
    );
    assert!(
        css.contains("@media (prefers-color-scheme: dark) {\n  :root {\n    --gr-theme-SiteTheme-paper: #141a16;\n    --gr-theme-SiteTheme-ink: #ece8df;"),
        "author tokens override in the dark scheme\n{css}"
    );
    assert!(
        html.contains("color: var(--gr-theme-SiteTheme-ink)"),
        "theme paint is a custom property"
    );

    assert!(
        css.contains("@media (max-width: 760px)"),
        "below(760) is a max-width rule\n{css}"
    );
    assert!(css.contains("flex-direction: column"), "direction: column");
    assert!(
        css.contains("@media (max-width: 900px)") && css.contains("grid-template-columns: 1fr 1fr"),
        "footer/grid below(900)"
    );
    assert!(
        css.contains("@media (max-width: 560px)") && css.contains("grid-template-columns: 1fr"),
        "below(560) collapses to one column"
    );
    assert!(css.contains("position: sticky"), "sticky nav");
    assert!(css.contains("flex-wrap: wrap"), "wrapping row");

    assert_eq!(
        dom.text("Page/section/$if/label").as_deref(),
        Some("Fails closed"),
        "slot section still paints its eyebrow, keys {:?}",
        dom.keys()
    );
    assert_eq!(
        dom.text("Page/section/body").as_deref(),
        Some("Slot body"),
        "the filler replaces the slot hole, keys {:?}",
        dom.keys()
    );
    assert_eq!(
        dom.text("Page/links/list/$for/Quickstart/0").as_deref(),
        Some("Quickstart"),
        "LinkList parameter items is the rendered link, keys {:?}",
        dom.keys()
    );

    assert!(
        html.contains("font-size: 14px"),
        "named style NavLink sets size"
    );
    assert!(
        html.contains("text-decoration: none"),
        "named style clears the link underline"
    );
    assert!(
        html.contains(":hover") && html.contains("var(--gr-theme-SiteTheme-paper)"),
        "named style hover merges the theme color"
    );

    let title = UiTheme::default().typography(Typography::Title);
    let ratio = title.line_height.expect("title line ratio");
    let expected = format!("line-height: {}px", format_num(40.0 * f64::from(ratio)));
    assert!(
        html.contains(&expected),
        "size 40 without line_height scales by the title ratio {ratio}, wanted {expected}\n{html}"
    );
    assert!(
        html.contains("font-family: \"IBM Plex Sans\""),
        "const FONT is inlined into font"
    );
    assert!(
        css.contains(":where(a).gr-link {"),
        "the default link rule drops element specificity\n{css}"
    );
    assert!(
        !css.contains("a.gr-link {"),
        "element+class must not beat [data-gr-key]"
    );
    let default_at = css.find(":where(a).gr-link").unwrap();
    let authored_at = css.find("text-decoration: none").unwrap();
    assert!(default_at < authored_at);
    assert!(
        css.contains(".gr-markdown :not(pre) > code {"),
        "inline code in markdown keeps the chip"
    );
    assert!(
        !css.contains(".gr-text-code {\n  background:"),
        "role code is monospace without the chip\n{css}"
    );
}

fn format_num(number: f64) -> String {
    if (number - number.round()).abs() < 1e-9 && number.abs() < 1e15 {
        return format!("{}", number.round() as i64);
    }
    format!("{number:.6}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}
