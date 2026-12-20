#!/usr/bin/env bash
# Render examples/site/landing.gr to HTML and attach the wasm hydration session
# so interactive controls (such as the mobile Menu toggle) work in the browser.
#
#   scripts/site-build.sh
#   OUT=site-out PROFILE=debug scripts/site-build.sh
#
# Writes $OUT/index.html and $OUT/pkg/ (default site-out/). The folder is not
# named dist or build. Meta matches the live grapheme-lang.org landing page.
# --head loads IBM Plex Sans 400/500/600 and IBM Plex Mono 400/500. `font` in
# the page only names the family; grapheme itself does not fetch a face.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
profile="${PROFILE:-release}"
cd "$root"

need="$(grep -A1 '^name = "wasm-bindgen"$' Cargo.lock | sed -n 's/^version = "\(.*\)"$/\1/p' | head -n1)"
have="$(wasm-bindgen --version 2>/dev/null | awk '{print $2}' || true)"
if [ "$have" != "$need" ]; then
  echo "wasm-bindgen $need is required (found: ${have:-none})." >&2
  echo "Install it with: cargo install wasm-bindgen-cli --version $need --locked" >&2
  exit 1
fi

out="${OUT:-site-out}"
mkdir -p "$out"
cp "$root/examples/site/favicon.svg" "$out/favicon.svg"

cargo run --locked -p grapheme-ui-cli --quiet -- html examples/site/landing.gr \
  --glyph LandingApp \
  --out "$out/index.html" \
  --lang en \
  --title "Grapheme — a typed workflow language with capability-gated side effects" \
  --description "Grapheme compiles .gr programs to a verified artifact and executes them step by step. Side effects are capabilities the host grants; every step is recorded in a trace. Runs native, in WASI, or in your browser." \
  --canonical "https://grapheme-lang.org/" \
  --favicon favicon.svg \
  --og-title "Grapheme — a typed workflow language with capability-gated side effects" \
  --og-description "Grapheme compiles .gr programs to a verified artifact and executes them step by step. Side effects are capabilities the host grants; every step is recorded in a trace. Runs native, in WASI, or in your browser." \
  --og-image "https://grapheme-lang.org/og.png" \
  --og-image-width 1200 \
  --og-image-height 630 \
  --og-image-alt "Grapheme — a typed workflow language with capability-gated side effects" \
  --og-url "https://grapheme-lang.org/" \
  --og-type website \
  --site-name Grapheme \
  --twitter-card summary_large_image \
  --theme-color "#1f3528" \
  --theme-color-dark "#141a16" \
  --head '<link rel="preconnect" href="https://fonts.googleapis.com">' \
  --head '<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>' \
  --head '<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=IBM+Plex+Mono:wght@400;500&family=IBM+Plex+Sans:wght@400;500;600&display=swap">'

OUT_DIR="$out" python3 - <<'PY'
import os
from pathlib import Path

out = Path(os.environ["OUT_DIR"])
page_path = out / "index.html"
page = page_path.read_text()
source = Path("examples/site/landing.gr").read_text()
if "</script>" in source.lower():
    raise SystemExit("landing.gr contains </script>, cannot embed raw")

head_fallback = """    <style data-gr-fallback>
      @media (max-width: 720px) {
        #gr-root[data-gr-error] [data-gr-target-click="ToggleMenu"] { display: none !important; }
        #gr-root[data-gr-error] header nav.gr-row { display: flex !important; flex-wrap: wrap; }
      }
    </style>
    <noscript>
      <style>
        @media (max-width: 720px) {
          [data-gr-target-click="ToggleMenu"] { display: none !important; }
          header nav.gr-row { display: flex !important; flex-wrap: wrap; }
        }
      </style>
    </noscript>
"""

snippet = """    <script type="text/grapheme" id="gr-program">
""" + source + """</script>
    <script type="module">
      import init, { hydrate } from "./pkg/hydrate_web.js";
      const source = document.getElementById("gr-program").textContent;
      const root = document.getElementById("gr-root");
      const pending = [];
      const capture = (event) => {
        const target = event.target instanceof Element ? event.target.closest("[data-gr-events]") : null;
        if (target) pending.push(target);
      };
      if (root) root.addEventListener("click", capture);
      init().then(() => {
        if (root) root.removeEventListener("click", capture);
        hydrate(source);
        for (const el of pending.splice(0)) el.click();
      }).catch((err) => {
        if (root) {
          root.removeEventListener("click", capture);
          root.setAttribute("data-gr-error", String(err));
        }
      });
    </script>
"""

if "</head>" not in page or "</body>" not in page:
    raise SystemExit("static page is missing </head> or </body>")
if "data-gr-fallback" not in page:
    page = page.replace("  </head>", head_fallback + "  </head>", 1)
if 'id="gr-program"' not in page:
    page = page.replace("  </body>", snippet + "  </body>", 1)
page_path.write_text(page)
PY

flags=()
if [ "$profile" = release ]; then
  flags+=(--release)
fi
cargo build --locked -p hydrate-web --lib --target wasm32-unknown-unknown "${flags[@]}"
mkdir -p "$out/pkg"
wasm-bindgen --target web --no-typescript \
  --out-dir "$out/pkg" \
  "target/wasm32-unknown-unknown/$profile/hydrate_web.wasm"

echo "Wrote $out/index.html and $out/pkg/"
echo "Serve with: python3 -m http.server -d $out 8000"
