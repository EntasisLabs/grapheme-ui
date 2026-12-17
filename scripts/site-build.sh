#!/usr/bin/env bash
# Render examples/site/landing.gr to static HTML.
#
#   scripts/site-build.sh
#   OUT=site-out scripts/site-build.sh
#
# Writes $OUT/index.html (default site-out/index.html). The folder is not
# named dist or build. Meta matches the live grapheme-lang.org landing page.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

out="${OUT:-site-out}"
mkdir -p "$out"

cargo run -p grapheme-ui-cli --quiet -- html examples/site/landing.gr \
  --glyph LandingApp \
  --out "$out/index.html" \
  --lang en \
  --title "Grapheme — a typed workflow language with capability-gated side effects" \
  --description "Grapheme compiles .gr programs to a verified artifact and executes them step by step. Side effects are capabilities the host grants; every step is recorded in a trace. Runs native, in WASI, or in your browser." \
  --canonical "https://grapheme-lang.org/" \
  --og-title "Grapheme — a typed workflow language with capability-gated side effects" \
  --og-description "Grapheme compiles .gr programs to a verified artifact and executes them step by step. Side effects are capabilities the host grants; every step is recorded in a trace. Runs native, in WASI, or in your browser." \
  --og-image "https://grapheme-lang.org/og.png" \
  --og-url "https://grapheme-lang.org/" \
  --og-type website \
  --site-name Grapheme

echo "Wrote $out/index.html"
echo "Serve with: python3 -m http.server -d $out 8000"
