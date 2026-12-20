#!/usr/bin/env bash
# Build the full static + wasm-hydrated grapheme-lang.org site:
#   - /                       (examples/site/landing.gr)
#   - /playground/            (examples/site/playground.gr)
#   - /docs/                  (redirect to /docs/why-grapheme)
#   - /docs/<slug>/           (all 18 DOC_NAV routes via examples/site/docs.gr)
#   - /404.html               (examples/site/not_found.gr)
#   - /pkg/hydrate_web.*      (one shared wasm hydration bundle)
#   - CNAME, .nojekyll, favicon.svg, og.png, robots.txt, sitemap.xml
#
# Usage:
#   scripts/site-build.sh
#   OUT=site-out PROFILE=debug DOCS_DIR=../grapheme/docs scripts/site-build.sh
#
# --head loads IBM Plex Sans 400/500/600 and IBM Plex Mono 400/500. `font` in
# each page only names the family; grapheme itself does not fetch a face.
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

docs_dir="${DOCS_DIR:-}"
if [ -z "$docs_dir" ] && [ -d "$root/../grapheme/docs" ]; then
  docs_dir="$root/../grapheme/docs"
fi
if [ -n "$docs_dir" ] && [ ! -d "$docs_dir" ]; then
  echo "DOCS_DIR does not exist: $docs_dir" >&2
  exit 1
fi

# Static site assets & GitHub Pages metadata.
cp "$root/examples/site/favicon.svg" "$out/favicon.svg"
cp "$root/examples/site/og.png" "$out/og.png"
cp "$root/examples/site/CNAME" "$out/CNAME"
: > "$out/.nojekyll"

# Build the CLI once, then render every page directly with the binary.
cli_flags=()
wasm_flags=()
if [ "$profile" = release ]; then
  cli_flags+=(--release)
  wasm_flags+=(--release)
fi
cargo build --locked -p grapheme-ui-cli --bin grapheme-ui "${cli_flags[@]}"
cli="$root/target/$profile/grapheme-ui"

# Render landing page (root route keeps --favicon favicon.svg for root relative checks).
"$cli" html examples/site/landing.gr \
  --glyph LandingApp \
  --out "$out/index.html" \
  --lang en \
  --title "Grapheme — a typed language for governed workflows, reactive UI, and full-stack apps" \
  --description "Grapheme compiles .gr programs to a verified artifact with capability-gated side effects, renderer-free reactive UI, and mounted external capabilities like grapheme serve. Runs native, in WASI, or in your browser." \
  --canonical "https://grapheme-lang.org/" \
  --favicon favicon.svg \
  --og-title "Grapheme — a typed language for governed workflows, reactive UI, and full-stack apps" \
  --og-description "Grapheme compiles .gr programs to a verified artifact with capability-gated side effects, renderer-free reactive UI, and mounted external capabilities like grapheme serve. Runs native, in WASI, or in your browser." \
  --og-image "https://grapheme-lang.org/og.png" \
  --og-image-width 1200 \
  --og-image-height 630 \
  --og-image-alt "Grapheme — a typed language for governed workflows, reactive UI, and full-stack apps" \
  --og-url "https://grapheme-lang.org/" \
  --og-type website \
  --site-name Grapheme \
  --twitter-card summary_large_image \
  --theme-color "#1f3528" \
  --theme-color-dark "#141a16" \
  --head '<link rel="preconnect" href="https://fonts.googleapis.com">' \
  --head '<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>' \
  --head '<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=IBM+Plex+Mono:wght@400;500&family=IBM+Plex+Sans:wght@400;500;600&display=swap">'

# Render playground page.
"$cli" html examples/site/playground.gr \
  --glyph PlaygroundApp \
  --out "$out/playground/index.html" \
  --lang en \
  --title "Playground · Grapheme" \
  --description "Write and run Grapheme in your browser. The compiler and runtime execute in Wasm — no server." \
  --canonical "https://grapheme-lang.org/playground" \
  --favicon /favicon.svg \
  --og-title "Playground · Grapheme" \
  --og-description "Write and run Grapheme in your browser. The compiler and runtime execute in Wasm — no server." \
  --og-image "https://grapheme-lang.org/og.png" \
  --og-image-width 1200 \
  --og-image-height 630 \
  --og-image-alt "Playground · Grapheme" \
  --og-url "https://grapheme-lang.org/playground" \
  --og-type website \
  --site-name Grapheme \
  --twitter-card summary_large_image \
  --theme-color "#1f3528" \
  --theme-color-dark "#141a16" \
  --head '<link rel="preconnect" href="https://fonts.googleapis.com">' \
  --head '<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>' \
  --head '<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=IBM+Plex+Mono:wght@400;500&family=IBM+Plex+Sans:wght@400;500;600&display=swap">'

