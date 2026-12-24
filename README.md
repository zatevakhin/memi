# memi

A local-first, global memory for AI agents. Agents decide what to keep and in which scope; memi
stores, indexes and retrieves. It is one binary with three faces:

- `memi serve`: the server. It is the only process that opens the SQLite store, and it owns all
  background work: embedding and the change feed. It listens on a private Unix socket and on one
  HTTP port (default `127.0.0.1:3040`): MCP at `/mcp`, the CLI API at `/api` and, if enabled, the
  web UI at `/`.
- `memi …`: the CLI. Each command is a short request to the server, so no command blocks on long work.
- MCP, on by default in the same server. It is reachable over a private `mcp.sock`
  (Streamable HTTP), through the `memi mcp` stdio bridge, or at `/mcp` on the HTTP port with an
  optional token.

Everything lives in one SQLite file: memory records with usage counters, an FTS5 keyword index,
sqlite-vec vectors, the embedding queue and the change feed. Recall ranks by relevance, importance,
pinning and activation, a decay model where memories that get used stay strong and unused ones fade.
Embeddings come from an external [OpenAI-compatible endpoint](docs/embeddings.md), local or remote.
memi itself runs no model.

## Install

On Linux or macOS, with Rust 1.89.0 or later and a C compiler:

```sh
cargo install memi --locked
```

The crate includes the web UI; Node.js is not needed. From a Git checkout, run `nix build`
and use `./result/bin/memi`, or run `nix profile add .`. You can also run
`cargo install --path . --locked` with the checkout's Rust toolchain and Node.js 24 with npm.

