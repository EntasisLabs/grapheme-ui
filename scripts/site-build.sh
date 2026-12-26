#!/usr/bin/env bash
# Build the full static + wasm-hydrated grapheme-lang.org site using Grapheme:
#   - /                       (examples/site/landing.gr)
#   - /playground/            (examples/site/playground.gr)
#   - /docs/                  (redirect to /docs/why-grapheme)
#   - /docs/<slug>/           (all 18 DOC_NAV routes via examples/site/docs.gr)
#   - /404.html               (examples/site/not_found.gr)
#   - /pkg/hydrate_web.*      (one shared wasm hydration bundle)
#   - /rndr/                  (the landing page drawn by rndr, examples/site-rndr)
#   - CNAME, .nojekyll, favicon.svg, og.png, robots.txt, sitemap.xml
#
# All page rendering, docs stamping, link rewriting, hydration injection, and
# static file emission are orchestrated by `scripts/site-build/build.gr` under
# explicit least-privilege `fs.read` / `fs.write` / `compiler.compile` grants —
# zero Python required.
#
# Usage:
#   scripts/site-build.sh
#   OUT=site-out PROFILE=debug DOCS_DIR=../grapheme/docs scripts/site-build.sh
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
out_abs="$(cd "$out" && pwd)"

docs_dir="${DOCS_DIR:-}"
if [ -z "$docs_dir" ] && [ -d "$root/../grapheme/docs" ]; then
  docs_dir="$root/../grapheme/docs"
fi
docs_dir_abs=""
if [ -n "$docs_dir" ]; then
  if [ ! -d "$docs_dir" ]; then
    echo "DOCS_DIR does not exist: $docs_dir" >&2
    exit 1
  fi
  docs_dir_abs="$(cd "$docs_dir" && pwd)"
fi

# Locate `grapheme` CLI (override with GRAPHEME_BIN, sibling checkout, or PATH).
grapheme_bin="${GRAPHEME_BIN:-}"
if [ -z "$grapheme_bin" ]; then
  if [ -x "$root/../grapheme/target/$profile/grapheme" ]; then
    grapheme_bin="$root/../grapheme/target/$profile/grapheme"
  elif [ -x "$root/../grapheme/target/release/grapheme" ]; then
    grapheme_bin="$root/../grapheme/target/release/grapheme"
  elif [ -x "$root/../grapheme/target/debug/grapheme" ]; then
    grapheme_bin="$root/../grapheme/target/debug/grapheme"
  elif [ -f "$root/../grapheme/Cargo.toml" ]; then
    build_cli_flags=()
    if [ "$profile" = release ]; then
      build_cli_flags+=(--release)
    fi
    cargo build --manifest-path "$root/../grapheme/Cargo.toml" -p grapheme-cli --bin grapheme "${build_cli_flags[@]}"
    grapheme_bin="$root/../grapheme/target/$profile/grapheme"
  elif command -v grapheme >/dev/null 2>&1; then
    grapheme_bin="$(command -v grapheme)"
  else
    echo "grapheme CLI is required (set GRAPHEME_BIN, install grapheme-cli, or check out ../grapheme)." >&2
    exit 1
  fi
fi

wasm_flags=()
if [ "$profile" = release ]; then
  wasm_flags+=(--release)
fi

# 1. Build the sandboxed WASI SSR/site-build worker (`serve_ssr.wasm`).
cargo build --locked \
  --manifest-path "$root/capabilities/serve/ssr/Cargo.toml" \
  --target wasm32-wasip1 \
  "${wasm_flags[@]}"
ssr_wasm="$root/target/wasm32-wasip1/$profile/serve_ssr.wasm"

# 2. Stage an ephemeral capability directory + least-privilege `grapheme.toml`
#    and execute `scripts/site-build/build.gr` through `grapheme site-build`.
work_dir="$(mktemp -d)"
trap 'rm -rf "$work_dir"' EXIT

mkdir -p "$work_dir/cap/catalog"
cp "$root/scripts/site-build/capability.json" "$work_dir/cap/capability.json"
cp "$root/scripts/site-build/build.gr" "$work_dir/cap/build.gr"
cp "$root/capabilities/serve/catalog/v2.json" "$work_dir/cap/catalog/v2.json"
cp "$ssr_wasm" "$work_dir/cap/serve_ssr.wasm"

{
  printf '[project]\nname = "grapheme-site-build"\n\n'
  printf '[capabilities.site-build]\n'
  printf 'source = "%s"\n' "$work_dir/cap"
  printf 'allow = [\n'
  printf '  "fs.read:%s",\n' "$root/examples/site"
  if [ -n "$docs_dir_abs" ]; then
    printf '  "fs.read:%s",\n' "$docs_dir_abs"
  fi
  printf '  "fs.write:%s",\n' "$out_abs"
  printf '  "compiler.compile",\n'
  printf ']\n'
} > "$work_dir/grapheme.toml"

build_args=(
  --site-dir "$root/examples/site"
  --out "$out_abs"
)
if [ -n "$docs_dir_abs" ]; then
  build_args+=(--docs-dir "$docs_dir_abs")
else
  echo "Note: DOCS_DIR not found; skipped /docs/<slug> pages (pass DOCS_DIR=/path/to/grapheme/docs)."
fi

"$grapheme_bin" site-build "$work_dir" "${build_args[@]}"

# 3. Build the shared browser Wasm hydration bundle (`$out/pkg/hydrate_web.*`).
cargo build --locked -p hydrate-web --lib --target wasm32-unknown-unknown "${wasm_flags[@]}"
mkdir -p "$out_abs/pkg"
wasm-bindgen --target web --no-typescript \
  --out-dir "$out_abs/pkg" \
  "target/wasm32-unknown-unknown/$profile/hydrate_web.wasm"

# 4. Draw the landing page with rndr (`$out/rndr`). Without it, or in a browser
#    that can't run it, the page hydrates its HTML instead. SITE_RNDR=0 skips it.
if [ "${SITE_RNDR:-1}" != 0 ]; then
  OUT="$out_abs/rndr" "$root/scripts/site-rndr-build.sh"
fi

echo "Built full site in $out/ (shared wasm bundle at $out/pkg/)"
