## MODIFIED Requirements

### Requirement: The UI serves a read-only HTTP API

The UI listener SHALL serve the application at `/` and its bundled assets. `POST /api/<operation>` SHALL serve only `stats`, `catalog`, `query`, `get`, `history`, `recall`, `context`, `graph`, `embeddings.status` and `server.status`. `POST /api/map` SHALL serve the projection and `GET /api/events` the change feed. The UI SHALL require no credentials and SHALL NOT check Origin or Host. All reads SHALL honor server scope policy.

#### Scenario: Embedded page and catalog reads
- **WHEN** a client with no credentials requests `/`, a referenced asset and `POST /api/stats`, with Origin and Host headers different from the listen address
- **THEN** the page and asset load, and the stats equal the catalog result for the same request

#### Scenario: UI refuses mutations
- **WHEN** a client tries `POST /api/write`, `/api/maintenance.used`, `/api/package.apply`, `/api/view.save`, `/api/embeddings.reindex`, `/api/server.stop` or retired `/api/list` and `/api/scopes`
- **THEN** each request returns HTTP 404 and no memory, usage, queue, package, view or server state changes

#### Scenario: UI honors the existing scope policy
- **WHEN** the server allows only `work:*` and a UI client lists catalog scopes or explicitly reads a record, query, view or context from `global`
- **THEN** discovery omits hidden scopes and local definitions, explicit forbidden reads return `permission_denied` and no hidden counts are shown

#### Scenario: UI serves the graph read
- **WHEN** a client calls `POST /api/graph`, then `/api/package.bind`, `/api/entity.set`, `/api/entity.list` and `/api/link.add`
- **THEN** the first matches the passive graph read and all others return HTTP 404 and change nothing

#### Scenario: Context preview is the actual briefing
- **WHEN** a user previews the same query, scopes and budget as a passive `memi context` request against the same state, policy, defaults, time and embedding responses
- **THEN** Markdown, item order, IDs, reasons, searched scopes, counts, truncation and warnings agree, and usage remains unchanged after the flush interval

### Requirement: Memories can be filtered and paged

Memories SHALL use the server query for one scope, a group pattern or all allowed scopes, showing scope for patterns. Kind, type, validation, support, state, pinned, stale, near-duplicate and text filters SHALL compose before paging. Sort by newest, oldest or last used, following `next_cursor` and resetting on criteria changes. Untyped records SHALL remain browsable without any local package.

#### Scenario: Memory filters compose across pages
- **WHEN** a user changes filters and sort on a scope with multiple pages of matches and nonmatches
- **THEN** only matching rows appear in server order, pages neither skip nor repeat records and changing criteria resets the cursor

## ADDED Requirements

### Requirement: A package is discoverable without a custom page

`#views` SHALL show searchable package and local view descriptions, definitions and active scope information from the passive catalog. A type SHALL link to matching Memories even without a saved view. New kinds SHALL appear by name in Overview, filters and detail without a UI rebuild. Package content SHALL be displayed as data, not interpreted as markup or executable code.

#### Scenario: Add a domain after deployment
- **WHEN** an administrator installs and binds a package with a new kind, a type, a view and a description containing HTML and the user refreshes
- **THEN** the domain is discoverable, the HTML is inert, the kind has a readable label and the type opens its matching records without hiding plain notes

#### Scenario: A store with only core
- **WHEN** no package or local views exist
- **THEN** Views explains the empty state while Memories, Recall, Context, Graph, Map and Activity remain usable

### Requirement: A view runs the same question as an agent

The UI SHALL request typed parameters, show required values, effective entity alternatives and validation errors, then call `POST /api/query` with the selected scope and view. Display the server's ordered results, searched scopes, warnings, revision and pagination. Offer the equivalent `memory_query` JSON without the cursor. Discard obsolete responses and keep parameter values out of URLs and persisted settings.

#### Scenario: Compare a view with an agent
- **WHEN** an owner runs `commitments.by-person` and an agent uses the displayed request with the same permissions, state and clock
- **THEN** every page has the same IDs, versions, due-date order and warnings, with no usage changes after the flush interval

#### Scenario: The question changes in flight
- **WHEN** the user changes a participant while a page is loading, then the old response arrives last
- **THEN** the new participant starts on page one, stale rows never replace current rows, and reload does not restore the participant from storage

#### Scenario: A view changes between pages
- **WHEN** a definition revision invalidates a cursor or a local definition disappears
- **THEN** the page distinguishes an unavailable view or stale cursor from no matches, offers a fresh query where possible and never substitutes an unfiltered list

### Requirement: Tables and details retain context

Use declared display columns or default to declared fields, distinguishing false, zero, missing and rejected values. Rows SHALL open existing shared detail showing ID, version, kind, type, definition revision, current fields, validation issues, authored text and derived rendering without duplicating prose. Preserve history, evidence, external authority, links and graph navigation. Projected relations SHALL identify supporting records separately from manual links.

#### Scenario: Inspect a machine and its history
- **WHEN** the current capacity is 128, the prior capacity 64 and an authored note exists
- **THEN** current detail shows 128 and the original note once, history shows 64, and any supporting records are navigable without recording access

#### Scenario: Navigate a wide table by keyboard
- **WHEN** a user pages a wide view, opens a row by keyboard and closes detail with Escape or Back at 1024 and 1440 pixels
- **THEN** table overflow stays local, the current page and parameters survive and focus returns to the originating row

### Requirement: Missing information has its own review path

Overview SHALL link to visible incomplete records separately from unsupported evidence, expired records and unconsolidated counts. Totals SHALL match server filtering or explicitly indicate a lower bound. Review SHALL identify missing fields and rejected input without providing a mutation endpoint or claiming external verification.

#### Scenario: Incomplete does not mean false
- **WHEN** one live promise lacks a beneficiary and an unrelated derived claim has outdated support
- **THEN** the incomplete list shows the promise and missing field, the evidence review shows the affected claim, and neither is presented as automatically invalidated
