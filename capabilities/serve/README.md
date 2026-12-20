# `serve` External Capability (v0)

`serve` is the first externally mounted capability for Grapheme (`grapheme.capability/v1`), providing file-based routing, per-request SSR, dynamic route `Load`ers, typed server actions with fail-closed policy enforcement, SPA client-side navigation, slim MIR-only hydration, static asset serving, and live reload (SSE `/_gr/hmr`) without adding any web server or UI logic to `grapheme` core.

## Architecture

- **`capability.json`** (`grapheme.capability/v1`): Declares the `grapheme serve` CLI command, exports `grapheme-ui`'s `catalog/v2.json` and typed module signatures (`serve_ssr.*`, `serve.*`, `browser.*`) to the Grapheme compiler, and declares required host grants (`net.listen`, `fs.read`, `fs.watch`, `compiler.compile`).
- **`serve.gr`**: Pure Grapheme workflow orchestrating `net.http_serve`, `fs.*`, `compiler.eval_store` (emitting pre-compiled MIR artifacts), `compiler.invoke_action`, and `serve_ssr.*`.
- **`ssr/` (`serve_ssr.wasm`)**: Sandboxed WASI/WASIX Rust worker compiled to `wasm32-wasip1` (no sockets, no filesystem access, no `.gr` compiler — ~1.2 MB stripped) implementing CLI flag parsing, file-based routing (`routes/index.gr`, `routes/[slug].gr`, `routes/[...slug].gr`, `routes/404.gr`), `POST /_gr/action/<name>` dispatch, MIME detection, and semantic HTML+CSS SSR over `grapheme-ui::html` from pre-compiled MIR artifacts.

## Server Actions, Client Navigation & Slim Hydration

- **Typed server actions (`POST /_gr/action/<name>`)**: UI `task` blocks invoke `serve.action(name: "MyAction", payload: ...)` over same-origin `POST`. On the server, `compiler.invoke_action` enforces two fail-closed gates: the target must appear in the route glyph's `expose` list (`403 not_exposed`), and all host calls run under the mount's `PolicyGuard` (`403 capability_refused` with RFC-0007 effect receipts).
- **Client-side navigation (SPA)**: The browser hydrator intercepts same-origin `<a>` clicks inside `#gr-root`, fetches the SSR HTML, swaps `<title>`, `<style>`, `#gr-root`, `#gr-program`, `#gr-artifact`, and `#gr-load` in-place via `history.pushState` (plus `popstate` Back/Forward support), and re-hydrates in the already-loaded Wasm runtime without reloading the page.
- **Slim MIR-only hydrator (`hydrate_slim`)**: SSR embeds `<script type="application/json" id="gr-artifact">`. Normal sites ship `hydrate-web` built with `--no-default-features` (~1.8 MB raw / ~520 KB gzipped vs ~8.8 MB raw / ~2.6 MB gzipped for the full compiler bundle, which is only needed for `/playground`).

## Build `serve_ssr.wasm` and Hydrators

```bash
# Build the sandboxed WASI SSR worker (~1.2 MB)
./capabilities/serve/build.sh

# Build the slim MIR-only browser hydrator (~520 KB gzipped)
cargo build -p hydrate-web --lib --no-default-features --target wasm32-unknown-unknown --release
wasm-bindgen --target web --no-typescript --out-name hydrate_slim \
  --out-dir examples/serve-demo/public/pkg \
  target/wasm32-unknown-unknown/release/hydrate_web.wasm
```

## Run the Demo Site

```bash
cd examples/serve-demo
grapheme serve --port 4173
```
