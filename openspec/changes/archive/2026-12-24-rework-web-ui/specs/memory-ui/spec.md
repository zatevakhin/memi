## ADDED Requirements

### Requirement: The UI takes every name from the open store

The UI SHALL know only the engine's own concepts. Kinds, types, fields, accepted values, entity types, relations, views, their names and their descriptions SHALL come from the catalog and data of the open store, `core` included. A package with names nobody has seen, installed into a running store, SHALL be usable on every page and in every filter, legend and panel without a change to the UI. Package text SHALL be shown as text, never as markup.

#### Scenario: A package installed into a running store works everywhere
- **WHEN** a page is open, `tests/fixtures/unfamiliar.toml` is applied and bound, and records of its types, entities and relations are written
- **THEN** without a reload or a new build its types and kinds are listed on Home, filter Search, have tables and forms under Views, appear in the Graph, the Map legend, Activity and the detail panel with their own names, marks and descriptions, and its markup is shown as text

#### Scenario: A store of plain notes
- **WHEN** a store holds only untyped records of `core` kinds in scopes without colons
- **THEN** every page is usable, no page asks for a package, and no heading, legend or filter is left empty

### Requirement: Marks come from what the store contains

Each record type, each kind of untyped records and each entity type SHALL have a colour and a letter assigned by one rule from the names in the store's catalog, the same on every page and after a reload, in both themes. No name SHALL have a colour or letter of its own in the code. The colour SHALL never be the only distinction: letter and name SHALL tell apart types that share a colour.

#### Scenario: More types than colours
- **WHEN** a store has more types than the palette has colours
- **THEN** each type has a colour that is not a grey rest group, types that share one differ in their letters, and each legend entry gives colour, letter and name

#### Scenario: Marks agree between pages
- **WHEN** a user sees the same type on Home, Search, Graph, Map and in the detail panel, then reloads
- **THEN** its colour and letter are the same each time

### Requirement: Date-times are in the reader's zone

The UI SHALL show, accept and filter the date-times of fields and parameters in the time zone of the browser. A value at exactly midnight UTC SHALL be shown as its date alone.

#### Scenario: A date-time and a plain date
- **WHEN** a record has one field at 03:30 UTC and one at midnight UTC, and the browser is west of UTC
- **THEN** the first shows the local time on the day before, and the second its date

### Requirement: One rule titles a record

A record SHALL have the same title on every page: the summary somebody wrote or, for a typed record without one, the first of these that has a value: its first required text field, its identity fields, its authored text, another field. The engine's rendering of the fields SHALL NOT be the title of such a record.

#### Scenario: A typed record without a written summary
- **WHEN** records of an unknown type, one with a written summary and one without, are shown on Home, in the Graph, the search and the detail panel
- **THEN** the first is called by its summary and the second by its field, the same in each place

### Requirement: Scope names are opaque

The UI SHALL show scope names as stored. Grouping by the part before the first colon SHALL be display only and SHALL appear only when several scopes share that part. A scope without a colon SHALL be shown at the same level as a group.

#### Scenario: Flat scope names
- **WHEN** a store has only scopes without a colon
- **THEN** no page shows a group, an "ungrouped" label or an empty prefix

### Requirement: Search is reachable from every page

Ctrl+K, or Cmd+K on macOS, SHALL open a search over records, entities, types, views and pages from every page. Choosing a result SHALL open it; closing the search SHALL return the focus. A result of an earlier text SHALL NOT be selectable, here and in every picker; Enter SHALL wait for the answer to what is typed.

#### Scenario: Open an entity from any page
- **WHEN** a user presses Ctrl+K on each page, types part of an entity's name and chooses it with the keyboard
- **THEN** the entity's page opens each time, and Back returns to the page before

#### Scenario: Enter before the answer
- **WHEN** results are shown, a user replaces the text and presses Enter before the new answer is there
- **THEN** nothing opens until it is, and then its first result does

### Requirement: Addresses restore the page

The address SHALL name the page and the open record or server status, entity, type, kind, state or view, so that links, reload, Back and Forward restore them. Query text and parameter values SHALL NOT appear in addresses, browser storage or saved settings.

#### Scenario: Back and Forward follow what was opened
- **WHEN** a user opens a record from Search, an entity from that record, a view from that entity, then goes Back three times and Forward three times
- **THEN** each step restores the page and the open record, and Search still shows its query and results

#### Scenario: Back finds an entity page as it was left
- **WHEN** a user opens more of an entity's records, scrolls down, goes to another page and back
- **THEN** the same records are shown at the same position

#### Scenario: Private input stays in the page
- **WHEN** a user searches, runs a view with parameters and pins that view
- **THEN** neither the query nor a parameter value is in the address, the browser history or browser storage

### Requirement: One detail panel shows a record everywhere

Every page SHALL open a record in the same panel. It SHALL show what the record says and its fields first, then scope, kind, type, state, version and dates, evidence, entities, relations grouped by name, near-duplicates and history, without repeating a text. Its links SHALL lead to records in the same panel and to entity pages. It SHALL stay in view while the page scrolls, Escape and Back SHALL close it, and focus SHALL return to what opened it.

#### Scenario: The same panel from every page
- **WHEN** a user opens the same record from Home, Search, a view, the Graph, an entity page, the Map, Context and Activity
- **THEN** the panel has the same content each time, the page keeps its state, and Escape returns the focus to the opener

#### Scenario: Follow a record's lineage
- **WHEN** a user opens a record that replaced another one, has a relation of a package, an entity and a near-duplicate, follows each and goes Back
- **THEN** each group is named after its relation, each link opens its target, an unavailable target says so, and Back returns to the previous record without recorded usage

### Requirement: Home answers what changed, what is here and what needs attention

