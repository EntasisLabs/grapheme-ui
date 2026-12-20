# `serve` External Capability (v0)

`serve` is the first externally mounted capability for Grapheme (`grapheme.capability/v1`), providing file-based routing, per-request SSR, dynamic route `Load`ers, static asset serving, and live reload (SSE `/_gr/hmr`) without adding any web server or UI logic to `grapheme` core.

## Architecture

- **`capability.json`** (`grapheme.capability/v1`): Declares the `grapheme serve` CLI command, exports `grapheme-ui`'s `catalog/v2.json` and typed module signatures (`serve_ssr.*`, `serve.*`, `browser.*`) to the Grapheme compiler, and declares required host grants (`net.listen`, `fs.read`, `fs.watch`, `compiler.compile`).
- **`serve.gr`**: Pure Grapheme workflow orchestrating `net.http_serve`, `fs.*`, `compiler.eval_store`, and `serve_ssr.*`.
- **`ssr/` (`serve_ssr.wasm`)**: Sandboxed WASI/WASIX Rust worker compiled to `wasm32-wasip1` (no sockets, no filesystem access) implementing CLI flag parsing, file-based routing (`routes/index.gr`, `routes/[slug].gr`, `routes/[...slug].gr`, `routes/404.gr`), MIME detection, and semantic HTML+CSS SSR over `grapheme-ui::html`.

## Build `serve_ssr.wasm`

```bash
./capabilities/serve/build.sh
```

## Run the Demo Site

```bash
cd examples/serve-demo
grapheme serve --port 4173
```

Optional: copy the `hydrate-web` bundle (`scripts/hydrate-build.sh`) into `examples/serve-demo/public/pkg/` for full browser hydration alongside SSR and live reload.