# Render 404 page.
"$cli" html examples/site/not_found.gr \
  --glyph NotFoundApp \
  --out "$out/404.html" \
  --lang en \
  --title "Not found · Grapheme" \
  --description "That route does not exist on grapheme-lang.org." \
  --canonical "https://grapheme-lang.org/404.html" \
  --favicon /favicon.svg \
  --site-name Grapheme \
  --theme-color "#1f3528" \
  --theme-color-dark "#141a16" \
  --head '<link rel="preconnect" href="https://fonts.googleapis.com">' \
  --head '<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>' \
  --head '<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=IBM+Plex+Mono:wght@400;500&family=IBM+Plex+Sans:wght@400;500;600&display=swap">'

# Render docs pages, attach hydration loader to every HTML page, and emit
# /docs/index.html redirect, robots.txt, and sitemap.xml.
OUT_DIR="$out" CLI_BIN="$cli" DOCS_DIR="$docs_dir" python3 - <<'PY'
import json
import os
import re
import subprocess
import tempfile
from pathlib import Path

out = Path(os.environ["OUT_DIR"])
cli = os.environ["CLI_BIN"]
docs_dir_env = os.environ.get("DOCS_DIR", "").strip()
docs_dir = Path(docs_dir_env) if docs_dir_env else None

GH = "https://github.com/EntasisLabs/grapheme"
ORIGIN = "https://grapheme-lang.org"

HEAD_LINKS = [
    '<link rel="preconnect" href="https://fonts.googleapis.com">',
    '<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>',
    '<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=IBM+Plex+Mono:wght@400;500&family=IBM+Plex+Sans:wght@400;500;600&display=swap">',
]

DOC_NAV = [
    ("why-grapheme", "Why Grapheme", "Start", "why-grapheme.md"),
    ("quickstart", "Quickstart", "Start", "quickstart.md"),
    ("hero-workflow", "Hero workflow", "Start", "hero-workflow.md"),
    ("language-tour", "Language tour", "Language", "language-tour.md"),
    ("capabilities", "Capabilities & packages", "Language", "capabilities.md"),
    ("playbooks", "Playbooks", "Language", "playbooks.md"),
    ("faq", "FAQ", "Language", "faq.md"),
    ("tutorials", "Tutorials", "Learn", "tutorials/README.md"),
    ("tutorials/01-first-value", "01 · First value", "Learn", "tutorials/01-first-value.md"),
    ("tutorials/02-language-core", "02 · Language core", "Learn", "tutorials/02-language-core.md"),
    ("tutorials/03-control-flow-and-state", "03 · Control flow", "Learn", "tutorials/03-control-flow-and-state.md"),
    ("tutorials/04-integrations-and-policy", "04 · Integrations", "Learn", "tutorials/04-integrations-and-policy.md"),
    ("tutorials/05-debugging-and-operations", "05 · Debugging", "Learn", "tutorials/05-debugging-and-operations.md"),
    ("tutorials/06-realworld-scenarios", "06 · Real-world", "Learn", "tutorials/06-realworld-scenarios.md"),
    ("tutorials/07-adoption-playbook", "07 · Adoption", "Learn", "tutorials/07-adoption-playbook.md"),
    ("tutorials/08-weekly-kpi-build-along", "08 · Weekly KPI", "Learn", "tutorials/08-weekly-kpi-build-along.md"),
    ("tutorials/09-support-triage-build-along", "09 · Support triage", "Learn", "tutorials/09-support-triage-build-along.md"),
    ("tutorials/10-invoice-intake-build-along", "10 · Invoice intake", "Learn", "tutorials/10-invoice-intake-build-along.md"),
]

TUTORIAL_TITLES = {
    slug.split("/", 1)[1]: re.sub(r"^\d+ · ", "", title)
    for slug, title, _, _ in DOC_NAV
    if slug.startswith("tutorials/")
}

def rewrite_doc_links(source: str) -> str:
    def repl_tutorial(match: re.Match[str]) -> str:
        name = match.group(1)
        if name in TUTORIAL_TITLES:
            return f"[{TUTORIAL_TITLES[name]}](/docs/tutorials/{name})"
        return match.group(0)

    s = re.sub(r"`(\d{2}-[a-z0-9-]+)\.md`", repl_tutorial, source)
    s = re.sub(r"\]\(\.\./CHANGELOG\.md(#[^)]*)?\)", rf"]({GH}/blob/main/CHANGELOG.md\1)", s)
    s = re.sub(r"\]\(\.\./examples/", f"]({GH}/tree/main/examples/", s)
    s = re.sub(r"\]\(examples/", f"]({GH}/tree/main/examples/", s)
    s = re.sub(r"\]\(docs/internal/", f"]({GH}/tree/main/docs/internal/", s)
    s = re.sub(r"\]\(\.\./docs/internal/", f"]({GH}/tree/main/docs/internal/", s)
    s = re.sub(r"\]\(docs/([^)#]+)\.md(#[^)]*)?\)", r"](/docs/\1\2)", s)
    s = re.sub(r"\]\(\./([^)#]+)\.md(#[^)]*)?\)", r"](/docs/\1\2)", s)
    s = re.sub(r"\]\(([^)/#:]+)\.md(#[^)]*)?\)", r"](/docs/\1\2)", s)
    return s

