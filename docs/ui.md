# Web UI

A read-only browser UI served by `memi serve`. It shows what changed in a store, what it holds and how that is connected. It changes nothing in the store. Kinds, types, fields, relations and views, with their names and descriptions, come from the open store, so an installed package shows up without a UI change or a reload.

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

The UI needs the HTTP listener: `ui = true` with `http = false` is a configuration error. It works with or without MCP and the CLI API (`mcp = false`, `api = false`). The page and its assets are at `/` and `/assets/`; its JSON reads are at `/ui/api/<operation>` and its event stream at `/ui/api/activity`.

## Network exposure

**The UI has no login.** The default `127.0.0.1` accepts local connections only. If you bind another address, for example `--http-host 0.0.0.0`, anyone who can reach that address and port has read-only access to every memory the server's scope policy allows: text, metadata, history, usage counts and the change feed, plus the server status (paths, PID, options and effective settings, with secrets redacted). The MCP and API tokens do not protect the UI, and the UI has no Origin/Host check. They can also call `recall`, `search` and `context`, which send query text to the configured embedding endpoint. The server logs one warning at start when the UI is enabled on a non-loopback address. A wildcard host is a listen address, not a browsing address: open `ui.url` with a host name or IP that reaches the machine.

## Reads only

The UI answers a fixed set of read operations (`stats`, `catalog`, `query`, `get`, `history`, `recall`, `context`, `graph`, `entity.list`, `entity.show`, `embeddings.status`, `server.status`, plus the UI's own reads below) and refuses everything else with HTTP 404. They never record access, use or recall appearances, so looking at a memory does not strengthen it. The browser never connects to an embedding service and never fetches a reference: every read goes through the server. `memi get` and the MCP `memory_get` tool record access unless you pass `--no-touch` or `no_touch`.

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

## Titles, colours and letters

A record is called by its summary. Without a written one, a typed record is called by its first required text field, else the fields that identify it, else its authored text, else its first field that says something. The rest of the line follows in grey.

Each type, each kind of untyped records and each entity type has a colour and a letter. They follow from the names in the store's catalog and are the same on every page. A store with more types than colours uses colours twice; the letters then differ. Where a kind has the name of a type, `untyped` stands beside the kind.

Dates with a time are shown, typed and filtered in your time zone. A value at exactly midnight UTC is a date without a time and is shown as that date.

## Search from any page

Ctrl+K, or Cmd+K on macOS, finds records, entities, types, views and pages. It uses keywords only: what you type is not sent to the embedding endpoint, and it is not kept in the address or the browser. A heading such as `first 6 of 130` says that more match. `All records for “…”` takes the words to the Search page. Enter opens the first result of what is typed, also when it is pressed before the answer is there. When the server was away, an open search asks again as soon as it is back.

## Home

- **Since your last visit**: one line per record, with what happened to it. A visit ends when the UI was closed or hidden for half an hour; its time is kept in the browser (`localStorage`, key `memi.visit`). On a first visit Home shows the recent changes. Long lists are grouped by scope or, in a store with one scope, by type. The list is made from the events the page has, 200 when it opens; when that is not enough, it says from when on it is complete.
- **Needs attention**: records not embedded, records with changed evidence, incomplete records and records with near-duplicates. `100+` means at least that many. An incomplete record lacks a required field or has a value that was not accepted; it is live and not thereby false.
- What the store holds: its types and kinds with the number of their live records, and in one line how many records are in each other state, such as `12 expired, 3 superseded`. Each entry opens what it counts: records in Search, entities in the Graph.
- **Server**: whether it runs and for how long, how the embeddings are, version and size of the store. The whole block opens the details, as `Details` beside its heading says. On a phone it stands below the search field, with a chevron at its end.
- **Pinned views**: the first rows of the views you pinned, kept in the browser. Nothing is pinned in advance.

## Record panel

A record opens in the same panel on every page. The address names it (`?record=ID`), so links, reload and Back work. Escape and Back close it. The panel shows what the record says and its fields first, then entities, relations by name, near-duplicates, evidence and references, then scope, type, state, dates and source, and the earlier versions. A reference is shown as text; the browser never opens or fetches it.

## Server status

The section on Home, a sign in the header and `Server` in Ctrl+K open the details beside any page (`?server` in the address): the server and the health of its parts, the store, what can be reached and whether with a token, the embeddings, and the settings with where each comes from, those that are not the default first.

| Home says | It means |
|---|---|
| `Embeddings up to date` | Every record is embedded. |
| `Nothing to embed yet` | The store has no records to embed. |
| `Embeddings: 5 waiting` | Five records are about to be embedded. |
| `Embeddings being redone` | The model or its settings changed, or somebody asked for it; until it is done, search by meaning is incomplete. |
| `Embeddings: 3 failed` | Three records could not be embedded. `Needs attention` lists them. |
| `Embeddings: no answer` | The endpoint does not answer; records wait and search goes by words only. |
| `Embeddings: errors` | The endpoint answers with an error, which stands below. |
| `Embeddings switched off` | No endpoint is configured. |
| `memi does not answer` | The values are the last ones, from the time below. |

The header says `Embeddings down` while the last request to the endpoint failed, and nothing while all is well. The server does not record when failures began, so the page says when an embedding last succeeded. The status is read every 15 seconds, at once after a reconnect, and not while the tab is hidden.

## Search

Without a query, Search lists the records of the chosen scopes, the newest change first. With one, it ranks them as `recall` does, by words and by meaning, which sends the query to the embedding endpoint.

- **Filters**: a type or kind, the fields of a chosen type, an entity, a topic, a state. Each field has a control that fits it: accepted values to tick, entities to pick by name, a range for days and numbers, the exact value for a text; `not set` finds records without one. A chosen type or kind, or without one a state, is part of the address, so Back takes it away and a reload keeps it. The filters in effect stand above the list, each with its own `Remove`.
- **Why here**: what the words, the meaning, the names, the importance, the use and a pin add to a result's score. `Numbers` shows the server's ranks, scores and weights. `none` means that a signal did not take part, which is not the same as 0. When the embedding endpoint is unavailable, Search says that it went by words only, and why.
- **Connected with these results**: records that did not match but are related to one that did. They have no rank.
- **Scopes**: finds a scope by part of its name and groups those that share the part before a colon. A chosen group is sent as a pattern, so scopes added to it later are included.

The links under `Needs attention` on Home open Search with a check: `Incomplete` names the missing fields and the values that were not accepted, `Changed evidence` the source that changed, `Not embedded` the error, and `Near-duplicates` puts records side by side with how alike they are.

## Views and tables

- **A view** is called by the first sentence of its description. Its parameters are a form; while one is missing, the page offers what can be chosen. The rows have the view's columns and its order. `Pin` puts it on Home.
- **Every type has a table**, with or without a view: a column for each field that has a value somewhere or is required. A heading sorts. Fields that do not fit are named below the table and shown on request. `Missing` is a required field without a value, `not accepted` a value the type refused, `–` a field that is not set. `Search in these` takes the filters to Search. On a phone each record is a line.
- **Definitions** lists every package with its version, bindings, kinds, types, entity types, relations and views, one line each: name, description, and how many records or entities the store has, which leads to their list. What is not used is grey. `12 typed` beside a kind are records with a type; they are in the tables of their types, which the opened kind names. Relations stand below what they connect. A line with a chevron opens in place and shows the rest, such as the fields of a type or the query of a view. The filter opens what it finds only there. The page is found from any table or view, whose link opens the entry.

## Entity

The page of an entity shows what is known about it, its current records by type, its relations with role and time, what happened, what needs checking, and the views that take it, each with the entity filled in. A relation that comes from a record links to it. Back finds the page as it was left.

## Graph

- **Opening**: the types, kinds and entity types of the store as badges with their counts, joined by lines that name the field or relation. A type that is one entity by definition shares a badge with its entity type. What does not fit is counted beside the picture and can be opened there. Without entities, topics that share records are shown, without topics the scopes; `Types`, `Topics` and `Scopes` switch. A store without types has `Kinds` instead. In a narrow picture a line that has no room for its name shows none.
- **A type**: its connections in the picture, its most connected members beside it, and a link to all its records in Search. Of entities the panel lists all: the first eight, then `124 more` opens the rest in place, 100 at a time. The number in a row is what the entity is connected with. Entities that only records mention that are not current come last, in grey. A type that shares its badge with an entity type says what each number counts, such as `65 records, 73 entities`, and leads to both. The address of the entity type opens the same badge.
- **A record or entity**: what it is connected with, by field, relation and mention, with direction and name. Near-duplicates have dotted lines. The most connected neighbours come first, the rest is counted and can be opened. A missing target says `Unavailable`. These groups have current records only. What is expired, superseded, invalidated or inactive has a dashed node for each state, such as `5 expired`; it opens a list beside the picture with how each record is connected and what replaced it, when it ran out or why it was invalidated. The list loads what the graph's limit of 100 cut. Forgotten records do not appear.

The path above the picture leads back, as does Back. Drag to pan or to move a badge, scroll or use the buttons to zoom, `Fit` to see everything. Every badge and row can be reached with Tab and opened with Enter. `Scopes` limits the picture to some scopes.

## Map

Every record with an embedding is a point; records that say something alike are close together. `PCA` keeps the large distances, `UMAP` keeps neighbours together and is worked out in the browser. Points are coloured by kind or type, scope or state; a click in the legend singles a group out. Names on the map are words that are frequent there among the current records and rare elsewhere, taken from what people wrote: titles and texts, topics and the names of entities. A place that no such word sets apart has no name. More names appear as you zoom in, and `Labels` hides them. Records that are not current are hidden: a switch such as `292 not current` shows them as hollow points, and nothing else moves. With `States`, or when a hidden record matches the last search, the legend says so and offers to show them. Forgotten records are never on the Map. The last search is ringed, and with `PCA` its own place is shown.

Drag to pan, scroll or use the buttons to zoom, `Fit all` to see everything. With the keyboard, Shift and an arrow key go to the next record and Enter opens it. `Live` off keeps the map as it is while the store changes, and says how many changes wait, also those made while another page was open. New records take a place beside the old ones; `Lay out anew` works all places out again. Projection, colours and the three switches are kept in the browser (`localStorage`, keys `memi.map.*`).

## Context

What an agent would receive from `context` for a task, some scopes and a number of characters (4000 unless you say otherwise); without a task, what it receives at the start of a session. The task is sent to the embedding endpoint like a search.

- **What the agent reads**: the exact text, and beside each line its record and why it is there. `Copy` copies the text.
- **What does not fit**: pinned records first, then the others, with the number of characters that would hold them. `Use` takes that number.
- Above them: how full the size is, insights left out because their evidence has changed, and whether the search went by words only.

## Activity

The last 200 changes, then new ones as they happen, one line per event: when, what happened, to which record or entity, in which scope. An import is one line for each scope and each thousand records. `Scopes`, `Types` (`Kinds` in a store without types) and `Changes` limit the list. `Background work` adds embedding and near-duplicate events.

New lines wait while the pointer is on the list or you have scrolled down, and always on a touch screen; `12 new` shows them. `Connected` becomes `Disconnected, trying again` when the connection is lost. Afterwards the list goes on where it stopped; when too much has happened in between, it starts anew and says from when on changes may be missing.

## Live updates

Queries, filters and the parameters of a view stay in the tab's memory: Back and Forward find them, a reload does not. They are neither in the address nor in the browser's storage.

Every page follows the store over one connection; Activity opens a second one while its list is limited. Changes are collected, so a burst causes few reads. A list does not move while the pointer or the keyboard focus is on it or on a list above or below it; it says how many changes wait. A touch screen has no pointer that rests on a list, so there changes always wait until you ask for them. A tab hidden for a minute gives its connection back, as does one opened in the background, and catches up when it is shown.

## Views and structured records

Packages add kinds, typed records and views. A view is a saved question; the UI and an agent ask it with the same `query` and get the same rows in the same order. `POST /ui/api/query` answers the request below as `memi query` does, without recording usage:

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

## Build

The default build embeds the UI in the binary; nothing else is needed at run time. `cargo install memi --locked` uses the finished UI shipped in the crate, without Node or npm.

In a checkout, `cargo build` builds the UI from `web/ui`; it never picks up a leftover `web/ui/dist`. It runs `npm ci` when `node_modules` is missing or `package-lock.json` changes, then `npm run build`. Changes to `web/ui/src`, `web/ui/static` or other UI inputs are picked up by the next `cargo build`. To override the UI in either kind of build, set `MEMI_UI_DIST` to a directory containing `index.html`. The Nix and Docker builds do this with a separately built UI.

From a clean checkout, `scripts/package-crate.sh` uses Node.js 24 and npm to build a fresh UI, runs Cargo's package verification and prints the path to the `.crate` file. It also needs Git and jq and does not publish anything.

The finished UI serves its third-party license notices at `/assets/licenses.md`.

The build gzip-compresses compressible assets before embedding them. The server sends them with `Content-Encoding: gzip` to clients that accept gzip and uncompressed to the others, and revalidates with `ETag`.

`cargo build --no-default-features` omits the UI and needs no Node. The `--ui` flags still parse, but enabling the UI then fails with `invalid_config`.

## Develop and review

The UI is a static SvelteKit build with Bits UI. The dev server shows the store of a running memi, by default the one on port 3040:

```sh
npm --prefix web/ui ci
MEMI_UI_SERVER=http://127.0.0.1:3040 npm --prefix web/ui run dev
```

It prints its address and reloads what you edit. To open it from another machine, add `-- --host 0.0.0.0`; it has no login either.

```sh
npm --prefix web/ui run check
npm --prefix web/ui run test
npm --prefix web/ui run test:e2e
```

`check` runs the type checker and `test` runs vitest. `test:e2e` runs Playwright in Chromium (`chromium` on `PATH`, or set `MEMI_UI_CHROMIUM`). Each test gets a server of its own with a temporary home, a fake embedding endpoint and a free port; it never touches your own server. The frontend and a test fixture are built in `target/e2e`. Playwright is not part of CI.
