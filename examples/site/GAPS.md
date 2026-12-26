# Landing page gap list

`examples/site/landing.gr` is the grapheme-lang.org landing page in the syntax adopted 2026-12-17 (grapheme PR #72). `scripts/site-build.sh` renders it with `grapheme-ui html`. The compiler records consts (inlined), themes, named styles, `below(px)`, view parameters, and slots. This crate paints them.

## What the page can say now

- `theme SiteTheme` with a `dark` block. HTML writes `--gr-theme-SiteTheme-*` and overrides tokens that declare `dark` under `prefers-color-scheme: dark`. Native uses the light value or the dark value from the OS appearance.
- `style NavLink` and `style PrimaryLink`. Inline `style { }` on the same element replaces matching keys.
- `view LinkList(heading, items)` and `view PageSection(eyebrow = "")` with `slot body`. grapheme-ui copies the callee under the call, substitutes the arguments, and puts the `$fills` child in the `$slot` hole before the session evaluates the tree. The session itself still walks a `$view` in the caller's scope.
- `below(760) { direction: column }` on the release panel, `below(800) { columns: [1, 1] }` and `below(600) { columns: [1] }` on the footer grid, and `below(1000)` on the refusal row. HTML emits `@media (max-width)`. At 600px a `footer` lays each link group out inline and draws a divider under the brand column. The native projector reads rndr's `Viewport` (800px when that resource is absent).
- `position: sticky` and `top: 0` on the nav. Native inserts rndr's `Sticky`.
- `wrap: true` on the nav and the call-to-action row. Native inserts rndr's `Wrap`.
- `font`, `size`, `line_height` (a float is a ratio, an int is px), `letter_spacing`, `transform`, `radius`, `border`, `decoration`, `whitespace`, `opacity`, and `margin: { x: auto }`. An omitted `line_height` next to `size` keeps the text role's line-box ratio, so a 40px title does not keep a 28px line box.
- Fluid lengths (`rem`, `em`, `vw`, `vh`, `ch`, `clamp()`, `min()`, `max()`, and `+/-` arithmetic emitted as `calc(...)`). The landing page uses `clamp(1rem, 4vw, 3rem)` page padding, `clamp(1.75rem, 3vw, 2.5rem)` headline sizing, `ch` measure caps, and `min: { height: 100vh - 3.5rem - 5rem }` on `main`.
- Responsive `visible: Bool` (including inside `below(px)`). Below 720px, the desktop nav hides (`display: none`) and the `Menu` / `Close` button toggles `menu_open` via `ToggleMenu` to show the mobile link drawer. Native maps `visible: false` to `rndr_core::Hidden`.
- `Grid` column lists still come from one function. A `below()` `columns` entry replaces the list there.

## 1. The face is named in the page and loaded by the site build

`font: "IBM Plex Sans"` sets `font-family` and, on native, `TextStyle.family`. It does not fetch a file. `scripts/site-build.sh` passes `--head` links that load IBM Plex Sans 400/500/600 and IBM Plex Mono 400/500 from Google Fonts, the same faces grapheme-lang.org requests. HTML tries those faces first (`IBM Plex Sans`, then Inter; `IBM Plex Mono`, then `ui-monospace`), so text that does not set `font` paints the loaded face. A page that does not load the file still paints Inter. rndr 0.9's builtin shaper uses the faces already registered (bitmap, and Inter when that face is installed). A missing family falls back. The `|>` mark asks for the mono const; on native, without the face, it is the builtin face.

A `Column`, `Row`, `Grid`, `Stack`, or `Scroll` whose key is `header`, `nav`, `main`, `footer`, or `section` is that element. A key `section_<name>` is also a section, because a view call replaces the callee root's key and two sections under one parent cannot both be named `section`. The landing page uses those keys. There is no catalog prop for any other tag.

## 2. Native is the rndr 0.9 subset

HTML has the full key set. Native degrades where rndr 0.9 has no matching widget:

- `decoration: none` removes the short-form link underline (`TextSpan`). Underline on a plain `Text` is not a span, so a non-link underline is CSS only.
- `transform` rewrites the label string (`uppercase`, `lowercase`, `capitalize`). It is not a paint-time transform, so a later reader of the label sees the cased text.
- `whitespace: pre` keeps the characters. `normal` and `nowrap` collapse whitespace. `pre` and `nowrap` use `TextOverflow::Visible` (one line); `normal` and `pre_wrap` use `Wrap`. A parent that forces a width can still wrap a `pre` line inside the text engine.
- `margin: { x: auto }` centers with `AlignSelf::Center`. A vertical `auto` margin does not.
- `letter_spacing` is ems in CSS and points (`em * size`) on `TextStyle`.
- Interaction states still restyle button paint on native. A `hover` that only changes layout is CSS. The button face still follows `hover`, `pressed`, `focused`, and `disabled`.
- Breakpoints and viewport lengths (`vw`, `vh`) follow `Viewport`. A headless world with no viewport resource is 800×600, so `below(900)` applies and `below(760)` does not until something sets the viewport.

`examples/site-rndr` draws this page with rndr in the browser, and works around what native still lacks for it:

- A `Markdown` node in a column that hugs has no height, because rndr's markdown view is a scrollport. The host mounts it as text and marks the inline code itself.
- rndr insets every label by 12x8 points, and lays out a label's vertical margins centered, so unequal ones shift the text by half the difference.
- A node a column stretches is sized before it has its width, so text that wraps inside it got too little height. The host makes those nodes `fill`.
- The footer's link groups stay stacked at 600px; the inline row is HTML's.

## 3. Browser effects, live runs, playground, and docs (Phase 3)

`examples/hydrate` and `HtmlSession` attach to `data-gr-key` / `data-gr-target-*` and register the `browser` host capability module (`browser.run_grapheme`, `browser.location`, `browser.replace_url`, `browser.copy_text`, `browser.share_playground`, `browser.encode_share`, `browser.decode_share`) with no new Grapheme syntax. On attach, `hydrate-web` invokes `task Init` when declared.

- **Live hero and refusal (`examples/site/landing.gr`):** Both `release.gr` and `needs-http.gr` compile and execute in-tab against the Wasm-safe stdlib profile (`core`, `json`, `csv`, `yaml`, `html`), displaying the live step trace, elapsed time, `gph-…` artifact id, final state / refusal diagnostic, and working `run again` buttons (with SSR initial content and `<noscript>` fallback).
- **Playground (`examples/site/playground.gr`):** Uses the `CodeEditor` catalog element (HTML syntax-highlighted overlay + `<textarea>` with live `input`, `Tab`, `Cmd/Ctrl+Enter`, scroll sync, and native `TextField` fallback) with all 8 production snippets, collapsible `args` JSON editor, `State` / `Trace` / `Raw` tabs, `?example=` loading, and `#code=` share links.
- **Docs and static assets (`examples/site/docs.gr`, `examples/site/not_found.gr`, `scripts/site-build.sh`):** Renders `/`, `/playground/`, `/docs/` redirect, all 17 `DOC_NAV` routes (with GFM tables, blockquotes, horizontal rules, repo-relative link rewriting, desktop sticky sidebar, mobile `≤ 860px` `Contents` drawer, pager, and GitHub edit link), `/404.html`, `CNAME`, `.nojekyll`, `favicon.svg`, `og.png`, `robots.txt`, `sitemap.xml`, and one shared `/pkg/hydrate_web.*` bundle.

## What carried

All production routes, visual tokens (light and dark), responsive breakpoints, semantic landmarks, live Wasm execution, playground editor and share links, docs navigation, Open Graph / Twitter metadata, and IBM Plex font loading are built directly from `.gr` sources by `scripts/site-build.sh`.