With Docker, `docker run -d -v memi-data:/data -p 127.0.0.1:3040:3040 ghcr.io/zatevakhin/memi:0.3` serves MCP and the CLI API on port 3040. The web UI is off by default and has no login. See [Docker](docs/deploy.md#docker) for tokens, embeddings and Compose.

## Server

Run `memi serve` in the foreground or use `memi server start` for a detached server. The CLI does not start one automatically unless you pass `--start-server`. For a managed service, see [Deployment](docs/deploy.md). For a read-only browser view of the store, see the [Web UI](docs/ui.md).

Keyword search works without an embedder. To enable semantic search, configure an OpenAI-compatible embedding endpoint (see `memi config init --help`). Your server owns the SQLite store; the CLI uses its private Unix socket by default. To use a server on another machine, pass `--url http://host:3040` (see [remote CLI access](docs/deploy.md#remote-cli-access)).

<!-- tested: quickstart -->
```sh
memi server start
memi server status
memi write --scope myapp --kind preference 'Prefer focused commits'
memi recall --scope myapp --mode keyword 'focused commits'
memi stats --scope myapp
memi server stop
```

## CLI

Use `memi <command> --help` for flags. Results are JSON on stdout; diagnostics go to stderr. Use `--pretty` for formatted JSON, `--text` for human-readable output where supported (one `id<TAB>scope<TAB>kind<TAB>summary` row per memory for `recall`, `query` and `similar`, full labelled records for `get`; see [MCP](docs/mcp.md#tool-results)), and `--deadline 10s` to bound a request. Scopes are caller-chosen strings; reads (`recall`, `context`, `similar`, `query`, `stats`) also accept patterns such as `--scope 'fleet:*'`, while writes take scopes literally. Seven commands do everyday work: `context`, `recall`, `get`, `write`, `query`, `catalog` and `history`. `write` creates, patches (`--id`) or replaces (`--supersede`) a memory; `query` retrieves an exact, paged set by filters, typed `--where` conditions or a named `--view`; `catalog` shows what is defined and active in a scope. Retention and curation live under `memi maintenance` (`maintenance forget` is reversible; `maintenance purge` permanently deletes forgotten records after explicit confirmation). The query model is in [Querying and views](docs/query.md).

Sync Markdown explicitly with `memi sources sync ./notes --source notes --scope myapp --dry-run`, then omit `--dry-run` to apply it. Use `memi sources list` to inspect managed sources. For backup and transfer, see the [JSONL format](docs/export-format.md). Entity types, relations, memory kinds and typed memories are defined by [packages](docs/packages.md), files in JSON, YAML or TOML (`memi catalog`, `memi package check|apply|bind|unbind`, `memi view save|remove`). To add structure to notes you already have, an external agent can follow the [formalization guide](docs/formalization.md); structure stays optional.

## MCP

Register `memi mcp` as a stdio command in your client:

```json
{"command":"memi","args":["mcp"]}
```

The bridge uses the running server's default agent profile. For administration, pass `--profile admin`. The server also listens on the private `mcp.sock`; `memi server status` reports its path. Over HTTP, use `http://127.0.0.1:3040/mcp`. See [MCP configuration](docs/mcp.md) and [deployment examples](docs/deploy.md).

## Web UI

The UI is off by default. Start it with `memi serve --ui` or `memi server start --ui`, then open the `ui.url` that `memi server status` reports (default `http://127.0.0.1:3040`). It has no login. It shows what changed since your last visit, what needs attention, what the store holds and how its types, entities and records are connected, searches and filters records and says why one ranks where it does, answers saved views, has a table for every type, maps records by what they say, shows what an agent would read for a task and lists every change as it happens. Ctrl+K finds anything from any page. All names come from the store and its packages. It is read-only and records no access or use. The crate ships the UI; a build from a Git checkout needs Node and npm unless `MEMI_UI_DIST` names a prebuilt UI directory. `--no-default-features` builds without the UI. Settings, network exposure, the pages and the development commands are in the [Web UI guide](docs/ui.md).

## Specification

The behaviour contracts for 12 capabilities are in [`openspec/specs/`](openspec/specs/):
`memory-server`, `memory-records`, `memory-retrieval`, `embedding-pipeline`, `memory-retention`,
`memory-sync`, `memory-events`, `memory-cli`, `memory-mcp`, `memory-ui`, `memory-vocabularies`,
`memory-graph`. To check them:
`openspec validate --specs --strict`.

The proposal that introduced them is archived in
[`openspec/changes/archive/2026-12-05-add-memi-memory-server/`](openspec/changes/archive/2026-12-05-add-memi-memory-server/):

| File | Contents |
|---|---|
| [`proposal.md`](openspec/changes/archive/2026-12-05-add-memi-memory-server/proposal.md) | Why, what changes, non-goals, capabilities, impact |
| [`design.md`](openspec/changes/archive/2026-12-05-add-memi-memory-server/design.md) | Process model; endpoints; control protocol; lifecycle and logging; what is taken from the upstream knowledge layer; storage and vector extension choice; schema; retrieval, usage and decay; embedding; bulk operations; CLI and MCP; deployment; testing; milestones; risks; follow-ups |
| [`tasks.md`](openspec/changes/archive/2026-12-05-add-memi-memory-server/tasks.md) | Implementation plan in four milestones; each spec scenario maps to exactly one named test |

Later changes, also archived:

- [`2026-12-06-add-memi-ui/`](openspec/changes/archive/2026-12-06-add-memi-ui/): the read-only
  web UI (`memory-ui`) and its listener in the server.
- [`2026-12-06-update-scope-queries-and-output/`](openspec/changes/archive/2026-12-06-update-scope-queries-and-output/):
  scope patterns in reads, forgotten memories out of counts, and full text output.
- [`2026-12-06-add-memi-graph-view/`](openspec/changes/archive/2026-12-06-add-memi-graph-view/):
  the Graph view of a memory's links in the web UI, and fixed kind colours in the Map.
- [`2026-12-07-add-memi-vocabularies/`](openspec/changes/archive/2026-12-07-add-memi-vocabularies/):
  vocabularies (`memory-vocabularies`), entities and typed relations (`memory-graph`), schema 2
  and export format 2.
- [`2026-12-07-add-memi-map-labels/`](openspec/changes/archive/2026-12-07-add-memi-map-labels/):
  keyword cluster labels on the Map by zoom level, with a Labels switch (`memory-ui`).

## Lineage

- **An upstream agent runtime's knowledge tools** (`knowledge_*`): the starting point for the record
  model, consolidation, multilingual keyword processing and Markdown source reconciliation. memi has
  its own tools and formats and is not tied to that runtime. Copied files name their origin in a
  header.
- **An agent client CLI:** the CLI output contract: JSON results, exit codes 0 to 4, recovery data,
  bounded waits.
- **An MCP server:** the optional bearer token for MCP over HTTP.

## License

MIT. The `LICENSE` file is added with the scaffold (task 1.1).