Home SHALL offer search; the changes since the last visit, one line per record; the store's own types and kinds with counts of live records, and the number of records in every other state that occurs, each opening its list; what the engine's checks found: incomplete records, changed evidence, failed embeddings and near-duplicates; and the views the user pinned, kept in the browser. Nothing SHALL be pinned or chosen in advance.

#### Scenario: Changes since the last visit
- **WHEN** a user returns after one record was created and changed twice and another one was replaced
- **THEN** Home shows one line for each record with its current summary, type and scope and what happened to it

#### Scenario: More changes than the answer holds
- **WHEN** all 200 events of the activity answer are newer than the last visit
- **THEN** Home says that there are more changes than it shows and from when on the list is complete

#### Scenario: Records that are not current are counted by state
- **WHEN** a store has live, expired, superseded and forgotten records, a user opens the number of superseded ones on Home, reloads and goes Back
- **THEN** Home names each of these states with its number and no other one, Search lists the superseded records before and after the reload, and Back returns to Home

#### Scenario: Home on an empty store
- **WHEN** the store has no records
- **THEN** Home says so and how a first record is written, and shows no zero counters

#### Scenario: Pinned views stay in this browser
- **WHEN** a user pins two views, reloads, and one of them is then removed from its package
- **THEN** both are offered after the reload, and later the missing one says that it is no longer available and can be unpinned

### Requirement: The status of the server is in sight

Home SHALL say in words whether the server runs and for how long, how the embeddings are, and the version and size of the store, in sight without scrolling on a desktop and on a phone. A problem SHALL stand out and say what is wrong and, as far as the server reports it, since when. That the section opens the details SHALL be visible without hovering. The header of every page SHALL say when the page is disconnected or the server reports a problem, and nothing otherwise.

#### Scenario: All is well
- **WHEN** a user opens Home while the server runs and every record is embedded
- **THEN** Home says how long the server has run and that the embeddings are up to date, and the header shows nothing

#### Scenario: The embedding endpoint is down
- **WHEN** the embedding endpoint does not answer
- **THEN** Home says so, how many records wait and when an embedding last succeeded, and the header of every page says `Embeddings down` and opens the details

#### Scenario: Embeddings are switched off
- **WHEN** no embedding endpoint is configured
- **THEN** Home says that embeddings are switched off, and the header shows nothing

### Requirement: Server details open in the panel

The status SHALL open in the panel of records, with an address of its own, from Home, the header and Ctrl+K on every page. It SHALL show what `server.status` reports about the server, the store, access, embeddings and settings in plain words, settings that are not the default first. Paths, addresses and IDs SHALL be copyable.

#### Scenario: Open the server details
- **WHEN** a user opens the details from Home, closes them with Escape, goes Back and reloads
- **THEN** the same details are open again, and Escape had returned the focus to Home's section

### Requirement: The status stays current

The status SHALL be read about every 15 seconds, at once after a reconnect, once for the whole tab and never while the tab is hidden. While the server does not answer, the last values SHALL stay, with the time they are from. A change of state SHALL NOT move what stands below.

#### Scenario: The server stops and starts again
- **WHEN** the server stops while Home is open and starts again
- **THEN** Home says that it does not answer and from when its values are, nothing below moves, and after the start the new running time is shown without a reload

#### Scenario: A hidden tab does not ask
- **WHEN** a tab is hidden for a minute and shown again
- **THEN** it reads no status meanwhile and one when it is shown

### Requirement: Search finds and filters records in one page

Search SHALL list the matching records of the chosen scopes, without a query as an exact, paged list and with a query ranked by `recall`. Its filters SHALL be built from the catalog: kinds, types, and the fields of a chosen type with controls that fit the field types. Why a result ranks where it does SHALL be one action away and SHALL show the server's explanation, absent signals and degraded search. Search SHALL say which filters are active and SHALL NOT drop one silently.

#### Scenario: Filters come from the catalog
- **WHEN** a user chooses a type of an installed package and filters by an enum, a date and an entity field
- **THEN** the accepted values and entities are offered, and the rows are those of `query` with the same conditions, in the server's order and pages

#### Scenario: Why a result ranks here
- **WHEN** a user searches with a query and opens the explanation of a result
- **THEN** it shows the ranks, scores and contributions that `recall` returns for the same request, and tells an absent signal from a contribution of zero

#### Scenario: Search without semantic signals
- **WHEN** the embedding endpoint is unavailable
- **THEN** Search shows the keyword results and says why semantic search did not take part

### Requirement: Every type has a table and every view a form

Views SHALL list the views of the store with their descriptions as headings, and every record type, whether it has a view or not. A type SHALL open as a table of its fields. A view SHALL show the columns it declares, or else the fields that have a value. Its form SHALL be built from its parameters: entities are picked by name from the accepted types, enums from their values, dates from a date control, so that nobody has to type an ID.

#### Scenario: Run a view without knowing a key
- **WHEN** a user opens a view with an entity and a date parameter, types part of the entity's name, picks it and picks a day
- **THEN** the view runs with the entity's canonical key and the day, and the rows link to the records and their entities

#### Scenario: A type without a view
- **WHEN** a type has records and no view
- **THEN** its table shows a column for each declared field and tells missing and rejected values from false and zero

### Requirement: Package definitions have a reference page

A reference page SHALL show each package's version, bindings, kinds, types, entity types, relations and views, as `catalog` returns them for the allowed scopes. Each definition SHALL be one entry with name, description and, where it has any, the number of its records or entities with a link to them. Technical details SHALL show only in an opened entry. Relations SHALL be grouped by what they connect. The other pages SHALL link to it instead of repeating definitions.

#### Scenario: Read a definition
- **WHEN** a user follows a type's name from its table to the reference page and searches there for an accepted value
- **THEN** the type's fields, their types, accepted values, defaults and descriptions are shown, and a package hidden by the scope policy is absent

#### Scenario: Open entries
- **WHEN** a user opens the address of a definition, and then another entry with the keyboard
- **THEN** the first is in sight and open, and both are open in place

