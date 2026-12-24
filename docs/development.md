# Development

This page is for work on memi itself.

```sh
nix develop
cargo build
cargo test --features test-hooks
```

The Nix shell has everything. Without Nix you need Rust 1.89.0 or later, a C compiler, and Node.js 24 with npm for the web UI. The rules for changes and the checks before a hand-off are in [`AGENTS.md`](../AGENTS.md).

## Install from a checkout

| Command | Result |
| --- | --- |
| `cargo install --path . --locked` | memi in Cargo's folder |
| `nix build` | `./result/bin/memi` |
| `nix profile add .` | memi in your Nix profile |

## How the UI gets into the binary

A default build contains the UI, so nothing else is needed at run time. The crate on crates.io brings the finished UI and needs no Node.js.

In a checkout, `cargo build` builds the UI from `web/ui`:

- It runs `npm ci` when `node_modules` is missing or `package-lock.json` changed, then `npm run build`. It sees changes in `web/ui/src` and `web/ui/static`, and never takes an old `web/ui/dist`.
- `MEMI_UI_DIST` names a folder with a finished UI (with an `index.html`) to use instead. The Nix and Docker builds do this.
- `cargo build --no-default-features` leaves the UI out and needs no Node.js. The `--ui` options still exist, but turning the UI on then fails with `invalid_config`.

Files that get smaller are stored with gzip and sent that way to browsers that accept it; others get them unpacked. With the `ETag`, a browser asks whether its copy is still good, and gets a 304 if so. The licences of the libraries in the UI are at `/assets/licenses.md`.

## Work on the UI

The UI is a static SvelteKit app with Bits UI. The development server shows the store of a running memi and reloads what you edit:

```sh
npm --prefix web/ui ci
MEMI_UI_SERVER=http://127.0.0.1:3040 npm --prefix web/ui run dev
```

It prints its address. `-- --host 0.0.0.0` at the end makes it reachable from other machines. It has no login either.

| Command | Does |
| --- | --- |
| `npm --prefix web/ui run check` | Checks the types |
| `npm --prefix web/ui run test` | Runs the unit tests (vitest) |
| `npm --prefix web/ui run test:e2e` | Runs Playwright in Chromium: `chromium` on `PATH`, or `MEMI_UI_CHROMIUM` |

Each Playwright test has its own server with a temporary home, a fake embedding service and a free port. It never touches yours. The builds for it are in `target/e2e`. CI does not run Playwright.

## Demo data and pictures

[`docs/demo`](demo/) holds an invented store: `memories.jsonl` for `memi import`, and two more days as commands in `changes.txt`. Its packages and bindings are those of [`docs/packages/demo.txt`](packages/demo.txt), and a test compares them. The pictures in the documentation show it. This takes them again:

```sh
nix develop -c node scripts/pictures.mjs
```

It needs an embedding service in the [`MEMI_EMBEDDING_*` variables](reference/settings.md#embeddings). Names after the command, such as `home search`, take only those. Look at every picture before you commit it, and keep each below 300 KB.

## Specifications

What memi must do is written in [`openspec/specs`](../openspec/specs/), one folder for each part. Proposals and designs of finished changes are in [`openspec/changes/archive`](../openspec/changes/archive/).

```sh
openspec validate --specs --strict
```

## Documentation

[`tests/docs.rs`](../tests/docs.rs) runs the examples of the README, the guides and the reference, and checks all links. If you change an example, run `cargo test --features test-hooks --test docs`.

## Package

```sh
scripts/package-crate.sh
```

This builds the UI and the crate from the current commit, lets Cargo check it and prints the path of the `.crate` file. It needs a clean checkout, Node.js 24, npm, Git and jq. It publishes nothing.

## Origin

memi began with the knowledge tools of an agent runtime: its record model, consolidation, keyword search in many languages and Markdown sync come from there. Copied files name their origin at the top. The output of the command line and the optional MCP token follow other agent tools.
