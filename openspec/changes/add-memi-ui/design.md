# Design: read-only memi web UI

## Context

The existing server owns the store, queue, scope policy and change feed. The CLI uses the private
Unix control socket; MCP has its own transports. See [proposal.md](proposal.md) for the motivation.
Build on the operation catalog in archived design D6, usage and retrieval in D9, MCP TCP in D13,
and the feed in D14 (`openspec/changes/archive/2026-12-05-add-memi-memory-server/design.md`). The UI
consumes memi's existing operations and adds no new data path.

## Goals / Non-Goals

- Use the existing server as the only data owner. Read the store without changing usage or recall
  appearances. Do not fork ranking, introduce a browser-side store, or proxy through another process.
- Build the specified views and embed assets in the binary. Ship no separate frontend service,
  mutations, server logs, auth layer or settings screen. See the proposal's full Non-goals list.

## D1. Listener, lifecycle and assets

- Use a separate axum router and TCP listener in `memi serve`; `/` is the app, and static paths serve
  its bundled assets. Do not mount on the control socket or on any MCP transport. `--ui` or
  `[server] ui = true` enables it independently of MCP. Mirror the MCP TCP naming and precedence
  (`--ui-host`, `--ui-port`; `MEMI_UI_HOST`, `MEMI_UI_PORT`; `[server] ui_host`, `ui_port`). Defaults
  are numeric loopback `127.0.0.1` and port `3041`, distinct from the documented MCP example `3040`.
  Port `0` is for ephemeral binding. No auth, token, or Origin/Host check is added.
- Bind before reporting readiness, use the actual bound port in the URL (bracket IPv6 as needed),
  and fail startup with `invalid_config` if bind fails, as the MCP TCP listener does. A wildcard
  host is a listen address, not a browsing address; document using an address that reaches the
  host. Normal shutdown closes the listener and follows the existing shutdown path for open streams. Reuse the `server restart` option carry-forward,
  keeping the requested port (`0` stays `0`), not the last allocated port. `memi server status`
  reports `ui.enabled` and `ui.url`; the server section of `memi config show` shows `ui`, `ui_host`
  and `ui_port` with their sources, like the MCP settings, including a requested port `0`.
- The default-on Cargo feature `ui` gates the API, listener, assets and frontend build step. Keep
  parsing the flags/config without the feature, so enablement fails clearly with `invalid_config`
  before readiness rather than producing an unknown flag or silently disabling the UI.
- Embed the assets with `rust-embed` (with `axum`, and embedded assets in debug builds as well)
  from `$OUT_DIR/memi-ui`, named to the compiler by `MEMI_UI_EMBED_DIR`. There is no disk
  override, management route, compatibility variable or WebSocket, and no asset-directory setting
  at run time.
- `build.rs` (feature `ui` only, logic in `build_support/ui.rs`) stages the UI in
  `$OUT_DIR/.memi-ui-staging`, then renames it to `$OUT_DIR/memi-ui`; the staging directory is
  removed on error. If `MEMI_UI_DIST` is set and non-empty, that prebuilt directory is staged
  (it must contain `index.html`) and no npm runs. Otherwise `npm ci` runs only when
  `web/ui/node_modules` is missing or `package-lock.json` differs from the copy recorded by the last
  `npm ci`, then `npm run build -- --outDir <staging> --emptyOutDir`, under an exclusive lock on
  `web/ui/.build.lock` so concurrent builds in other target directories do not run npm together.
  `rerun-if-changed` covers the UI inputs (`src`, `index.html`, `index.css`, the package files,
  Vite and TypeScript configuration, `public`), never `node_modules`, `dist`, `e2e` or
  `artifacts`, so editing `web/ui/src` is picked up by `cargo build`. A missing npm fails with a
  message suggesting Node, `MEMI_UI_DIST` or `--no-default-features`.
- Compressible assets (`js mjs css html json svg map txt wasm`, 1 KiB or more) are gzipped with
  `flate2` at best compression and mtime 0, and stored as `<name>.gz` when smaller. The asset
  handler looks up `<path>.gz` first. It sends the stored bytes with `Content-Encoding: gzip` when
  `Accept-Encoding` allows gzip (an explicit `gzip`/`x-gzip` entry decides, else `*`; `q=0`
  refuses), otherwise the decompressed bytes. Gzipped assets carry `Vary: accept-encoding`.
  `Content-Type` comes from the requested path; `ETag` from rust-embed's SHA-256 (the decompressed
  variant has a distinct tag); `Cache-Control: no-cache`; a matching `If-None-Match` gets 304.