#### Scenario: Follow a number
- **WHEN** a user follows the number at the end of a type's or an entity type's line
- **THEN** the list of these records or entities opens, and a definition without any shows 0 and is quiet

### Requirement: Graph opens with the shape of the store

Without a chosen node, Graph SHALL show the store's record types and entity types and how they are connected, each line named after its field or relation, strongest first. What does not fit SHALL be folded, with its count, and SHALL be reachable. A type that is one entity by definition MAY share a node with its entity type. In a store without entities, topics SHALL connect the records; without topics, scopes SHALL be the starting points.

#### Scenario: A store with packages
- **WHEN** a user opens Graph on a store with several types, entity types and relations
- **THEN** it shows them with their counts and the strongest connections named, no two labels overlap, and what is folded is counted and can be opened

#### Scenario: Notes without entities
- **WHEN** a store has untyped records with topics and no entities, and another one has neither
- **THEN** Graph shows the topics and which of them share records in the first, and the scopes in the second

### Requirement: Every number leads to everything it counts

A number of records or entities on Home, in the Graph and in the definitions SHALL lead to a page that shows the same number and gives access to all of them. A list that shows only the first ones SHALL say so and offer the rest. Where a type and an entity type share a node, the panel SHALL say what each number counts and lead to the records and to the entities, and the address of either SHALL open that node.

#### Scenario: Every number leads to everything it counts
- **WHEN** a store has an entity type with 130 members, one with 9, a type that stands for an entity type of which some entities have no record and one has two, 46 topics and three scopes, and a user follows every number on Home, in the definitions and in the three modes of the Graph
- **THEN** each page shows the number it was reached by, and its list can be extended until it has that many entries, each once

#### Scenario: A type and its entity type say what each number counts
- **WHEN** a user opens the address of an entity type that shares its node with a type
- **THEN** that node opens with the number of records and of entities, and the list of entities goes on in one order with one kind of number, those that only records mention that are not current last and set apart

#### Scenario: Lists that show only the first ones say so
- **WHEN** a picker or the search of every page has more matches than it lists
- **THEN** it says how many there are

#### Scenario: A record with more links than one request reads
- **WHEN** a user opens a record with 130 links and asks for the rest of them
- **THEN** all are named, and none is shown as unavailable

### Requirement: Graph leads from a type to its neighbours

Choosing a type SHALL show its most connected members, choosing a member its neighbours, by relation, field and mention, with direction and name. Near-duplicates SHALL be told apart from relations. Every node SHALL be reachable by keyboard, and nodes and lines SHALL be told apart by more than colour. Missing targets SHALL be shown as unavailable.

#### Scenario: From the store to a record
- **WHEN** a user chooses a type, one of its members, a neighbour of that member, and goes Back three times, once with the pointer and once with the keyboard
- **THEN** each step shows the chosen node with its named connections, and Back returns through the same steps to the store

#### Scenario: More neighbours than fit
- **WHEN** a member has more neighbours than the space allows
- **THEN** the shown ones are the most connected, the others are counted per relation or type, and each can be reached

### Requirement: Graph sets apart what is not current

The groups around a record or entity SHALL hold current neighbours only. Each other state that occurs SHALL have one node with its number, after the groups, reachable by keyboard and told apart by more than colour. It SHALL open a list beside the picture that says how each record is connected and what replaced it, when it expired or why it was invalidated. Numbers SHALL be right beyond the limit of the graph, and the list SHALL load the rest on request. Forgotten records SHALL be absent.

#### Scenario: What is not current stands apart from the neighbours
- **WHEN** an entity has a current record, two that were replaced one after the other, an expired, an invalidated and a forgotten one, and a user opens the superseded ones with the keyboard
- **THEN** the only group has the current record, three nodes name the other states with their numbers, the forgotten record is nowhere, and both superseded records link to the current one

#### Scenario: More records in a state than the graph holds
- **WHEN** an entity has 100 current and 160 expired records in two scopes, and a user opens the expired ones, asks for the rest and then chooses one scope
- **THEN** the node says 160, all of them can be listed with their connection, and the number is then that of the scope

### Requirement: An entity has its own page

An entity's page SHALL show its name, key, type, aliases and description, its current records, what happened, what needs checking, its relations with role and validity, and the views that accept its type. Relations derived from records SHALL name those records. Lists SHALL be paged beyond any limit of the Graph, and records of hidden scopes SHALL be absent and uncounted.

#### Scenario: Read about one entity
- **WHEN** a user opens an entity that has current records, events, an incomplete record, a written and a derived relation, and a type that two views accept
- **THEN** each is in its own section, and each view opens with this entity filled in

#### Scenario: Unknown entity
- **WHEN** a user opens the address of an entity that does not exist or is mentioned only in hidden scopes
- **THEN** the page says that it was not found, the same in both cases

### Requirement: Activity opens with recent events

Activity SHALL open with up to 200 recent events that pass its filter, newest first, followed by live ones. Each line SHALL say what happened to which record or entity, with its current summary, type and scope. Events of the engine's own work SHALL be left out unless asked for. Activity SHALL show whether it is connected and SHALL recover by itself after a dropped connection.

#### Scenario: Activity shows what happened before it opened
- **WHEN** a user opens Activity on a store with 300 changes and more technical events than changes, and two more changes follow
- **THEN** it shows the latest 200 changes and then the two new ones, each once

#### Scenario: Activity recovers from a long break
- **WHEN** the connection returns after its cursor has expired
- **THEN** the list is replaced by the current recent events and Activity says that events in between may be missing

### Requirement: Pages stay current without moving under the reader

Every page SHALL follow the store's changes without a reload. A burst of events SHALL be collected, and only what is on screen SHALL be read again. Rows SHALL NOT move while the pointer or the keyboard focus is on them; waiting changes SHALL be counted and applied on request or when the pointer and focus leave.

