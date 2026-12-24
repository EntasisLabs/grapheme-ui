# grapheme-ui

**The web and native UI runtime for [Grapheme](https://github.com/EntasisLabs/grapheme).**

[Website & Playground](https://grapheme-lang.org) · [`serve` Capability](capabilities/serve/README.md) · [`desktop` Capability](capabilities/desktop/README.md) · [Changelog](CHANGELOG.md) · [Releases](https://github.com/EntasisLabs/grapheme-ui/releases)

---

`grapheme-ui` turns verified, renderer-free Grapheme View IR (`grapheme-ui/v2`) into real applications across three targets — while keeping `grapheme` core free of UI/renderer dependencies and `rndr` free of Grapheme dependencies:

- **Full-stack SSR web apps (`serve` capability):** File-based routing, dynamic `[slug]` loaders, single-pass SSR, bundled slim MIR-only Wasm hydration (`/_gr/pkg/hydrate_slim.js`), async SPA navigation, typed async server actions with CSRF + `expose` + `PolicyGuard` enforcement, and dev-mode HMR — installable via `grapheme install serve` with zero Rust/Wasm toolchain required.
- **Static HTML & Wasm hydration (`html` feature, default):** Semantic HTML + CSS emission with adaptive light/dark themes, responsive `below(px)` breakpoints, fluid lengths, `CodeEditor`, and `browser.*` host capabilities — powering **[grapheme-lang.org](https://grapheme-lang.org)** (live hero runner, interactive `/playground`, and `/docs/*`).
- **Native desktop & embedded UI (`desktop` feature):** Native [`rndr`](https://github.com/EntasisLabs/rndr) window runner (`grapheme-ui run` / `dev`), host embedding (`GraphemeSurface::mount`), sandboxed guest widgets (`guest::mount_guest` + `GuestManifest`), accessibility tree projection, and headless testing/goldens.

## Architecture & Dependency Model

```text
grapheme (core)   ─────────────────────────  renderer-free View IR & StoreSession
     ▲
grapheme-ui       ──►  HTML + Wasm hydrator  (default `html` feature)
     │            ──►  serve capability      (capabilities/serve, `grapheme.capability/v1`)
     │            ──►  desktop capability    (capabilities/desktop, native `rndr` window)
     │            ──►  rndr / rndr_render    (opt-in `desktop` / `web` / `capture` features)
     ▲
host application / site
```

- **Grapheme** never depends on `grapheme-ui` or `rndr`.
- **rndr** never depends on `grapheme` or `grapheme-ui`.
- **Crates.io dependencies:** `grapheme-ui 0.6.0` depends on `grapheme-{sdk,runtime,stdlib,artifact} 0.15.0` and `rndr* 0.9.1` from crates.io. The bundled `serve` capability (`serve-v0.6.0`) targets Grapheme CLI `>=0.14.0`.

## Quickstart

### 1. Full-stack web app with `grapheme serve` (no Rust/Wasm toolchain required)

With the [`grapheme`](https://github.com/EntasisLabs/grapheme/releases) CLI (`>=0.14.0`) installed:

```bash
grapheme install serve
grapheme serve init my-site --template fullstack   # or --template starter
grapheme serve my-site --dev
```

- **Production mode (default):** `grapheme serve my-site` serves SSR HTML and bundled `/_gr/pkg/hydrate_slim.js` (~520 KB gzipped) with HMR disabled.
- **Dev mode (`--dev`):** Watches `routes/` and `public/` and injects `/_gr/hmr` SSE live reload with mtime-cached route compilation.
- **Typed server actions (`POST /_gr/action/<name>`):** Browser `serve.action(...)` calls use async `fetch` (`X-Gr-Action: 1`, `credentials: same-origin`), pass snapshotted client store state for UI ergonomics, and fail closed on CSRF (`Origin` / `Sec-Fetch-Site` / `X-Gr-Action: 1`), glyph `expose`, and `PolicyGuard`.

See [capabilities/serve/README.md](capabilities/serve/README.md) for routing, templates, security boundaries, and local bundling (`./capabilities/serve/build.sh --pack`).

### 2. Static HTML & Wasm hydration

Render any `.gr` UI file to semantic HTML + CSS:

```bash
cargo run -p grapheme-ui-cli -- html examples/counter/counter.gr --out counter.html --title Counter
```

Or from Rust:

```rust
use std::path::Path;
use grapheme_ui::html::{PageMeta, render_path};

let page = render_path(
    Path::new("examples/counter/counter.gr"),
    None,
    &PageMeta {
        title: Some("Counter".into()),
        description: Some("A counter".into()),
        canonical: Some("https://grapheme-lang.org/counter".into()),
        ..PageMeta::default()
    },
)?;
page.write(Path::new("counter.html"))?;
```

Build the full **[grapheme-lang.org](https://grapheme-lang.org)** site (landing page + live hero + `/playground` + `/docs/*`):

```bash
scripts/site-build.sh
python3 -m http.server -d site-out 8000
```

### 3. Native desktop runner & headless Rust embedding

Open a project in a native window from the stock `grapheme` CLI with the [`desktop` capability](capabilities/desktop/README.md). From a checkout:

```bash
./capabilities/desktop/build.sh && grapheme install ./capabilities/desktop
grapheme desktop init my-app
grapheme desktop my-app --dev
```

A prebuilt archive is `grapheme-desktop-<version>-<target>.tar.gz` on a `desktop-v*` GitHub release. `grapheme install desktop` needs that release plus a CLI change that lists the name and picks the archive for this platform. `grapheme install github:EntasisLabs/grapheme-ui` installs `serve`.

Or run a single `.gr` file from this workspace (`--features desktop` requires a display):

```bash
cargo run -p grapheme-ui-cli --features desktop -- run examples/glass-panel.gr
cargo run -p grapheme-ui-cli --features desktop -- dev examples/glass-panel.gr
```

Or mount a UI glyph inside your own `rndr` app (headless or windowed):

```rust
use grapheme_ui::{GraphemeSurface, install};
use rndr_core::{App, Layout};

let mut app = App::new();
install(&mut app);
let parent = app.world_mut().spawn((Layout::column(),));
let mut surface = GraphemeSurface::mount(app.world_mut(), parent, source, None)?;
let id = surface.actions().iter().find(|a| a.key.ends_with("/increment")).unwrap().id.clone();
surface.invoke_action(app.world_mut(), &id)?;
```

## Element Catalog (`grapheme-ui/v2`) & Browser Effects

`SurfaceBuilder` and `HtmlCatalog` implement the **`grapheme-ui/v2`** catalog (also bundled in `capabilities/serve/catalog/v2.json`):

- **Layout:** `Column`, `Row`, `Grid` (`columns: [fr...]`), `Stack`, `Spacer`, `Scroll`, `Divider`
- **Controls & inputs:** `Text`, `Button`, `TextField`, `CodeEditor` (live Grapheme highlighting, `Tab` indent, `Cmd/Ctrl+Enter` submit), plus `rndr_view` adapters (`Card` including `surface: "glass"`, `Switch`, `Slider`, …)
- **Content & landmarks:** `Link` (text or wrapped children), `Markdown` (sanitized), `CodeBlock` (Grapheme + `rndr` syntax highlighting), `Image`, and semantic HTML landmarks (`header`, `nav`, `main`, `footer`, `section` / `section_<name>`)
- **Styling & themes:** `const`, adaptive `theme` tokens (`dark {}` -> CSS custom properties + `prefers-color-scheme`), named `style {}` blocks, responsive `below(px)` media queries, fluid CSS lengths (`rem`, `em`, `vw`, `vh`, `ch`, `clamp`, `min`, `max`), and responsive `visible`
- **Browser host capabilities (`crates/grapheme-ui/src/browser.rs`):** `browser.run_grapheme`, `browser.location`, `browser.replace_url`, `browser.copy_text`, `browser.share_playground`, `browser.encode_share`, `browser.decode_share`, and `serve.action` via `BrowserEffects`

## Hydration: Slim vs. Full Wasm Bundles

`examples/hydrate` (`hydrate-web`) attaches [`HtmlSession`](crates/grapheme-ui/src/html/live.rs) to `#gr-root`, patches keyed DOM nodes in place (never drawing to a canvas), and handles async `fetch` SPA navigation (`history.pushState` + `popstate`) and server actions:

| Bundle | Build flag | Size (raw / gzip) | Use case |
| --- | --- | --- | --- |
| **Slim (`hydrate_slim`)** | `--no-default-features` | ~1.9 MB / ~520 KB | Default for `grapheme serve` sites (hydrates `#gr-artifact` MIR without linking the `.gr` compiler) |
| **Full (`hydrate_web`)** | default (`compiler` feature) | ~8.8 MB / ~2.6 MB | Browser compilation & execution (`browser.run_grapheme`, e.g. `/playground` and live hero) |

## Embedded Guests, Accessibility & Canvas

- **Sandboxed guest widgets (`guest::mount_guest`):** Embed untrusted `.gr` UI scripts under a host-owned `rndr` region with a fail-closed `GuestManifest` (`GuestManifest::locked` by default — explicitly grant components/groups, ops, read/write store fields, host capabilities, and frame/node budgets). Try `cargo run -p guest-panel`.
- **Accessibility:** Projected buttons, labels, text inputs, and groups publish `AccessRole` nodes in `rndr_core::access_tree` (bridged to OS assistive tech via `accesskit` under `desktop`). Verified headlessly by `cargo test -p grapheme-ui --test access`.
- **WebGPU / WebGL2 canvas (`examples/web`):** Optional `web` feature renders through `rndr_render::run`, preferring WebGPU and falling back to WebGL2 (or a clean `#fallback` message when neither exists). Build with `scripts/web-build.sh`.

## Testing, Harness & Goldens

Default workspace checks are completely headless (no window or GPU needed):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test --manifest-path capabilities/serve/ssr/Cargo.toml
```

- **Headless UI harness:** [`grapheme_ui::testing::Harness`](crates/grapheme-ui/src/testing.rs) drives actions, synthetic clicks, and keyboard input without a window and inspects View IR, access trees, and layout rects.
- **View IR, HTML & PNG goldens:**
  ```bash
  cargo test -p grapheme-ui --test html --test hydrate --test harness --test goldens
  # Regenerate PNG goldens under Mesa lavapipe (matching Linux CI):
  UPDATE_GOLDENS=1 WGPU_BACKEND=vulkan GALLIUM_OVERRIDE_CPU_CAPS=avx LP_NATIVE_VECTOR_WIDTH=256 \
    cargo test -p grapheme-ui --features capture --test goldens -- --test-threads=1
  ```
  *(Do not combine `capture` with `desktop` when regenerating goldens: `desktop` enables Parley while goldens use the built-in text engine.)*

## Workspace Map

| Path | Role |
| --- | --- |
| [`crates/grapheme-ui`](crates/grapheme-ui) | Core library: `GraphemeSurface`, `Shell`, `guest`, `browser`, `html` / `HtmlSession`, `testing::Harness`, `catalog/v2.json` |
| [`crates/grapheme-ui-cli`](crates/grapheme-ui-cli) | `grapheme-ui` CLI (`html`, `run`, `dev`) |
| [`capabilities/serve`](capabilities/serve) | Self-contained `serve` external capability (`capability.json`, `serve.gr`, `ssr/` WASI worker, bundled catalog, `starter` & `fullstack` templates, `build.sh --pack`) |
| [`capabilities/desktop`](capabilities/desktop) | `desktop` external capability (`capability.json`, `host/` native window binary, `app` & `panel` templates, `build.sh --pack`) |
| [`examples/hydrate`](examples/hydrate) | Browser Wasm hydrator (`hydrate-web` full & `hydrate_slim` MIR-only) |
| [`examples/site`](examples/site) | Full `grapheme-lang.org` source (landing page, `/playground`, `/docs/*`, assets) |
| [`examples/serve-demo`](examples/serve-demo) | Full-stack `grapheme serve` demo site (dynamic `[slug]`, server actions, refusals, SPA nav) |
| [`examples/counter`](examples/counter), [`counter-desktop`](examples/counter-desktop), [`embed`](examples/embed), [`guest-panel`](examples/guest-panel), [`web`](examples/web) | Headless, desktop, host-embed, sandboxed guest, and WebGPU/WebGL2 examples |

## Release Tags

- **`v<version>`** (e.g. `v0.6.0`): `grapheme-ui` and `grapheme-ui-cli` crate releases on crates.io.
- **`serve-v<version>`** (e.g. `serve-v0.6.0`): Triggers `.github/workflows/release-serve.yml` to build and attach the self-contained `grapheme-serve-<version>.tar.gz` bundle and `SHA256SUMS` to GitHub Releases for `grapheme install serve`.
- **`desktop-v<version>`**: Triggers `.github/workflows/release-desktop.yml` to build one `grapheme-desktop-<version>-<target>.tar.gz` per platform and attach them with `SHA256SUMS`.

## License

Apache-2.0. See [LICENSE](LICENSE).
