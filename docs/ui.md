# Web UI

A read-only browser UI served by `memi serve`. It lists and shows memories and typed records, runs the saved questions of knowledge packages, previews the briefing an agent request would receive, runs recall, follows the change feed, plots the embeddings and draws a memory or thing as a graph. It changes nothing in the store.

## Start it

The UI is off by default. It is served on the server's one HTTP port (default `127.0.0.1:3040`), next to MCP at `/mcp` and the CLI API at `/api`. In the foreground:

```sh
memi serve --ui
```

Detached, then inspect, restart and stop:

```sh
memi server start --ui
memi server status
memi config show
memi server restart
memi server restart --ui --http-host 127.0.0.1 --http-port 0
memi server stop
```

- `memi server status` reports `ui.enabled` and `ui.url`, the address the HTTP listener actually bound. Open that URL.
- `memi config show` reports `server.ui`, `http_host` and `http_port` with their sources (`flag`, `env`, `file`, `default`). The port shown is the requested one; `0` asks for a free port.
- `memi server restart` with no options keeps the previous options, including `--ui`, and the HTTP settings the previous server had from flags or its environment. Any option you pass replaces the previous options, so repeat `--ui`. To turn the UI off, `memi server restart --ui=false`.
- If the address cannot be bound, startup fails with `invalid_config`, naming the address and the settings to change, and the server does not become ready.

## Settings

Highest first: flags, then environment, then `[server]` in `config.toml`. The environment accepts `true`, `false`, `1` and `0` for switches.

| Flag | Environment | `[server]` | Default |
|---|---|---|---|
| `--ui[=BOOL]` | `MEMI_UI` | `ui` | off |
| `--http-host` | `MEMI_HTTP_HOST` | `http_host` | `127.0.0.1` |
| `--http-port` | `MEMI_HTTP_PORT` | `http_port` | `3040` |

```toml
[server]
ui = true
http_host = "127.0.0.1"
http_port = 3040
```

The UI needs the HTTP listener: `ui = true` with `http = false` is a configuration error. It works with or without MCP and the CLI API (`mcp = false`, `api = false`). The page and its assets are at `/` and `/assets/`; its JSON reads are at `/ui/api/<operation>` and its event streams at `/ui/api/activity` and `/ui/api/events`.

## Network exposure

**The UI has no login.** The default `127.0.0.1` accepts local connections only. If you bind another address, for example `--http-host 0.0.0.0`, anyone who can reach that address and port has read-only access to every memory the server's scope policy allows: text, metadata, history, usage counts and the change feed, plus the server status (paths, PID, options and effective settings, with secrets redacted). The MCP and API tokens do not protect the UI, and the UI has no Origin/Host check. They can also call `recall`, `search` and `context`, which send query text to the configured embedding endpoint. The server logs one warning at start when the UI is enabled on a non-loopback address. A wildcard host is a listen address, not a browsing address: open `ui.url` with a host name or IP that reaches the machine.

## Reads only