#### Scenario: A burst of changes
- **WHEN** 300 records are written within a minute while a page is open
- **THEN** the page is current within 5 seconds of the last write, repeats each of its reads at most once every 2 seconds, and stays usable

#### Scenario: A list changes under the pointer
- **WHEN** new records match a list while the pointer is over one of its rows
- **THEN** the row stays where it is, the list says how many changes wait, and shows them when the pointer leaves

### Requirement: Lists on touch screens wait

On a device without hover, changes to a list SHALL always wait behind their count until the reader asks for them, at any scroll position. A row that a new one pushes out of a list that is cut off SHALL NOT be counted as a change of its own.

#### Scenario: New rows wait behind their count
- **WHEN** a record is written while a list that would show it is open on a phone
- **THEN** no row moves, the list says that one change waits, and touching that shows the record

### Requirement: The overview read describes the groups of a store

`POST /ui/api/overview` SHALL return, for the allowed or the given `scopes`: live records per scope, kind and type; entities per type with the records that mention them; topics and the strongest pairs that share records, with a given `topic` all of its pairs; the connections between types, by field, relation, derived relation or mention; and up to 8 most connected members per type. Every group SHALL be listed, and cut pairs SHALL give their total.

#### Scenario: Overview describes a package with unknown names
- **WHEN** a store holds plain notes and records, entities and relations of `tests/fixtures/unfamiliar.toml`
- **THEN** every group is returned under its stored name with its count, each connection names its field or relation and direction, and only the type whose identity is one entity field has an identity field, and a typed member without a written summary carries its valid fields and the start of its authored text

#### Scenario: Overview names the identity field of a type
- **WHEN** the identity of a type is one field that accepts one entity type
- **THEN** the overview names that field for the type and leaves its definition to `catalog`

#### Scenario: Overview lists every group
- **WHEN** a store has 45 types, entity types and topics
- **THEN** all of them and all connections between them are returned, the largest first

#### Scenario: Overview cuts pairs of topics and completes those of one
- **WHEN** topics form 120 pairs and a client asks for the overview without a topic and with one
- **THEN** both answers have the strongest 100 and the number of all pairs, and the second one also has every pair of that topic

#### Scenario: An empty store has an empty overview and activity
- **WHEN** a client reads the overview, entities and activity of a store without records
- **THEN** every list is empty, every total is 0 and the activity stream stays open

### Requirement: The entities read orders entities by use

`POST /ui/api/entities` SHALL return visible entities ordered by live records, most first, filtered by `type`, `scopes`, exact `keys` and a case-insensitive `match` on key, name or alias, a page at a time with the total. It SHALL show the entities `entity.list` shows under the same policy, and count the records of each in every state but live and forgotten.

#### Scenario: Entities count what is not current by state
- **WHEN** an entity has live, expired, superseded, invalidated and forgotten records in two allowed scopes and one hidden scope, and a client asks for it in all scopes and in one
- **THEN** each answer has the number per state in these scopes, without live, forgotten and hidden records and without states that do not occur

#### Scenario: Entities are ordered by use, filtered and paged
- **WHEN** a client pages through entities of different use, then filters by type, scope, keys and part of an alias
- **THEN** pages neither skip nor repeat an entity, the order follows the number of live records, and each filter returns only its matches with their total

### Requirement: The entities read goes on where the overview stops

With `order` `connections`, `POST /ui/api/entities` SHALL list entities in the order of the members in `overview`, each with its number of connections. Entities that only records mention that are not current SHALL come last in both.

#### Scenario: Entities go on where the overview stops
- **WHEN** a client reads the overview and then pages through more than 200 entities of a type by connections, in all scopes and in one
- **THEN** the members of the overview are the first entities with the same numbers, no entity is skipped or repeated, and there are as many as the overview counts

### Requirement: The search reads narrow query and recall for the page

`POST /ui/api/records` SHALL answer as `query` does, with the newest change first unless the request has an order or a view. `POST /ui/api/search` SHALL rank as `recall` does, with its explanation, among the records of a `type` that meet the typed conditions in `where`, those without a type (`untyped`), or those in one `state`. The CLI, the MCP tools and their schemas SHALL NOT change.

#### Scenario: Search ranks within a filter
- **WHEN** a client searches without a filter, with a type, with a type and a condition, for untyped records and for another state
- **THEN** the first answer has the results of `recall` in their order and each other one only records that match; a condition without a type or on an unknown field is refused

#### Scenario: Records are listed by their last change
- **WHEN** an old record is changed and a client pages through `records`, then asks with an `order_by`
- **THEN** the changed record comes first and no record is skipped or repeated, and the ordered answer equals that of `query`

#### Scenario: Additions for the UI stay out of the tools
- **WHEN** a client lists the MCP tools and calls `memory_query` and `memory_recall` with the names of the UI's additions
- **THEN** no schema has these names and the answers are those of the same calls without them

### Requirement: The tally and failed reads count and name records

`POST /ui/api/tally` SHALL count the live records that a filter matches, by type and kind, and for a `type` how many have a value in each field. `POST /ui/api/failed` SHALL name the records that could not be embedded, up to 100 from an `offset` on, with their total.

#### Scenario: Tally counts within a filter
- **WHEN** a client counts all records, those of a type, of a type with a condition, of a kind, of a scope, and untyped ones
- **THEN** each count equals the matching live records, and only the answer for a type has counts of its fields

#### Scenario: Failed embeddings are listed
- **WHEN** the embedding endpoint refuses a record
- **THEN** `failed` names it with the total that `embeddings.status` counts

### Requirement: The entity reads page through changes and relations

`POST /ui/api/changes` SHALL return the retained events that name an entity or a record about it, newest first, described as in `activity`, without technical events. `POST /ui/api/relations` SHALL return every visible relation of an entity, written or derived, with its direction and other end, and the total. Both SHALL page.

