# Design: keeping Grapheme × rndr dependencies boring

## Decision

Ship **model A** first:

1. `grapheme` — language, stores, views, View IR, headless app session. Zero renderer deps.
2. `rndr` — application-owned world and widgets. Zero Grapheme deps.
3. `grapheme-ui` (this repo) — the only bridge. Host applications depend on it directly when they want Grapheme UI.

**Model B** (later): an optional rndr facade feature that only re-exports `grapheme-ui`, never depends on `grapheme` crates directly.

## Why not put the bridge in either monorepo?

- Graphemeci would need rndr; rndr CI would need Grapheme.
- Workspace version coupling and feature creep (“just enable grapheme on rndr”).
- Harder to keep the RFC rule: *Grapheme does not depend on any renderer*.

## Embed vs full app

Same `GraphemeSurface` / guest machinery:

- Full app: `shell::Shell` mounts the program as a guest under a padded full-window column. The shell is a host like any other; it only happens to own the window. Its manifest is `GuestManifest::standalone()` (no host I/O), and a network grant needs an explicit `SurfaceBuilder::policy_guard`.
- Embed: an rndr component owns a parent entity; the surface or guest mounts under it.

This matches rndr’s existing host-slot pattern (markdown slots, structured embeds): the host owns the mount; the guest has no authority over parent history or IO.

Not in scope: per-frame Grapheme scripting of rndr (RFC-0007 non-goal).

## Action routing

1. View IR action ids (node key + event + binding epoch) come from Grapheme’s session.
2. Each interactive widget is routed by entity through an `EventRoute` (`SwitchChanged`, `SelectionChange`, `SliderChange`, `ActionIntent`, `TextChanged`). The payload is the `invoke_action` payload.
3. `HostIntent::Command` tokens are still written on buttons. That map is a deprecated compatibility shim: a click the entity route already claimed is not invoked again, and a token no route claimed is still resolved.
4. Stale epochs fail the same way headless sessions do (`stale_action`).

Native click and headless invoke therefore share one codepath.