- Commit `web/ui/package-lock.json`; ignore `web/ui/dist/` and the lock file. In Nix,
  `buildNpmPackage` with `npmDepsHash` builds the frontend and the Rust derivation sets
  `MEMI_UI_DIST` to its `dist` directory, so Cargo does not fetch npm dependencies there. Install
  Node with `setup-node` in CI for the default build; keep the existing fmt, Clippy and Rust tests
  only.

## D2. Same-origin reads and catalog parity

```mermaid
flowchart LR
    Browser -->|assets, JSON reads, SSE| Router[UI HTTP listener]
    CLI -->|Unix JSON-RPC| Catalog[Server operations]
    MCP --> Catalog
    Router -->|explicit allowlist, no touch| Catalog
    Router -->|map: current vectors| Store[(Existing SQLite store)]
    Router -->|map: optional query embedding| Endpoint[Configured embedding endpoint]
    Catalog --> Store
    Catalog -->|query embedding when needed| Endpoint
    Router -->|PCA components| Browser
```

- Use `POST /api/<operation>` with the catalog's JSON params and result, and stable operation
  errors as `{"error":{"code":...,"message":...,"retryable":...}}` (plus existing details where
  available). POST carries the same query structures as other clients; it does not imply a write.
  Unknown/unlisted operations are 404; malformed params are 400, denied reads 403, missing records
  404, and unavailable services 503. Keep the existing ordinary request deadline and cancellation
  behavior; do not make a generic control-protocol or MCP gateway. `server.status` uses the existing
  lifecycle read, not the general lifecycle dispatcher.
- The allowlist is fixed to the operations in the UI spec. Do not derive it from `readOnlyHint`:
  `used` is annotated read-only but changes usage. Force a no-touch context for every HTTP read
  and `explain: true` for recall after parsing; the body cannot opt out or supply arbitrary protocol
  metadata. Use the existing server scope policy (no new profiles). Apply it before point fitting,
  and on links, stats, detail and events through the existing read paths.
- `get` already checks `RequestContext.meta.no_touch` in `src/ops.rs:201` and `src/ops/read.rs:145-185`;
  `memi get --no-touch <id>` uses the global CLI flag (`src/cli.rs:59-60`). Keep Unix `_meta.no_touch`
  and make `memory_get` advertise optional `no_touch`, using the MCP dispatcher that already lifts
  it into the request context (`src/mcp.rs:804-808`). Default CLI/MCP calls and resource reads keep
  their existing access recording. Ordinary read-only mode is not the same as no-touch.
- The existing `list` already supports the near-duplicate predicate and time-based staleness
  (`src/ops/read.rs:283-307,364-418`). Add just `text_contains`, a literal substring over summary or
  text (ASCII case-insensitive; non-ASCII matched literally), evaluated with other predicates before
  sorting and cursor paging. Map it to `memi list --text-contains` and `memory_list.text_contains`.
- `stats` is used as it is (`src/ops.rs:62-73`); it gains no field.
- The map projection is not a catalog operation. `POST /api/map` is a route of the UI listener,
  as `server.status` is a lifecycle method outside the catalog, so D6's catalog, its CLI-only list
  and the CLI/Unix/MCP parity tests stay unchanged. Embedding vectors never travel through `get`
  or another shared operation.

## D3. Activity uses the existing change feed

`GET /api/events` adapts `events.follow`, not stderr, `server.log` or journald. Keep the same scope
policy, ordering and content-free event payload (`memory-events`; `src/ops/feed.rs:211-322`). A
connection without `Last-Event-ID` starts at the feed head at connection time; no historical
backfill or new feed storage. Send a `ready` control frame whose SSE ID is the resolved start
cursor, so a reconnect before the first event resumes from there, then default message frames with
each existing event as JSON and its sequence as `id`. Close the follow on disconnect. An expired
cursor produces a `feed-error` control frame carrying the existing error and `oldest_seq`, then the
stream ends; `done` carries the existing follow reason, including `server_stopping`. Control frames
are never Activity rows.

