# Web UI

![The Home page of the web UI: what changed since the last visit, the state of the server, what needs attention and how many records there are](../images/home.png)

The web UI shows what a store holds, what changed and how things are connected. It only reads: it changes nothing. It is part of the program: you need no Node.js, not even to install the crate. ([Development](../development.md#how-the-ui-gets-into-the-binary) explains the build.) **It has no login.** Kinds, types, fields, relations and views come from the store, so a new package shows up without a reload.

## Start it

The UI is off by default. This runs the server in the foreground with the UI, at `http://127.0.0.1:3040`:

```sh
memi serve --ui
```

Or in the background:

```sh
memi server start --ui
memi server status
memi config show
memi server restart
memi server restart --ui --http-host 127.0.0.1 --http-port 0
memi server stop
```

- `memi server status` has the address in `ui.url`. Open that one.
- `memi config show` says for `server.ui`, `ui_hosts`, `http_host` and `http_port` where each value comes from. It shows the port you asked for; `0` asks for a free one.
- `memi server restart` keeps explicit server flags unless you override them one by one. You do not need to repeat `--ui` to change the port. `--timeout` applies only to the current command. `memi server restart --ui=false` turns the UI off.
- If the port is taken, the start fails with `invalid_config` and names the address and the settings.

To have the UI always, put this into [`config.toml`](settings.md):

```toml
[server]
ui = true
```

Then run `memi server restart` to reread the file. An explicit `--ui` or `--ui=false` from the previous launch still takes precedence, as does `MEMI_UI` in the restart command's environment when no UI flag is set. See [Settings](settings.md).

The UI needs the HTTP listener, so `ui = true` with `http = false` is an error. It works without MCP and without the API.

## Who can see it

By default only your own machine can reach the UI. With another address, such as `--http-host 0.0.0.0`, **everybody who reaches the port can read every memory** the server gives access to:

- text, metadata, history, use and the change feed,
- the server's status: paths, process ID, options and settings, without secrets.

The UI accepts `Host` and, if sent, `Origin` only for `localhost`, loopback addresses (`127.0.0.0/8` or `::1`), a specific `http_host`, and names you add to `[server] ui_hosts`. Case and port do not matter. `0.0.0.0` and `::` are addresses to listen on, not names accepted by default.

If you open the page under another name, including through a proxy that passes the original `Host`, add the name to [`ui_hosts`](settings.md#the-server) without a scheme or port, and restart memi:

```toml
[server]
ui_hosts = ["memi.example.org"]
```

This protects against websites whose names point at your memi; it is not a login. Anyone who can reach the port can send an allowed name, read the memory the server exposes, and search using your embedding service. MCP and API tokens do not protect the UI. Keep `http_host` on loopback and use a proxy with a login or an [SSH tunnel](server.md#ssh-tunnels) for access from another machine.

The Privacy boxes keep nobody out: they filter broad reads, not access. Text copied into a normal scope is still visible.

## On every page

- **Find anything**: Ctrl+K, or Cmd+K on macOS, finds records, things, types, views and pages. It searches by words only, so what you type is not sent to the embedding service. `All records for “…”` takes the words to Search. `first 6 of 130` means that more match. Enter opens the first result.
- **A record** opens in a panel: first what it says and its fields, then things, relations, near-duplicates and evidence, then scope, type, state, dates, source and earlier versions. See [Expired and forgotten records](#expired-and-forgotten-records). Its address (`?record=ID`) can be shared. Escape and Back close it. References are shown as text and never opened.
- **Names**: a record is called by its summary. Without one, by its first required text field, the fields that identify it, its text, or the first field that says something. If its type limits the summary and memi shortened it, the shortened summary is the name.
- **Colours and letters** stand for types, kinds and entity types. They are the same on every page. With more types than colours, a colour is used twice, with another letter. `untyped` stands beside a kind that has the name of a type.
- **Times** are in your time zone. Exactly midnight UTC is a date without a time.
- **Theme**: Auto, Light or Dark. Auto follows your system.
- **Privacy** (beside Theme): neither box shows `normal`; **Show private** includes normal and private; **Show confidential** checks both and includes all three levels. The button highlights when either box is checked. The setting applies to every page in this tab, including Activity. Reloading keeps it; new and duplicated tabs start at normal. It never changes a stored scope level.

Higher-level scopes and records are labeled when shown. A dot on **Privacy** means that the page left out scopes. Open it to see how many of each level, and click **Show them** to raise the tab to the highest level listed. Home says the same in a row below its search. Deliberately picking one allowed scope includes just that scope above the tab's level; All, groups and restored pins do not opt in. A deliberate open by known ID can show that record, not its excluded neighbours. Changing the tab level or a stored scope level refreshes results and live subscriptions; it cannot take back data already seen. See [Scope privacy](records.md#scope-privacy).

## Home

| Part | Shows |
| --- | --- |
| Since your last visit | What happened to which record, in groups by scope, or by type if there is one scope. A visit ends when the UI was closed or hidden for half an hour. |
| Needs attention | Records that are not embedded, have changed evidence, are incomplete, or are nearly the same as others. An incomplete record lacks a required field or has a value that was refused. It is live, and not wrong because of that. `100+` means at least so many. |
| Records | How many live records each type and kind has, and how many are in other states |
| Server | Whether it runs, how the embeddings are, version and size. It opens the details. |
| Pinned views | The first rows of the views you pinned |

The list of changes starts with the last 200 events. If that is not enough, it says from when on it is complete.

### What the server section says

| Home says | It means |
| --- | --- |
| `Embeddings up to date` | Every record is embedded |
| `Nothing to embed yet` | The store has no records to embed |
| `Nothing to embed`, `3 left out by their type` | All records have a type that is not embedded. This is not a failure. |
| `Embeddings: 5 waiting` | Five records are about to be embedded |
| `Embeddings being redone` | The model or its settings changed, or somebody asked for it. Until it is done, search by meaning is incomplete. |
| `Embeddings: 3 failed` | Three records could not be embedded. `Needs attention` lists them. |
| `Embeddings: no answer` | The service does not answer. Records wait, and search goes by words only. |
| `Embeddings: errors` | The service answers with the error shown below |
| `Embeddings switched off` | No service is set |
| `memi does not answer` | The values are the last ones, from the time shown |

The header says `Embeddings down` while the last request failed. The status is read every 15 seconds while the page is visible. `Server` in Ctrl+K, or `?server` in the address, opens the details on any page: the parts of the server, the store, what can be reached and whether with a token, and the settings with their sources. `Left out` counts the live records whose type is not embedded. They are not part of `Embedded`, `Waiting` or `Failed`. Below the number are the types that are not embedded.

## Search

Without a question, Search lists records, the last changed first. With one, it ranks them like [`recall`](retrieval.md), by words and by meaning, and sends the question to the embedding service.

- **Filters**: type or kind, the fields of a type, a thing, a topic, a state. Each field has a fitting control, and `not set` finds records without a value. The type or kind is part of the address.
- **Why here** shows what the words, the meaning, the names, importance, use and a pin add to the score. `Numbers` has the values. `none` means that a signal took no part, which is not the same as 0.
- **Types that are not embedded** are found by their words. If you search in one, the page says so once. `Why here` tells such a record from one that still waits for its embedding.
- **Connected with these results** lists records that did not match but are related to one that did.
- **Scopes** groups scopes that have the same part before a colon. A chosen group also takes in scopes that come later.

The links under `Needs attention` on Home open Search with the reason beside each record: the missing fields, the source that changed, the error, or the records that are alike.

### Expired and forgotten records

Choose `Expired` or `Forgotten` under `State`. Each row says its state in words. An expired record that its type would forget also says why it is still there:

| Row | Means |
| --- | --- |
| `waiting to be forgotten` | The time its type sets has not passed |
| `waiting for a lasting link` | Its type forgets it only while a live record without an end points to it |
| `Waiting for a lasting link: an existing link is more private than this record.` | A record in a more private scope points to it, which does not count. Only a reader who may see both is told, and the page does not name the link. |
| `kept by its pin` | It is pinned |
| `managed outside memi` | A synced source manages it, or it has an external authority |

Open the record for the rest:

- `Expires` has the date and who set it: `set by its type` or `set manually`. `Never, set manually` means that somebody ruled out an end.
- `Forgetting` has the reason from the row in full.
- `Forgotten` has the time, and `by its type` or `manually`.
- `Embedding` says for a forgotten record whether its embedding is still stored. For a live one it says that the embedding is still to come, or that the type has none.
- `Evidence` of another record lists a forgotten source as `Forgotten record` without its text; click it to read it. A source that ended because of its type still counts as evidence, so the page reports no problem.
- `Restore it with` has the command for this record, `memi maintenance restore <id>`, to copy. The page does not run it.

A record opened beside Search or a table keeps to the scopes chosen there: links, evidence and reasons from other scopes are not shown. If you leave out the scope of the record itself, the panel says so instead of showing it.

Words typed into Search narrow the list of forgotten records. They are not ranked, and nothing goes to the embedding service. Apart from that list and the record you open, no page reads forgotten records.

## Views and tables

- **A view** is a saved question, called by the first sentence of its description. Its parameters are a form. `Pin` puts it on Home.
- **A table** exists for every type, with a column for each field that has a value or is required. A heading sorts. Fields that do not fit are named below. `Missing` is a required field without a value, `not accepted` a refused value, and `–` a field that is not set. `Search in these` takes the filters to Search.
- **Packages** stand above the tables, and each leads to the page Packages. That page lists them all with their version, their scopes and their kinds, types, entity types, relations and views, and how often each is used. Unused ones are grey. An opened type shows its fields and, below them, the [settings](packages.md) it has, by their names in the package file, such as `expire.when` or `limits.summary`. A setting that is not listed is not set. `embed` `no` means that the type is never embedded; `forget.drop_embedding` means that its records are, until they are forgotten. The page cannot apply, preview or change settings. `12 typed` beside a kind are records that have a type; you find them in the table of that type. A line with an arrow opens in place. `Get ready-made packages` leads to [files you can download](../packages/README.md) on GitHub. Nothing is asked of GitHub before you click, and the pages install nothing.

## Entity

A page about one thing: what is known about it, its records by type, its relations with role and time, what happened, what needs a look, and the views that fit it, already filled in.

## Graph

- **At first** it shows the types, kinds and entity types of the store with their counts. The lines have the name of the field or relation. A type that always stands for one thing shares a badge with the type of that thing. In a store without things you see topics, and without topics the scopes. `Types`, `Topics` and `Scopes` switch between them.
- **A type** shows what it is connected with, and beside it its most connected members. The number in a row is how many connections there are. Things that only old records mention come last, in grey.
- **A record or a thing** shows its neighbours by field, relation and mention, with direction. Near-duplicates have dotted lines. Records that are not current stand apart, one dashed node for each state, such as `5 expired`; it opens a list with the reasons.

What does not fit is counted and can be opened, 100 at a time. A target that is gone says `Unavailable`. Forgotten records do not appear. Drag to move, scroll to zoom, `Fit` to see everything. Tab and Enter reach every badge. The path above the picture and Back lead back.

## Map

![The Map: records as points, with names such as payment, planning and prices on the regions](../images/map.png)

Every embedded record is a point, and records that say similar things are close together. The Map needs an [embedding service](embeddings.md).

| Control | Does |
| --- | --- |
| `PCA`, `UMAP` | `PCA` keeps the large distances. `UMAP` keeps neighbours together and is computed in your browser. |
| `Types`, `Scopes`, `States` | What the colours mean. A click on an entry shows only that one. |
| `Labels` | Names on the map: words that are frequent there and rare elsewhere. Zoom in for more. A place without such a word has no name. |
| `Live` | Off keeps the map still while the store changes, and counts what waits |
| `2 not current` | Shows records that are not live as hollow points |
| `Lay out anew` | Works out all places again. New records otherwise get a place beside the old ones. |

- The last search is marked with rings. With `PCA` it has a place of its own. If a hidden record matches, the legend says so.
- Drag to move, scroll to zoom, `Fit all` to see everything. Shift and an arrow key go to the next record, Enter opens it.
- Forgotten records are never on the Map. Neither are records whose type is not embedded; the legend says how many and which type.

## Context

![The Context page: the text an agent gets for the task "add gift wrapping to the basket", line by line, with the record behind each line](../images/context.png)

What an agent gets from `context` for a task, some scopes and a number of characters (4000 at first). Without a task, it is what an agent gets at the start of a session. The task is sent to the embedding service, like a search.

- **What the agent reads** is the exact text, with the record and the reason beside each line. `Copy` copies it.
- **What does not fit** is listed below, pinned records first. `Use` takes the size that would hold everything.
- Above them you see how full it is, which insights are left out because their evidence changed, and whether the search went by words only.

## Activity

The last 200 changes, and new ones as they happen: when, what, which record, which scope. An import is one line for each scope and each thousand records. `Scopes`, `Types` and `Changes` narrow the list. `Background work` adds embeddings and near-duplicates.

When memi forgets records because their type says so, each step is one line, such as `forgotten by type`, `37 records`. It counts the records you can see at your privacy level and leads to the forgotten ones in Search. A step is at most 100 records of one scope. Home counts a step of several records on one line too.

New lines wait while the pointer is on the list, while you have scrolled down, and always on a touch screen; `12 new` shows them. If the connection breaks, the list says so and goes on where it stopped. If it cannot, it says from when on changes may be missing.

## Views and structured records

The UI and an agent ask a view with the same `query` and get the same rows in the same order. `POST /ui/api/query` answers this request as `memi query` does:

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

To apply a package, change a record or save a view, use the command line or MCP. The UI never edits.

## Live updates

- Every page follows the store over one connection; Activity uses a second one while its list is limited.
- A list does not move while the pointer or the focus is on it. It says how many changes wait. On a touch screen, changes always wait until you ask for them.
- A tab that is hidden for a minute gives its connection back, and catches up later.

### What the browser keeps

What you type into searches, filters and views stays in the tab: Back finds it, a reload does not. It is not in the address or in storage. The browser stores (`localStorage`) only the theme (`memi.theme`), your last visit (`memi.visit`), pinned views (`memi.pins`) and the switches of the Map (`memi.map.*`).

## Requests

The page is at `/`, its files at `/assets/`, its data at `/ui/api/<operation>`. The UI can use only these reads; everything else is 404. Only the panel of a record sends `include_forgotten: true`, for the one ID that is open. Beside Search or a table it also sends the chosen `scopes` and `exclude_scopes`. None of them records use, so looking at a record does not make it stronger. The browser never talks to the embedding service itself.

- The same as the commands: `stats`, `catalog`, `query`, `get`, `history`, `recall`, `context`, `graph`, `entity.list`, `entity.show`, `embeddings.status`, `server.status`.
- The UI's own, below. They may change with the page, so scripts should use the command line. All respect the allowed scopes. `scopes` takes names and patterns; without it, it means every allowed scope.

`get`, `records` and the `memories` of `graph` can add `forget_wait_detail` to a record. It is optional and has one value, `privacy`. It is there only when all of this is true:

- The record has `forget_wait: link`.
- A link from a lasting record would let it go, if the scope of that record or of the link were not more private than the record.
- Both scopes are allowed by the server, within the `privacy` of the request and among its `scopes` without its `exclude_scopes`. To name a scope does not raise the level.

Otherwise the field is absent, and nothing says that something was left out. It never names or counts links, records or scopes. `query` has the field too, but as on the command line its `scopes` only choose the records and do not limit the reason.

| `POST /ui/api/…` | Takes | Returns |
| --- | --- | --- |
| `map` | | Places for the Map: a row for each record that has a vector and is not forgotten, with scope, kind, type and state, and the words for the names |
| `overview` | `scopes`, `topic` | Live records by scope, kind and type, things by type, topics, connections between these groups, and the most connected members |
| `entities` | `type`, `match`, `keys`, `scopes`, `order`, `limit`, `cursor` | Things as in `memi entity list`, by number of live records, or by `connections` |
| `records` | As `query` | The same as `query`, but the last changed first, unless the request has an order or a view |
| `search` | As `recall`, and `type`, `where`, `untyped`, one `state` | The ranking of `recall` among these records, with explanations |
| `tally` | `scopes`, the filters of `query`, `type`, `where`, `untyped` | How many live records match, by type and kind. With a `type`, how many have a value in each field. |
| `failed` | `offset` | Up to 100 IDs of records that could not be embedded, the last first, and the `total` |
| `changes` | `entity`, `limit`, `before` | What happened to a thing and its records, the newest first. `before` is the number of the last event you have. |
| `relations` | `entity`, `limit`, `offset` | All relations of a thing with the other ends, and the `total` |

`limit` is 1 to 100. The default is 10 for `search`, 20 for `records` and 50 for the others.

**`overview`** has lists as `{items, total}`, the largest first. Only pairs of topics are cut, to the 100 strongest; `topic` adds all pairs of one, and `total` counts the cut ones too. `via` says what a connection is: `field`, `relation`, `derived` or `mention`. `identity_field` marks a type whose records each stand for one thing of one entity type. `past` marks a member that only old records mention.

**`entities`** counts current records in `live` and those in other states in `not_live`, without forgotten ones. `keys` asks for exactly these. With `order` `connections`, the rows look like the members in `overview`, and those marked `past` come last.

**`GET /ui/api/activity`** is a stream of server-sent events. It takes `last` (0 to 200, default 200), `kind`, `scope`, `type`, `untyped` and `technical` in the address; `kind`, `scope`, `type` and `untyped` can be repeated.

- The first event, `recent`, has the last changes. Each later change is an event of its own, with the current summary of its records.
- `type` keeps events of records of that type, `untyped` those of records of that kind without a type. Embedding and near-duplicate events come only with `technical=true` or when their kind is named.
- With `Last-Event-ID`, a reconnect goes on where it stopped. If the history does not reach back so far, a new `recent` with `expired` true replaces the list.

`overview` and `activity` add `fields` and a short `text` to a typed record whose summary nobody wrote. The page makes a title from them.