The UI answers a fixed set of read operations (`stats`, `catalog`, `query`, `get`, `history`, `recall`, `context`, `graph`, `entity.list`, `entity.show`, `embeddings.status`, `server.status`, plus the `events` feed and the UI's own reads below) and refuses everything else with HTTP 404. They never record access, use or recall appearances, so looking at a memory does not strengthen it. The browser never connects to an embedding service and never fetches a reference: every read goes through the server. `memi get` and the MCP `memory_get` tool record access unless you pass `--no-touch` or `no_touch`.

### The UI's own reads

These exist for the page only and may change with it; scripts use the CLI. Each honors the scope policy, reads one state of the store and records no usage. `scopes` takes names and patterns; left out, it means every allowed scope.

- `POST /ui/api/map`: the projection behind the Map, one row per memory that is not forgotten, with its scope, kind, type and state, and the words the Map names its regions with.
- `POST /ui/api/overview` with `scopes` and `topic`: what the store holds. Live records per scope, kind and type, entities per type, topics, the connections between these groups (`via` is `field`, `relation`, `derived` or `mention`) and the most connected members of each type. A type whose records each stand for one entity has `identity_field`, if that field accepts exactly one entity type. `past` marks a member that only records mention that are not current. Every list is `{items, total}`, largest first, and names every group. Only the pairs of topics are cut, to the strongest 100; with `topic`, all pairs of that one are added, and `total` counts what was cut too.
- `POST /ui/api/entities` with `type`, `match`, `keys`, `scopes`, `order`, `limit` (1 to 100, default 50) and `cursor`: the entities `memi entity list` shows, ordered by live records. With `order` `connections` they come as the members in `overview` do, with the same `connections`: the most connected first, those that only records mention that are not current last. `keys` asks for exactly these `type:key`s. `live` counts the current records of each, `not_live` those in every other state that occurs, without forgotten ones.
- `POST /ui/api/records` with what `query` takes: its answer, but with the newest change first unless the request has an `order`, an `order_by` or a `view`.
- `POST /ui/api/search` with what `recall` takes, and also `type`, `where` (conditions on the fields of that type, as in `query`), `untyped` and one `state`: the ranking of `recall` among these records, always with its explanation.
- `POST /ui/api/tally` with `scopes`, the filters of `query`, `type`, `where` and `untyped`: how many live records match, by type and kind. With a `type`, `fields` says how many of them have a value in each field.
- `POST /ui/api/failed` with `offset`: the IDs of up to 100 records that could not be embedded, the latest first, and their `total`.
- `POST /ui/api/changes` with `entity`, `limit` (1 to 100, default 50) and `before`: what happened to an entity and to the records about it, newest first, as `activity` describes it. `before` is the sequence number of the last event of the page before.
- `POST /ui/api/relations` with `entity`, `limit` (1 to 100, default 50) and `offset`: every relation of an entity with its other end, and the `total`. `graph` stops at 100 nodes.
- `GET /ui/api/activity` with `last` (0 to 200, default 200), `kind`, `scope`, `type`, `untyped` and `technical` in the query string: a server-sent event stream. Its first event, `recent`, holds the last changes that pass the filter, and every later change follows as its own event, with the current summary of the records it names. `kind`, `scope`, `type` and `untyped` can be repeated; `type` keeps the events of records of that type, `untyped` those of records of that kind without a type. Embedding and near-duplicate events are left out unless `technical=true` or their kind is named. A reconnect with `Last-Event-ID` continues where it stopped; when the history no longer reaches back that far, a new `recent` with `expired` true replaces the list.

Where `overview` and `activity` name a typed record whose summary nobody wrote, they add `fields` and `text`, cut to the length of a summary. The page makes the title from them.

## Theme

The Theme control has Auto, Light and Dark. Auto follows the operating system. The choice is saved in the browser (`localStorage`, key `memi.theme`) and applied before the page paints. Nothing is stored on the server.

## Views

Each view starts with one toolbar row: controls on the left, a one-line summary on the right.

- **Overview**: the store at a glance (below).
- **Memories**: a table for the scope picker's selection, with Text contains, Order and a `Filters` section for kind, type, validation, state, pinned, stale for, has near-duplicates and insights needing review. Kinds and types come from the catalog, so a package applied after the UI was built shows up by name. Untyped records stay browsable with no package installed; `Validation` separates ordinary notes (`untyped`) from typed records that are `complete` or `incomplete`. Controls apply on change; Text contains and Stale for apply on Enter or when they lose focus. Every change starts again at the first page. A Scope column appears when the selection is a pattern. Summaries are cut to two lines; a row opens the detail view.
- **Views**: the packages, kinds, types and saved questions the server lets you discover, and a form that runs one of them (below). With no package and no saved view it says so; every other view keeps working.
- **Recall**: Query, the scope picker, Mode and `Run` on one row; the other filters in `Filters` below it, whose closed label names the active ones, for example `Filters: kind fact, limit 20`. Enter in Query runs recall. Results show the server's ranks and score contributions. Absent signals, zero contributions and degraded semantic search are shown as different things. `Preview related leads` under `Filters` asks for each result's related records. They are listed under the result as supporting leads with their connection (a relation or a shared thing), have no rank or score, and leave the ranked list unchanged. Warnings, including insights whose evidence needs review, are listed below the results.
- **Context**: previews the briefing for a task, from the same operation as `memi context` and the MCP `memory_context` tool, so the Markdown, items, reasons, searched scopes and truncation are the server's. Enter a query (or leave it empty for standing memories), choose scopes and a character budget (default 4000) and press `Preview`. The briefing is shown as selectable text, verbatim; beside it the items in briefing order, each opening the shared detail view. Diagnostics are kept outside the text: characters used of the budget, the scopes searched, `Truncated` when a matching item did not fit and was skipped, degraded signals (for example semantic search falling back to keywords) and warnings, such as an insight left out because its sources changed. No matches, matches that do not fit the budget and a failed request are three different messages. A late answer to an earlier request never replaces a newer one. The query, scopes and result stay while you open and close a detail. `Compare signals in Recall` and, in Recall, `Preview this query as a briefing` carry the query and scopes across in the page's memory, not in the URL. The preview is passive and always runs with the UI server's policy and defaults. It is a preview of a request, not a replay of any agent's past session, and it does not reproduce an MCP profile that has different defaults.
- **Activity**: a live log of the change feed, newest first, the last 200 events since you opened the page. Affected memories link to their detail. It reconnects after a dropped connection and says when events were lost.
- **Map**: the embeddings in two dimensions (below).
- **Graph**: one memory or thing and its neighbours, two hops deep (below).

## Views and structured records

Packages add kinds, typed records and saved questions without a UI rebuild. **Views** (`#views`) reads the passive `catalog` and lists:

- each package with its description, bindings, kinds and types, and `Active in this scope` for the server's default scope; a type links to Memories filtered by that type, so a type without a saved view is still browsable;
- each package view and each local view (`local.NAME`, owned by one scope) with its description, revision and parameters. `Fields and behavior` and `Parameters` reveal accepted values, defaults and required flags.

The search box filters what the catalog returned by name and description. Descriptions, definitions and locators are shown as text; nothing in a package is interpreted as markup or run. The catalog is discoverable only for scopes the server policy allows, so hidden scopes and their local views are absent.

`Open view` asks for the scope (a local view runs in its own scope) and one typed field per parameter: dates, timestamps, numbers and enum values are checked before anything is sent, and an entity may be a canonical key or an alias, resolved by the server. `Run` calls `POST /ui/api/query` with the selected scope, view and parameters, and shows the server's pages as they come: rows in the server's order, the searched scopes, the definition revision, warnings, `Previous` and `Next` following the opaque cursor. Declared `columns` come first, else the type's fields; a value of `false` or `0` is a value, a field with no value says `Missing`, and a rejected input says `Rejected` with the reason. ID and version stay in the row, and a row opens the shared detail view. An empty result, an unavailable view, a rejected parameter, an expired cursor and a scope you may not read each have their own message, and a failed page is never replaced by a list without the view. Changing the question starts again on page one and a slower earlier response is ignored.

Under `Equivalent memory_query request` the page shows the arguments an agent would send, without the cursor. The parameters are kept in the page only: not in the URL, the browser's storage or any other request, so a reload asks for them again. Run the same request as an agent to compare; every page has the same IDs, versions and order (the page's reads record no access, so usage stays unchanged):

