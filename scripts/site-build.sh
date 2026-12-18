#!/usr/bin/env bash
# Render examples/site/landing.gr to static HTML.
#
#   scripts/site-build.sh
#   OUT=site-out scripts/site-build.sh
#
# Writes $OUT/index.html (default site-out/index.html). The folder is not
# named dist or build. Meta matches the live grapheme-lang.org landing page.
# --head loads IBM Plex Sans 400/500/600 and IBM Plex Mono 400/500. `font` in
# the page only names the family; grapheme itself does not fetch a face.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

out="${OUT:-site-out}"
mkdir -p "$out"
cp "$root/examples/site/favicon.svg" "$out/favicon.svg"

cargo run -p grapheme-ui-cli --quiet -- html examples/site/landing.gr \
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

echo "Wrote $out/index.html"
echo "Serve with: python3 -m http.server -d $out 8000"
