# site-rndr

The grapheme-lang.org landing page drawn by [rndr](https://github.com/EntasisLabs/rndr). It mounts `examples/site/landing.gr`, the program the site build renders to HTML, so there is one page and no second copy of it.

The HTML is what loads first and what stays when rndr can't run. `site.js` asks for a graphics backend, and once rndr has frames on the canvas the page opens over the HTML like blinds. Then:

- The hero's code turns over character by character when the syntax changes, every few seconds until the reader picks one. The cards are `examples/site/syntax/*.gr`.
- Panels open as slats when they are first scrolled to. A trace flips when its program is run again.

## When it is HTML

- `prefers-reduced-motion`, no WebGPU and no WebGL2, graphics that only run in software, no first frame in 20 seconds, or a click before rndr is ready.
- `?html` in the address.
- Tab, find in page, or a screen reader's focus, at any time. The HTML stays in the document under the canvas and takes over for the rest of the visit.

The hydration bundle (`/pkg/hydrate_web.js`) is only fetched in these cases.

## Build

```bash
scripts/site-rndr-build.sh
```

`scripts/site-build.sh` runs it into `$OUT/rndr`; `SITE_RNDR=0` leaves it out. It needs the `wasm32-unknown-unknown` target and the `wasm-bindgen` CLI in `Cargo.lock`. `WASM_OPT=/path/to/wasm-opt` shrinks the builds further.

There are two builds: `pkg/` for WebGPU and `pkg/webgl/` for WebGL2, which is larger because it carries wgpu's GL backend and shader translator. A browser downloads one. `?backend=webgl` forces the second, `?backend=webgpu` tries the first even in software, `?paused` stops the syntaxes changing, and `?hold=2000` sets how long each one stays.

## rndr version

The transitions it uses are not in a released rndr yet, so this is a workspace of its own whose `[patch.crates-io]` puts every rndr crate on one git commit. grapheme-ui itself stays on the released version. Once rndr publishes them, drop the patch.

## Text

rndr's `parley` feature embeds about 6 MB of fonts. This app has none: it lays the page out once to learn which characters it needs, the page draws those with a 2D canvas in its own fonts, and `PageText` lays out text from that atlas.
