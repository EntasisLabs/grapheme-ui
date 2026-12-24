# `desktop` External Capability

`desktop` opens a Grapheme UI app in a native [`rndr`](https://github.com/EntasisLabs/rndr) window. It mounts into the `grapheme` CLI through the same `grapheme.capability/v1` manifest as [`serve`](../serve/README.md), so a stock `grapheme` binary needs no `--features ui` rebuild.

## Quickstart

Until a `desktop-v*` GitHub release exists, install from a packed archive or a checkout (see [Install](#install)). After that release is published:

```bash
# Direct archive for this machine, digest from the release SHA256SUMS
grapheme install https://github.com/EntasisLabs/grapheme-ui/releases/download/desktop-v<version>/grapheme-desktop-<version>-<target>.tar.gz --sha256 <hex>
grapheme desktop init my-app                      # or --template panel
grapheme desktop my-app --dev
```

`grapheme install desktop` is the intended named install, matching `grapheme install serve`. It needs a CLI change in [EntasisLabs/grapheme](https://github.com/EntasisLabs/grapheme) (list `desktop` next to `serve`, and pick the archive for this platform). `grapheme install github:EntasisLabs/grapheme-ui` currently installs the latest capability tarball on that repo, which is `serve`.

- `grapheme desktop [dir]` opens the window and blocks until it closes.
- `--dev` reloads the window when the file is saved. Store state is kept. A save that does not compile leaves the last good UI up with the error over it.
- `--check` compiles and mounts the app without a window. It works in CI and over SSH.
- `--main FILE` and `--glyph NAME` override the config below.

## Configuration

```toml
[capabilities.desktop]
allow = ["exec.native"]

[capabilities.desktop.config]
main = "app.gr"      # default
glyph = "HomeApp"    # needed only when the file has several UI glyphs
title = "My App"     # default: the glyph name
width = 720          # default: 1200
height = 480         # default: 820
```

An unknown key is an error.

## Architecture

- **`capability.json`**: declares the `grapheme desktop` command, the `grapheme-ui/v2` element catalog, templates, and `runtime.kind: "native"`.
- **`host/` (`bin/grapheme-desktop`)**: a small binary that reads the mount context and hands the program to `grapheme_ui::shell::Shell`.

`serve` is `hybrid`: a sandboxed Wasm worker plus sockets the CLI owns. The CLI has no window primitive to lend a Wasm worker, and a window needs the OS event loop and GPU, so `desktop` is a native binary instead. That has two consequences:

- **Trust.** `exec.native` runs the bundled binary with your user's permissions; `PolicyGuard` does not sandbox it. The `.gr` app is still contained: the shell gives it no host I/O and no network.
- **One archive per platform.** `serve` ships one bundle for every machine. `desktop` ships one per target.

The host carries its own Grapheme compiler, the version `grapheme-ui` depends on (0.15.0). Language features added in a later CLI are not available in desktop apps until `grapheme-ui` moves to that release.

## Install

Need [`grapheme` 0.14.0 or later](https://github.com/EntasisLabs/grapheme/releases) on `PATH`.

### From a packed archive (no Rust toolchain)

Build once on a machine of the same target, or download the archive for that target after `desktop-v*` is tagged:

```bash
./capabilities/desktop/build.sh --pack
SHA=$(awk '{print $1}' capabilities/desktop/dist/SHA256SUMS)
grapheme install capabilities/desktop/dist/grapheme-desktop-*.tar.gz --sha256 "$SHA"
```

Linux x86_64 archive name: `grapheme-desktop-<version>-x86_64-unknown-linux-gnu.tar.gz`. Other targets use the rustc host triple (`aarch64-unknown-linux-gnu`, `x86_64-apple-darwin`, `aarch64-apple-darwin`, `x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc`).

### From a checkout

On macOS, Linux or Windows (Git Bash), with Rust:

```bash
./capabilities/desktop/build.sh
grapheme install ./capabilities/desktop
```

On Linux the build needs `pkg-config libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libfontconfig1-dev libxcb1-dev libx11-dev`.

### Runtime libraries (Linux)

The prebuilt Linux binary dlopens the window backends. A typical desktop already has them. A minimal image needs:

- X11: `libxkbcommon-x11-0`, `libxcb1`, `libx11-6`
- Wayland: `libwayland-client0`
- plus a Vulkan or OpenGL driver

`--check` does not need a display or those window libraries.

### Release URL

Pick the archive for your target and pass its digest from `SHA256SUMS`:

```bash
grapheme install https://github.com/EntasisLabs/grapheme-ui/releases/download/desktop-v<version>/grapheme-desktop-<version>-<target>.tar.gz --sha256 <hex>
```

That URL 404s until someone tags `desktop-v<version>` and the release workflow attaches the archives. Do not use `grapheme install github:EntasisLabs/grapheme-ui` for desktop: with no tag it resolves to the latest release tarball, which is `serve`.

## Packaging and releases

```bash
./capabilities/desktop/build.sh --pack   # dist/grapheme-desktop-<version>-<target>.tar.gz + SHA256SUMS
```

`.github/workflows/release-desktop.yml` builds every target and attaches the archives to the GitHub release for a `desktop-v*` tag.