#### Scenario: An entity has its changes and relations page by page
- **WHEN** a client pages through both for an entity with written and derived relations
- **THEN** nothing is skipped or repeated, a derived relation names its records, and the total does not depend on the page

### Requirement: The activity read hands over from history to live events

`GET /ui/api/activity` SHALL send, as server-sent events, one `recent` frame with the last events that pass the filter, `last` of them (0 to 200, default 200), and then each new one, with no event missing or repeated between the two. A client that sends a retained `Last-Event-ID` SHALL receive the events after it instead; with any other one it SHALL receive a new `recent` frame marked as expired.

#### Scenario: Activity hands over from history to live without gap or repeat
- **WHEN** clients open the stream while another client keeps writing
- **THEN** history and live events together hold every write once, in order

#### Scenario: Activity recovers from an expired cursor
- **WHEN** a client reconnects with a `Last-Event-ID` older than the retained history
- **THEN** it receives a new `recent` frame marked as expired, then live events on the same connection

#### Scenario: Activity starts again from a cursor it does not know
- **WHEN** a client reconnects with a `Last-Event-ID` beyond the end of the feed
- **THEN** it receives a new `recent` frame marked as expired

#### Scenario: Activity refuses unknown parameters
- **WHEN** a client sends an unknown parameter, a `last` over 200 or a scope outside the policy
- **THEN** the request fails with the matching error and no stream opens

### Requirement: The activity read filters before it counts

`kind`, `scope`, `type` (a record type) and `untyped` (a kind of records without a type) SHALL limit the recent and the live events of `GET /ui/api/activity`, and each can be repeated.

#### Scenario: Activity filters by type before counting
- **WHEN** a client asks for the last events of one record type, or of one kind of records without a type
- **THEN** it receives that number of events that name such a record, then only live ones that do

### Requirement: Activity events are recognisable changes

Each event of `GET /ui/api/activity` SHALL carry the current summary, scope, kind, type and state of its visible records, the fields and authored text of typed ones without a written summary, and the key and name of its visible entities. Embedding and near-duplicate events SHALL be left out before counting unless `technical=true` or their kind is asked for.

#### Scenario: Activity leaves technical events out before counting
- **WHEN** a store has more embedding events than changes and a client asks for the last events
- **THEN** it receives that number of changes, and the embedding events only when it asks for them

#### Scenario: Activity describes records as they are now
- **WHEN** a record was created, then changed, and another was purged
- **THEN** every event of the first carries its current summary and state, and the events of the purged one carry no text

### Requirement: UI reads reveal nothing of hidden scopes

Under a scope policy, `overview`, `entities`, `records`, `search`, `tally`, `failed`, `changes`, `relations`, `activity`, `map`, `entity.list` and `entity.show` SHALL return no count, name, topic, entity, connection, summary or total that comes from a scope outside it. An event that also touches hidden records SHALL follow the rules of `memi events`.

#### Scenario: UI reads reveal nothing of hidden scopes
- **WHEN** the server allows only some scopes, and hidden ones hold records, topics, entities and relations, links to visible records and the replacement of a visible record
- **THEN** no answer contains a name, count, topic, entity or text of the hidden scopes, naming one is refused, an entity known only there is not found like one that does not exist, and the activity events are those `memi events` returns under the same policy

#### Scenario: UI entity reads follow policy and leave usage unchanged
- **WHEN** a client calls `entity.list`, `entity.show`, `overview`, `entities` and `activity` under a restricted policy
- **THEN** the entity operations equal the CLI's answers under that policy, and no usage count or time changes after the flush interval

### Requirement: Map shows the projection with the store's marks

Map SHALL show PCA and UMAP modes and colour points by type, scope or state, with the colours and letters of the other pages. Clicking a point SHALL open its record. The results of the latest search SHALL be highlighted where present in either projection. A compatible query point SHALL be shown in PCA only. Empty and unavailable projections SHALL be explained in plain text.

#### Scenario: Map changes projection and color grouping
- **WHEN** a user views a fixture with usable embeddings, switches between PCA and UMAP, changes colour grouping and clicks a point
- **THEN** the plotted positions follow the selected projection, the legend matches the grouping, and the point opens the memory's detail

#### Scenario: Map overlays the latest search results
- **WHEN** a user runs a semantic or hybrid search with a compatible vector and switches from PCA to UMAP
- **THEN** both modes highlight the same eligible result IDs, only PCA plots the query point, and the map uses the resolved app theme

#### Scenario: Map handles unavailable data
- **WHEN** no embeddings are usable, or UMAP cannot produce a view
- **THEN** the map names the empty or unavailable state without inventing points, and PCA remains selectable if only UMAP is unavailable

### Requirement: Map can be paused

A switch SHALL turn the live updates of the Map on and off. Off, the picture SHALL stay as it is, and the Map SHALL say that changes wait, those made while another page was open included.

#### Scenario: Map live updates can be turned off
- **WHEN** records are embedded with the switch on, then with it off, and the switch is turned on again
- **THEN** the first appear without losing the zoom, the second do not appear and the Map says that it is paused, and they appear when it is on again

### Requirement: Map names the regions where records stand close together

With `Labels` on, the Map SHALL name the dense regions of the displayed layout, found from the positions of its records alone. A name SHALL be one to three words that are more frequent in its region than in the whole Map. A word SHALL name one region of a scale only and SHALL NOT be repeated in a finer region inside it. Finer names SHALL appear as the reader zooms in. Names SHALL NOT cover each other or take a click from a point.

#### Scenario: Regions are named by the words that set them apart
- **WHEN** three groups of records stand apart, all records share one word and each group has another word of its own
- **THEN** each group is named by its own word, and no name has the shared one

#### Scenario: A region without such a word has no name
- **WHEN** groups of records differ in nothing but their scope
- **THEN** none of them has a name