```sh
memi package apply --in docs/packages/commitments.toml
memi package bind commitments personal
memi write --scope personal --type commitment --fields '{"responsible":"person:me","beneficiary":"person:alex","due":"2027-01-08"}' "Review the proposal"
memi write --scope personal --type commitment --fields '{"responsible":"person:me","beneficiary":"person:alex","due":"2027-01-02","status":"waiting"}' "Send the notes"
cat > request.json <<'JSON'
{"scopes":["personal"],"view":"commitments.by-person","parameters":{"person":"person:alex"}}
JSON
memi query --in request.json
```

The UI never edits. Applying or binding a package, writing or completing a record and saving a view are done with the CLI or MCP tools (`memi package`, `memi write`, `memi view`).

## Scope picker

Recall and Memories choose scopes with one picker. It lists only the scopes the server allows.

- A scope `p:rest` belongs to the group `p:`; a scope without a colon is ungrouped. A bare `fleet` is not in `fleet:`.
- Each scope shows its live count; a group shows the sum. Scopes without live memories are folded into one row, `N scopes without live memories`.
- The search box filters scope names (case-insensitive substring) and also finds folded scopes.
- What is sent: a checked group is the pattern `p:*`, `All scopes` is `*`, anything else the exact names. Unchecking one member of a checked group sends the remaining names. With nothing checked the server default applies (`Default scopes`).
- Recall checks several. Memories chooses one scope, one group or `All scopes`, and closes on the choice.
- Escape or a click outside closes the picker and returns focus to its button.

