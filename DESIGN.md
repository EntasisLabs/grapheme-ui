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

Same `GraphemeSurface` API:

- Full app: surface is the window content.
- Embed: an rndr component owns a parent entity; the surface mounts under it.

This matches rndr’s existing host-slot pattern (markdown slots, structured embeds): the host owns the mount; the guest has no authority over parent history or IO.

Not in scope: per-frame Grapheme scripting of rndr (RFC-0007 non-goal).

## Action routing

1. View IR action ids (node key + event + binding epoch) come from Grapheme’s session.
2. Each interactive widget is routed by entity through an `EventRoute` (`SwitchChanged`, `SelectionChange`, `SliderChange`, `ActionIntent`, `TextChanged`). The payload is the `invoke_action` payload.
3. `HostIntent::Command` tokens are still written on buttons. That map is a deprecated compatibility shim: a click the entity route already claimed is not invoked again, and a token no route claimed is still resolved.
4. Stale epochs fail the same way headless sessions do (`stale_action`).

Native click and headless invoke therefore share one codepath.

The store session lives on a worker thread the surface owns. The UI thread sends action ids and payloads and applies the snapshots that come back. `drain_actions` runs from Update and does not wait inside a capability, so a task can paint each `apply` before it finishes. The runtime hook is `StoreSession::set_commit_observer` (no renderer types; see EntasisLabs/grapheme#50). Publish that grapheme change before this crate. Until it is on crates.io, grapheme-ui pins the commit by git.

A click that arrives while a task is running is queued and runs after that task, in order. It is not dropped and it does not run in parallel. The queued value is the action id from when the intent was drained. If an earlier invoke rebinds it, the queued invoke fails with `stale_action` and `DrainStatus` records that the same way two intents in one frame do.

## Catalog ownership

RFC-0007: the primitive catalog is owned by GraphemeUI. `crates/grapheme-ui/catalog/v2.json` is the layout document. The merged catalog passed to `GraphemeEngine::builder().element_catalog` is named `grapheme-ui/v2`. `grapheme-ui/v1` is retired because `Button` no longer accepts child elements; a host document or a `.gr` file that still names it gets a diagnostic pointing at v2. The compiler checks element names, props, prop types, events and payload params. It does not render.

`project` dispatches `$prim` through the element adapter registry (`SurfaceBuilder::register` / `register_all`). The eight built-ins and rndr_view v0 share that table. Last registration wins. Catalogs from the registered adapters are merged and passed to `element_catalog`. rndr-view v0 `Text` and `Button` replace the earlier entries; one name each. grapheme-ui's projectors for those two stay until rndr_view's match their look. The hot path borrows `EvalNode` as `ViewNode` / `PropSlot` and does not build JSON. `Divider` is a built-in adapter. A host can still pass `element_catalog` to replace the merged document. The catalog hook ships in grapheme 0.10.0.

`style { }` is language data (RFC-0007 C.5), not a catalog prop. grapheme type-checks it and this crate maps the View IR onto rndr `Layout` (`Align`, `Padding`, `MaxSize`), `TextStyle`, and rndr_ui theme tokens. `Spacer` and `Stack` are catalog elements here; the compiler does not special-case them.