def strip_leading_h1(md: str) -> str:
    lines = md.splitlines()
    i = 0
    while i < len(lines) and not lines[i].strip():
        i += 1
    if i < len(lines) and re.match(r"^#\s+", lines[i]):
        i += 1
        while i < len(lines) and not lines[i].strip():
            i += 1
    return "\n".join(lines[i:])

def first_paragraph(md: str) -> str:
    for block in re.split(r"\n\s*\n", md):
        text = block.strip()
        if not text or text.startswith(("#", "```", "|", ">", "-", "*", "1.")):
            continue
        clean = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", text)
        clean = re.sub(r"[`*_]", "", clean)
        clean = " ".join(clean.split())
        if clean:
            return clean[:197] + "..." if len(clean) > 200 else clean
    return "Grapheme documentation."

def gr_string_expr(text: str) -> str:
    """Encode arbitrary text as a Grapheme string expression with no `{$` interpolation."""
    parts = text.split("{$")
    if len(parts) == 1:
        return json.dumps(text, ensure_ascii=False)
    chunks = [json.dumps(parts[0] + "{", ensure_ascii=False)]
    for piece in parts[1:-1]:
        chunks.append(json.dumps("$" + piece + "{", ensure_ascii=False))
    chunks.append(json.dumps("$" + parts[-1], ensure_ascii=False))
    return " + ".join(chunks)

def stamp_doc_template(template: str, fields: dict[str, str], body_md: str) -> str:
    out_lines = []
    for line in template.splitlines():
        matched = False
        for tag, val in fields.items():
            marker = f"// @{tag}"
            if marker in line:
                prefix = line.split("=", 1)[0]
                out_lines.append(f"{prefix}= {json.dumps(val, ensure_ascii=False)} {marker}")
                matched = True
                break
        if matched:
            continue
        if "// @DOC_BODY" in line:
            indent = line[: len(line) - len(line.lstrip())]
            out_lines.append(f"{indent}content: {gr_string_expr(body_md)} // @DOC_BODY")
            continue
        out_lines.append(line)
    return "\n".join(out_lines) + "\n"

def inject_hydration(page_path: Path, source: str) -> None:
    page = page_path.read_text()
    if "</script>" in source.lower():
        raise SystemExit(f"{page_path}: embedded .gr source contains </script>")

    head_fallback = """    <style data-gr-fallback>
      @media (max-width: 720px) {
        #gr-root[data-gr-error] [data-gr-target-click="ToggleMenu"] { display: none !important; }
        #gr-root[data-gr-error] header nav.gr-row { display: flex !important; flex-wrap: wrap; }
      }
      @media (max-width: 860px) {
        #gr-root[data-gr-error] [data-gr-target-click="ToggleDocsNav"] { display: none !important; }
      }
    </style>
    <noscript>
      <style>
        @media (max-width: 720px) {
          [data-gr-target-click="ToggleMenu"] { display: none !important; }
          header nav.gr-row { display: flex !important; flex-wrap: wrap; }
        }
        @media (max-width: 860px) {
          [data-gr-target-click="ToggleDocsNav"] { display: none !important; }
        }
      </style>
    </noscript>
"""

    snippet = """    <script type="text/grapheme" id="gr-program">
""" + source + """</script>
    <script type="module">
      import init, { hydrate } from "/pkg/hydrate_web.js";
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
        raise SystemExit(f"{page_path} is missing </head> or </body>")
    if "data-gr-fallback" not in page:
        page = page.replace("  </head>", head_fallback + "  </head>", 1)
    if 'id="gr-program"' not in page:
        page = page.replace("  </body>", snippet + "  </body>", 1)
    page_path.write_text(page)

# Attach hydration to landing, playground, and 404.
inject_hydration(out / "index.html", Path("examples/site/landing.gr").read_text())
inject_hydration(out / "playground/index.html", Path("examples/site/playground.gr").read_text())
inject_hydration(out / "404.html", Path("examples/site/not_found.gr").read_text())

sitemap_urls = [f"{ORIGIN}/", f"{ORIGIN}/playground"]

# Redirect /docs/ -> /docs/why-grapheme.
docs_redirect = out / "docs/index.html"
docs_redirect.parent.mkdir(parents=True, exist_ok=True)
docs_redirect.write_text(
    """<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8">
    <meta http-equiv="refresh" content="0; url=/docs/why-grapheme">
    <link rel="canonical" href="https://grapheme-lang.org/docs/why-grapheme">
    <title>Docs · Grapheme</title>
    <script>window.location.replace("/docs/why-grapheme");</script>
  </head>
  <body>
    <p>Redirecting to <a href="/docs/why-grapheme">/docs/why-grapheme</a>…</p>
  </body>