## Overview

- **Totals line**: live memories, scopes with live memories, pinned, insights, and embedding coverage as embedded of embedded, pending and failed.
- **Needs attention**: insights that need review (unsupported, or with changed sources), incomplete records (typed records with a missing or rejected field, with the fields named), memories with near-duplicates and failed embeddings with the last error. Each count is a bounded read of 50 (`50+` above that); the first three have `Show in Memories`, which opens Memories with that filter and `All scopes`. A zero reads `None`. Incomplete is not false: an incomplete record is live and kept, and it is counted apart from insights whose evidence is stale; neither is shown as invalidated. Unconsolidated memories are not a problem on their own and are counted in the scope table.
- **Recent replacements**: the newest live memories, within a sample of the newest 50, that replace an earlier record, with the replaced record and the reason the recorder reported (`correction`, `changed`, `refinement`, or none). The section says how many it searched. A reason reports what the recorder believed; it does not show that the new statement is true. Older replacements are not listed.
- **Newest memories**: the 8 newest live memories; a row opens the detail view. `Live changes` opens Activity.
- **Scopes**: one row per group and ungrouped scope with Live, Unconsolidated, Pinned, Insights, Never used and Latest memory. A group row expands to its scopes; scopes without live memories are folded as in the picker. Below the table, one row with the count of each state and one with the count of each kind.
- **Embeddings and server**: status, coverage, pending, failed, circuit, worker, last error, UI URL and MCP state. Paths, PID, protocol, schema, sizes, model and dimensions are under `More server details`.

## Detail view

Memories, Recall, Context, Map, Graph, Activity and Overview open the same detail view. From 1200 px wide it is a column on the right that stays in view; narrower, it is a drawer over the right side. `Close`, Escape and the browser's Back close it; the URL is `#<view>/<id>`. `Show graph`, next to `Close`, opens the Graph centred on the record with its detail still open.

From the top: scope, kind, type, state, `Pinned`, importance and version; created and updated dates; the ID. Then the summary (only when it is not the start of the text or, for a typed record, of its rendering), the authored text once, topics, and the status reason and lifecycle dates that are set. **Typed record** (typed records only) gives the type, the definition revision, the current valid field values, the validation issues (what is missing or was rejected, with the rejected input kept as text; it can be completed only by writing, which this UI does not do), the authority (`External` is recorded, never verified, and its locator is plain text) and, under `Derived rendering`, the fields rendered by the server without repeating the authored text. **Evidence** lists who recorded the assertion, its origin, when it was observed and when it was recorded, the reported change reason of a replacement, the support of an insight and its references. A value that was not recorded says `Not recorded`; nothing is guessed. A reference is an opaque locator shown as plain text with a `Copy` button. It is never a link, and the browser does not open or fetch it. **Source and metadata** lists `source`, the managed source and every metadata key as stored. **Projected relations** lists relations the server derived from typed fields, each with the records that support it; they are kept apart from **Links** and **Things**, which are what someone wrote. **Things** lists the entities the memory mentions (`mentions`) and its relations to things, grouped by relation and direction, each with its role and validity; every thing links to the Graph centred on it. For an insight, **Insight sources** lists each source with its state and, when it no longer backs the insight, why (no longer live, changed since the insight was derived, purged and unavailable); a source opens its own detail, whose Links show what replaced it and the reason reported. Back retraces the chain. **Links** groups links by relation (Supersedes, Superseded by, Derived from, Derived into, then other relations by name) with up to 5 items each and `Show N more`. **Near-duplicates** lists similar memories with their similarity. `History` (for a typed record each older version shows its field values and the fields that changed), `Usage` and `Embedding` are closed sections. Following a link replaces the record; Back returns to the previous one.

## Map

PCA is computed by the server on each request, over every memory in the allowed scopes that has a usable embedding, whatever its state. A memory's point is the normalized mean of its chunk vectors. Memories without a usable vector (pending, disabled, failed) have no point. UMAP is computed in the browser from the leading PCA components; it can be slow on large stores and is unavailable for too few or degenerate points.

