# grapheme-ui

Bridge from [Grapheme](https://github.com/EntasisLabs/grapheme) View IR to [rndr](https://github.com/EntasisLabs/rndr).

GraphemeUI is to Grapheme what SwiftUI is to Swift: the layer that turns a verified UI glyph into a native tree. It is also the **only** crate that depends on both Grapheme and rndr.

## Dependency model (A)

```text
grapheme  ─────────────────────────  no UI / renderer deps
   ▲
grapheme-ui  ──►  rndr_core / rndr_ui
   ▲
host application
```

- **Grapheme** never depends on this crate or on rndr.
- **rndr** never depends on Grapheme or this crate. rndr apps depend on grapheme-ui; rndr itself does not.
- **Host apps** that want Grapheme UI add `grapheme-ui` to their `Cargo.toml` (opt-in at the app, not inside rndr).
- This crate depends on **grapheme** (`grapheme-sdk`, `grapheme-runtime`, `grapheme-artifact`) at git commit `d9aa30c` (grapheme main at the [grapheme#60](https://github.com/EntasisLabs/grapheme/pull/60) merge: interpreter fuel, on the typed view tree and `set_export_ir`). **rndr** is crates.io 0.9.1; every rndr crate, including `rndr_view`, comes from that release. `SurfaceBuilder::register` / `register_all` merge adapter catalogs into the document passed on every compile. Default tests stay headless: no window and no GPU.

A later convenience re-export on the rndr facade (`features = ["grapheme"]`) is model **B** and is deliberately deferred.

## Two host shapes, one API

| Shape | Who owns the window | How you use this crate |
| --- | --- | --- |
| Full Grapheme app | your runner (via rndr) | `GraphemeSurface::mount` on the window root |
| rndr app with Grapheme inside | the rndr host | `GraphemeSurface::mount` under a host-owned parent entity |

Both call the same surface. Embedding is not “script rndr frames with Grapheme”; it is mounting a compiled UI glyph into a host slot and driving it through the app session (`mount` / `sync` / `invoke_action` / `drain_actions`).

`GraphemeSurface::builder` passes a policy guard, host factory, capability interceptor, or module-registry edit into that session. `const` field seeds are not on the public SDK (`GraphemeEngine::store_session` always uses `StoreSession::new`), so the builder does not accept them.

## Quick start (headless)

```rust
use grapheme_ui::{install, GraphemeSurface};
use rndr_core::{App, Layout};

let mut app = App::new();
install(&mut app);
let parent = app.world_mut().spawn((Layout::column(),));
let mut surface = GraphemeSurface::mount(app.world_mut(), parent, source, None)?;
let id = surface.actions().iter().find(|a| a.key.ends_with("/increment")).unwrap().id.clone();
surface.invoke_action(app.world_mut(), &id)?;
```

Try the counter example:

```sh
cargo run -p counter
cargo test -p grapheme-ui
```

## Desktop counter

The `desktop` feature opens a real rndr window (`rndr` + `rndr_render`). Default tests stay headless and do not compile the GPU runner. A display is required to launch the window; CI does not start it.

```sh
cargo run -p counter-desktop --features desktop
cargo run -p grapheme-ui-cli --features desktop -- run examples/feed-view.gr
```

`grapheme-ui run <file.gr> [--glyph NAME]` compiles the file, mounts the only UI glyph (or the named one), and opens an rndr window titled with the glyph name. Compile failures print `file:line:col: message` when the compiler reports a position, and the process exits non-zero. The binary's default build does not link the GPU runner; pass `--features desktop` to open a window.

Clicks take rndr's normal pointer path: the button emits `HostIntent::Command`, and an Update system calls `drain_actions`, which maps the token back to a Grapheme action id. The headless test `drain_click_matches_headless_session` drives that path with a synthetic pointer (no window) and checks the store against a pure Grapheme session.

The store session runs on a worker thread. A task `apply` is projected, and the frame is presented, before the task continues, so `Loading…` in `examples/feed-view.gr` can show while a capability runs. A second click during that task is queued and runs after it, in order. `cargo test -p grapheme-ui --test async_actions` covers both. The runtime callback is `StoreSession::set_commit_observer` from [grapheme#50](https://github.com/EntasisLabs/grapheme/pull/50). Publish that change first; this repo pins the commit by git until crates.io has it.

Manual checklist when a display is available:

1. The window title is `GraphemeUI — Counter`.
2. The label reads `Count: 0 (doubled: 0)`, with buttons Increment and Add 5.
3. Click Increment. The label becomes `Count: 1 (doubled: 2)`.
4. Click Increment again, then Add 5. The label becomes `Count: 7 (doubled: 14)`.
5. Close the window. The process exits.

## Browser

`examples/web` mounts the same `CounterApp` glyph and, with the `web` feature, starts it through rndr's canvas runner (`rndr_render::run`). The page provides `<canvas id="rndr">`. rndr draws into that canvas on WebGPU when an adapter exists, and on WebGL2 when WebGPU is missing and a WebGL2 context is present. A headless check, `mounted_counter_label`, mounts the glyph and invokes Increment without a GPU. `cargo test -p counter-web` runs that check on the host.

wasm32 runs the store session on the calling thread. A plain mutation (Increment, Add 5) finishes inside the click's Update, and the label changes on that frame. A task started from the frame loop is queued behind `requestAnimationFrame`, so the browser paints the current view before the task body runs. The body, including a blocking capability, then runs to completion on the next turn; the interpreter cannot stop between an `apply` and the capability on one thread. Native targets still run the body on the worker and present each `apply` before the capability continues. A synchronous `invoke_action` (the headless check, and `mounted_counter_label`) still runs immediately. The file watcher is native-only, so `grapheme-ui dev` stays a desktop command. Clocks go through `web-time` (`performance.now` in the browser).

The page is served over HTTP. Wasm modules do not load from `file://`. `start` asks `navigator.gpu.requestAdapter`, then whether a throwaway canvas accepts a `webgl2` context. WebGPU wins. When WebGPU is missing and WebGL2 is present, `start` still calls `rndr_render::run`: the `web` feature builds `rndr_render` with rndr 0.9.1's `webgl` feature, and rndr tries WebGL2 after WebGPU. When neither backend is available, `start` returns `CanvasError::NoAdapter` (`no graphics adapter`) and does not enter the runner. The canvas is hidden and `#fallback` shows a short message in the canvas container. Any other HTML on the page stays. `canvas_startup` is that check without opening a window; Node, which has no `window`, rejects with the same error.

The `webgl` feature compiles `wgpu-core` into the wasm binary. On `wasm32` without atomics, rndr's `GpuEffect` does not require `Send`, so the renderer can hold WebGL resources. WebGPU is still preferred when an adapter exists.

```sh
rustup target add wasm32-unknown-unknown
# wasm-bindgen must match the wasm-bindgen crate in Cargo.lock (0.2.130).
cargo install wasm-bindgen-cli --version 0.2.130 --locked
scripts/web-build.sh
python3 -m http.server -d examples/web 8000
```

Open `http://127.0.0.1:8000`. The canvas shows `Count: 0 (doubled: 0)` with Increment and Add 5. Click Increment and the label becomes `Count: 1 (doubled: 2)`.

`PROFILE=debug scripts/web-build.sh` builds the debug wasm. The script writes `examples/web/pkg/`, which is gitignored.

## Accessibility

After layout, every projected button is an `AccessRole::Button` in `rndr_core::access_tree`, every projected text node is an `AccessRole::Label`, and every projected text field is an `AccessRole::TextInput` whose name is the `label` prop. The role comes from the rndr widget (`Button`, `Label`, `TextField`), and `GraphemeNode.role` repeats the View IR role on the same entity (`button`, `text`, `textbox`). `cargo test -p grapheme-ui --test access` checks both, including after a click changes the label.

`Column` and `Row` keep `GraphemeNode.role = "group"` and also carry `CollectionAccess` with `AccessRole::Group`. That marker does not make the group focusable, so it is not a tab stop. `rndr_core::access_tree` is unconditional. Publishing that tree to the operating system needs the `accesskit` feature on `rndr_render`, which the desktop feature enables. This check does not open a window.

`expose:` actions (key `expose/Increment`) are session entry points, not widgets. Every `click` action key is in the projected set.

## Standalone shell

`grapheme-ui run` and `grapheme-ui dev` (and `grapheme run` / `grapheme dev` built with `--features ui`) mount the file through `shell::Shell`, the same guest path an rndr host uses. The default shell allows every registered element (the built-ins plus `rndr_view`'s `Card`, `Switch`, `Slider`, …), every op, every store field, and style roles. It grants no host I/O, so no network. An app that needs `http` passes `Shell::with_builder(SurfaceBuilder::new().policy_guard(guard)).manifest(manifest)` with `capabilities` granting `http` to `desktop::run_file_with`; granting a network module without a guard fails the mount.

```sh
cargo run -p grapheme-ui-cli --features desktop -- dev examples/glass-panel.gr
cargo test -p grapheme-ui --test shell
```

`dev` reloads on save. A save that does not compile, or that misses a budget and rolls back, keeps the last good tree and lists the `ReloadReport` diagnostics in the overlay.

## Embed

An rndr app can mount a Grapheme glyph in a slot it owns. The host keeps its own widgets; guest clicks are drained by the surface and never require the host to know action id strings.

```sh
cargo run -p embed
cargo test -p embed
```

`cargo run -p embed --features desktop` opens the same shell in a window (needs a display). rndr apps depend on grapheme-ui; rndr itself does not.

## Guest programs

`guest::mount_guest` interprets an untrusted `.gr` program under a parent the rndr app owns. The host passes a `GuestManifest`: which elements (or a named group such as `controls`), which ops, which store fields, and which host I/O modules. `GuestManifest::standalone` is the shell's preset. `GuestManifest::default` is `GuestManifest::locked`, which grants nothing until `grant_components`, `grant_ops`, `grant_read`, `grant_write`, `grant_capabilities`, or `grant_theme_roles`; use that for an agent-written script embedded in a third-party app. The program is checked against that manifest before anything is shown. A disallowed component, op, or field is a compile error with a `help:` line. A capability the manifest did not grant refuses that invoke and leaves the last good tree up. An `eval_time` or `max_nodes` miss does the same with a nudge, and the first miss shows only an error overlay.

```sh
cargo run -p guest-panel
cargo test -p guest-panel
```

`guest-panel` mounts `examples/glass-panel.gr` in a host region and prints a refused script's diagnostics. Several guests can be parked with `GuestHandle::drive`; they share one drive list with a `GraphemeSurface::drive` surface (still one plain surface per world).

## UI harness and goldens

[`grapheme_ui::testing::Harness`](crates/grapheme-ui/src/testing.rs) mounts a `.gr` file with no window. It drives an action, a synthetic pointer click, or a key, then reads the View IR, the access tree, and laid-out rects. [`Harness::settle`](crates/grapheme-ui/src/testing.rs) runs frames until the View IR repeats. That is the wait a later worker-thread session uses; today the session runs on the calling thread.

```sh
cargo test -p grapheme-ui --test harness --test goldens
UPDATE_GOLDENS=1 cargo test -p grapheme-ui --test goldens
```

`crates/grapheme-ui/tests/goldens/` holds a View IR JSON file for the counter and feed-view examples in three states: initial, after a click, and after typing. Those JSON files are compared on every OS. The matching PNGs are offscreen frames from `rndr_render::capture` (the `capture` feature, which turns on rndr's `observe` feature). A channel may differ by 40 (override with `GOLDEN_PIXEL_TOLERANCE`). CI compares the PNGs on Linux with lavapipe. Generate them the same way:

```sh
# Point VK_DRIVER_FILES at the lavapipe ICD first.
# GALLIUM_OVERRIDE_CPU_CAPS=avx clears AVX-512 and keeps AVX2, so an
# AVX-512 host rasterizes the same focus-ring fringe as CI.
UPDATE_GOLDENS=1 WGPU_BACKEND=vulkan GALLIUM_OVERRIDE_CPU_CAPS=avx LP_NATIVE_VECTOR_WIDTH=256 cargo test -p grapheme-ui --features capture --test goldens -- --test-threads=1
```

Do not combine `capture` with `desktop` for that run. `desktop` enables Parley, and the goldens are the builtin text engine.

## Catalog

`SurfaceBuilder` merges registered element adapters into one `grapheme-ui/v2` document and passes it to the compiler. The default set is the layout builtins (`Column`, `Row`, `Grid`, `Stack`, `Spacer`, `TextField`, `Divider`, `Scroll`) plus the reading elements (`Link`, `Markdown`, `CodeBlock`, `Image`) plus [`rndr_view::adapters`](https://github.com/EntasisLabs/rndr/pull/184) (`Card`, `Switch`, `Slider`, and the rest of rndr-view v0).

`Scroll` is a fill-sized scroll port; its children are the scrolled content. `Link` takes `label` and `href`, and children are optional. Without children the label is the text. With children the label is the accessible name and the child subtree is the hit target. A click or Enter calls rndr's `request_open_url` (`http`, `https`, and `mailto` only). `Grid` takes `columns`, a list of `fr` weights, and lays its children out in those tracks, wrapping onto the next row. `Markdown` takes `content` and mounts rndr's markdown view; a link click in that view opens the same way. `CodeBlock` takes `code`, an optional `title`, and an optional `language` (a fenced-code info string such as `rust` or `gr`). Token colors come from rndr's code palette. `gr` and `grapheme` use a scanner based on grapheme 0.12's `grapheme.pest` lexemes. `Image` takes `src` and `alt`. `src` is a filesystem path, read when the `desktop` or `capture` feature is linked, or an `http` / `https` URL. A URL is not fetched; the native renderer shows a placeholder with the alt text. `examples/content-page.gr` uses each of them. Guest manifests can grant the set with the `content` group (`Scroll` is also in `layout`; `Grid` is a `layout` element).

rndr-view v0 `Text` and `Button` replace the earlier entries. There is one of each name. No prop was renamed: `Text` still takes `content` and an optional typography `role`; `Button` still takes `label` and `enabled`, plus an optional `variant`, and no longer accepts child elements. That children change is why the catalog id is `grapheme-ui/v2` rather than `grapheme-ui/v1`. A host catalog document or a `.gr` file that still names `grapheme-ui/v1` gets a diagnostic pointing at v2. A removed child or an unknown prop names the v2 props in the compile diagnostic.

grapheme-ui's `Text` and `Button` projectors stay for now, so those two keep their current look. They will be removed once rndr_view's projectors match. Until then, last registration wins: `register_all(rndr_view::adapters())` again replaces them.

`examples/glass-panel.gr` is a glass `Card` (`surface: "glass"`, `elevation: 12.0`) with a `Switch` bound by `value: $on` / `on change` and a `Slider`. Widget events are routed by entity. `HostIntent::Command` tokens are a deprecated compatibility shim.

```sh
cargo run -p grapheme-ui-cli --features desktop -- run examples/glass-panel.gr
```

## Static HTML

The `html` feature (on by default) walks an evaluated view tree and writes one HTML document. Text is real text, buttons and fields are real controls, and `style { }` becomes flexbox plus CSS variables. Light and dark follow `prefers-color-scheme`. `hover`, `pressed`, `focused`, and `disabled` become `:hover`, `:active`, `:focus-visible`, and `:disabled`. The static file does not run clicks. [`HtmlSession`](crates/grapheme-ui/src/html/live.rs) and `examples/hydrate` attach a wasm session to `data-gr-key` and patch the DOM in place.

```sh
cargo run -p grapheme-ui-cli -- html examples/counter/counter.gr --out counter.html --title Counter
```

```rust
let page = grapheme_ui::html::render_path(
    Path::new("examples/counter/counter.gr"),
    None,
    &grapheme_ui::html::PageMeta {
        title: Some("Counter".into()),
        description: Some("A counter".into()),
        canonical: Some("https://grapheme-lang.org/counter".into()),
        ..grapheme_ui::html::PageMeta::default()
    },
)?;
page.write(Path::new("counter.html"))?;
```

`og:title` defaults to the document title, `og:type` to `website`, and `og:url` to the canonical URL. `--og-image-width`, `--og-image-height`, and `--og-image-alt` are written with `--og-image`. `--twitter-card` adds the Twitter card (title, description, and image default to the Open Graph values). `--theme-color` and `--theme-color-dark` set `theme-color`. `--favicon` is an `http`/`https` URL or a relative path. `--head` (repeatable) writes one `<link>` into `<head>` before the stylesheet: an `http` or `https` `stylesheet`, `preconnect`, `preload`, or `dns-prefetch`. That is how a build loads a webfont. `font` in `style { }` only sets `font-family`. Text that does not set `font` tries IBM Plex Sans, then Inter; code tries IBM Plex Mono, then `ui-monospace`. A `Text` role of `title` is an `h1`, `heading` an `h2`, `reading` (the default) a `p`, `code` a `code` element (monospace, no chip; a JSON value is token-coloured), and `emphasis` a `strong`. Inline code inside `Markdown` keeps the chip. An authored link color or `decoration` wins over the default underline because that rule is `:where(a).gr-link`, and `-webkit-text-fill-color` follows that color in dark mode. A `Column`, `Row`, `Grid`, `Stack`, or `Scroll` whose key is `header`, `nav`, `main`, `footer`, or `section` is that element. `Scroll` is a flex overflow container. `Link` is an `<a href>` on the same `http` / `https` / `mailto` allowlist, and an external link gets `rel="noopener"`. When the page has a canonical URL, a link on another host also gets the external-link arrow. A `Link` with children wraps them in that one anchor and sets `aria-label` from `label`. `Grid` is `display: grid` with `grid-template-columns` taken from `columns`. `Markdown` becomes headings, paragraphs, lists, emphasis, inline code, links, and fenced code. Authored HTML is escaped. A markdown link may be the allowlist or a relative path or fragment; any other scheme is the label with no anchor. `CodeBlock` is a `<figure>` with an optional `<figcaption>` and `<pre><code>` token spans (`gr-tok-*`) coloured by `--gr-code-*`. Each source line is a `gr-ln` span so a wrapped line hangs two characters past its indent. `Image` is `<img alt loading="lazy">`, with `width` and `height` when a local header can be read. An element this crate does not map is a `div` with `data-gr-unmapped="true"` and its children are still walked. [`HtmlCatalog::register`](crates/grapheme-ui/src/html/mod.rs) replaces a mapping without editing the built-in table. The `data-gr-*` attributes from the static renderer stay on these elements.

```sh
cargo test -p grapheme-ui --test html
UPDATE_HTML=1 cargo test -p grapheme-ui --test html
```

`examples/site/landing.gr` is the grapheme-lang.org landing page in this catalog. `scripts/site-build.sh` writes `site-out/index.html` with the live title, description, canonical URL, favicon, Open Graph image size and alt, Twitter card, and theme color, and loads IBM Plex Sans (400/500/600) and IBM Plex Mono (400/500) with `--head`. `examples/site/GAPS.md` lists what the page cannot express.

```sh
scripts/site-build.sh
python3 -m http.server -d site-out 8000
```

## Hydration

`examples/hydrate` is the counter page from `grapheme-ui html`, then a wasm session that makes it live. The wasm build does not link rndr's canvas and does not call WebGPU. Serve the directory over HTTP and open it. The label reads `Count: 0 (doubled: 0)`. Click Increment and the same text node becomes `Count: 1 (doubled: 2)`.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
scripts/hydrate-build.sh
python3 -m http.server -d examples/hydrate 8000
```

`hydrate(source)` finds `#gr-root` (or `[data-gr-hydrate]`). An empty source reads `<script type="text/grapheme" id="gr-program">`. The root's `data-gr-glyph` selects the glyph. Listeners sit on the root, one per name in `data-gr-events`. A click or change walks from the event target up to the node that lists that event, reads `data-gr-on-{event}` (the action id) and `data-gr-target-{event}` (the mutation or task), and invokes the session. A stale action id is retried once with the current binding for that key and event. `data-gr-payload-{event}` names one parameter. A checkbox or switch sends a bool, a range sends a number, and any other control sends the string in the control's live `.value`. The root's `data-gr-hydrate` flips from `pending` to `done`.

Patches edit the existing DOM. Text and attributes change on the keyed node. `value`, `checked`, and `disabled` on a `data-gr-control` also set the DOM property, so a field the user is editing follows the store. A view node that appears is inserted. One that disappears is removed. A keyed node that changes order is moved. A tag change replaces that node. An unkeyed control whose shape changes (a progress ring gaining a circle) replaces the inside of its keyed widget. When authored CSS changes, the page's `<style>` element is replaced with the full stylesheet. The page is not redrawn from scratch and nothing is painted to a canvas.

A task runs to completion on the calling thread before those patches are applied, same as the wasm canvas session. Intermediate `apply` frames are not shown. A second `hydrate` on a page that is already `done` is refused. Duplicate `data-gr-key` values patch the first node. `Scroll`, `Link`, `Markdown`, `CodeBlock`, and `Image` are real elements (`div`, `<a href>`, sanitized markdown, a highlighted `<figure>`, `<img>`). Hydration patches those keyed roots. Markdown and token spans (`gr-tok-*`) are markup inside the keyed element, so a change there replaces that element's contents. Hover, pressed, and focused stay CSS.

```sh
cargo test -p grapheme-ui --test hydrate
cargo test -p hydrate-web
```

The wasm CI job builds `hydrate-web`, runs `hydrated_counter_label` (the patch pipeline with no document), and clicks Increment in jsdom.

## Status

Vertical slice: headless mount of `CounterApp`, projected node keys/roles, surface invoke parity with the headless Grapheme session, a desktop runner that drains real button activations, an access-tree check that buttons and labels keep rndr's roles, and an embed demo where an rndr host mounts the guest. The rndr facade re-export (model B) stays deferred: it would be an optional feature in the rndr repo, and rndr would depend only on this crate.
