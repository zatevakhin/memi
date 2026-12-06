# Proposal: add a read-only web UI to memi

## Why

`memi` exposes the store through the CLI and MCP. Inspecting one memory is easy; seeing what is in
several scopes, why a recall ranked as it did, or how the embedding queue is doing takes several
commands. Give the store owner a browser view of the same data. Looking at a memory or trying a
query must not make it appear used or change the next recall's usage-based ranking.

## What Changes

- **Embedded listener.** `memi serve --ui`, `memi server start --ui`, or `[server] ui = true` enables
  a separate HTTP listener in the server process, on loopback by default. Host and port follow the
  MCP TCP setting conventions, and `memi server restart` keeps the effective UI options.
  `memi server status` reports the UI state and URL, and `memi config show` the UI settings. The
  `ui` Cargo feature is on by default; a build without default features needs neither Node nor UI
  assets.
- **Read-only browser API.** The server calls selected catalog reads in-process with usage tracking
  disabled, and serves the map projection from a route of its own. `get` gains an advertised
  `no_touch` on MCP (`_meta.no_touch` and `memi get --no-touch` already exist). `list` gains a
  literal text predicate so the Memories text filter applies before paging. Stream the existing
  change feed as server-sent events.
- **Views.** Overview shows counts, embedding and server status; Memories is a filterable, sorted,
  cursor-paged table with a detail panel. Recall is a playground with the actual `explain` breakdown
  and degraded signals. Activity is a minimal live log of the change feed: the latest 200 received
  events, with links to memories. It is not a server log viewer.
- **Map.** Plot one point per memory with usable embeddings. The server aggregates chunk vectors
  and returns a PCA projection; the browser can show PCA or run UMAP on its components. Use
  a flat Canvas 2D scatter of our own (UMAP from Embedding Atlas's WASM); colour by scope, kind or state, click to inspect a
  memory, and overlay the latest playground results and, in PCA mode, the query point when available.
- **Flat theme.** Use square, dense tables and plain CSS tokens. Follow the system colour scheme by
  default; persist Auto/Light/Dark and apply it before the first paint, including the Map's theme.

## Rework after first use

Using the UI on a real store (about 20 scopes, growing) showed that every page lists every scope,
Overview is mostly zeros, the Map forgets its settings and repeats colours after eight groups, the
detail panel buries the important fields, and the Recall form pushes results below the fold. The
rework amends this change (design D4 and D6, tasks U5 to U8):

- **Scope picker.** One shared control with search, grouping by prefix (`fleet:`, `project:`),
  live counts, and empty or forgotten-only scopes collapsed. Selecting a group sends the pattern
  `<prefix>:*`; selecting everything sends `*`.
- **Overview at a glance.** A totals line, a "Needs attention" block (unconsolidated,
  memories with near-duplicates, failed embeddings), live counts per scope group, and the newest memories.
  Server and embedding details move to a secondary block.
- **Map.** Projection and colour-by persist in `localStorage` like the theme. At most eight
  colours (beyond eight groups, seven plus a grey "Other"), a "Scope group" grouping, a legend
  that never hides groups, and a canvas that fills the view and fits the bulk of the points, with
  one "Fit all" toggle.
- **One detail view.** Scope, kind, state, importance and summary first; readable text; source and
  metadata as-is; navigable lineage (`supersedes`, `derived_from`, and custom relations such as
  `split_from` by name) and near-duplicates; history, usage and embedding collapsed. It is a side
  column at 1200 px and wider and an overlay drawer below, always in view.
- **Recall form.** Query, scopes, mode and Run on one row; the other filters and the limit in a
  collapsed "Filters" section that names the active ones.
- **Style.** The same flat tokens with clearer hierarchy: fewer boxes, muted zeros, clamped
  summaries, one section-label level.

Scope patterns and the hiding of forgotten-only scopes come from the change
`update-scope-queries-and-output` (parts A and B), which lands first; the picker, Overview and
Memories groups depend on it. No new server operation, route or setting is added.

## Non-goals

- Any store or server write from the UI; auth, tokens, Origin/Host checks, or an extra access layer.
- A TUI, `memi top`, or streaming server logs.
- The full Embedding Atlas app, Mosaic or DuckDB; a chart library (use plain SVG for small charts).
- Mobile layouts or i18n.
- Other graphs or heatmaps: a neighbourhood graph from `similar`, a similarity heatmap, and
  activation timelines are follow-ups. memi stores usage counters and last timestamps, not per-use
  history.

## Capabilities

### New Capabilities

- `memory-ui`: read-only HTTP API, change-feed stream, browser shell and theme, Overview, Memories,
  Recall playground, Activity, and embedding Map.

### Modified Capabilities

- `memory-server`: UI listener options, lifecycle, readiness, feature availability and live status.
- `memory-cli`: UI settings in `memi config show`.
- `memory-records`: a no-touch `get` advertised on MCP, and text filtering in `list`.

## Impact

- **CLI and configuration:** `memi serve` and `memi server start`/`restart` gain `--ui`, `--ui-host`
  and `--ui-port`; `MEMI_UI_HOST` and `MEMI_UI_PORT`; `[server] ui`, `ui_host` and `ui_port`.
  `memi server status` and `memi config show` include UI reporting. `memi list --text-contains`
  adds a shared read argument; `memi get --no-touch` is unchanged.
- **Control protocol and MCP:** `list` gains the optional `text_contains` field
  (`memory_list.text_contains`), and `memory_get` advertises `no_touch`. No new protocol method,
  MCP tool, resource, transport or auth change. The map projection is a UI route, not a catalog
  operation, so CLI/MCP parity is unchanged.
- **Browser HTTP:** the UI listener serves the HTML and assets, same-origin JSON reads, and SSE
  backed by `events.follow`. No remote assets, browser calls to the embedding endpoint, or browser
  database. The theme choice and the Map's projection and colour-by are stored in browser
  `localStorage`.
- **Build environment:** `MEMI_UI_DIST` (build time) names a prebuilt UI directory to embed instead
  of building `web/ui` with npm. Compressible assets are embedded gzip-compressed.
- **Existing interfaces reused:** the same SQLite/FTS5/sqlite-vec store and scope policy, and the
  configured OpenAI-compatible `POST <base>/embeddings` for semantic recall/query projection. No
  foreign database or new endpoint contract.
- **Dependencies and build:** `rust-embed` with `axum`; React 19, Vite, TypeScript, vitest, plain CSS,
  sparse `lucide-react`, and MIT `embedding-atlas` (standalone React view and WASM UMAP). Cargo or
  Nix packages the assets into the same binary. A Node setup step supports the default build in CI;
  Playwright/Chromium is for local and review verification only.
