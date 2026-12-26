#!/usr/bin/env bash
# Build examples/site-rndr for the browser into $OUT: a WebGPU build in pkg/,
# one that can also draw with WebGL2 in pkg/webgl/, and site.js, which loads
# the one the browser can run.
#
#   scripts/site-rndr-build.sh                  # into examples/site-rndr
#   OUT=site-out/rndr scripts/site-rndr-build.sh
#
# WASM_OPT=/path/to/wasm-opt also shrinks both builds.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
crate="$root/examples/site-rndr"
out="${OUT:-$crate}"
mkdir -p "$out"
out="$(cd "$out" && pwd)"
need="$(grep -A1 '^name = "wasm-bindgen"$' "$crate/Cargo.lock" | sed -n 's/^version = "\(.*\)"$/\1/p' | head -n1)"
have="$(wasm-bindgen --version 2>/dev/null | awk '{print $2}' || true)"
if [ "$have" != "$need" ]; then
  echo "wasm-bindgen $need is required (found: ${have:-none})." >&2
  exit 1
fi

# A target directory each: the two builds differ only in features, and one
# directory would rebuild wgpu for every switch.
build() {
  local target="$root/target/$1" pkg="$2"
  shift 2
  (cd "$crate" && CARGO_TARGET_DIR="$target" cargo build --locked --release --lib --target wasm32-unknown-unknown "$@")
  wasm-bindgen --target web --no-typescript --out-dir "$pkg" \
    "$target/wasm32-unknown-unknown/release/site_rndr.wasm"
  if [ -n "${WASM_OPT:-}" ]; then
    # Only features browsers ship. --all-features also emits proposals they
    # refuse to load.
    "$WASM_OPT" -Oz --mvp-features --enable-bulk-memory --enable-bulk-memory-opt \
      --enable-reference-types --enable-sign-ext --enable-mutable-globals \
      --enable-nontrapping-float-to-int --enable-multivalue \
      --enable-call-indirect-overlong \
      "$pkg/site_rndr_bg.wasm" -o "$pkg/site_rndr_bg.wasm"
  fi
}
build site-rndr "$out/pkg"
build site-rndr-gl "$out/pkg/webgl" --features webgl
[ "$out" = "$crate" ] || cp "$crate/site.js" "$out/site.js"
echo "Built $out"
