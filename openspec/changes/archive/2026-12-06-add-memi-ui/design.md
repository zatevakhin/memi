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
radii, shadows or gradients. No icon package: no icon aids recognition enough to need one (D6).
No Tailwind, UI kit, CDN or chart library.
Each view loads when opened; no background polling is needed. Navigation and detail links share one
read-only shell and one memory-detail component. Ship only navigation for implemented views.

| View | Catalog data and rendering |
|---|---|
| Overview | `stats`, `embeddings.status`, `server.status`, and two bounded `list` reads (D4.3). A totals line, Needs attention, live counts per scope group and the newest memories first; embedding and server details second. Use actual coverage, queue, circuit/endpoint health, last error, worker state, re-embedding flag and counts, and server/MCP status; with re-embedding in progress show embedded, pending and failed with the counts, not a fabricated job percentage or ETA. |
| Memories | `scopes` feeds the scope picker (D4.2) in single mode. Use `list` for the selection (initially the server default), with kind, state, pinned, stale duration, has-near-duplicates and text. Use server order and cursor; changing a predicate or order resets the cursor. |
| Detail | `get` and `history` by public ID; request `include_forgotten` when following a forgotten record or an arbitrary ID. One shared view, laid out as in D4.5. Show absent values as such, but omit rows that only say a lifecycle timestamp is absent. |
| Recall | `recall` with the selected query, mode, scopes, filters and limit, in the form of D4.6. Use catalog defaults and expose its kind, topic, entity, created-time, pinned, minimum importance, included states and insight filters. Display server ranks and contributions from `explain` without recomputing them. Distinguish an absent rank from a zero contribution and expose degradation/error reasons. Retain only the latest submitted result set and its query in app memory for Map; clear stale results on a new submission. |
| Activity | SSE as in D3. |
| Map | `POST /api/map` as in D5, laid out as in D4.4; use the same detail view, not a parallel detail model. No scope selector: the projection covers every allowed scope, and scope or scope group is a colour grouping with counts. |

The rework below (D4.1 to D4.7) amends the views after first use on a store with about 20
scopes. Parts marked **[A]** or **[B]** depend on the change `update-scope-queries-and-output`:
**A** lets the scope arguments of `recall`, `list` and `stats` take allowlist patterns (`p:*` is a
prefix, `*` is everything); **B** hides forgotten-only scopes from `scopes` and per-scope `stats`
and counts forgotten records only under the forgotten state. That change lands first; this rework
adds no server operation, route, field or setting.

### D4.1 Shell and layout

- One header row: the `memi` name, the view tabs, and the theme control at the right. The view
  title is not repeated as a page heading; each view starts with its own toolbar row (controls
  left, a one-line result or status summary right).
- Content is a two-column grid when a detail is open: main column `minmax(0, 1fr)` and the detail
  column (D4.5). Tables keep local horizontal overflow; the page never scrolls sideways.
