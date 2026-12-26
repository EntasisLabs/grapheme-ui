# site-hero: a split-flap code board for the landing page (spike)

The hero cycles through Grapheme syntaxes on one store. Only the characters
that differ turn, so `on Billing {` stays still while the domain changes
around it. rndr draws the board on a canvas over plain HTML.

```sh
WASM_OPT=/path/to/wasm-opt scripts/site-hero-build.sh   # WASM_OPT is optional
python3 -m http.server -d examples/site-hero 8000
```

`?backend=webgl` skips WebGPU, `?html` keeps the static page, `?paused` holds
the first scene.

## How it falls back

`index.html` is complete by itself. `hero.js` starts the board only when the
reader has not asked for reduced motion and the browser has WebGPU or WebGL2.
Until a frame is on the canvas, and after any error, the HTML shows. The
snippets stay in the document under the canvas, which is `aria-hidden`.

## Why it does not use `rndr_kit::SplitFlap`

- Each `SplitFlap` half turns with `Perspective`, which composites a group of
  its own. That suits a gate number, not a few hundred characters of code.
  Here a flap half is one image quad, scaled about the hinge.
- `rndr_kit` is not published, and the 3D turns are newer than rndr 0.9.1. This
  crate pins an rndr git revision, so it stands outside the workspace.
- rndr's `parley` feature embeds about 6 MB of fonts. The page rasterises its
  own code font into an atlas instead, which also lines the canvas up with the
  HTML.

| Build | wasm, gzipped |
| --- | --- |
| rndr's `examples/web` with WebGL2, no `wasm-opt` | 9.9 MB |
| this board, WebGPU | 0.56 MB |
| this board, WebGPU or WebGL2 | 1.24 MB |

## Scenes

`scenes/*.gr` compile after `scenes/store.gr` with grapheme 0.16. `api` and
`mcp` use the reference capabilities' `syntax.gr`; `cli` and `job` use
`scenes/syntax.gr`. The highlighted copies in `index.html` are written by hand
for the spike and nothing checks that they match.

## Not done

- `examples/site/landing.gr` and `scripts/site-build.sh` do not use it yet.
- A window resize or a colour scheme change does not rebuild the atlas.
- Only software rendering in headless Chromium has been tried.
