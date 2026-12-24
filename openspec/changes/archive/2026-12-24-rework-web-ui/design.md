# Design

Nothing here is carried over from the upstream knowledge layer.

## The page knows the engine, the store knows the rest

The page's vocabulary is: scopes, records, kinds, types, fields and field types, states, versions, evidence, entities, relations, views, events, embeddings and near-duplicates. `catalog` supplies names, descriptions, accepted values, columns and parameters. `overview` supplies what is in use. Neither repeats the other.

A test installs a package of invented names (`tests/fixtures/unfamiliar.toml`) into a running store and visits every page. That test, not a review, keeps the rule.

**Colours and letters.** A record is marked by its type, or by its kind when it has no type; an entity by its entity type. Names are taken from the whole catalog, not from the page's rows, so all pages agree. Kinds and types come first, because they mark the records, then entity types, each in name order. A name prefers the palette slot given by a hash of the name and takes the next free one if it is taken; when all ten are used they are shared. Up to ten kinds and types therefore never share a colour, entity types never change the colour of a record, and a new package can move the colour only of a name it collides with. The letter is the name's first, or its first two when another name of the same colour has the same one. Name and letter always accompany the colour.

**Titles.** The engine's automatic summary of a typed record is its rendering (`name: … status: …`), which is no title. The type's definition decides instead (`web/ui/src/lib/title.ts`, the only place). Shared operations return whole records, from which the page sees whether the summary is automatic. `overview` and `activity` return only summaries, so they add `fields` and `text` for these records (`src/ui/title.rs`). CLI and MCP answers do not change.

**A type that is an entity.** `overview` gives `identity_field` for a `current` type whose identity is exactly one entity field that accepts one entity type. The graph may then draw the type and that entity type as one node. It has two numbers, because an entity can have no record or several, so the panel names both. `groupAt` in `web/ui/src/lib/graph/shape.ts` reads the address, so that every link and bookmark to the entity type finds the node. The engine's definition decides this, not a name.

**What is not current.** That is every state but `live`. `notCurrent` in `web/ui/src/lib/filters.ts` has the order and the words of the states for Home, the Graph's nodes and its panel. The Graph's numbers come from `entities`, because `graph` stops at 100 nodes; around a record they are counted from its links. The chain of replacements is followed when its list is opened.

**Controls.** Buttons, selects, pickers and the small fields beside them share one quiet border. It is weaker than the 3:1 that WCAG 1.4.11 asks of what identifies a control, and need not carry that: the text and the chevron identify a select, the label or placeholder a small field, and these keep their contrast. Only the large search fields, which stand alone, have the stronger border.

**Definitions.** The numbers come from `overview`, which lists every group. A kind's list has its untyped records, so its typed ones lead to the tables of their types.

## Reads

All are in `src/ui/`, resolve scopes through the server's policy, run in one read transaction and record nothing. They are routes of the UI, not operations: the CLI, MCP and their schemas do not change.

