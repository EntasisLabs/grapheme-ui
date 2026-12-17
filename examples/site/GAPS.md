# Landing page gap list

`examples/site/landing.gr` is the grapheme-lang.org landing page written with the catalog and syntax that compile today. `scripts/site-build.sh` renders it with `grapheme-ui html`. Nothing in this file is proposed syntax. The compiler's style diagnostic is the property list: `width`, `height`, `min`, `max`, `padding`, `gap`, `align`, `justify`, `fill`, `color`, `size`, `weight`.

Ranked by how much it changes the picture.

## 1. Link, CodeBlock, Markdown, and Scroll paint as empty divs

`grapheme-ui html` warns `no HTML mapping` and emits `<div data-gr-unmapped="true">` with no text. The label, code, and markdown live on props, and an unmapped element does not print props.

Where it hurts:

- The nav wordmark, Docs / Tutorials / Playground / GitHub, both "Open the playground" buttons, "Install the CLI", "Quickstart", "edit in playground", and every footer link are invisible. The filled ones show up as empty dark rectangles. The page has zero `<a>` elements.
- `release.gr` and `needs-http.gr` are missing. The dark panels show only the trace text written as `Text`.
- The refusal sentence ("This host grants only the Wasm stdlib…") is a `Markdown` node and does not appear. Inline `` `http.get` `` has nowhere else to go: `Text` has no nested markup.
- `Scroll` wraps the page and contributes no overflow behavior. Children still render, which is why the rest of the page is visible.

`Image` is in the same bucket (`src` is not an `<img>`). This page has no content image; the mark is drawn type, not a file.

## 2. No breakpoints, no wrap, no grid

A `Row` is one non-wrapping flex line. There is no media query, no `flex-wrap`, and no track list. Lengths are px. `clamp()`, `vw`, and `ch` are not style values.

Where it hurts:

- At 390px the refusal row keeps the headline and the dark panel on one line, so the headline stacks one word wide and the panel is clipped.
- The hero instrument is a row with a 320px trace. On a phone the trace is cut off and the source column (already empty) cannot drop below it. The live site stacks that panel under 760px and the refusal under 1000px.
- The footer stays four equal columns. The live site goes to two columns, then one, and turns each link group into a wrapping inline list. The brand blurb wraps mid-sentence ("Entasis / Labs.") because the column cannot be `1.4fr`.
- The nav cannot hide its links behind a Menu button. There is no sticky bar either (no `position`).
- Page padding is a fixed 32px. The live site uses `clamp(1rem, 4vw, 3rem)`.

## 3. Type scale, fonts, and text decoration are not authorable

`Text` roles ship a fixed size and line-height (title 22/28, heading 18/26, reading 14/22, overline 11/14). `style { size }` replaces `font-size` only. A 40px title keeps the 28px line-height and the lines collide, so the headline stays at the theme's 22px. The live headline is `clamp(1.75rem, 3vw, 2.5rem)` with line-height 1.15.

Also missing, and where it shows:

- No `font-family`. The page is the theme's Inter stack. The site is IBM Plex Sans and IBM Plex Mono, loaded from Google Fonts. The `|>` mark cannot pick a mono face except by using the `code` role.
- No `letter-spacing` and no `text-transform`. Eyebrows are typed as `FAILS CLOSED` because overline will not uppercase them. The site's tracking (`-0.02em` on the headline, `0.06em` on eyebrows) is absent.
- No `text-decoration`. Once `Link` becomes an `<a>`, the structural sheet underlines `.gr-link`. The site's buttons and quiet links are not underlined.
- The `code` role paints a light chip (`background` on `.gr-text-code`). On the dark panel that chip covered the type until `fill: transparent` cleared it. A role and a fill should not have to fight.

## 4. No border, radius, or sticky

`style { radius: 2 }` is a compile error. There is no border property.

Where it hurts:

- Section rules are `Divider` (`<hr>`). That is close to the site's `1px solid` rules, and it is a full-width line rather than a border on the section.
- The nav cannot stick to the top while the page scrolls.
- The logo mark and the word "grapheme" cannot be one hit target. `Link` takes `label` and `href` and no children, so the dark square is a `Stack` and the word is a separate `Link`.
- Primary actions use `Button`'s 8px radius when they are buttons. The site's buttons are 2px. These CTAs are links, so they do not even get the button chrome.

## 5. The page does not run

`grapheme-ui html` sets `data-gr-hydrate="pending"` and stamps `data-gr-on-click` / `data-gr-target-click="Increment"` on the button. `LandingApp` exposes `Increment`. Clicking Increment leaves `Count: 0 (doubled: 0)`. The command does not emit a wasm module, and nothing in the document attaches to those attributes.

The live hero is a different runtime: `grapheme-wasm` compiles `release.gr`, streams the step list, and shows an artifact id, elapsed time, and "run again". A view can print the recorded final state (`{ "service": "checkout", "status": "complete", "step": 3 }`, 15 steps). It cannot execute that program, animate the trace, or defer the policy example until it scrolls into view.

## 6. View parameters and slots are not implemented

`view Param($label: String) on Site` fails to parse (`expected kw_on`). The RFC lists params, slots, and event declarations as not yet implemented. A view cannot take a label, an href list, or a child.

Where it hurts: the same `Link` style block is repeated for the nav and for each footer column. `for $item in $learn` removes the per-link boilerplate, and naming `nav: SiteNav` inside `LandingView` works (views on the same store compose). What does not work is one `LinkList` used four times, or a `LiveRun` that takes a snippet and a stacked/side-by-side flag. Those are the two components the Svelte page actually factors (`SiteNav` is parameterized with `compact`; `LiveRun` takes `snippet`, `file`, `autorun`, `stack`).

## 7. Smaller, still visible

- No `white-space`. A multiline `Text` collapses to spaces, so the final state is one wrapped line instead of a pretty-printed block.
- No `opacity`. The footer fine print is a lighter hex (`#6d8274`) rather than 80% ink.
- No external-link glyph. The site draws one with a CSS mask on `.ext`.
- No custom theme. Paper `#f5f2ea` and ink `#1f3528` are repeated on every node. `prefers-color-scheme` still recolors anything that used a theme role; this page avoids that by using hex, so it stays on the light paper the site uses.
- No `margin`. The 1216px column is centered with `align: center` and `max: { width: 1216 }`, which is close and is not the same as `margin: 0 auto` on a max-width wrapper.
- `for` keys become path segments (`$for/Docs/0`). A label with a slash would be a bad identity. Href keys were worse: the `/` in `https://` was percent-encoded into the key.

## What did carry

Section order, the paper and ink colors, the dark instrument panels, the recorded final state and the refusal message, the footer headings, and the counter. `Column`, `Row`, `Stack`, `Divider`, `Text` roles, `Button`, `style` (including hex, hover, hug, fill, and max width), view references, `for`, interpolation, multiline strings, `derive`, and `expose` all compiled. The build script passes the live title, description, canonical URL, language, and Open Graph tags.

Desktop is a recognizable outline of the page with the two things a visitor looks at first — the links and the program — missing. Mobile does not reflow, so it is further away.
