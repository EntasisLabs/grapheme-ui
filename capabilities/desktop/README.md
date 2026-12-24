# `desktop` External Capability

`desktop` opens a Grapheme UI app in a native [`rndr`](https://github.com/EntasisLabs/rndr) window. It mounts into the `grapheme` CLI through the same `grapheme.capability/v1` manifest as [`serve`](../serve/README.md), so a stock `grapheme` binary needs no `--features ui` rebuild.

## Quickstart

```bash
./capabilities/desktop/build.sh && grapheme install ./capabilities/desktop
grapheme desktop init my-app                      # or --template panel
grapheme desktop my-app --dev
```

See [Install](#install) for prerequisites and prebuilt archives.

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

The host carries its own Grapheme compiler, the version `grapheme-ui` depends on (0.13.1 today). Language features added in a later CLI are not available in desktop apps until `grapheme-ui` moves to that release.

## Install

From a checkout, on macOS, Linux or Windows (Git Bash), with Rust:

```bash
./capabilities/desktop/build.sh
grapheme install ./capabilities/desktop
```

On Linux the build also needs `pkg-config libxkbcommon-dev libwayland-dev libfontconfig1-dev`.

From a release, pick the archive for your target and pass its digest from `SHA256SUMS`:

```bash
grapheme install https://github.com/EntasisLabs/grapheme-ui/releases/download/desktop-v<version>/grapheme-desktop-<version>-<target>.tar.gz --sha256 <hex>
```

`grapheme install desktop` and `grapheme install github:…@desktop-v…` do not work yet: the CLI does not list `desktop` as an official name and cannot choose an archive by platform.

## Packaging and releases

```bash
./capabilities/desktop/build.sh --pack   # dist/grapheme-desktop-<version>-<target>.tar.gz + SHA256SUMS
```

`.github/workflows/release-desktop.yml` builds every target and attaches the archives to the GitHub release for a `desktop-v*` tag.