#### Scenario: Zooming in shows finer names
- **WHEN** a user zooms in on a broad region that has finer ones inside
- **THEN** the finer names join the broad one, and one that would cover another name is not drawn

### Requirement: Map names regions in words people wrote

The names of regions SHALL come from titles, text values, topics and the names of entities, never from field names, accepted values or keys. A region that no such word sets apart SHALL have no name. The names SHALL be those of current records.

#### Scenario: Typed records without a written summary
- **WHEN** a region holds typed records whose summary nobody wrote, about an entity with a name
- **THEN** its name can hold words of their texts and the name of the entity, and no field name and no key

### Requirement: Map hides what is not current until asked

Records in another state than live SHALL be hidden at first, and then be in no count, legend, name or match, nor found by pointer or keyboard. A switch SHALL show them and say how many there are; without any there is no switch. Shown, they SHALL differ from current points by more than colour. Switching SHALL move nothing. Where they are missed, in the grouping by state and among the matches of a search, the Map SHALL say so and offer to show them.

#### Scenario: Map hides what is not current until it is asked for
- **WHEN** a store has 24 current records with an embedding, one invalidated and one forgotten, and a user searches for the invalidated one, opens the Map, colours by state and shows what is not current
- **THEN** the Map first has 24 records and says that a match and a record are hidden, then has 25 with the same view and names, never the forgotten one, and the switch stays on after a reload

### Requirement: Map gives every group a mark and fits the plot

Map SHALL give every group of the chosen grouping a colour and a letter and SHALL NOT fold groups into one grey rest. The legend SHALL list every group with its count and mark, largest first, and choosing an entry SHALL single out its points. The canvas SHALL fill the remaining view height and initially fit the bulk of the points, with one toggle to fit all.

#### Scenario: Map groups stay distinct beyond the palette
- **WHEN** a user colours a fixture with more scopes than palette colours by scope, then chooses a legend entry
- **THEN** no point is drawn as a grey rest, the legend counts sum to the point count, and only the points of the chosen group stand out

#### Scenario: Map fits the plot area
- **WHEN** a fixture has a few far outlier points and the map loads at 1440 and 1024 px, then the user turns Fit all on and off
- **THEN** the canvas fills the space below the toolbar, the bulk of the points spans most of it, with Fit all every point is inside the canvas, and turning it off restores the first fit

## MODIFIED Requirements

### Requirement: The UI serves a read-only HTTP API

With the UI enabled, the HTTP listener SHALL serve the application at `/` and its bundled assets. `POST /ui/api/<operation>` SHALL serve only `stats`, `catalog`, `query`, `get`, `history`, `recall`, `context`, `graph`, `entity.list`, `entity.show`, `embeddings.status` and `server.status`, and the reads of its own that have a requirement here. The UI SHALL require no credentials and SHALL NOT check Origin or Host. All reads SHALL honor server scope policy.

#### Scenario: Embedded page and catalog reads
- **WHEN** a client with no credentials requests `/`, a referenced asset and `POST /ui/api/stats`, with Origin and Host headers different from the listen address
- **THEN** the page and asset load, and the stats equal the catalog result for the same request

#### Scenario: UI refuses mutations
- **WHEN** a client tries `POST /ui/api/write`, `/ui/api/maintenance.used`, `/ui/api/package.apply`, `/ui/api/view.save`, `/ui/api/embeddings.reindex` or `/ui/api/server.stop`
- **THEN** each request returns HTTP 404 and no memory, usage, queue, package, view or server state changes

#### Scenario: UI honors the existing scope policy
- **WHEN** the server allows only `work:*` and a UI client lists catalog scopes or explicitly reads a record, query, view or context from `global`
- **THEN** discovery omits hidden scopes and local definitions, explicit forbidden reads return `permission_denied` and no hidden counts are shown

#### Scenario: UI serves the graph read
- **WHEN** a client calls `POST /ui/api/graph` and `/ui/api/entity.list`, then `/ui/api/package.bind`, `/ui/api/entity.set` and `/ui/api/link.add`
- **THEN** the first two match the passive reads and all others return HTTP 404 and change nothing

#### Scenario: Context preview is the actual briefing
- **WHEN** a user previews the same query, scopes and budget as a passive `memi context` request against the same state, policy, defaults, time and embedding responses
- **THEN** Markdown, item order, IDs, reasons, searched scopes, counts, truncation and warnings agree, and usage remains unchanged after the flush interval

### Requirement: UI reads never record usage

UI reads SHALL NOT record accesses, uses or recall appearances, even if a request asks for usage tracking. `recall` from the UI SHALL always return `explain` data for successful results.

#### Scenario: UI probes leave usage unchanged
- **WHEN** a UI client calls `get`, `history` and `recall` against matching memories, including requests that try to turn off `no_touch` or `explain`
- **THEN** recall returns explanations, and all three usage counts and their timestamps remain unchanged even after the usage flush interval

### Requirement: The shell resolves its theme before first paint

The shell SHALL offer Auto, Light and Dark. Auto SHALL be the default and follow changes in `prefers-color-scheme`. The choice SHALL persist in `localStorage` and determine the first paint after reload. The Map and the Graph SHALL use the same resolved theme.

#### Scenario: Auto follows the browser scheme
- **WHEN** the app opens with no saved preference and the browser changes its preferred scheme
- **THEN** the first paint matches the initial scheme and the app changes to the new scheme without a reload

#### Scenario: Saved choice wins before first paint
- **WHEN** a user selects Light or Dark against the system preference and reloads with the app bundle delayed
- **THEN** the page already paints in the chosen theme before the app loads and the control shows that choice after loading

### Requirement: The map API returns one projection row per eligible memory

`POST /ui/api/map` SHALL return one point for each allowed memory that has a usable current embedding and is not forgotten, aggregating its chunks. For an unchanged embedding generation and memory set the PCA coordinates SHALL be identical. Rows SHALL carry only ID, scope, kind, type (null when untyped), state and a short summary. Aligned XY and PCA component matrices SHALL be row-major little-endian Float32, base64-encoded.

