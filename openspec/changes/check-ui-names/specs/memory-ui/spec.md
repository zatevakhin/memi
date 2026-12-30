## MODIFIED Requirements

### Requirement: The UI serves a read-only HTTP API

With the UI enabled, the HTTP listener SHALL serve the application at `/` and its bundled assets. `POST /ui/api/<operation>` SHALL serve only `stats`, `catalog`, `query`, `get`, `history`, `recall`, `context`, `graph`, `entity.list`, `entity.show`, `embeddings.status` and `server.status`, and the reads of its own that have a requirement here. The UI SHALL require no credentials. All reads SHALL honor server scope policy. The UI SHALL check request host and origin names.

#### Scenario: Embedded page and catalog reads
- **WHEN** a client with no credentials requests `/`, a referenced asset and `POST /ui/api/stats` under an accepted name
- **THEN** the page and asset load, and the stats equal the catalog result for the same request

#### Scenario: A browser asks under an unaccepted name
- **WHEN** a request to `/`, `/assets/*` or anywhere under `/ui/api`, including the activity stream and unknown operations, has a missing, repeated, malformed or unaccepted `Host`, or has a repeated, malformed or unaccepted `Origin` (including `null`)
- **THEN** the UI returns 403 with plain text saying to add the name to `ui_hosts` in the settings and restart memi; it repeats a rejected name only if readable as a host name, and returns no store data

#### Scenario: Known names work across ports
- **WHEN** the request has one valid `Host` and either no `Origin` or one valid HTTP or HTTPS origin, each name being `localhost`, an address in `127.0.0.0/8` or `::1`, the configured `http_host` other than an unspecified bind address, or a name or address in `ui_hosts`
- **THEN** UI reads work without credentials; the match uses the whole host name, ignoring case and port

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