- **Projection** PCA or UMAP, and **Color by** Scope group (the default), Scope, Kind or State. Both, and the **Labels** checkbox, are saved in the browser (`localStorage`, keys `memi.map.projection`, `memi.map.color` and `memi.map.labels`) and restored on the next visit. A missing or unknown value means PCA, Scope group and Labels on.
- **Scope group** uses the picker's groups: `fleet:` holds every `fleet:*` scope, and a scope without a colon, such as `fleet`, is a group of its own.
- **Colours**: by Kind, each kind has one fixed colour, whatever its count: `note` blue, `fact` orange, `preference` green, `procedure` teal, `event` ochre, `insight` rose. No kind is grey. The Graph fills its nodes with the same colours. By Scope group, Scope and State, groups are ranked by point count. Up to 8 groups each get their own colour. With more, the 7 largest get colours and the rest are drawn in grey as `Other`.
- **Legend**: each coloured group with its count, then `Other (N groups)` with its count. `Other` expands to list its groups and counts.
- **Fit**: the view fits the 2nd to 98th percentile of the points on each axis, with the same scale on both axes, so a few far points do not shrink the rest. Points outside stay drawn; pan or zoom to reach them. `Fit all` fits every point; press it again to return. It is not saved.
- **Overlays**: the results of your latest Recall submission are marked and listed in the legend. In PCA, a semantic or hybrid query also shows a query marker. UMAP has no query marker.
- **Labels**: the checkbox after Color by names the regions of the picture. A label is the most distinctive one to three words of a cluster of the points shown, found by word statistics (no language model) in the language of the memories. The words come from the summary, topics and entity keys of the memories, not from their full text. A word names a cluster when it is frequent in it and rare in the other clusters, so a word common to the whole store does not. Clusters come from the layout on screen: the label positions are the median of their points, and they follow the layout, so the labels can differ between PCA and UMAP, and UMAP labels appear only once UMAP is done.
- **Label zoom levels**: at the fit zoom the Map shows only broad labels. At 2 times and 4 times the fit zoom, finer labels replace a broad label when at least two of its sub-clusters are large enough. A label shows only when its cluster is at least 48 px wide, 24 px high and 60 % as wide as the name on screen. Labels never overlap or leave the plot, and at most 12 show, largest clusters first. Zoom further in, or pan a region to the middle, to see more. A cluster with no distinctive word is named by its scope when that scope holds at least 60 % of its points; otherwise it has no label. With Labels on and no cluster named, the legend says `No cluster is large enough to label.`
- Limits of labels: names are statistics, not meaning. Languages written without spaces (Chinese, Japanese, Thai) give no words from the summary, so their clusters are named from topics, entity keys or scope. Labels are plain text over the plot and never take clicks, so click the point under a label.
- Click a point to open the detail view.

The Map is a flat Canvas 2D scatter that works in any current browser, with no GPU feature or browser flag. It fills the window height. Drag to pan, scroll to zoom, hover a point for its summary. Tab to the plot to use the arrow keys to pan, `+` and `-` to zoom and `0` to refit.

A 2-D layout distorts distances. In PCA the axes are only the first two components. In UMAP, neighbourhoods are meaningful but distances between clusters and cluster sizes are not. Use Recall for ranking, not the picture.

## Graph

The Graph shows one memory, the centre, with the memories it links to, is linked from or is a near-duplicate of (hop 1), and the same neighbours of those (hop 2). Open it with `Show graph` in any detail view; the URL is `#graph/<id>`, and `#graph/<id>/<id>` with the detail open. The `Graph` tab alone only says how to open one.

