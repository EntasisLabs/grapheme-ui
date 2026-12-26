# Changelog

All notable changes to grapheme-ui are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.7.0] - 2026-12-26

Depends on grapheme 0.16.0 (`grapheme-sdk`, `grapheme-runtime`, `grapheme-stdlib`, and `grapheme-artifact` from crates.io) and rndr 0.9.1 from crates.io. The bundled `serve` external capability (`capabilities/serve`, tagged separately as `serve-v0.6.0`) targets Grapheme CLI **>=0.14.0**. The mounted `desktop` capability (`capabilities/desktop`) is tagged separately as `desktop-v*`.

### Added

- **Mounted `desktop` external capability (`capabilities/desktop`, #64, #65).** `grapheme desktop [dir]` opens a Grapheme UI app in a native rndr window from a stock `grapheme` CLI (>=0.14.0), with `--dev` live reload, `--check` for a mount without a display, `app` and `panel` templates, and window title and size from `[capabilities.desktop.config]`. The runtime kind is `native`, so a project must grant `exec.native`. `.github/workflows/release-desktop.yml` packs one archive per platform on `desktop-v*` tags.
- **`Shell::title` and `Shell::window_size` (#64, #65).** Set the title bar and initial size `desktop::run_file_with`, `run_program_with` and `dev_file_with` open.
- **Native multiline `CodeEditor` (#63).** The native projector uses a multiline `Editor` with a line-number gutter, live syntax spans, caret preservation on round-trip `on change`, and `Ctrl+Enter` / `Cmd+Enter` routed to `on submit`. `examples/code-editor.gr` is a multi-file workspace.
- **Grapheme site build (`scripts/site-build`, #60).** `scripts/site-build.sh` runs `scripts/site-build/build.gr` through `grapheme site-build` under `fs.read` / `fs.write` / `compiler.compile` grants. `serve_ssr.site_build_init` and `site_build_step` stamp docs, metadata, hydration, and static files. `grapheme_ui::standard_catalog_json()` exposes the merged `grapheme-ui/v2` catalog.
- **grapheme-lang.org v0.14 refresh (#59).** Landing, docs nav, and footers cover governed workflows, renderer-free UI, `grapheme install serve`, and `/docs/capabilities`.

### Changed

- **grapheme 0.16.0 from crates.io (#65, #66).** Was 0.13.1. Desktop apps compile with the same language release as the current CLI.
- **Native desktop shell (#62).** Default window size is `1200×820` (`min 640×480`). Fallback outer padding is `16px`. A full-bleed root (`Scroll`, painted `Color`, or authored `Padding`) drops the outer shell padding and gap.
- **Authored `Button` chrome and `width: fill` (#62, #63).** Authored `padding`, `radius`, `border`, `font`, `line_height`, `letter_spacing`, and `transform` stay on the button face. `width: fill` reaches the inner face so a full-width button hit-tests across the row.
- **Non-auto margins (#62).** Pixel and fluid `margin` edges, including `below(...)` overrides, apply as layout insets on unfilled elements.

### Fixed

- **Desktop window theme (#65).** The standalone window pins the dark `UiTheme` that matches rndr's dark clear colour, so `rndr_view` labels such as the `Slider` caption stay readable.
- **Desktop packaging (#65).** The capability ships `catalog/v2.json`, `build.sh --pack` checks that the Linux binary contains the Wayland and X11 backends, a missing `libxkbcommon-x11` is an error message, and CI installs a packed archive with a stock CLI, scaffolds both templates, and opens a window under Xvfb.
- **Link interaction states (#62).** Hover, pressed, focused, and disabled `fill` and `color` paint on `Link`, including span ink and underline. Pointer leave restores the default link colour. Typography and paint reapply across viewport breakpoints.
- **CodeEditor document switch (#63).** An external document or language change resets the body entity so undo history does not leak across files. Unauthored root fill and border follow theme changes.

## [0.6.0] - 2026-12-20

Depends on grapheme 0.13.1 (`grapheme-sdk`, `grapheme-runtime`, `grapheme-stdlib`, and `grapheme-artifact` from crates.io) and rndr 0.9.1 from crates.io. The bundled `serve` external capability (`capabilities/serve`, tagged separately as `serve-v0.6.0`) targets Grapheme CLI **>=0.14.0**.

### Added

- **Mounted `serve` external capability (`capabilities/serve`, #54, #55, #56).** Self-contained `grapheme.capability/v1` web server package (`serve.gr`, compiler-free `serve_ssr.wasm` WASI worker, bundled `catalog/v2.json`, bundled slim MIR hydrator at `/_gr/pkg/hydrate_slim.{js,wasm}`, and `starter` + `fullstack` templates). Supports file-based routing (`routes/index.gr`, `[slug].gr`, `[...slug].gr`, `404.gr`), single-pass host-seeded SSR, typed async `fetch` server actions (`POST /_gr/action/<name>`) with CSRF enforcement (`Origin`, `Sec-Fetch-Site`, `X-Gr-Action: 1`), client store state passing (`HtmlSession::state_snapshot`), async SPA client-side navigation (`history.pushState` + `popstate`), production-safe HMR default-off (`--dev` / `--hmr` enables SSE `/_gr/hmr`), `./capabilities/serve/build.sh --pack`, `.github/workflows/release-serve.yml` (on `serve-v*` tags), and cross-repo `serve-e2e` CI.
- **Browser host capabilities & `CodeEditor` element (#53).** Added `browser.*` host capabilities (`browser.run_grapheme`, `browser.location`, `browser.replace_url`, `browser.copy_text`, `browser.share_playground`, `browser.encode_share`, `browser.decode_share`) and `serve.action` via `BrowserEffects` (with fallible `invoke_server_action_result` for async browser `fetch`), plus the `CodeEditor` catalog element (`grapheme-ui/v2`) with live Grapheme syntax highlighting, `Tab` indentation, and `Cmd/Ctrl+Enter` submit.
- **Full `grapheme-lang.org` site & playground (#52, #53).** Ported the live hero (`LiveRun`), interactive `/playground` with examples and URL sharing, all `/docs/*` pages, and static site metadata/assets (`scripts/site-build.sh`).
- **Slim MIR-only browser hydrator (`hydrate-web` `--no-default-features`, #55).** Hydrates pre-compiled `#gr-artifact` pages without linking the `.gr` compiler (~1.9 MB raw / ~520 KB gzipped vs ~8.8 MB raw for the full compiler bundle).
- **Head links.** `PageMeta.head` and `grapheme-ui html --head` (repeatable) write one `<link>` into `<head>` before the stylesheet. Allowed relations are `stylesheet`, `preconnect`, `preload`, and `dns-prefetch`, each with an `http` or `https` href. `scripts/site-build.sh` uses it to load IBM Plex Sans 400/500/600 and IBM Plex Mono 400/500 from Google Fonts. `font` in `style { }` still only sets `font-family`.
- **Page meta for the landing card.** `PageMeta` and `grapheme-ui html` accept `--favicon`, `--og-image-width`, `--og-image-height`, `--og-image-alt`, `--twitter-card` (title, description, and image default to the Open Graph values), and `--theme-color` / `--theme-color-dark`. `scripts/site-build.sh` writes the same tags as grapheme-lang.org and copies `examples/site/favicon.svg`.
- **Landmark tags from node keys.** A `Column`, `Row`, `Grid`, `Stack`, or `Scroll` whose own key is `header`, `nav`, `main`, `footer`, or `section` is that HTML element, without `role="group"`. `section_<name>` is also a section, so several sections can share a parent (a view call replaces the callee root's key). Other boxes stay `div`s. `Text` roles are unchanged (`title` is still `h1`, `heading` is still `h2`).

### Changed

- **Async browser hydrator.** Replaced synchronous `XmlHttpRequest` in `examples/hydrate` with async `fetch` (`wasm-bindgen-futures`) for both `serve.action` and SPA navigation/popstate, sending `X-Gr-Action: 1` and snapshotted client store state.
- **Document font.** HTML tries IBM Plex Sans before Inter, and IBM Plex Mono before `ui-monospace`. A page that does not load the face still paints the next family. Text and links that do not set `font` then use the face the landing build loads.
- **Code lines.** `CodeBlock` and fenced markdown wrap with `pre-wrap`. Each source line is a `gr-ln` span whose `--gr-in` is the leading spaces, so a wrapped continuation hangs two characters past that indent.
- **JSON in a code role.** A `Text` with `role: code` whose content is a JSON value is coloured: keys `#cfe0d3`, strings `#f0b48a`, numbers `#9ec9f5`, literals `#e8c38f`. Other code text stays one colour.
- **Off-site links.** When the page has a canonical URL, an `http`/`https` link on another host gets `gr-ext` and the external-link arrow. Same-site links do not.
- **Footer at 600px.** A `footer` whose grid's later columns are link groups lays those groups out inline, with a divider under the brand column. `examples/site/landing.gr` breaks the footer at 800px and 600px.
- **Trace rows.** Direct children of a node keyed `trace` use a 200ms slide-in. `prefers-reduced-motion` turns it off.
- **Landing page.** `examples/site/landing.gr` no longer includes the counter demo. That section is not on grapheme-lang.org. The live counter stays `examples/hydrate` and `examples/counter`. The footer breaks at 800px and 600px, and the page uses `header`, `nav`, `main`, `section`, and `footer`.
- **WebGL2 fallback in `examples/web`.** rndr crates are 0.9.1. The browser example builds `rndr_render` with the `webgl` feature and calls `run` when WebGPU is missing and a WebGL2 context exists. No adapter at all is still `CanvasError::NoAdapter` and does not enter the runner.

### Fixed

- **Native fluid units, viewport resize & scrolling (#52).** Updated `vw`/`vh` on window resize, resolved integer `line_height` against the resolved fluid font size, restored outer `Scroll` on native landing, and hydrated mobile menu toggles in static HTML builds.
- **Strict server-action CSRF & mistyped project directory errors.** `serve_ssr` now rejects bare `POST /_gr/action/<name>` requests lacking `Origin`, `Sec-Fetch-Site: same-origin`, or `X-Gr-Action: 1` (`403 csrf_missing_origin`) and rejects unconsumed positional directory arguments cleanly.
- **PNG goldens on AVX-512 lavapipe.** CI sets `GALLIUM_OVERRIDE_CPU_CAPS=avx` (and keeps `LP_NATIVE_VECTOR_WIDTH=256`). Mesa 25 already caps that width at 256, and the JIT still enables AVX-512 from the host CPU caps, so the focus-ring fringe in `counter-after-typing.png` exceeded the channel tolerance of 40 on EPYC 9V45. The override clears `has_avx512*` and leaves AVX2 plus FMA, which is the path the checked-in PNGs match. The tolerance stays 40.
- **Authored link styles.** The default link rule is `:where(a).gr-link`, so it keeps class specificity. It still beats the user-agent underline, and a later `[data-gr-key]` rule wins for `color` and `text-decoration`. Unstyled links stay `--gr-link` and underlined. `-webkit-text-fill-color` follows that colour, including under `prefers-color-scheme: dark`, so a filled link does not keep the system link blue.
- **Dark landing contrast.** The mark keeps `SiteTheme.ink` behind `SiteTheme.on_ink`. The primary link's hover text uses `on_hover` (`#f5f2ea` in both appearances), so the dark hover fill does not put dark text on a dark button.
- **Code role.** `Text` with `role: code` is monospace without the inline-code chip. The chip stays on `.gr-markdown :not(pre) > code`.

## [0.5.0] - 2026-12-18

Depends on grapheme 0.13.0 (`grapheme-sdk`, `grapheme-runtime`, and `grapheme-artifact`, all from crates.io) and rndr 0.9.0 from crates.io.

### Added

- **Adopted UI syntax.** Consts, `theme` tokens (light value plus optional `dark`), named `style` blocks, `below(px)`, view parameters, and slots render in HTML and in the native projector. A theme colour is a CSS custom property, overridden under `prefers-color-scheme: dark`; native resolves the same token against the OS appearance. `below(px)` is `@media (max-width)` in HTML, including a `grid-template-columns` replacement, and a viewport-width choice in rndr. New style keys (`font`, `line_height`, `letter_spacing`, `transform`, `radius`, `border`, `decoration`, `whitespace`, `opacity`, `margin`, `position: sticky`, `wrap`, `direction`) map to CSS. When `size` is set and `line_height` is omitted, the line box keeps the role's ratio. rndr 0.9 paints sticky, wrap, radius, border, opacity, and font metrics; a custom family is requested and falls back when the face is not registered. `examples/site/landing.gr` is the canonical page for this syntax.

- **`Link` children.** `Link` in `grapheme-ui/v2` has `children: true`. `Link(label:, href:)` is unchanged: the label is the text. With children, HTML writes one `<a>` around them and puts `label` on `aria-label`. The native projector keeps `OpenUrl` on the link, so a press anywhere in the child subtree opens the same `http` / `https` / `mailto` href. `examples/site/landing.gr` wraps the SiteNav mark and wordmark in one link.
- **`Grid`.** `Grid(columns: [1.4, 1, 1, 1])` is a catalog element. `columns` is a list of `fr` weights (`{ "list": "Float" }`). HTML sets `grid-template-columns` and still applies `gap`, `padding`, and `width`. The native projector uses rndr's `Grid` with `Track::Fr` and wraps extra children onto the next row. A missing, empty, or non-positive list warns and lays out one `1fr` column. Both projectors read the weights from one function. A `below()` `columns` entry replaces that list. `examples/site/landing.gr` uses it for the footer.

- **HTML hydration.** `HtmlSession` mounts the program behind a static page and returns DOM patches (text, attributes, control values, inserts, removes, moves) instead of redrawing it. `examples/hydrate` is the counter rendered with `grapheme-ui html`, then a wasm session that listens on `data-gr-key` / `data-gr-target-*` and sets `data-gr-hydrate="done"`. The wasm build does not use WebGPU. A task still finishes on the calling thread before the DOM is patched.
- **Reading elements for a document surface.** `Scroll`, `Link`, `Markdown`, `CodeBlock`, and `Image` are catalog entries in `grapheme-ui/v2` (`examples/content-page.gr`). `Scroll` is a scroll port. `Link` takes `label` and `href` and opens `http`, `https`, and `mailto` through rndr's `request_open_url`. `Markdown` takes `content` and wraps rndr's markdown view, including its link clicks. `CodeBlock` takes `code`, optional `title`, and optional `language`, and colors tokens with rndr's code palette. `Image` takes `src` and `alt`; a local `src` is decoded when `desktop` or `capture` is linked. The guest group `content` names all five, and `Scroll` is also in `layout`. No new language syntax and no new `style { }` properties. rndr 0.9.0 already had the widgets; `rndr_view` does not catalog them, so the adapters live in this crate.
- **Browser session.** On `wasm32-unknown-unknown` the store session runs on the calling thread. Native targets still spawn `grapheme-session`. `web-time` supplies `Instant` and `SystemTime`, so a timed guest and `Harness::settle` can read a clock in the browser. The file watcher stays native-only.
- **`examples/web`.** Mounts `CounterApp` on rndr's WebGPU canvas. `scripts/web-build.sh` builds the wasm and `wasm-bindgen` package. Serve `examples/web` over HTTP. `mounted_counter_label` checks the headless mount without a GPU. `canvas_startup` / `start` return `CanvasError::NoAdapter` when no WebGPU adapter exists and do not call `rndr_render::run`. The page hides the canvas and shows a fallback in that container. WebGL2 is detected and not used: wgpu's `webgl` feature makes GPU resources `!Send` and `!Sync` on wasm, which rndr's effect traits require, and it compiles `wgpu-core` into the wasm binary.
- **Static HTML.** The `html` feature (on by default) walks an evaluated view tree and writes one document: semantic tags, a flexbox stylesheet, theme colors as CSS variables, and `prefers-color-scheme` for light and dark. `hover`, `pressed`, `focused`, and `disabled` become `:hover`, `:active`, `:focus-visible`, and `:disabled`. `grapheme-ui html <file.gr>` writes that file, with `--title`, `--description`, `--canonical`, and Open Graph flags. Each node keeps `data-gr-key` for a later hydration pass. `Scroll` is an overflow container, `Link` is an `<a href>` (`http`, `https`, and `mailto`; external links get `rel="noopener"`), `Markdown` is sanitized semantic HTML, `CodeBlock` is a `<figure>` with token spans, and `Image` is an `<img loading="lazy">`. A name with no emitter is still a `div` with `data-gr-unmapped="true"`. `HtmlCatalog::register` replaces a row without editing the built-in table.
- **Grapheme highlighting.** `CodeBlock` with language `gr` or `grapheme` is coloured from the lexical rules in grapheme 0.12's `grapheme.pest` (comments, strings, numbers, keywords, scalars, `$` variables, `@` directives). The same tokens feed the HTML spans and, when the native code block already highlights, its palette spans. Other languages still use rndr's highlighter. Token colours are `--gr-code-*` variables taken from rndr's code palette.
- **Image URLs.** `Image` `src` accepts an `http` or `https` URL as well as a filesystem path. The HTML emitter uses the URL. The native renderer shows a placeholder (theme fill and the alt text) and does not fetch the bytes. A local file still decodes when `desktop` or `capture` is linked, and the HTML emitter adds `width` and `height` when the header is a PNG, GIF, JPEG, or WebP.

### Fixed

- **Wasm paints before a task body.** A frame-loop invoke on `wasm32` is queued behind `requestAnimationFrame`, so the current view is painted before the task body runs. Native sessions are unchanged: the worker still blocks until the frame presents each `apply`. A synchronous `invoke_action` still runs immediately.

## [0.4.0] - 2026-12-11

Depends on grapheme 0.12.0 (`grapheme-artifact` 0.6.0) and rndr 0.9.0 from crates.io. grapheme is no longer a git dependency.

### Added

- **Long-lived session benchmarks.** `tests/long_lived.rs` (ignored, release) runs thousands of clicks, keystrokes, feed likes and dev reloads through `Shell::new`, and every step prints time per op, the session string table's `len` and `heap_bytes`, the current `intern_bytes` estimate, node count and live heap from a counting allocator. Plain-surface variants separate the guest path's cost. grapheme is pinned to `e372452`, the [grapheme#62](https://github.com/EntasisLabs/grapheme/pull/62) merge.
- **Standalone shell on the guest path.** `shell::Shell` mounts a program through `guest::mount_guest_with`, the same path an rndr host uses for an agent-written script; the shell only owns the window. `desktop::run_file`, `run_program` and `dev_file` (and so `grapheme-ui run|dev`, and `grapheme run|dev` built with `ui`) use `Shell::new()`: `GuestManifest::standalone()`, which allows every registered element including `rndr_view`'s `Card`, `Switch` and `Slider`, every op, every store field, style roles, default budgets, and no host I/O, so no network. `Shell::describe` prints that. `Shell::with_builder` keeps `SurfaceBuilder`'s policy guard, capability interceptor, host factory and extra adapters; granting `http`, `tcp`, `smtp`, `email`, `sql` or `surreal` without `SurfaceBuilder::policy_guard` is a `shell_unguarded_network` mount error. `run_file_with`, `run_program_with` and `dev_file_with` take a `Shell`.
- **Dev reload shows the `ReloadReport`.** `dev_file` reloads through `GuestHandle::reload`, and every diagnostic of the report (compile error, budget miss with `rolled back`) is in the error overlay and on stderr. A failed save keeps the last good tree. `shell::install_dev_reload` is that Update system without the file watcher; `DevReloadStatus` holds the latest report.
- **`grapheme-ui dev`.** `grapheme-ui-cli` gains `dev <file.gr> [--glyph NAME]`, matching `grapheme dev`.
- **`Harness::mount_shell` and `Harness::save`.** Headless tests can mount through a `Shell` and deliver a save to the dev loop; `save` returns that reload's `ReloadReport`. `Harness::guest_diagnostics` reads the guest's latest notes.
- **`GraphemeUiError::Guest`.** A guest or shell refusal, with every `GuestDiagnostic`. `desktop::RunFileError::Surface` carries it for a compile error or manifest refusal.
- **Guest fuel.** `Budgets.eval_time` is the interpreter deadline and `Budgets.max_steps` (default 1_000_000 when unset) is the step cap. Both are set on the guest session before each eval. A loop, call, or recursive entry past the cap is a budget nudge with the fuel span's line and column; that eval is discarded and the last good tree stays. The session can run the next invoke. A reload whose first eval runs out of fuel rolls back. On wasm the deadline is not enforced; the step cap still is. A normal `GraphemeSurface` leaves fuel unset. grapheme is pinned to `d9aa30c`, grapheme main at the [grapheme#60](https://github.com/EntasisLabs/grapheme/pull/60) merge.
- **Guest reload rolls back a budget miss.** A reload that compiles but whose first eval misses a budget restores the previous program, its tree and its field values. `ReloadReport::rolled_back` is set and the diagnostic names the budget. Field values come from a `StoreCheckpoint` taken before the reload, so a field the bad save retyped, and every transient field, keep the value they had instead of resetting to the default. grapheme is pinned to `d45ec4b`, the [grapheme#61](https://github.com/EntasisLabs/grapheme/pull/61) merge (`StoreSession::checkpoint`/`restore`).
- **`GuestManifest::locked` / `deny_all`.** Deny-by-default preset for an agent-written script in a third-party app. `GuestManifest::default()` is `locked()`; `GuestManifest::standalone()` is the shell's preset (host catalog, every op and field, theme roles, no host I/O). This is a breaking change: a host that relied on `default()` granting everything uses `standalone()`. `grant_components`, `grant_ops`, `grant_read`, `grant_write`, `grant_capabilities`, and `grant_theme_roles` widen a locked manifest.
- **Guest embed API.** `guest::mount_guest` interprets an untrusted `.gr` program under a host-owned entity. `GuestManifest` grants components (the host catalog, or a named group such as `controls`), ops, store fields, and host I/O modules. Disallowed components, ops, and fields are compile errors with a `help:` line. A capability that was not granted, or a write to a field the write grant does not name, refuses that invoke and leaves the last good tree up. `eval_time` and `max_nodes` misses discard that eval, keep the last good tree, and stay a nudge; the first miss shows only the error overlay. `GuestHandle::reload` replaces the source without unmounting a good tree when the new source fails. `action_log` records each committed action with its arguments and the store before and after. `GuestHandle::drive` parks any number of guests. `GraphemeSurface::drive` is still one surface per world. `examples/guest-panel` mounts `examples/glass-panel.gr` and shows a refused script's diagnostics on a host label.
- **Element adapter registry.** `SurfaceBuilder::register` and `register_all` install `ElementAdapter`s. The default set is the eight built-ins plus `rndr_view::adapters()`. Their catalogs are merged into the document passed to `element_catalog`, so `Card`, `Switch`, and `Slider` compile and project. The hot path borrows `EvalNode` as `ViewNode` / `PropSlot`. Typed rndr events (`SwitchChanged`, `SelectionChange`, `SliderChange`, button `ActionIntent`, `TextChanged`) become `invoke_action` payloads keyed by entity. `examples/glass-panel.gr` is a glass card with a bound switch and slider.
- **rndr 0.9.0 from crates.io.** `rndr`, `rndr_core`, `rndr_ui`, `rndr_render`, and `rndr_view` are crates.io 0.9.0 instead of the git pin `b163933` ([rndr#184](https://github.com/EntasisLabs/rndr/pull/184)). The keyboard focus ring on lavapipe is a harder blue than rndr 0.8, so `counter-after-typing.png` was recaptured. The other PNG goldens still match within 40.

### Changed

- **grapheme 0.12.0 from crates.io.** `grapheme-sdk` (`slim`), `grapheme-runtime` (defaults off) and `grapheme-artifact` 0.6.0 replace the git pin `b722532`. grapheme 0.12.0 contains every commit the pin named, plus [grapheme#66](https://github.com/EntasisLabs/grapheme/pull/66) catalog prop types, [grapheme#67](https://github.com/EntasisLabs/grapheme/pull/67) statement-body `let`/`throws`, and SurrealDB 4.1.0. No call sites changed.
- **Action log is a ring of field diffs.** `GuestHandle::action_log` keeps the latest `ACTION_LOG_CAPACITY` (256) actions; `set_action_log_capacity` changes that, and `0` turns it off. `ActionRecord.from_state` / `to_state` are replaced by `revision` and `diff` (the commit's `field: [old, new]`), so a click on a 500-row feed no longer copies the store twice. Breaking.
- **`intern_bytes` measures the tree's own strings.** The budget is now `StringInterner::heap_bytes` of the evaluated tree's table, the strings that eval computed, instead of an estimate summed over realized keys and props. The program's frozen strings are not counted. grapheme is pinned to `b722532`, the [grapheme#65](https://github.com/EntasisLabs/grapheme/pull/65) merge commit, which contains the [grapheme#63](https://github.com/EntasisLabs/grapheme/pull/63) merge (`adeea97`: frozen program strings, a string table per tree, `Arc<str>` store strings, 1024-revision log); `tests/long_lived.rs` now prints the tree's own table and the shared program table.
- **Derived edges come from the compiler.** grapheme is pinned to `b722532`, the [grapheme#65](https://github.com/EntasisLabs/grapheme/pull/65) merge commit, which contains the [grapheme#64](https://github.com/EntasisLabs/grapheme/pull/64) merge. The compiler infers each op's legal lifecycle source states (`MirFunction::from_states`) and refuses an invoke from any other state before it runs. A guest sees that as `GuestCode::WrongState`, like any `invalid_transition`; a task makes no capability call first. An `@loop(each:)` may run zero times, so a transition that lives only in that body does not refuse the caller when the list is empty. `DerivedEdges` stays for host rules on top; `AllowDerivedEdges` adds none.
- **One drive list.** `GraphemeSurface::drive` and `GuestHandle::drive` park onto one list drained by `drain_driven`, in park order, instead of two Update systems. Each guest still applies its budgets, action log and derived edges in its own drain. `with_driven_surface` and `guest::with_guest` take the whole list out for the call. `drain_installed` and `guest::drain_guests` are deprecated aliases of `drain_driven`. Still one plain surface per world.
- **Text and Button catalog entries are rndr-view v0.** One name each. `Text` gains an optional typography `role`. `Button` gains an optional `variant` and no longer accepts child elements. `content`, `label`, and `enabled` were not renamed. A removed child or an unknown prop on those elements says so. grapheme-ui's projectors still draw `Text` and `Button` so existing screens keep their look when `role` and `variant` are absent. Those projectors will be removed once rndr_view's match that look. Last registration wins until then.
- **Catalog id is `grapheme-ui/v2`.** Button no longer accepting children is a breaking change, so the merged document is not `grapheme-ui/v1`. A host catalog or a `.gr` file that still names `grapheme-ui/v1` fails with a diagnostic that points at `grapheme-ui/v2`. The layout file is `catalog/v2.json`. IR goldens do not record the catalog id.
- **`HostIntent::Command` is a compatibility shim.** Button clicks route by entity. `GraphemeSurface::set_command` is deprecated. A token no route claimed is still resolved.

- **Typed view tree.** Projection reads `snapshot.tree` and `StyleSlots` instead of `pointer("/props/...")` on the JSON export. The mounted session calls `set_export_ir(false)`, so snapshot and click no longer build that JSON. `GraphemeSurface::ir_root` takes `&mut self` and exports the tree the first time a host asks. grapheme is pinned to git commit `d9aa30c`, grapheme main at the [grapheme#60](https://github.com/EntasisLabs/grapheme/pull/60) merge, which includes [grapheme#59](https://github.com/EntasisLabs/grapheme/pull/59) typed store values, [grapheme#58](https://github.com/EntasisLabs/grapheme/pull/58) `set_export_ir`, and the typed-tree merge [grapheme#57](https://github.com/EntasisLabs/grapheme/pull/57). After a release publishes the typed tree, `set_export_ir`, typed store values, and fuel, switch the workspace dependency back to crates.io.
- **Typed store values.** The pin moves to that same commit so view eval and ordinary mutations read grapheme's typed store instead of JSON maps. Snapshot JSON, action payloads, and the View IR are unchanged. A pure `apply` no longer calls the host; `host_factory` is still invoked for capabilities such as `core.value`.
- **rndr 0.8.0.** The workspace moves from rndr 0.6.0 to 0.8.0 (`rndr`, `rndr_core`, `rndr_ui`, `rndr_render`). Grapheme stays 0.11.0. The projector is still the `WIDGETS` table; no new catalog elements. `CollectionAccess` on groups now sets the new `position`, `set_size`, and `multiselect` fields (`None` / `false`). The harness names the `AccessRole` variants added in 0.7 and 0.8. PNG goldens were recaptured on Mesa 26.2 lavapipe. Pointer focus no longer draws a focus ring (keyboard focus still does). The focus-ring fringe still differs by up to the mid-30s across lavapipe hosts, so the PNG channel tolerance is 40. View IR goldens are unchanged.

### Fixed

- **A `Fill` child no longer collapses a plain `Column` or `Row`.** A group without `style { width }` (or `height`) fills that axis when every child fills it. A child with its own size (a `Button` beside a `Spacer`) keeps it hugging. Before, it hugged and measured the child as 0, so a `Card` inside a `Column` laid out 0 wide and `examples/glass-panel.gr` opened blank.

## [0.3.1] - 2026-11-27

Depends on grapheme 0.11.0 and rndr 0.6.0, as 0.3.0 did.

### Fixed

- **Reload no longer reuses a widget whose element changed.** View IR keys are positional, so a reload that inserted an element (say a `Spacer` before a `Button`) moved the button onto a new key and left the old button at the old key, showing two buttons. The projection now records which catalog element sits at each key; when that changes, it despawns the old widget and its subtree and mounts the new one with a fresh UiId.
- **Dropping a surface while a task step is in flight no longer hangs.** If the worker had sent a step the UI had not received yet, `SessionBridge`'s drop sent no ack and then joined a worker that was waiting for one. Drop now closes the ack channel, so the worker finishes the task and exits.
- **`Harness::settle` waits for a running store action.** Two equal frames while the worker was between task steps counted as settled, so a slow machine could assert on the `pending` view (seen as a hang, then a golden mismatch, in `feed_after_click_ir` on macOS). Frames while an action is running or queued no longer count, with a 10 s cap.

## [0.3.0] - 2026-11-27

Depends on **grapheme 0.11.0** (`grapheme-sdk`, `grapheme-runtime`) and **rndr 0.6.0**. Hosts that link grapheme 0.10 must move to 0.11 with this release.

### Added

- **Layout and style.** View `style { }` (width, height, min, max, padding, gap, align, justify, fill, text color, font size, weight) projects onto rndr `Layout` and rndr_ui theme tokens. Light and dark follow the OS appearance; tests can force either. Button `hover`, `pressed`, `focused` and `disabled` blocks restyle that button. Catalog primitives `Spacer` and `Stack` (overlay) ship in `catalog/v1.json`. (#17)
- **Reload in place.** `GraphemeSurface::reload_source` recompiles a program into the running session through grapheme's `StoreSession::reload` (RFC-0007 A.9): plain fields keep their values, transient fields reset, and a running task is cancelled. A program that does not compile leaves the last good tree up and shows an in-window overlay (`ERROR_OVERLAY_KEY`) with the file, line, column and message; the next good reload clears it. `testing::Harness::reload_source` does the same headlessly. (#18)
- **`desktop::dev_file`.** Opens a `.gr` file and reloads it in place on save; the window wakes within one file-watch event. (#18)

### Changed

- **Diagnostics come from grapheme's source spans.** `load` reads line and column from grapheme 0.11's structured diagnostics instead of parsing them out of the error text. (#18)
- **grapheme 0.11.0 from crates.io.** Was 0.10.0.

## [0.2.0] - 2026-11-27

Depends on **grapheme 0.10.0** (`grapheme-sdk`, `grapheme-runtime`) and **rndr 0.6.0**. Hosts that link grapheme 0.9 must move to 0.10 with this release.

### Added

- **Element catalog `catalog/v1.json` (`grapheme-ui/v1`), bundled in the crate.** grapheme-ui owns the element catalog: Column, Row, Text, Button and TextField. Every compile in `load` and in the surface engine passes it to `GraphemeEngine::builder().element_catalog`. Projection dispatches on the element name through a table, so a host can add an element (catalog entry plus projector) without a grapheme change. Unknown elements and props name `grapheme-ui/v1` with a line and column.
- **Test harness `grapheme_ui::testing::Harness`.** Mounts a `.gr` file headlessly, clicks, presses keys, types or invokes actions, and reads the View IR, the access tree and laid-out rects. `settle` runs frames until the View IR stops changing. View IR JSON goldens run on every OS; PNG goldens (feature `capture`, via `rndr_render::capture`) run on Linux with lavapipe with a per-channel tolerance of 16. `UPDATE_GOLDENS=1` rewrites them.

### Changed

- **Store actions run off the UI thread.** `GraphemeSurface` owns a worker thread for the store session. A task doing IO no longer freezes the window, and each task `apply` is painted before the task continues (via grapheme's `StoreSession::set_commit_observer`). A click that arrives while a task runs is queued and runs after it, in order; if an earlier invoke rebinds its action id, it fails with `stale_action`. `GraphemeSurface`'s public signatures are unchanged.
- **rndr 0.6.0.** The workspace moves from rndr 0.5.0 to 0.6.0. No call sites changed.
- **grapheme 0.10.0 from crates.io.** Was 0.9.0.

## [0.1.0] - 2026-11-11

First release: the bridge between the Grapheme View IR / headless store session and rndr, with `desktop::run_program` and `desktop::run_file` behind the `desktop` feature.