</html>
"""
)

# Stamp and render all 18 docs routes when DOCS_DIR is available.
if docs_dir is not None:
    template = Path("examples/site/docs.gr").read_text()
    with tempfile.TemporaryDirectory() as tmp:
        tmp_path = Path(tmp)
        for idx, (slug, title, section, rel_file) in enumerate(DOC_NAV):
            src_md = docs_dir / rel_file
            if not src_md.exists():
                raise SystemExit(f"missing doc source: {src_md}")
            raw_md = src_md.read_text()
            body_md = strip_leading_h1(rewrite_doc_links(raw_md))
            desc = first_paragraph(body_md)

            prev_title, prev_href = ("", "")
            if idx > 0:
                prev_slug, prev_t, _, _ = DOC_NAV[idx - 1]
                prev_title = prev_t
                prev_href = f"/docs/{prev_slug}"
            next_title, next_href = ("", "")
            if idx + 1 < len(DOC_NAV):
                next_slug, next_t, _, _ = DOC_NAV[idx + 1]
                next_title = next_t
                next_href = f"/docs/{next_slug}"

            stamped = stamp_doc_template(
                template,
                {
                    "DOC_SLUG": slug,
                    "DOC_SECTION": section,
                    "DOC_TITLE": title,
                    "DOC_PREV_TITLE": prev_title,
                    "DOC_PREV_HREF": prev_href,
                    "DOC_NEXT_TITLE": next_title,
                    "DOC_NEXT_HREF": next_href,
                    "DOC_EDIT_HREF": f"{GH}/blob/main/docs/{rel_file}",
                },
                body_md,
            )
            gr_file = tmp_path / f"{slug.replace('/', '_')}.gr"
            gr_file.write_text(stamped)

            dest = out / "docs" / slug / "index.html"
            canonical = f"{ORIGIN}/docs/{slug}"
            page_title = f"{title} · Grapheme Docs"
            cmd = [
                cli,
                "html",
                str(gr_file),
                "--glyph",
                "DocsApp",
                "--out",
                str(dest),
                "--lang",
                "en",
                "--title",
                page_title,
                "--description",
                desc,
                "--canonical",
                canonical,
                "--favicon",
                "/favicon.svg",
                "--og-title",
                page_title,
                "--og-description",
                desc,
                "--og-image",
                f"{ORIGIN}/og.png",
                "--og-image-width",
                "1200",
                "--og-image-height",
                "630",
                "--og-image-alt",
                page_title,
                "--og-url",
                canonical,
                "--og-type",
                "article",
                "--site-name",
                "Grapheme",
                "--twitter-card",
                "summary_large_image",
                "--theme-color",
                "#1f3528",
                "--theme-color-dark",
                "#141a16",
            ]
            for link in HEAD_LINKS:
                cmd.extend(["--head", link])
            subprocess.run(cmd, check=True)
            inject_hydration(dest, stamped)
            sitemap_urls.append(canonical)
else:
    print("Note: DOCS_DIR not found; skipped /docs/<slug> pages (pass DOCS_DIR=/path/to/grapheme/docs).")

# Emit robots.txt and sitemap.xml.
(out / "robots.txt").write_text(
    f"User-agent: *\nAllow: /\nSitemap: {ORIGIN}/sitemap.xml\n"
)
sitemap_items = "\n".join(f"  <url><loc>{u}</loc></url>" for u in sitemap_urls)
(out / "sitemap.xml").write_text(
    f'<?xml version="1.0" encoding="UTF-8"?>\n'
    f'<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n'
    f"{sitemap_items}\n"
    f"</urlset>\n"
)
PY

cargo build --locked -p hydrate-web --lib --target wasm32-unknown-unknown "${wasm_flags[@]}"
mkdir -p "$out/pkg"
wasm-bindgen --target web --no-typescript \
  --out-dir "$out/pkg" \
  "target/wasm32-unknown-unknown/$profile/hydrate_web.wasm"

echo "Built full site in $out/ (shared wasm bundle at $out/pkg/)"
echo "Serve with: python3 -m http.server -d $out 8000"