- **Size**: at most 40 nodes, the centre included: hop 1 first, then hop 2, each in a fixed order (supersedes, derived_from, other relations by name, then near-duplicates by similarity). After the hop-1 memories come the centre's things: the entities it mentions and the other ends of its relations to things. Things are not expanded to hop 2. The rest are listed under `N more` below the legend, as links. The toolbar names the centre and counts the nodes and edges, for example `40 of 49 nodes, 39 edges`.
- **Layout**: the centre in the middle, hop 1 on a ring around it, clockwise from the top, and hop 2 on an outer ring, each hop-2 node beside the hop-1 node it was reached from. Labels move a little up or down, and edge labels along their edge, so they do not cover each other. The same graph and window size always give the same picture. There is no pan or zoom.
- **Navigation**: click a node, or Tab to it and press Enter, to centre the graph on it; an open detail follows the new centre, a closed one stays closed. Activating the centre opens its detail. Back returns to the previous centre.
- **Nodes**: squares filled with the kind's colour, the same fixed colours as the Map's Kind colouring. The centre is larger, with an accent outline. Forgotten and superseded memories are hollow squares with a muted label. Each label gives the summary and the scope, kind and state; hop-2 labels, and the labels of their edges, appear on hover and keyboard focus. A link end that no longer exists is a dashed square labelled with its bare ID and `unavailable`; it is not a link.
- **Things**: circles labelled with the thing's name, or its key without one. Click a thing to centre the graph on it: the URL is `#graph/<type:key>`, read with one `graph` request of depth 2 that records no usage. A thing centre shows the memories that mention it and its relations, with the same rings, cap, `N more`, edge styles and legend, and its key, name, aliases, description and memory and relation counts beside the graph. Clicking a memory there centres the graph on that memory. An unknown thing says that it was not found. Below the graph, `Memories mentioning this thing` reads the live memories that mention the canonical entity, 20 a page and newest first, beyond the 40-node cap of the picture. An event is labelled `Event`: it is a historical occurrence, not necessarily a current fact. Each row gives its scope and how it is tied to the thing (`mentions`, and any explicit relation such as `about`). The scopes on the page are listed with their descriptions when they have one. A page never includes a scope the server policy does not allow. A row opens the shared detail view (`#graph/<type:key>/<id>`); Escape returns focus to the row and keeps the page.
- **Projected relations**: in a thing's graph, relations derived from typed records are listed beside the legend with the records that support them (each opens the shared detail), apart from explicit links.
- **Edges**: `supersedes` solid, `derived_from` dashed, any other relation, `mentions` included, dash-dot and labelled with its name, each with an arrowhead at the link's target. A near-duplicate is dotted, without arrowhead, and labelled with its similarity. The legend lists the edge styles, kinds and node styles shown.
- **Detail**: from 1200 px wide the detail is a column on the right, the legend a row above the graph and `N more` below it; narrower, it is a drawer over the right side of the graph. `Close`, Escape and Back close it and return to the centre node.

The Graph reads with at most three requests per memory centre, one `graph` request per thing centre plus a `catalog` scopes read and one `query` and `get` per page of the reading view, and never records access, use or recall appearances.

## Build

The default build includes the UI and embeds it in the binary; nothing else is needed at run time. `cargo build` builds the UI from `web/ui` (it runs `npm ci` when `node_modules` is missing or `package-lock.json` changed, then `npm run build`), so the default build needs Node and npm. Editing `web/ui/src` or the other UI inputs is picked up by the next `cargo build`; no separate `npm run build` is needed. The build gzip-compresses the compressible assets (JavaScript, CSS, HTML, JSON, SVG, source maps, text, WebAssembly) before embedding them. The server sends them with `Content-Encoding: gzip` to clients that accept gzip and uncompressed to the others, and revalidates with `ETag`.

To embed a prebuilt UI instead, set `MEMI_UI_DIST` to a directory that contains `index.html` (for example the output of `npm --prefix web/ui run build`); the build then runs no npm. The Nix package does this with its separately built frontend.

`cargo build --no-default-features` omits the UI and needs no Node. The `--ui` flags still parse, but enabling the UI then fails with `invalid_config`.

## Develop and review

```sh
npm --prefix web/ui ci
npm --prefix web/ui run test
npm --prefix web/ui run test:e2e
```

`test` runs vitest. `test:e2e` runs Playwright in Chromium (`chromium` on `PATH`, or set `MEMI_UI_CHROMIUM`) against a throwaway server with a temporary home, a fake embedding endpoint and an ephemeral port; it never touches your own server. It builds the frontend and a test fixture in `target/e2e`. Playwright is not part of CI.

All specs, including `map.spec.ts`, run headless. The specs save screenshots of each view in light and dark at 1440 and 1024 px wide to `web/ui/artifacts/`, which is gitignored.
