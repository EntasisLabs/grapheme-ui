# `serve` External Capability

`serve` is the first externally mounted capability for Grapheme (`grapheme.capability/v1`), providing file-based routing, per-request SSR, dynamic route `Load`ers, typed async server actions with CSRF and fail-closed policy enforcement, SPA client-side navigation, bundled slim MIR-only hydration, static asset serving, project templates, and dev-mode live reload (SSE `/_gr/hmr`) without adding any web server or UI logic to `grapheme` core.

## Quickstart (Zero Rust/Wasm Toolchain Required)

Install the prebuilt self-contained `serve` capability bundle, scaffold a project, and start the dev server:

```bash
grapheme install serve
grapheme serve init my-site --template fullstack   # or --template starter
grapheme serve my-site --dev
```

- **Production mode (default):** `grapheme serve my-site` serves SSR pages and bundled `/_gr/pkg/hydrate_slim.js` with HMR disabled and no reload script emitted.
- **Dev mode (`--dev` / `--hmr`):** `grapheme serve my-site --dev` watches `routes/` and `public/` and injects `/_gr/hmr` SSE live reload.
- **Templates:** `starter` (minimal home + 404 + static asset) and `fullstack` (dynamic `[slug]` route, client state passing, async `serve.action`, and policy refusal demo). You can also run `grapheme new my-site --template fullstack` or `grapheme new --list-templates`.

## Architecture

- **`capability.json`** (`grapheme.capability/v1`): Declares `grapheme_version` compatibility, the `grapheme serve` CLI command, bundled `catalog/v2.json` and typed module signatures (`serve_ssr.*`, `serve.*`, `browser.*`), bundled `assets/` (`/_gr/pkg/*`), project `templates/`, and required host grants (`net.listen`, `fs.read`, `fs.watch`, `compiler.compile`).
- **`serve.gr`**: Pure Grapheme workflow orchestrating `net.http_serve`, targeted `fs.list_dir` over `routes/` + `public/`, mtime-cached `compiler.eval_store` (single-pass `Load` + pre-compiled MIR artifact), `compiler.invoke_action` (with client state hydration), and `serve_ssr.*`.
- **`ssr/` (`serve_ssr.wasm`)**: Sandboxed WASI/WASIX Rust worker compiled to `wasm32-wasip1` (no sockets, no filesystem access, no `.gr` compiler — ~1.2 MB stripped) implementing CLI flag parsing, file-based routing (`routes/index.gr`, `routes/[slug].gr`, `routes/[...slug].gr`, `routes/404.gr`), `POST /_gr/action/<name>` CSRF & dispatch planning, single-pass host-seeded SSR over `grapheme-ui::html`, and bundled `/_gr/pkg/*` resolution.
- **`assets/pkg/hydrate_slim.{js,wasm}`**: Bundled slim MIR-only browser hydrator (~520 KB gzipped) served automatically at `/_gr/pkg/hydrate_slim.js` without copying Wasm artifacts into every project's `public/` directory.

## Server Actions, CSRF, State Passing & SPA Navigation

- **Typed async server actions (`POST /_gr/action/<name>`)**: UI `task` blocks invoke `serve.action(name: "MyAction", payload: ...)` over same-origin async `fetch` (`credentials: same-origin`, `X-Gr-Action: 1`). The browser automatically snapshots the current client store state (`state`) in the request body so server actions observe client edits cleanly.
  - **Security note (`client_state` trust boundary):** Client state is hydrated onto mutable store fields **after** `Load` so server actions can read interactive UI state (form inputs, counters, selections). Treat `client_state` as untrusted user input — **never** trust client-writable store fields for authentication, roles, or authorization decisions. Verify identity and permissions server-side (e.g. from signed `HttpOnly` cookies or server-owned state).
- **Fail-closed security boundary**:
  1. **CSRF guard**: Rejects non-`POST` with `405`, rejects cross-origin `Origin` (`403 csrf_origin_mismatch`) and `Sec-Fetch-Site: cross-site` (`403 csrf_cross_site`), and requires at least one positive same-origin signal (validated `Origin`, `Sec-Fetch-Site: same-origin`, or custom `X-Gr-Action: 1` header; bare requests fail with `403 csrf_missing_origin`).
  2. **Exposure gate**: Target action must appear in the route glyph's `expose` list (`403 not_exposed`).
  3. **Capability policy**: All host calls inside the server action run under the mount's `PolicyGuard` (`403 capability_refused` with RFC-0007 effect receipts).
- **Async SPA navigation**: Same-origin `<a>` clicks inside `#gr-root` fetch the SSR HTML asynchronously (`X-Gr-Nav: 1`), swap `<title>`, `<style>`, `#gr-root`, and embedded scripts via `history.pushState` (with `popstate` Back/Forward support and stale-navigation guards), and re-hydrate in-place without reloading the page.

## Release Tags

Prebuilt `serve` capability bundles are published via `.github/workflows/release-serve.yml` on `serve-v*` tags (for example `serve-v0.6.0`), keeping capability releases isolated from `grapheme-ui` crate releases (`v0.6.0`).

## Building & Packaging Locally

```bash
# Build serve_ssr.wasm + bundled slim hydrator (capabilities/serve/assets/pkg/)
./capabilities/serve/build.sh

# Build + pack a self-contained release tarball + SHA256SUMS in capabilities/serve/dist/
./capabilities/serve/build.sh --pack

# Optional: also include the full compiler hydrator (needed for browser /playground apps)
./capabilities/serve/build.sh --pack --with-full-hydrator
```

Install a locally packed bundle with SHA-256 verification:

```bash
SHA=$(sha256sum capabilities/serve/dist/grapheme-serve-*.tar.gz | awk '{print $1}')
grapheme install capabilities/serve/dist/grapheme-serve-*.tar.gz --sha256 "$SHA"
```

## Run the Repo Demo Site

```bash
grapheme serve examples/serve-demo --dev --port 4173
```