- **`POST /ui/api/overview`** `{scopes[]}`. Counts, connections and most connected members. Every group is listed, or a page could not lead to it. Pairs of topics grow much faster than the store (3500 pairs of 700 topics in one), and every page reads the overview, so these are cut to the strongest 100, and the Graph asks with `topic` for all pairs of the open one. The order of members is one function, which `entities` uses with `order: connections`, so its pages go on where the overview stops.
- **`POST /ui/api/entities`** `{type[], match, keys[], scopes[], limit, cursor}`. One grouped query ordered by live records. `not_live` counts the other states of the entities on the page. `entity.list` stays ordered by key, because a parameter there would change the CLI and MCP.
- **`GET /ui/api/activity`** `?last&kind&scope&type&untyped&technical`. The stored feed's last matching events in one frame, then live events. The first frame carries the feed position its snapshot was read at as the SSE ID, and following starts there, so nothing falls between the two or comes twice. A reconnect with a retained `Last-Event-ID` continues; an expired or unknown one gets a new first frame marked `expired`, which replaces the list. The visibility rule is the feed's own (`visible_event` in `src/ops/feed.rs`).
- **`POST /ui/api/map`** rows also carry `type`.
- **`POST /ui/api/records`** is `query` in the order of the last change, which `query` does not have and a list that follows a store needs. `QueryRequest` has an internal `by_change` for it, which no request can set and no schema shows. The cursor of such a page belongs to this order.
- **`POST /ui/api/search`** is `recall` among the records of one type, state or set of conditions, because `recall` has no such filter and filtering its first 100 results would lose matches. `recall` itself calls the same function with an empty `Narrow` (`src/ops/query.rs`).
- **`POST /ui/api/tally`** counts what a filter matches: `query` pages and does not count.
- **`POST /ui/api/failed`** names the records `embeddings.status` only counts.
- **`POST /ui/api/changes`** and **`POST /ui/api/relations`** page through what concerns one entity. The feed filters by kind and scope only, and `graph` stops at 100 nodes. Both use the feed's and the graph's own visibility rules (`visible_event`, `relations_of`).

`tests/mcp.rs` (`additions_for_the_ui_stay_out_of_the_tools`) holds that the MCP tools neither show nor accept the internal additions.

`activity` covers all that `GET /ui/api/events` did, so the page needs one stream and `events` went with the React UI.

## Live updates

One stream per page, shared by its parts. Events are collected for a short time, so a burst causes one read, not hundreds. Then only the reads behind what is on screen are repeated. A list that would change shape under the pointer or the keyboard focus shows how many changes wait and applies them on request, or when the pointer leaves. Lists that stand above each other hold still together (`web/ui/src/lib/hold.svelte.ts`), or the upper would push the lower away. A page in a background tab reads once, when it is shown again.

The status of the server is one read, `server.status`, which contains that of the embeddings. No event reports it, so `web/ui/src/lib/status/status.svelte.ts` asks every 15 seconds for the whole tab. The words for each state are chosen in `says.ts` beside it, the only place.

Home's "since your last visit" is the `recent` frame cut at a time kept in the browser, one line per record. No read exists for it. `covers_from` and the length of the frame say whether the 200 events reach back far enough.

Activity shows the same stream as the other pages. Only while its list is limited does it open one of its own, because the last 200 events that pass a filter are not among the last 200 of all. After a break the page joins the first frame of the new stream to what it has (`web/ui/src/lib/activity/join.ts`).

## Map

The server projects to three components and the page draws two. Labels are the words that set a dense region apart from the rest, taken from titles, text values, topics and names of entities (`src/ui/map_terms.rs`), found at four scales; zooming in shows the finer ones (`web/ui/src/lib/map/regions.ts`). UMAP runs in a worker with `umap-js` and a fixed seed, so the same records give the same picture. A new record takes a place among its nearest neighbours instead of moving all others; `Lay out anew` works the layout out again. Scopes and states get their marks by the same rule as types. Records that are not current are always part of the layout, so showing them moves nothing; regions and names are those of the current records, shown or not. The legend offers the switch where a hidden record would be missed, instead of turning it on by itself.

## Context

The page asks twice: once with the chosen size and once with room for everything. The difference is what did not fit, in the order the engine would have taken it, and the lengths of the lines give the size that would hold the pinned records or all. `context` itself only says that something was cut, and a new field there would change the CLI and MCP.

## Addresses

Hash routing, because the server serves one page and the address then never reaches it. Page, record, entity and view are in the address. Query text and parameter values are not: they stay in the page's memory and survive Back and Forward, not a reload.

## Order of work

1. Server reads and this change. The React UI stays as it is.
2. The look, decided on the test stores: an empty store, plain notes, and a layout nobody here designed.
3. The SvelteKit UI replaces `web/ui`, and `events` is removed. Foundation, Home and Graph come first, then Search, Views, definitions and entities, then Map, Context and Activity.