#### Scenario: Projection is deterministic and policy filtered
- **WHEN** a fixture has multi-chunk memories, a pending memory, and an embedded memory in a disallowed scope
- **THEN** the result holds one row per eligible memory, the decoded coordinates match PCA of the normalized chunk means, and an unchanged request returns identical matrices

#### Scenario: Projection leaves out forgotten memories
- **WHEN** one of three embedded memories is forgotten and another one invalidated, and the first is later restored
- **THEN** the map has the invalidated and the live one and no text of the forgotten one, and all three after the restore

#### Scenario: Projection follows changed embeddings
- **WHEN** current-generation vectors are added or replaced, even for the same IDs, or a new generation starts
- **THEN** the next map read reflects the current vectors and never mixes generations

#### Scenario: Empty or degenerate projection is finite
- **WHEN** there are no eligible memories or just one eligible memory
- **THEN** the response has no rows or one finite XY point at the origin, respectively

### Requirement: The map API returns label terms for each row

`POST /ui/api/map` SHALL also return label terms: a list of readable words and, for each row, the indexes of the words found in its title and text values, its topics and the names of its entities, as aligned little-endian UInt32 matrices, base64-encoded. Terms SHALL follow the server's stopword and stemming rules for each row's language, SHALL be shown unstemmed, SHALL occur in at least two returned rows, and SHALL be computed only from rows the scope policy allows.

#### Scenario: Label terms are deterministic and policy filtered
- **WHEN** a fixture has two embedded memories in an allowed scope whose summaries share the word `deployments` and that both carry topic `scheduling` and entity `host:node1` with the name `Big Node`, and two embedded memories in a disallowed scope sharing the word `zeppelin`, and the map is read twice
- **THEN** both responses are identical, the word list holds `deployments` (not its stem), `scheduling` and `Big Node` and neither `node1` nor `zeppelin`, and each row's indexes name the words of its own summary, topics and entities

#### Scenario: Label terms follow each row's language
- **WHEN** a fixture has embedded memories with English, German and French summaries, each language with stopwords, and two rows sharing one content word per language
- **THEN** no stopword of any of the three languages is in the word list, and each shared content word is shown in a form written in a row's summary

#### Scenario: Label terms skip rare words and numbers
- **WHEN** a fixture has summaries with a word that occurs in one row only, and a bare number, a two-letter token and a token longer than 32 characters that each occur in two rows
- **THEN** none of them is in the word list and no row refers to them

#### Scenario: Empty map has no label terms
- **WHEN** there are no eligible memories, or exactly one
- **THEN** the word list is empty and the row matrices are empty or hold no indexes

### Requirement: Labelling stays within its budget

Finding and naming the regions SHALL take at most 240 ms for 10 000 points and 1.5 s for 50 000 points, and a map read of 10 000 memories with label terms SHALL return within 5 s, the bound of the other 10 000-memory reads.

#### Scenario: Large maps label within budget
- **WHEN** the regions of 10 000 and 50 000 synthetic points with terms are found and named, and 10 000 memories are read through `POST /ui/api/map`
- **THEN** finding and naming take at most 240 ms and 1.5 s, and the 10 000-memory read returns the terms within 5 s

### Requirement: The scope picker scales with many scopes

Pages that read chosen scopes SHALL use one picker that searches names, shows groups with summed live counts, and folds scopes without live memories into one expandable row, read with the `scopes` option `all`. Selecting a group SHALL send `<prefix>:*`, selecting all SHALL send `*`, and other selections SHALL send exact names.

#### Scenario: Picker filters and groups scopes
- **WHEN** a fixture has 20 scopes with `fleet:` and `project:` groups, an empty scope, a forgotten-only scope and two scopes whose records are all superseded or expired, and a user types part of one `fleet:` scope name in the picker
- **THEN** before typing it shows the groups with summed live counts, no empty or forgotten-only scope, and one folded row for the two scopes without live memories, and after typing only the matching scopes and their group remain

#### Scenario: Group selection sends a pattern
- **WHEN** a user selects the `fleet:` group and `global` in Search, runs it, then unchecks one `fleet:` scope and runs again
- **THEN** the first request sends `fleet:*` and `global`, the second the remaining `fleet:` names and `global`, and the results match recall with those scopes

### Requirement: Map remembers its settings

Map SHALL save the projection, colour grouping and its switches for labels, live updates and records that are not current in `localStorage` when changed and restore them before the first map draw after a reload or new visit. A missing, invalid or unreadable value SHALL fall back to PCA, type, labels on, live on and current records only.

#### Scenario: Map settings survive reload
- **WHEN** a user selects UMAP, colour by scope, labels off and live off, reloads, then opens the app in a new tab
- **THEN** both loads draw UMAP coloured by scope with labels and live updates off, without first drawing PCA

#### Scenario: Invalid map settings fall back
- **WHEN** the saved settings are unknown values
- **THEN** Map draws PCA coloured by type with labels and live updates on and keeps working

### Requirement: People can inspect task context without changing it

Context SHALL show what an agent would receive for a task, from a query, scope selection and budget. It SHALL show verbatim briefing text separately from ordered, inspectable items and show used versus available characters, searched scopes, selection reasons, warnings, truncation and degraded signals. It SHALL distinguish no matches, no fitting lines and request failure, discard stale replies and retain inputs when opening and closing detail.

#### Scenario: Understand a partial response
- **WHEN** a query falls back to keyword retrieval, skips an oversized item and omits an insight with changed sources
- **THEN** the user can see all three diagnostics outside the copyable text and inspect the cited records without changing the displayed briefing

#### Scenario: Empty and failed responses do not look alike
- **WHEN** successive requests return no candidates, no fitting candidates and then an error while a previous request completes late
- **THEN** each state is explained separately, and the late result never replaces the latest state