The store session lives on a worker thread the surface owns. The UI thread sends action ids and payloads and applies the snapshots that come back. `drain_actions` runs from Update and does not wait inside a capability, so a task can paint each `apply` before it finishes. The runtime hook is `StoreSession::set_commit_observer` (no renderer types; see EntasisLabs/grapheme#50). Publish that grapheme change before this crate. Until it is on crates.io, grapheme-ui pins the commit by git.

On `wasm32` there is no worker. A frame-loop invoke waits until `requestAnimationFrame` has let the browser paint the current view, then the task body runs on the caller. It still cannot pause between an `apply` and a capability. A synchronous `invoke_action` does not wait for a paint.

A click that arrives while a task is running is queued and runs after that task, in order. It is not dropped and it does not run in parallel. The queued value is the action id from when the intent was drained. If an earlier invoke rebinds it, the queued invoke fails with `stale_action` and `DrainStatus` records that the same way two intents in one frame do.

## Catalog ownership

RFC-0007: the primitive catalog is owned by GraphemeUI. `crates/grapheme-ui/catalog/v2.json` is the layout document. The merged catalog passed to `GraphemeEngine::builder().element_catalog` is named `grapheme-ui/v2`. `grapheme-ui/v1` is retired because `Button` no longer accepts child elements; a host document or a `.gr` file that still names it gets a diagnostic pointing at v2. The compiler checks element names, props, prop types, events and payload params. It does not render.

`project` dispatches `$prim` through the element adapter registry (`SurfaceBuilder::register` / `register_all`). The built-ins and rndr_view v0 share that table. Last registration wins. Catalogs from the registered adapters are merged and passed to `element_catalog`. rndr-view v0 `Text` and `Button` replace the earlier entries; one name each. grapheme-ui's projectors for those two stay until rndr_view's match their look. The hot path borrows `EvalNode` as `ViewNode` / `PropSlot` and does not build JSON. `Divider`, `Scroll`, `Link`, `Grid`, `Markdown`, `CodeBlock`, and `Image` are built-in adapters over rndr 0.9.0 (`Scroll`, `Grid` / `Track::Fr`, `markdown_view`, `code_spans` / `CodePalette`, `ImageView`, `request_open_url`). They are catalog entries, not language syntax, and they add no `style { }` properties. A host can still pass `element_catalog` to replace the merged document. The catalog hook ships in grapheme 0.10.0.

`Link` takes `label` and `href`. Children are optional. `Link(label:, href:)` paints the label. With children, the label is the accessible name and the child subtree is the one hit target. `Grid` takes `columns`, a list of `fr` weights (`{ "list": "Float" }` in `catalog/v2.json`). rndr_view 0.9 only stores scalar prop types, so the adapter table keeps `Text` for that prop and the catalog document sent to the compiler is the list type from the file. Both projectors read the weights from `grid::column_plan`. A `below(px) { columns }` entry replaces that list: HTML emits a `grid-template-columns` rule inside `@media (max-width: px)`, and the native projector picks the list for the current `Viewport` width (800 when the resource is absent).

`style { }` is language data (RFC-0007 C.5 and C.8), not a catalog prop. grapheme type-checks it and this crate maps the View IR onto rndr `Layout` (`Align`, `Padding`, `MaxSize`, `Sticky`, `Wrap`), `TextStyle`, `Radius`, `Border`, `Opacity`, and rndr_ui theme tokens. Author themes (`theme Name`, referenced as `{ "$theme", "$key" }`) become CSS custom properties with a `prefers-color-scheme: dark` override, and on native they follow the OS appearance. An omitted `line_height` next to `size` keeps the role's line-box ratio. `below(px)` is a max-width rule in HTML and a viewport check in the native layout pass. `Spacer` and `Stack` are catalog elements here; the compiler does not special-case them. View parameters and slots are inlined in this crate before the session evaluates the tree: the compiler records `$slot` / `$fills`, and the session still evaluates a `$view` in the caller's scope.

## Guest programs (agent-scripted UI)

An rndr app that wants an agent-authored glyph calls `guest::mount_guest`. The host owns the window and the parent entity. The guest is a Grapheme program interpreted by the store session (not AOT). It has no authority over parent history or host I/O. grapheme-ui returns structured diagnostics; it does not talk to the agent.

The manifest intersects the host catalog (`SurfaceBuilder` adapters, default `grapheme-ui/v2`) with the granted components, then compiles. Ops, fields, and a literal node count are checked on the MIR the compiler already emits. Failures are compile errors with `help:`. At runtime, only a missing capability (`http`, `tcp`, …) or a write outside the write grant refuses the invoke. Budget misses (`eval_time`, `max_steps`, `max_nodes`, optional intern bytes and revisions per second) discard that eval and keep the last good tree. They do not escalate. A zero `eval_time` always misses. The first miss, with no prior tree, shows only the error overlay.

`GraphemeSurface::drive` and `GuestHandle::drive` park onto one drive list of `Driven` trait objects, drained by one Update system, `drain_driven`, in park order. Each item keeps its own drain: a guest still applies budgets, the action log, and derived edges. Any number of guests; one plain surface per world, because `DrainStatus` and `with_driven_surface` address it without a key.

`GuestManifest::standalone` is the shell's preset (host catalog, all ops, all fields, theme roles, no host I/O). `GuestManifest::default` is `GuestManifest::locked` / `deny_all`, the preset for an agent-written script in a third-party app: nothing is granted until a `grant_*` helper allows it, including theme roles. `ThemeGrant::Set` stays refused. No current Grapheme syntax writes `UiTheme`.

A reload whose first eval misses a budget rolls the session back to the previous program, its tree and its field values (a `StoreCheckpoint` taken before the reload, so retyped and transient fields are not reset). `ReloadReport::rolled_back` says so, and the diagnostic names the budget.

Derived edges (an op legal only from a proven lifecycle state) are not in the language. The runtime already rejects a transition that is not in the field's state machine, and that failure is `GuestCode::WrongState`. `DerivedEdges` is the host extension point. No syntax was added.

## Static HTML

`html` (on by default) is a second projector. It does not mount an rndr world. It compiles with the same merged catalog, reads `snapshot.tree`, and writes HTML and CSS. Theme roles use the same rndr tokens as `style.rs` (`bg` is canvas, `hover` is the neutral control hover, `pressed` is the neutral control press). Interaction states are emitted for every element that authors them, so a stylesheet can restyle a card or a button without a frame. The rndr projector still paints those states on `Button` only.

`data-gr-key` is the hydration identity. The HTML `id` is that key with separators folded to `-`. A catalog element with no row in `html::elements::STANDARD` still renders its children. `Scroll`, `Link`, `Grid`, `Markdown`, `CodeBlock`, and `Image` each have an emitter: overflow container, `<a href>`, CSS grid, sanitized markdown, highlighted `<figure>`, and `<img>`. A `Link` with children is one `<a>` around those children and `label` is `aria-label`. The short form is the label as the anchor's text. `href` is still `http`, `https`, or `mailto`. `Grid` writes `grid-template-columns` from the `fr` list and uses the same `gap`, `padding`, and `width` rules as the other boxes. A column list that is missing, empty, or not a positive finite weight warns and falls back to `1fr`. `data-gr-key`, `data-gr-element`, and `data-gr-role` stay on the element root. `CodeBlock` language `gr` follows the grapheme 0.12 pest lexemes and is the same classification the native projector paints when it already highlights. No new Grapheme syntax is introduced here.

`HtmlSession` mounts that same program with no rndr world and no WebGPU. It invokes `data-gr-on-{event}` and diffs the previous HTML fragment against the next one. The browser entry (`examples/hydrate`) applies the diff to the live DOM: text, attributes, control properties, inserts, removes, and moves. `data-gr-hydrate` on `#gr-root` becomes `done`. A task still runs to completion on the caller before the diff is applied.

`eval_time` is the session fuel deadline, and `max_steps` (default 1_000_000 when unset) is the step cap. Both are installed on the guest session before each eval. A loop, call, or recursive entry past that cap stops the eval with `GuestCode::Budget` and the fuel span's line and column. The post-eval check still discards a finished snapshot for nodes, intern bytes, revisions, and a zero `eval_time` on a view that charged no step. On wasm the deadline is not enforced; the step cap still is. A normal `GraphemeSurface` leaves fuel unset, so its sync and click path does not count steps or read a clock. Intern bytes, when set, sum realized keys and string props; the session intern pool does not expose its size. Both optional budgets are skipped when unset. The grapheme pin is `ec4503b`, the [grapheme#72](https://github.com/EntasisLabs/grapheme/pull/72) merge. grapheme 0.13.0 is not on crates.io yet; switch the git dependency back before this crate merges.