Activity is a minimal live log. The browser relies on EventSource's reconnect with
`Last-Event-ID`, keeps the latest 200 events in arrival order, deduped by sequence on reconnect,
and renders them newest first. After a `feed-error` it shows a plain-text gap and opens a new
stream at the head. Show `Connecting`, `Live` or a disconnected/error state; close the stream when
leaving Activity. Display time, kind, scope and affected memory IDs as links; non-memory
identifiers are not links. A purged or unavailable target uses the ordinary detail error state. No
detail fetch for each event, and no filters or pause.

## D4. Frontend and view data

Use React 19, Vite, TypeScript and vitest, with plain CSS custom properties and no rounded
radii, shadows or gradients. Use `lucide-react` sparingly. No Tailwind, UI kit, CDN or chart library.
Each view loads when opened; no background polling is needed. Navigation and detail links share one
read-only shell and one memory-detail component. Ship only navigation for implemented views.

| View | Catalog data and rendering |
|---|---|
| Overview | `stats`, `embeddings.status` and `server.status`. Tables for totals and per-scope counts by state and kind, unconsolidated, insights, pinned and never used. Use actual coverage, queue, circuit/endpoint health, last error, worker state, re-embedding flag and counts, and server/MCP status; with re-embedding in progress show embedded, pending and failed with the counts, not a fabricated job percentage or ETA. |
| Memories | `scopes` populates scope selection. Use `list` for the selected scope (initially the server default), with kind, state, pinned, stale duration, has-near-duplicates and text. Use server order and cursor; changing a predicate or order resets the cursor. |
| Detail | `get` and `history` by public ID; request `include_forgotten` when following a forgotten record or an arbitrary ID. Show text, metadata, saved versions, incoming/outgoing links and lineage by walking IDs through this panel, usage counts and timestamps, embedding state/chunk count/truncation, and managed source. Show absent values as such. |
| Recall | `recall` with the selected query, mode, scopes, filters and limit. Use catalog defaults and expose its kind, topic, entity, created-time, pinned, minimum importance, included states and insight filters. Display server ranks and contributions from `explain` without recomputing them. Distinguish an absent rank from a zero contribution and expose degradation/error reasons. Retain only the latest submitted result set and its query in app memory for Map; clear stale results on a new submission. |
| Activity | SSE as in D3. |
| Map | `POST /api/map` as in D5; use the same detail panel, not a parallel detail model. No scope selector: the projection covers every allowed scope, and scope is a colour grouping with per-scope counts. |

## D5. Map data and rendering

- **Population.** Read current-generation chunk vectors in stable public-ID and chunk order, in
  one consistent store snapshot. Include one point for each allowed memory with a usable vector
  (regardless of state); omit pending/disabled/failed records without a usable vector. Average its
  valid chunk vectors with equal weights, then L2-normalize the mean; a zero/nonfinite mean is
  unusable. Fit centered, unwhitened PCA in the server on each map request; no cache, store
  migration, cap, timer or new server worker. Keep CPU work off the async listener and out of the
  store writer. Use a deterministic fit (stable order and axis sign/tie handling, no unseeded
  randomness). Never fit on or expose disallowed data.
- **Encoding.** The private JSON response carries `rows` in public-ID order (`id`, `scope`, `kind`,
  `state`, `summary` only; use the record summary shortened to the existing 200-character summary
  convention), `component_dim`, `xy_f32le` (two values per row), `components_f32le` (leading PCA
  coordinates per row up to 32), optional `query_xy_f32le`, and optional `query_unavailable` reason.
  Matrices are standard base64 of row-major little-endian Float32, with no headers; `rows.length`
  supplies the row count. The first two component scores are the XY axes, zero-padded if needed.
  An empty set has empty matrices and no basis; a single point is at the origin. Rank-deficient
  input has zeros for absent components; do not send NaN or infinity. No raw vectors, basis, full
  texts or usage data are sent in the payload.