- Routes stay `#<view>` and `#<view>/<id>`; the browser Back button closes or changes the detail.
  A link that opens Memories with criteria (Overview's near-duplicate row) uses the transient form
  `#memories?scope=*&near_duplicates=1`: Memories applies the scope and that flag once and replaces
  the URL with `#memories`, so it is not a saved route.

```
+--------------------------------------------------------------------------------------+
| memi   Overview  Memories  Recall  Map  Activity                         Theme [Auto v]|
+--------------------------------------------------------------------------------------+
| [toolbar: view controls ......................................]   [one-line summary] |
| +-------------------------------------------------------+  +-----------------------+ |
| | main content (table, map, overview blocks)            |  | detail view (D4.5)    | |
| |                                                       |  | sticky, own scroll    | |
| +-------------------------------------------------------+  +-----------------------+ |
+--------------------------------------------------------------------------------------+
```

### D4.2 Scope picker [A] [B]

One component, used by Recall (multi-select) and Memories (single-select). Map has no scope
selection; Overview uses the same grouping without selection.

- **Groups.** A scope `p:rest` belongs to the group `p:`; a scope without a colon is ungrouped.
  Groups and ungrouped scopes sort by name; scopes within a group by name. A bare scope `p` is an
  ordinary ungrouped scope even if a group `p:` exists, because the pattern `p:*` does not match it.
- **Policy.** The picker lists only what `scopes` returns, so it shows no disallowed scope, and it
  sends patterns only as the scope arguments of the reads `recall`, `list` and `stats`; the server
  applies the scope policy to each pattern (A). The UI never expands a pattern itself.
- **Counts.** Each scope row shows its `live` count from `scopes`; each group header the sum.
  Scopes with zero live records are hidden behind one row
  `N scopes without live memories` that expands them in place. With B, empty and forgotten-only
  scopes no longer come from `scopes` at all, so the folded row holds scopes whose records are all
  in other states (superseded, expired, ...); before B the picker hid them by the same zero-live rule.
- **Search.** A text box filters scope names by case-insensitive substring; matching groups expand,
  others hide. Search also matches hidden zero-live scopes and shows them.
- **Selection to patterns.** Checking a group header selects the pattern `p:*` (its members show as
  checked and are not sent separately); `All scopes` sends `*`; otherwise the exact names are sent.
  Unchecking one member of a selected group replaces `p:*` by the remaining names. With nothing
  selected the request omits scopes (server default and `global`, as today).
- **Closed state.** A button shows the selection as text, e.g. `fleet:*, global` or
  `All scopes`, or `Default scopes`; it opens a popover anchored below it (Escape or outside click
  closes, focus returns to the button). Single mode closes on choice and offers no checkboxes.

```
Scopes [fleet:*, global       v]
+------------------------------------------+
| [search scopes.......................]   |
| [ ] All scopes                       273 |
| [x] fleet:                (6)        112 |  <- selects fleet:*
|     [x] fleet:node1                   18 |
|     [x] fleet:node2                   12 |
|     ...                                  |
| [ ] project:              (7)        117 |  (collapsed until expanded or searched)
| [ ] fleet                             21 |
| [x] global                            13 |
| [ ] work                              10 |
| > 4 scopes without live memories         |
+------------------------------------------+
```

### D4.3 Overview at a glance [A] [B]

- **Totals line:** live memories, scopes with live memories, pinned, insights, and embedding
  coverage as embedded/(embedded + pending + failed) from `embeddings.status` with a 4px meter (the
  same coverage as the embeddings block; its counts are not limited to live records, so embedded/live
  could exceed 100 %). With B, totals and kind counts exclude forgotten records.
- **Needs attention:** exactly three rows, each a count from an existing read, with a link where
  a filtered view exists: unconsolidated live memories (`stats`); memories with near-duplicates,
  from one `list` with scope `*`, `has_near_duplicates` and limit 50, shown as `50+` when a cursor
  is returned, linking to Memories with that filter and `All scopes`; failed embeddings with the
  last error (`embeddings.status`). A zero row says `None` in muted text; the block is never
  hidden. Re-embedding and circuit state stay in the embeddings block.
- **Scopes:** one row per group and per ungrouped scope, columns Live, Unconsolidated, Pinned,
  Insights, Never used and Latest memory, with zeros muted. A group row expands to its scopes.
  Zero-live scopes are folded into one row as in D4.2. States other than live and the per-kind
  split are one totals row each under the table, not per scope.
- **Newest memories:** the 8 newest live memories from `list` with scope `*`, order newest: time,
  scope, kind, summary; a row opens the detail. A link `Live changes` opens Activity.
- **Embeddings and server:** a compact block with status, coverage, pending, failed, circuit,
  worker, last error, UI URL and MCP state; the remaining rows (PID, protocol, schema, paths,
  sizes, model, dimensions) in a closed `<details>` named `More server details`.

```
+--------------------------------------------------------------------------------------+
| 273 live   16 scopes   29 pinned   5 insights   embedded 273/273 [==========]       |
+------------------------------------------+-------------------------------------------+
| NEEDS ATTENTION                          | NEWEST MEMORIES                           |
| Unconsolidated            126            | 12-06 04:57 fleet:rig6  fact   Rig6 GPU.. |
| With near-duplicates      16  > Memories | 12-06 04:57 project:memi note  Map leg.. |
| Failed embeddings         None           | ...                          Live changes |
+------------------------------------------+-------------------------------------------+
| SCOPES          Live  Unconsol.  Pinned  Insights  Never used  Latest                |
| > fleet:  (6)    112        53      11         1          58   2026-11-08            |
| > project: (7)   117        54       8         2          71   2026-11-13            |
|   fleet           21         8       2         1           8   2026-11-08            |
|   global          13         3       1         0           7   2026-11-02            |
|   work            10         4       1         0           6   2026-10-30            |
| > 4 scopes without live memories                                                     |
| States: live 273  superseded 8  invalidated 1  inactive 1  expired 1  forgotten 12   |
| Kinds:  note 90  fact 63  preference 38  procedure 51  event 49  insight 5            |
+--------------------------------------------------------------------------------------+
| EMBEDDINGS AND SERVER  running  coverage 273/273  pending 0  failed 0  circuit closed |
| > More server details                                                                 |
+--------------------------------------------------------------------------------------+
```

### D4.4 Map layout, colours and saved settings

- **Saved settings.** Projection (`pca`, `umap`) and colour-by (`scope`, `group`, `kind`, `state`)
  are stored in `localStorage` under `memi.map.projection` and `memi.map.color`, read before the
  first map draw and written on change, like the theme. Missing, invalid or unreadable values
  fall back to PCA and Scope group; storage failures are ignored.
- **Colour by** offers Scope group (D4.2 grouping, the default), Scope, Kind and State.
- **Colours.** Groups are ranked by point count (ties by name). With up to 8 groups each gets
  its own colour of the 8-colour palette in rank order. With more, the 7 largest get the 7
  non-grey palette colours (the slate entry is skipped) and the rest are one `Other` drawn in
  `--muted`, so `Other` is the only grey on the plot. The slate entry is the palette's last, so
  with up to 7 groups no grey is used and with exactly 8 only the smallest group is slate (there is
  no `Other` then). `Other` is drawn first, under the named groups. `--muted` on `--surface` is
  6.3:1 in light and 7.0:1 in dark (at least the 3:1 of D6 for graphics). Colours never repeat
  within a grouping, and a group's colour depends only on the data (counts and names), not on row
  order.
- **Legend.** One row per coloured group with its count, largest first, then `Other (N groups)`
  with its count and a `--muted` swatch, expandable in place to list those groups with counts (no
  colour). The `Other` row is a `<button aria-expanded>` with the plain triangle marker; Enter and
  Space toggle it, Escape inside the legend closes it and returns focus to it. At most 8 group rows
  when `Other` is closed, so nothing is clipped; with `Other` open the legend may scroll within the
  plot height. In Scope group colouring one muted line names what a group label means, e.g.
  `fleet: holds the fleet:* scopes.` (a bare scope such as `fleet` is its own group, as in D4.2).
- **Space.** The canvas fills the remaining viewport height (minimum 480px, measured in script
  from the plot's top, as notes and a legend row above it vary) and the main column width; the
  legend is a 220px column to its right. With the detail open at 1200px and wider (the D4.5 side
  column) the legend moves above the canvas as a wrapping row of entries with muted counts.
- **Fit.** On load and on projection change fit the 2nd to 98th percentile extent of each axis
  to the canvas aspect, with uniform scale, centred, with a 5 % margin; points outside stay drawn
  and reachable by pan or zoom. One toggle button `Fit all` after Color by (shown when there are
  points; pressed state in the accent with `aria-pressed`) fits the full extent instead; releasing
  it restores the percentile fit. Toggling it discards the user's pan and zoom, and key `0` refits
  to the current mode. It is not saved.

```
+--------------------------------------------------------------------------------------+
| Projection [UMAP v]  Color by [Scope group v]  [Fit all]         276 points, UMAP    |
| +-----------------------------------------------------------------+ +--------------+ |
| |                      .  ..                                      | | SCOPE GROUP  | |
| |        ::.                     ...                              | | # fleet:  133| |
| |              .:::                                .:.            | | # project 133| |
| |    ..                  :::.                                     | | # global   13| |
| |                 ..             [] [] (latest results)           | | # work     10| |
| |          .:.                               ::                   | | # fleet    21| |
| |                     ...                                         | | PLAYGROUND   | |
| |                                                                 | | [] results 10| |
| +-----------------------------------------------------------------+ +--------------+ |
+--------------------------------------------------------------------------------------+
```

### D4.5 Shared detail view

One component for Memories, Recall, Map, Activity and Overview links. It is a panel, not a page.

- **Placement.** At 1200px and wider it is the right grid column, 480px wide, sticky below the
  header with its own scroll, so it is in view wherever the main column is scrolled. Below 1200px
  it is an overlay drawer of 440px over the right side of the content with a 1px left border and
  an 8px `--background` gutter outside it (no shadow or backdrop); the content underneath keeps its
  scroll and pointer use, and Tab cycles inside the drawer so focus never lands on covered controls. `Close`, Escape and Back close it;
  opening moves focus to its heading, closing returns focus to the opener.
- **Order.**
  1. Header line: scope, kind, state stripe and text, `Pinned` when pinned, importance (2
     decimals), version; then created and updated dates; the ID in selectable monospace.
  2. Summary in 16px semibold, only when it is not derived from the text; otherwise the text starts
     the view. Reads do not return `summary_defaulted`, so the view compares the summary with the
     server's default (`default_summary`: the first 200 Unicode scalar values, plus `…` when the
     text is longer) and hides it when equal.
  3. Text at 15px/22px, `white-space: pre-wrap`, at most 72ch, full length.
  4. Topics and entities as plain comma-separated text; status reason and lifecycle dates
     (consolidated, expires, invalidated, forgotten) only when set.
  5. **Source and metadata:** `source` and managed source when present, then every top-level
     `metadata` key in stored order as a definition row: strings and numbers as text, other values
     as indented JSON. No key is treated specially. `No metadata` when empty.
  6. **Links:** grouped and counted. The reserved relations come first as Supersedes, Superseded
     by, Derived from and Derived into; every other relation is custom (for example `split_from`)
     and is a group named by the relation as stored, outgoing `relation` and incoming
     `relation (incoming)`, sorted by name. No custom relation is treated specially. Each item is
     one line: linked summary clamped to one line, then scope, kind and state in muted text.
     Groups over 5 items show 5 and `Show N more`.
  7. **Near-duplicates:** same one-line items with the similarity in monospace first.
- **Item reads.** Linked IDs and near-duplicate IDs are read together in one no-touch `get`
  batch (`include_forgotten`). The combined read cannot fail on policy: `links` already omits
  link targets in disallowed scopes, and near-duplicates are only recorded within one scope
  (`record_duplicates` requires the same scope, and a memory's scope never changes). Missing or
  purged IDs come back in `missing` and are shown as their bare ID, as is every item while the
  read is pending or if it fails. The UI adds no filtering of its own.
  8. Closed sections: `History (N versions)`, `Usage` and `Embedding`, each a `<details>`. History
     lists versions newest first with their timestamp; opening one shows that snapshot's text and
     changed fields as in the main view.
- Following a link or near-duplicate replaces the view's record and pushes a route, so Back
  returns to the previous record. All reads stay no-touch.

```
+------------------------------------------------+
| Memory                                 [Close] |
| fleet:rig6  procedure  |live  Pinned  imp 0.90 |
| v3  created 2026-09-20  updated 2026-12-06     |
| 01940000-0000-7000-8000-000000000050           |
|                                                |
| Revised summary after review                   |
| Driver pinned after the regression; keep the   |
| pin until the fix ships and re-test then ...   |
| (full text, pre-wrap, 72ch)                    |
| Topics gpu        Entities rig6                |
|------------------------------------------------|
| SOURCE AND METADATA                            |
| source          import                         |
| imported_from   markdown                       |
| original_path   notes/fleet/rig6/rig6-53.md    |
|------------------------------------------------|
| LINKS                                          |
| Supersedes (1)                                 |
|   Old rig6 driver note ...  project:fleet fact |
| Derived into (1)                               |
|   Insight: Gguf on embedding ... fleet:rig6    |
| split_from (1)                                 |
|   Rig6 host notes, part 1 ...   fleet:rig6 note|
| NEAR-DUPLICATES (1)                            |
|   0.966  Cuda every and change model ...       |
|------------------------------------------------|
| > History (3 versions)                         |
| > Usage                                        |
| > Embedding                                    |
+------------------------------------------------+
```

### D4.6 Recall form

- **Common row:** Query (flexible width), the scope picker (D4.2, multi-select), Mode, and `Run`.
  Enter in the query runs recall; Enter in the picker's search box or on its checkboxes does not
  (its expand and fold buttons keep Enter).
- **Filters:** a closed `<details>` `Filters` below the row with Limit, Kind, Pinned, Minimum
  importance, Created since/until, Topics, Entities, Also search states and Exclude insights, laid
  out in a 4-column grid. When closed, its summary names the active non-default filters as text,
  e.g. `Filters: kind fact, since 2026-10-01, limit 20`, or `Filters` alone. The terms, in form
  order: `kind <k>`, `pinned`/`not pinned`, `importance <n>+`, `since <t>`, `until <t>`,
  `topics ...`, `entities ...`, `also <states>`, `no insights`, and `limit <n>` when not the
  default 10. Query, scopes and mode are not repeated. Filters apply with the form, on Run or Enter.
- **Results:** `#`, summary (clamped to 2 lines) with scope and kind in muted text below it, Score
  in semibold with the row's one 4px meter (the score over the sum of the four `explain` weights,
  which bounds it), then Keyword, Semantic, Fused, Importance, Activation and Pinned as plain
  numbers. The results start within 140px of the top of the content at 1440 and 1024 (D6).
- Controls on the common row carry accessible names (`Query`, `Scopes`, `Mode`) rather than
  visible labels above them; the labels inside Filters stay visible.

```
+--------------------------------------------------------------------------------------+
| [gpu inference server model............] [fleet:*, project:memi v] [hybrid v] [Run]  |
| > Filters: kind fact, limit 20                                                       |
+--------------------------------------------------------------------------------------+
| #  Summary                                   Score   Kw  Sem  Fused  Imp  Act  Pin   |
| 1  Revised summary after review ...          0.884    9    4  0.929 .135 .098 .000   |
|    fleet:rig6  preference                    [=====]                                 |
| 2  Insight: Gguf on embedding server ...     0.876   13   10  0.871 .120 .096 .050   |
|    fleet:rig6  insight                                                               |
+--------------------------------------------------------------------------------------+
```

The common row is one line at 1440 and at 1024 (the query box shrinks first; the picker button
keeps at least 200px and ellipsizes its text).

### D4.7 Memories and Activity

- Memories toolbar: the scope picker (single mode: one scope, one group pattern or `All scopes`)
  [A], Text contains, Order, and a closed `Filters` section for kind, state, pinned, stale for and
  has-near-duplicates, summarised like Recall's. A Scope column appears when the selection is a
  pattern. Summaries are clamped to 2 lines. There is no Apply button: selects, the picker and the
  checkbox apply on change, Text contains and Stale for on Enter or blur; every change restarts
  paging. The Filters disclosure is a button in the toolbar row; when open, its controls form a
  full-width row under the toolbar (see the disclosure rule in D6).
- When a detail is opened by URL for a record outside the listed selection, the detail header shows
  its scope as usual and the list is unchanged; no automatic re-selection.
- Activity keeps D3 unchanged and uses the shared row style (monospace time, scope, kind).

```
+--------------------------------------------------------------------------------------+
| Scope [fleet:* v]  Text [............]  Order [Newest v]  > Filters: state live      |
| Summary                                         Scope        Kind   State  Created  |
| Rig6 GPU driver pinned to 550 after the ...     fleet:rig6   fact   |live  12-06    |
| Backup runs nightly at 02:00 via restic ...     fleet:node3  proc.  |live  12-05    |
| [Previous] page 1 [Next]                                                             |
+--------------------------------------------------------------------------------------+
```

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
- **Browser.** The renderer is our own flat scatter on a Canvas 2D canvas scaled by
  `devicePixelRatio` (WebGL2 only if 2D cannot draw 50k points in about 30 ms; it can, so there is
  none). UMAP is the MIT [Embedding Atlas](https://github.com/apple/embedding-atlas) package's WASM
  `createUMAP`, imported from its UMAP module alone (a Vite alias, as the package exports no UMAP
  subpath); the `EmbeddingView` renderer, its workers, density contours and auto-labels are not
  used. There is no WebGPU requirement and the Map works in any current browser. Points are small
  solid squares coloured by scope group, scope, kind or state from the D6 palette, with at most 8
  colours plus a neutral `Other` (D4.4), without omitting records. The playground results are outlined squares
  and the PCA query point a larger outlined square, drawn as a second layer. The view fits the data
  as in D4.4 on load and on projection change and keeps the user's pan and zoom afterwards. A click
  resolves the nearest point within a small radius to its row and opens its detail; hover shows a
  plain summary tooltip. The canvas is keyboard focusable with a visible ring. Do not mount the
  full `EmbeddingAtlas` app or add a charting stack.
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
  `0.06em` letter spacing; 16px/22px headings inside a view. The rework drops the view title
  (D4.1); the active tab names the view.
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
- **Hierarchy (rework):** keep the tokens; make importance visible by type and space, not boxes.
  - Use full 1px boxes only for data tables, controls and the detail view; group definition rows
    with a top rule and 4px row padding instead of a bordered table per section.
  - One section-label level (12px uppercase); table headers are 12px `--muted` without uppercase.
  - Zero counts and absent values in `--muted`; numbers right-aligned and tabular.
  - Summaries in tables clamped to 2 lines with an ellipsis; full text only in the detail view.
  - Long text at most 72ch per line; values never break inside a word except IDs and paths.
  - A view's first row is its toolbar; results or the first block start within 140px of the
    top of the content at 1440 and 1024: measured from the bottom edge of the header row to the
    top of the first result row or first block, with Filters closed and no popover open.
  - Breakpoint: 1200px viewport width. At 1200px and wider the detail is a side column; below,
    an overlay drawer (D4.5). No other layout breakpoint is added.
  - Disclosure (`<details>`) for secondary content, with a plain triangle marker; the summary
    names what is inside and, for filters, what is active. Where the summary sits in a toolbar row
    and the content opens in a row of its own (Memories Filters), use a `<button aria-expanded>` with
    the same marker and summary text (WAI-ARIA disclosure).
  - Focus moves to the detail heading on open with the 2px ring only; no heavy box.
  - Popovers (scope picker) are `--surface` with a 1px `--border` and no shadow.
- **Theme:** the document resolves Auto/Light/Dark before styles/app paint via a small synchronous
  head script and a CSS media-query fallback. Store this choice in `localStorage` (the only other
  stored values are the two Map settings of D4.4); missing or invalid choice is Auto. Set the root theme and `color-scheme` together. In Auto listen for system
  scheme changes, otherwise ignore them. Draw the Map with the same resolved theme's tokens (the
  plot background is `--surface`); do not let the map pick a theme independently.

**Reject on sight:** gradients; drop shadows; glass or blur; rounded card grids; pill/badge overuse;
emoji; decorative icons; hero/welcome banners; marketing or chatty copy (`Welcome!`, `Unlock...`);
exclamation marks in UI copy; shimmer skeletons; decorative or looping animation; default
indigo/purple/violet palettes; placeholder lorem text; fake data; unused UI; settings for things
that do not exist.

**Review:** every UI task's Verify includes Playwright Chromium screenshots of each affected view
in both resolved themes at widths 1440 and 1024 (four captures per view), in gitignored
`web/ui/artifacts/`. Captures are viewport or clipped shots of at most 2000px per side; a view
taller than that gets several clipped captures rather than one full-page shot. Include the detail panel and both map projections where relevant. Reviewers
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
  a real home, server, socket, or live embedding endpoint. Exercise the real canvas and WASM in
  headless Chromium for Map; stubs are only for targeted failure cases. Keep Playwright out of CI.
- Review U1 (listener/API/build), U2 (shell/theme/Overview/Memories), U3 (Recall/Activity) and
  U4 (Map) in order; each is usable without the next. The rework follows in reviewed milestones
  U5 (shell, style and the shared detail view), U6 (scope picker, Overview and Memories), U7
  (Recall form) and U8 (Map), after `update-scope-queries-and-output` A and B have landed. The
  Playwright fixture seeds at least 20 scopes with prefix groups, empty and forgotten-only scopes,
  lineage of each relation kind, metadata and near-duplicates. Docs follow those reviews with verified
  examples. Do not ship throwaway views for milestones; U1 can use a minimal page for asset tests.

## Risks / Trade-offs

- **A configured non-loopback bind exposes reads to the network.** Document that fact and keep
  loopback as the default. Do not add tokens, Origin/Host checks or access layers.
- **PCA on a large set costs CPU and memory.** Fit only when the Map asks, off the async listener,
  and transmit compact coordinates instead of whole embeddings. No silent sampling or point cap.
- **UMAP can be slow or fail.** Show progress as plain loading text and allow the
  user to switch back to PCA if UMAP fails; report the failure instead of fake data.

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

Not in the rework: a scope filter on the Map, a near-duplicate count in `stats`, a feed backfill
for Overview, version diffs, saved Recall queries, and any further `localStorage` setting beyond
the theme and the two Map choices.