### Requirement: Evidence is inspectable in shared detail

Detail SHALL show available recorder, origin, observation time, source, copyable references, change reason and support alongside existing history and links. Users SHALL be able to trace a replacement or affected source and return to the original result. Unknown values SHALL NOT be guessed. Locators SHALL NOT be executed or fetched. Search SHALL distinguish supporting leads and warnings from ranked results.

#### Scenario: Follow the evidence and return
- **WHEN** a user follows a changed premise from an insight to its replacement, examines a reference and goes Back
- **THEN** visible states and reasons identify the chain, missing evidence is marked unavailable, the prior selection is restored and no network request targets the locator

#### Scenario: A related lead is not another hit
- **WHEN** a user requests related leads in Search and opens one via its shared entity
- **THEN** the lead shows the connection, the ranked list retains its original scores and length, and Back restores the original result

### Requirement: A view runs the same question as an agent

A view SHALL ask `POST /ui/api/query` for its name, the chosen scopes and the values of its form, and show the server's rows in the server's order, page by page. While a required value is missing, the page SHALL offer what can be chosen instead of asking. A late answer to an earlier question SHALL NOT replace the one to the current question. An error SHALL be shown as one, never as an empty or unfiltered list.

#### Scenario: Compare a view with an agent
- **WHEN** the UI runs `commitments.by-person` and an agent sends the same request with the same permissions, state and clock
- **THEN** every page of the answer has the same IDs, versions, due-date order and warnings, with no usage changes after the flush interval

#### Scenario: The question changes in flight
- **WHEN** the user changes a participant while a page is loading, then the old response arrives last
- **THEN** the rows are those of the new participant from the first one on

#### Scenario: A view changes between pages
- **WHEN** a definition revision invalidates a cursor or a local definition disappears
- **THEN** the request with that cursor or view fails with an error that says so, a fresh request for the revised view succeeds, and the page of the missing view says that it is no longer available

### Requirement: Missing information has its own review path

Home SHALL link to visible incomplete records separately from changed evidence. Totals SHALL match server filtering or explicitly indicate a lower bound. Review SHALL identify missing fields and rejected input without providing a mutation endpoint or claiming external verification.

#### Scenario: Incomplete does not mean false
- **WHEN** one live promise lacks a beneficiary and an unrelated derived claim has outdated support
- **THEN** the incomplete list shows the promise and missing field, the evidence review shows the affected claim, and neither is presented as automatically invalidated

## REMOVED Requirements

### Requirement: The listener streams the change feed as SSE
**Reason**: The activity read sends the same events, with history and without a second stream.

### Requirement: Overview describes the current store and server
**Reason**: Replaced by "Home answers what changed, what is here and what needs attention", "The status of the server is in sight" and "Server details open in the panel".

### Requirement: Memories can be filtered and paged
**Reason**: Replaced by "Search finds and filters records in one page".

### Requirement: Memory detail presents record context
**Reason**: Replaced by "One detail panel shows a record everywhere".

### Requirement: The detail view stays in view
**Reason**: Part of "One detail panel shows a record everywhere".

### Requirement: The playground exposes recall and its explanation
**Reason**: Replaced by "Search finds and filters records in one page".

### Requirement: The Recall form keeps the common case compact
**Reason**: Recall is no longer a page of its own.

### Requirement: Activity shows the recent live changes
**Reason**: Replaced by "Activity opens with recent events".

### Requirement: Graph centres on one memory
**Reason**: Replaced by "Graph opens with the shape of the store" and "Graph leads from a type to its neighbours".

### Requirement: Graph shows two hops within a cap
**Reason**: Replaced by "Graph leads from a type to its neighbours".

### Requirement: Graph edges name their relation
**Reason**: Part of "Graph leads from a type to its neighbours".

### Requirement: Graph nodes show kind, state and availability
**Reason**: Replaced by "Marks come from what the store contains"; it fixed colours by kind name.

### Requirement: Graph centres on a thing
**Reason**: Replaced by "Graph leads from a type to its neighbours" and "An entity has its own page".

### Requirement: Detail lists a memory's things
**Reason**: Part of "One detail panel shows a record everywhere".

### Requirement: An entity has a readable knowledge view
**Reason**: Replaced by "An entity has its own page".

### Requirement: A package is discoverable without a custom page
**Reason**: Replaced by "The UI takes every name from the open store" and "Package definitions have a reference page".

### Requirement: Map displays and inspects the memory projection
**Reason**: Replaced by "Map shows the projection with the store's marks"; it fixed colours by kind name.

### Requirement: Map colours and fit scale with many groups
**Reason**: Replaced by "Map gives every group a mark and fits the plot"; it folded groups into a grey rest.

### Requirement: Tables and details retain context
**Reason**: Replaced by "Every type has a table and every view a form", "One detail panel shows a record everywhere" and "An entity has its own page". The revision of the definition and the engine's rendering of the fields are no longer shown.

### Requirement: Map clusters the visible layout in nested levels
**Reason**: Replaced by "Map names the regions where records stand close together" and "Map names regions in words people wrote"; regions are found at four scales and need not nest.

### Requirement: Map names a cluster by its distinctive words
**Reason**: Replaced by "Map names the regions where records stand close together" and "Map names regions in words people wrote"; a region is never named after a scope.

### Requirement: Map labels depend on the zoom
**Reason**: Part of "Map names the regions where records stand close together".

### Requirement: Map labels never overlap and stay large enough
**Reason**: Part of "Map names the regions where records stand close together".

### Requirement: Map labels are flat text in the theme
**Reason**: It fixed fonts and colours of the old Map. The Map follows the theme like every page, see "The shell resolves its theme before first paint".

### Requirement: Labels can be turned off
**Reason**: The switch is part of "Map remembers its settings".
