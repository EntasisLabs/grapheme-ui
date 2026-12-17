#!/usr/bin/env bash
# Build examples/hydrate for the browser: static HTML for the counter, then
# the wasm session that hydrates it. No WebGPU.
#
#   scripts/hydrate-build.sh
#   PROFILE=debug scripts/hydrate-build.sh
#   python3 -m http.server -d examples/hydrate 8000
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

cargo run --locked -p grapheme-ui-cli -- html examples/counter/counter.gr \
  --out examples/hydrate/index.html --title Counter
python3 - <<'PY'
from pathlib import Path
root = Path("examples/hydrate")
page = (root / "index.html").read_text()
source = Path("examples/counter/counter.gr").read_text()
snippet = """
    <script type="text/grapheme" id="gr-program">
""" + source + """</script>
    <script type="module">
      import init, { hydrate } from "./pkg/hydrate_web.js";
      const source = document.getElementById("gr-program").textContent;
      const root = document.getElementById("gr-root");
      init().then(() => hydrate(source)).catch((err) => {
        if (root) root.setAttribute("data-gr-error", String(err));
      });
    </script>
"""
needle = "</body>"
if needle not in page:
    raise SystemExit("static page has no </body>")
if 'id="gr-program"' not in page:
    page = page.replace(needle, snippet + "  " + needle, 1)
    (root / "index.html").write_text(page)
PY

flags=()
if [ "$profile" = release ]; then
  flags+=(--release)
fi
cargo build --locked -p hydrate-web --lib --target wasm32-unknown-unknown "${flags[@]}"
mkdir -p examples/hydrate/pkg
wasm-bindgen --target web --no-typescript \
  --out-dir examples/hydrate/pkg \
  "target/wasm32-unknown-unknown/$profile/hydrate_web.wasm"
echo "Built examples/hydrate. Serve with: python3 -m http.server -d examples/hydrate 8000"
