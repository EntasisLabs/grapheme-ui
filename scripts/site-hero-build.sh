#!/usr/bin/env bash
# Build examples/site-hero for the browser: a WebGPU build into
# examples/site-hero/pkg and one that can also draw with WebGL2 into
# examples/site-hero/pkg/webgl. hero.js loads the one the browser can run.
#
#   scripts/site-hero-build.sh
#   python3 -m http.server -d examples/site-hero 8000
#
# WASM_OPT=/path/to/wasm-opt also shrinks both builds.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
crate="$root/examples/site-hero"
need="$(grep -A1 '^name = "wasm-bindgen"$' "$crate/Cargo.lock" | sed -n 's/^version = "\(.*\)"$/\1/p' | head -n1)"
have="$(wasm-bindgen --version 2>/dev/null | awk '{print $2}' || true)"
if [ "$have" != "$need" ]; then
  echo "wasm-bindgen $need is required (found: ${have:-none})." >&2
  exit 1
fi

# A target directory each: the two builds differ only in features, and one
# directory would rebuild wgpu for every switch.
build() {
  local target="$root/target/$1" out="$2"
  shift 2
  (cd "$crate" && CARGO_TARGET_DIR="$target" cargo build --locked --release --lib --target wasm32-unknown-unknown "$@")
  wasm-bindgen --target web --no-typescript --out-dir "$out" \
    "$target/wasm32-unknown-unknown/release/site_hero.wasm"
  if [ -n "${WASM_OPT:-}" ]; then
    # Only features browsers ship. --all-features also emits proposals they
    # refuse to load.
    "$WASM_OPT" -Oz --mvp-features --enable-bulk-memory --enable-bulk-memory-opt \
      --enable-reference-types --enable-sign-ext --enable-mutable-globals \
      --enable-nontrapping-float-to-int --enable-multivalue \
      --enable-call-indirect-overlong \
      "$out/site_hero_bg.wasm" -o "$out/site_hero_bg.wasm"
  fi
}
build site-hero "$crate/pkg"
build site-hero-gl "$crate/pkg/webgl" --features webgl
echo "Built examples/site-hero/pkg. Serve with: python3 -m http.server -d examples/site-hero 8000"
