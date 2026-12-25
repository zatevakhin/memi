# Development

This page is for work on memi itself.

```sh
nix develop
cargo build
cargo test --features test-hooks
```

The Nix shell has what these commands need. It has no Chromium, no Playwright modules (`npm --prefix web/ui ci` installs them) and no [OpenSpec](https://github.com/Fission-AI/OpenSpec). Without Nix you need Rust 1.89.0 or later, a C compiler, and Node.js 24 with npm for the web UI. The rules for changes and the checks before a hand-off are in [`AGENTS.md`](../AGENTS.md).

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

It needs Chromium and the modules of `web/ui`, as for the Playwright tests, and an embedding service in the [`MEMI_EMBEDDING_*` variables](reference/settings.md#embeddings). Names after the command, such as `home search`, take only those. Look at every picture before you commit it, and keep each below 300 KB.

## Specifications

What memi must do is written in [`openspec/specs`](../openspec/specs/), one folder for each part. Proposals and designs of finished changes are in [`openspec/changes/archive`](../openspec/changes/archive/).

```sh
openspec validate --specs --strict
```

## Documentation

[`tests/docs.rs`](../tests/docs.rs) runs the quick start of the README, most commands of the guides, the ready-made packages and a few examples of the reference, and checks that links between files lead somewhere. It does not open web addresses or start real agents. If you change an example, run `cargo test --features test-hooks --test docs`.

## Package

```sh
scripts/package-crate.sh
```

This builds the UI and the crate from the current commit, lets Cargo check it and prints the path of the `.crate` file. It needs a clean checkout, Node.js 24, npm, Git and jq. It publishes nothing.

## Origin

memi began with the knowledge tools of an agent runtime: its record model, consolidation, keyword search in many languages and Markdown sync come from there. Copied files name their origin at the top. The output of the command line and the optional MCP token follow other agent tools.

## Compare two builds

This shows whether a change made search better or worse.

1. **Prepare.** Make a private `MEMI_HOME` outside the repository, without other `MEMI_*` variables or real services. Fill it once with a small invented sample: facts, pins or words that compete, and a superseded fact with its replacement. Keep the IDs and use the same store for both builds. Stop the first server before you start the second, and use each build's own binary for server and commands.
2. **Write down what you expect** before you search: the right and the wrong IDs for each question, also outdated ones. Include a question without an answer, a task that needs two scopes, and one where the budget is too small. Keep scopes, weights, mode, limits and budget the same. Use a test clock, or run both close together, so that decay and expiry do not differ.
3. **Ask, without recording use.** For example with a Postgres fact about staging in `demo`, a deployment rule in `shared` and an empty `global`:

```sh
memi --no-touch recall --mode keyword --limit 3 'Which Postgres version runs on staging?'
memi --no-touch recall --scope demo --scope shared --mode keyword --limit 3 'Which Postgres version runs on staging?'
memi --no-touch recall --scope demo --scope shared --limit 3 'favourite pizza topping'
memi --no-touch context --scope demo --scope shared --query 'staging' --budget 160
```

4. **Repeat with embeddings** if you test search by meaning: the same model and dimensions, all records embedded. Without a service, compare keyword runs apart from degraded hybrid runs.
5. **Read the results with care.** Look at `degraded`, errors and `searched_scopes` before you call an empty result a miss. Keep timeouts, missing signals and cut briefings apart from bad ranking. `--explain` shows where a score comes from. Read `text` and `items` together to see which lines fit. A question without an answer is not answered because some record came first.

Write one row per case and build, with the IDs in their order, and `n/a` for what does not apply. Keep the report and the sample outside the repository.

```text
Build / evaluation time:
Store schema / fixture / allowed scopes / default:
Weights / model and embedded coverage / mode / limit / context budget:
Case | expected IDs | forbidden IDs | first hit | top three | stale hits | no-answer outcome | briefing IDs / expected coverage | truncated / used_chars | degraded reason / error
Regressions and explanations:
```