- **Query.** In PCA mode, if the latest successful playground submission used semantic or hybrid
  mode and has a nonblank query, pass its text as the optional `query` on `POST /api/map`. Use the
  existing query embedding template/cache and semantic time budget, then center and multiply the
  normalized query vector by the same basis as the returned memory rows. Do not re-rank, record
  usage, or delay keyword-only recall. The map can still show its rows when the endpoint fails or
  no compatible vector is available; show why the marker is absent. Use the rows and query
  projection from one response together. Do not ask for a query projection when showing UMAP.
- **Browser.** Use the MIT [Embedding Atlas](https://github.com/apple/embedding-atlas) package's
  `EmbeddingView` from `embedding-atlas/react` and its WASM `createUMAP`. The standalone view takes
  x/y `Float32Array`s and per-point `Uint8Array` categories and does not need Mosaic or DuckDB.
  Use category colours and a labelled legend for scope, kind and state; group colours can repeat
  when the renderer's category space is exhausted, without omitting records. Resolve clicks with
  `querySelection` to a row (its ID as the point's `identifier`) and open its detail from
  `onSelection`; use a plain summary tooltip, and extra `points` layers for matching playground IDs
  and the PCA query marker. Optional Atlas features (lasso, range selection, cluster label callbacks)
  are not part of this UI. Do not mount the full `EmbeddingAtlas` app or add a charting stack.
- **Browser requirement.** Embedding Atlas 0.27 renders only with WebGPU and needs the
  `shader-f16` feature; it has no WebGL fallback, and memi adds none. On Linux Chromium this
  currently means launching with `--enable-unsafe-webgpu --enable-features=Vulkan` plus either
  `--use-webgpu-power-preference=force-low-power` (to pick an integrated GPU that exposes
  `shader-f16`) or `--enable-dawn-features=vulkan_enable_f16_on_nvidia` (NVIDIA). Without it the
  Map shows a plain "renderer unavailable" message naming what is missing and pointing to
  `docs/ui.md`; the other views are unaffected. `docs/ui.md` documents the requirement and flags.
- **UMAP.** PCA is immediately available. In UMAP mode run `createUMAP(count, component_dim, 2,
  data, { metric: "euclidean", initializeMethod: "pca", ... })` on the component matrix in the
  browser: Euclidean distance between unwhitened scores approximates the cosine geometry of the
  normalized vectors, which cosine on centered scores would not. Advance with `step` so the shell
  stays responsive. Reuse the completed UMAP positions for the same loaded matrix; stop work when
  the view/matrix is abandoned. For insufficient or degenerate data show that UMAP is unavailable
  and keep PCA usable. UMAP has no out-of-sample transform: no query
  point, nearest-point stand-in or reclustering just to display a query. On renderer failure say so
  rather than silently switching views.

## D6. UI contract (review gate)

Use flat surfaces, a warm paper/near-black palette, status accents, compact rows and thin meters.
No mobile sizing, login screen, badges, inset shadows or spinning icon.

| CSS token | Light | Dark | Use |
|---|---|---|---|
| `--background` | `#f3f1e9` | `#161614` | Page and map surround |
| `--surface` | `#fbfaf5` | `#1f1e1b` | Tables, controls and detail |
| `--text` | `#222222` | `#e8e6dc` | Primary text |
| `--muted` | `#605d52` | `#aca89c` | Secondary labels |
| `--border` | `#868174` | `#797568` | 1px rules and controls |
| `--accent` | `#24597a` | `#83bbdc` | Links, selection and focus |
| `--ok` | `#38634b` | `#83c8a0` | Healthy/current |
| `--warn` | `#805400` | `#e2af59` | Pending/degraded |
| `--bad` | `#9c3229` | `#f08578` | Failed/unavailable |

- **Type:** `system-ui, sans-serif`, 14px/20px body; 12px/16px uppercase section labels at
  `0.06em` letter spacing; 16px/22px headings inside a view, 20px/26px for the view title.
  `ui-monospace, monospace` for values, IDs, timestamps and scores (tabular numbers).
- **Spacing:** 4/8/12/16/24px steps. Use 16px page gutters, 8px control gaps, 4px vertical and
  8px horizontal cell padding, 28px minimum row height. Desktop-first, 1024px minimum app width;
  at 1024px the tabs, controls and detail remain usable, with local table overflow if needed.
- **Components:** zero corner radius; 1px solid borders; 3px left status stripe where state is
  shown, paired with plain text (never colour alone). Use tables or definition rows, not card
  grids. Thin 4px meters and plain SVG for any small chart. Use a single shell accent; status
  colours and Map category colours carry data, not decoration. Stroke icons at 16px only when
  they aid recognition, with a text label or accessible name. Visible 2px focus ring with 2px
  offset; keyboard access to navigation, forms, links and detail. Meet WCAG AA in both themes
  (at least 4.5:1 for normal text and 3:1 for necessary control and focus indicators).
- **States:** render plain text for loading, empty and error states (e.g. `Loading memories`,
  `No matching memories`, `Could not load memories`). Render actual or empty data, no sample rows.
- **Theme:** the document resolves Auto/Light/Dark before styles/app paint via a small synchronous
  head script and a CSS media-query fallback. Store only this choice in `localStorage`; missing or
  invalid choice is Auto. Set the root theme and `color-scheme` together. In Auto listen for system
  scheme changes, otherwise ignore them. Use the same resolved value for Atlas `config.colorScheme`
  and its `theme` colours, including labels and tooltip contrast; do not let the map pick a theme
  independently.

**Reject on sight:** gradients; drop shadows; glass or blur; rounded card grids; pill/badge overuse;
emoji; decorative icons; hero/welcome banners; marketing or chatty copy (`Welcome!`, `Unlock...`);
exclamation marks in UI copy; shimmer skeletons; decorative or looping animation; default
indigo/purple/violet palettes; placeholder lorem text; fake data; unused UI; settings for things
that do not exist.

**Review:** every UI task's Verify includes Playwright Chromium screenshots of each affected view
in both resolved themes at widths 1440 and 1024 (four captures per view), in gitignored
`web/ui/artifacts/`. Include the detail panel and both map projections where relevant. Reviewers
check the captures against this contract and reject any anti-pattern before the task is ticked.
Use screenshots plus interaction/contrast assertions, not a pixel-golden replacement for review.

## D7. Testing and milestones

- Extend `tests/support/server.rs` (`TestServer`) and `tests/support/fake_embedder.rs` for ephemeral
  UI listeners and deterministic fixtures. Rust integration tests exercise real TCP requests,
  flags/config/reporting, lifecycle, mutation refusal, no-touch even after usage flush, SSE, and
  projection math, encoding and current-generation selection with known vectors.
- Use vitest for frontend logic, and local/review Playwright in Chromium for UI integration and
  screenshots. A test-only Rust fixture using `TestServer` and the fake embedder supplies the
  actual UI URL and deterministic seed data to Playwright and owns child teardown. Use a temporary
  `MEMI_HOME`, fake endpoint, isolated browser context and ephemeral port per test. No test touches
  a real home, server, socket, or live embedding endpoint. Exercise real Atlas and WASM in
  Chromium for Map; stubs are only for targeted failure cases. Keep Playwright out of CI.
- Review U1 (listener/API/build), U2 (shell/theme/Overview/Memories), U3 (Recall/Activity) and
  U4 (Map) in order; each is usable without the next. Docs follow those reviews with verified
  examples. Do not ship throwaway views for milestones; U1 can use a minimal page for asset tests.

## Risks / Trade-offs

- **A configured non-loopback bind exposes reads to the network.** Document that fact and keep
  loopback as the default. Do not add tokens, Origin/Host checks or access layers.
- **PCA on a large set costs CPU and memory.** Fit only when the Map asks, off the async listener,
  and transmit compact coordinates instead of whole embeddings. No silent sampling or point cap.
- **UMAP can be slow or WebGPU unavailable.** Show progress as plain loading text and allow the
  user to switch back to PCA if UMAP fails; report unsupported rendering instead of fake data.

## Migration Plan

No schema or store migration. Upgrade the binary and opt in with `memi serve --ui` or
`memi server restart --ui`. To stop serving the UI, stop the server, remove config enablement
if set, and start without `--ui`. Existing CLI and MCP clients can ignore the optional read
arguments and additional status fields.

## Follow-ups (not in this change)

A neighbourhood graph from `similar`, a similarity heatmap, or activation timelines. The store
keeps usage counters and last timestamps, not the per-use history a timeline would need.

Cut in review as unrequested: Activity kind/scope filters and pause, a stale count in `stats` and
Overview, a cache for the map projection, and a development asset-directory override.
