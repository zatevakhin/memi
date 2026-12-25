# memory-mcp Specification

## Purpose
The memi server's MCP interface, on by default, serves Streamable HTTP on a private Unix socket and
at `/mcp` on the server's HTTP listener (with an optional bearer token), and provides a stdio bridge. Every memi
operation is a tool with the CLI's inputs and results. Session profiles govern tool access, scope
and read-only policy; tools have concise descriptions and return structured content with a text
rendering that stands on its own (rows with ID, scope, kind and summary; full records for
`memory_get`), while `outputSchema` is advertised only when enabled. The interface also serves
resources (including server health), prompts and the memi skill.

## Requirements

### Requirement: MCP is an add-on of the server

MCP SHALL be on by default in the server process that serves the CLI; `--mcp=false`, `MEMI_MCP=false` or `mcp = false` in the server configuration SHALL turn it off. MCP sessions SHALL use the same store and change feed as CLI requests. When MCP is not enabled, the server SHALL open no MCP socket or port, and SHALL refuse MCP sessions with `mcp_disabled`.

#### Scenario: MCP disabled
- **WHEN** the server runs with `--mcp=false` and `memi mcp` starts
- **THEN** `memi mcp` exits 2 with error code `mcp_disabled` on stderr and writes nothing to stdout, and no `mcp.sock` exists

#### Scenario: Shared store
- **WHEN** an MCP client calls `memory_write`, and `memi recall` then runs for the same text
- **THEN** the CLI finds the memory

### Requirement: MCP is served on a private Unix socket

With MCP enabled, the server SHALL serve MCP Streamable HTTP on `mcp.sock`, in the control socket's directory and with mode 0600. It SHALL serve the default profile at `/mcp` and each profile at `/mcp/<profile>`.

#### Scenario: Client over the socket
- **WHEN** an MCP client connects through `mcp.sock` to `http://localhost/mcp` and lists tools
- **THEN** it receives the tools of the `agent` toolset

#### Scenario: Unknown profile
- **WHEN** a client posts an MCP request to `/mcp/nope`
- **THEN** it receives HTTP 404, and no session is created

### Requirement: memi mcp bridges stdio clients to the server

`memi mcp` SHALL relay one MCP session between its standard streams and the server, so that clients that launch a process get the same behaviour. Its stdout SHALL carry only MCP messages. It SHALL exit 0 when its standard input closes. It SHALL exit 2 when the server is unavailable or goes away, and report why on stderr.

#### Scenario: Clean stdout
- **WHEN** a client starts `memi mcp`, initializes, lists tools and calls `memory_write`
- **THEN** every line on stdout is a JSON-RPC message, and the call returns the new memory

#### Scenario: Server goes away
- **WHEN** the server is stopped while a `memi mcp` session is open
- **THEN** `memi mcp` exits 2 with `daemon_unavailable` on stderr, and closes stdout without writing a partial message

#### Scenario: Bridge with opt-in start
- **WHEN** no server runs and a client starts `memi mcp --start-server`
- **THEN** a server is started with MCP enabled, and the session works

### Requirement: MCP is served on the HTTP listener with an optional token

With MCP enabled, the server SHALL also serve MCP Streamable HTTP at `/mcp` and `/mcp/<profile>` on its HTTP listener (`http_host`, default `127.0.0.1`, and `http_port`, default `3040`). When a token is set (`--mcp-token`, `MEMI_MCP_TOKEN` or `mcp_token`), every request to those paths SHALL carry it as a bearer token. Without a token, they SHALL need no authentication.

#### Scenario: Loopback listener without a token
- **WHEN** `memi serve` runs and a client connects to `http://127.0.0.1:3040/mcp` without credentials
- **THEN** the session works

#### Scenario: Host from the environment
- **WHEN** `MEMI_HTTP_HOST=0.0.0.0 memi serve` runs
- **THEN** the server accepts MCP connections on every interface at port 3040

#### Scenario: Token required when set
- **WHEN** the server runs with `MEMI_MCP_TOKEN=s3cret` and a request carries no or a wrong bearer token
- **THEN** it receives HTTP 401 with a `WWW-Authenticate: Bearer` header, and a request with `Authorization: Bearer s3cret` is served

#### Scenario: Token stays secret
- **WHEN** the server runs with `MEMI_MCP_TOKEN=s3cret`, and `memi config show`, `memi server status` and a `debug` log run
- **THEN** none of their output contains `s3cret`

### Requirement: Browser origins are refused over HTTP

As the MCP specification requires for Streamable HTTP, the server SHALL refuse an HTTP request that carries an `Origin` header naming a non-loopback origin, before any MCP processing.

#### Scenario: Browser origin refused
- **WHEN** a request carries `Origin: https://evil.example`
- **THEN** it receives HTTP 403, and no session is created

### Requirement: Sessions use profiles

Sessions SHALL choose a profile by URL path or, for `memi mcp`, by `--profile`, then `MEMI_MCP_PROFILE`, then `default`. Profile tools, read-only status, allowed scopes and default scope SHALL remain within server policy. Unconfigured names `default`, `contributor`, `reader` and `admin` select the built-in profiles. Availability checks SHALL apply to every batch item, prompt and resource.

#### Scenario: Configured profile
- **WHEN** a configured `notes` profile is read-only and allows only `notes:*`
- **THEN** `/mcp/notes` lists only permitted reads and denies recall on `global`

#### Scenario: Profile cannot widen the policy
- **WHEN** a profile allowing `*` tries to query `global` under a server allowing only `work:*`
- **THEN** the call fails with `permission_denied`

#### Scenario: Profile hides a tool
- **WHEN** a profile omits `memory_write`
- **THEN** the tool is absent and direct invocation fails as unknown tool

#### Scenario: Bridge profile
- **WHEN** a client starts `memi mcp --profile admin`
- **THEN** the client sees the permitted admin tools

#### Scenario: Bridge profile from the environment
- **WHEN** `MEMI_MCP_PROFILE=admin` is set and clients start `memi mcp` and `memi mcp --profile default`
- **THEN** the first lists admin tools and the second only the primary tools

#### Scenario: Reader is passive
- **WHEN** the built-in reader recalls, gets a record with `no_touch:false`, reads a resource and requests a recall prompt
- **THEN** exactly six tools are listed, writes and marking used are unavailable and no counters change

#### Scenario: Contributor can correct but not administer
- **WHEN** a contributor session connects to a writable server
- **THEN** it lists seven primary tools and can replace a record through `memory_write` but cannot administer packages or purge

### Requirement: Every CLI operation is an MCP tool

Every operational request SHALL map to a tool in the unrestricted admin catalog. Primary tools use `memory_<command>`. Groups use an `action`; maintenance keeps individual `memory_<subcommand>` tools. Package reads use `memory_catalog`, package changes `memory_package`, saved view changes `memory_view`. CLI-only commands remain serve, server, mcp, exec, config, completions, version and help. Request names use snake case.

#### Scenario: Parity check
- **WHEN** the operation registry and admin tools are compared
- **THEN** every operational request has a single canonical mapping, without one tool per package, type or view

#### Scenario: Same result as the CLI
- **WHEN** `memi query --scope s` and `memory_query` with `{"scopes":["s"]}` run on the same state
- **THEN** structured results agree apart from the CLI `ok` envelope

#### Scenario: Split groups map to two tools
- **WHEN** an admin lists definitions, binds software and creates a saved view
- **THEN** the calls use `memory_catalog`, `memory_package` and `memory_view` respectively and the catalog cannot mutate definitions

### Requirement: Tools are grouped into toolsets

The `agent` toolset SHALL be exactly `memory_context`, `memory_recall`, `memory_get`, `memory_write`, `memory_query`, `memory_catalog` and `memory_history`. `admin` adds the other operational tools. Built-in `default` SHALL select `agent` without maintenance actions hidden inside `memory_write`.

#### Scenario: Default toolset
- **WHEN** a default agent connects before and after new packages are installed
- **THEN** it sees the same seven tools and callable schemas without per-domain tools

#### Scenario: All tools
- **WHEN** an unrestricted admin session lists tools
- **THEN** it also sees `memory_purge`, `memory_embeddings`, `memory_graph`, `memory_used` and `memory_doctor`

#### Scenario: Vocabulary and entity changes are admin tools
- **WHEN** `default` and `admin` sessions list tools
- **THEN** both offer the catalog and only admin offers `memory_package`, `memory_view` and `memory_entity`

### Requirement: Tools describe their purpose and inputs

Every tool SHALL have a concise description of its purpose and key behaviour. Every property in its input schema SHALL have a description.

#### Scenario: Tools describe themselves
- **WHEN** a client lists tools in an admin session
- **THEN** each tool has a concise, non-placeholder description, and every input property, including properties in referenced schemas, has a description

### Requirement: Tool results are structured with a text rendering

Successful calls SHALL return operation JSON as `structuredContent` and one concise text block. Declare `outputSchema` only if `[mcp] output_schema` is enabled. Recall, query and similar text SHALL identify each memory by ID, scope, kind and summary separated by tabs; recall and query end with `searched:` and warning lines. Query SHALL also show relevant typed values, versions, issues and continuation outside the summary row so text-only clients can act.

#### Scenario: Output schema is opt-in
- **WHEN** schemas are enabled and disabled on servers with a custom kind
- **THEN** both return structured content and text, and enabled schemas admit the new kind without rebuilding tool definitions

#### Scenario: Recall result
- **WHEN** `memory_recall` returns two hits
- **THEN** both IDs and summaries are present in text and `structuredContent.results`

#### Scenario: Recall rows carry scope and kind
- **WHEN** `memory_recall` spans `a` and `b` and `memory_query` selects `a`
- **THEN** rows cite ID, scope, kind and summary and the respective footers show `searched: a, b` and `searched: a`

#### Scenario: Write results keep their one-line text
- **WHEN** `memory_write` creates a complete record
- **THEN** the first line contains the ID, version, result and summary without requiring the client to parse JSON

#### Scenario: Prompts show the same rows
- **WHEN** a consolidation-capable client requests the consolidation prompt
- **THEN** its input records have the same ID, scope, kind and summary columns

### Requirement: Operation failures are tool errors

A failure of the operation itself, such as `not_found`, `conflict`, `invalid_argument` or `permission_denied`, SHALL return a tool result with `isError` true. Its `structuredContent` SHALL be the error object the CLI prints. Only unknown tools and malformed JSON-RPC SHALL produce JSON-RPC errors.

#### Scenario: Unknown memory
- **WHEN** `memory_get` is called with an unknown ID
- **THEN** the result has `isError` true and `structuredContent.error.code` `not_found`

### Requirement: Tools carry accurate annotations

`readOnlyHint` SHALL be true for operations that do not alter domain data or settings, including usage-only operations. `destructiveHint` SHALL cover write, maintenance actions that remove or invalidate, entity edits and package/view changes that can replace earlier data. `idempotentHint` SHALL identify reads except `memory_used`, and idempotent link, restore, entity and package operations, not general writes. `openWorldHint` SHALL be false.

#### Scenario: Read-only tools for plan modes
- **WHEN** a client lists primary tools
- **THEN** only `memory_write` is mutating and it is not advertised as idempotent

#### Scenario: Admin tool annotations
- **WHEN** an admin compares tools
- **THEN** `memory_package` and `memory_view` are mutating while `memory_catalog` and `memory_query` are read-only

### Requirement: Read-only sessions hide mutating tools

A profile or server set read-only SHALL hide mutating tools and reject otherwise available mutations with `read_only`, without stopping server background work. Usage recording continues unless passive. Batched writes SHALL NOT bypass this rule.

#### Scenario: Read-only listing
- **WHEN** a read-only admin requests `memory_write` with a batch
- **THEN** no mutating tool is listed, the request fails with `read_only` and no item is applied

### Requirement: Transfers over MCP are inline

`memory_export` SHALL return its JSONL in `structuredContent.jsonl`, and `memory_import` SHALL take JSONL in its `jsonl` argument, each up to 5 MiB. `memory_sources` with action `sync` SHALL take an absolute directory path on the server's host, and SHALL refuse a relative path with `invalid_argument`.

#### Scenario: Inline export
- **WHEN** `memory_export` is called with `{"scope":"s"}` on a small scope
- **THEN** `structuredContent.jsonl` holds the export, and nothing is written to disk

#### Scenario: Relative path refused
- **WHEN** a session calls `memory_sources` sync with the path `notes`
- **THEN** the call fails with `invalid_argument`, saying that the path must be absolute

### Requirement: Resources expose scopes, context and memories

The server SHALL offer these resources:
- `memi://scopes`: a JSON list of scopes;
- `memi://scopes/{scope}/context`: a Markdown briefing, as from `context` with defaults;
- `memi://scopes/{scope}/stats`: JSON statistics;
- `memi://memories/{id}`: one memory as JSON.

`{scope}` SHALL be percent-encoded. `resources/list` SHALL list the scopes resource and one context resource per allowed scope. Reads SHALL honour the session's access policy.

#### Scenario: Read a context resource
- **WHEN** a client reads `memi://scopes/my%20app/context`
- **THEN** it receives `text/markdown` content equal to the output of `memi --text context --scope "my app"`

#### Scenario: Disallowed scope
- **WHEN** the policy allows only `work:*` and a client reads `memi://scopes/global/context`
- **THEN** the read fails, and the content of `global` is not disclosed

### Requirement: A health resource reports server state

The server SHALL offer `memi://health`, listed by `resources/list`: JSON with the server version and uptime, the store status, the embedding state (`ok`, `degraded`, `reembedding` or `disabled`) with its last error, the worker state, the pending and failed counts, and the configured model and dimension.

#### Scenario: Health resource
- **WHEN** a client reads `memi://health` while the embedding endpoint is down and 3 memories are pending
- **THEN** it receives JSON with the server version and uptime, `store` `ok`, the embedding state `degraded` with the endpoint error, the worker state, `pending` 3, `failed` 0, and the configured model and dimension

### Requirement: Prompts guide memory workflows

Prompts SHALL use current store data and name only available next actions. Offer `recall_answer` (question and scope) and `session_start` (scope) for reads, `capture` (text and scope) when write is available and `consolidate` (scope and limit) only when consolidation is available.

#### Scenario: Consolidate prompt
- **WHEN** an admin requests `consolidate` for three unconsolidated records
- **THEN** their citations and `memory_consolidate` are present, while ordinary agents are not offered this prompt

#### Scenario: Recall-answer prompt
- **WHEN** a reader requests `recall_answer` for a matching question
- **THEN** it asks for citations to returned IDs without requesting `memory_used`

#### Scenario: Session-start prompt
- **WHEN** a session requests `session_start` for a scope with an eligible pin
- **THEN** its literal scope briefing starts with that pin

#### Scenario: Capture prompt
- **WHEN** a contributor requests `capture`
- **THEN** messages include the supplied text and suggest `memory_write` for durable knowledge without forcing a type

### Requirement: memory_wait is bounded

`memory_wait` SHALL return within its `timeout` (default 30 seconds, at most 300) with the embedding states it observed, and SHALL set `timed_out` true when it gave up.

#### Scenario: Wait gives up
- **WHEN** `memory_wait` is called with `{"ids":["<id>"],"timeout":"2s"}` while the endpoint is down
- **THEN** it returns after about 2 seconds with `timed_out` true and the memory's state `pending`

### Requirement: Cancellation stops work without undoing it

When the client cancels an in-flight tool call, the server SHALL stop working on that call. It SHALL keep everything already committed. Background embedding SHALL go on.

#### Scenario: Cancelled wait
- **WHEN** a client cancels `memory_wait` while memories are pending
- **THEN** the server stops waiting, and the memories are still embedded afterwards

### Requirement: Purge needs explicit confirmation

`memory_purge` SHALL run only with `confirm` true, and SHALL otherwise fail with `confirmation_required` and change nothing.

#### Scenario: Purge without confirmation
- **WHEN** `memory_purge` is called for two forgotten memories without `confirm`
- **THEN** the result has `isError` true with code `confirmation_required`, and nothing is purged

### Requirement: The memi skill is served

Clients negotiating the MCP Skills extension SHALL see the repository `memi` skill, the one place with the instructions for agents. It SHALL say when to use memi, what to look up at the start, what to save without being asked, and how to find in the catalog where it goes. It SHALL name the tool and the command for each action, and leave admin tasks to the person. It SHALL NOT name packages that are not built in, or their types, views and scopes: their own descriptions say how to use them.

#### Scenario: Skill listing
- **WHEN** a skills client reads `memi` and its `SKILL.md`
- **THEN** the file matches `skills/memi/SKILL.md`

#### Scenario: Skill explains vocabularies
- **WHEN** a client reads the skill
- **THEN** it explains `type:key`, package discovery, plain and typed writes and the use of a view, for a memory with any packages

### Requirement: Server instructions describe this memory

Initialization `instructions` SHALL begin with the habits, within the first 512 characters: context at the start, recall before asking the person, saving at once and before stopping. Then they SHALL describe the effective profile, read-only status, allowed scopes when restricted, search and write defaults, semantic availability and any degradation reason. They SHALL recommend only tools the session can call. An unconsolidated count alone SHALL NOT mandate consolidation.

#### Scenario: Habits come first
- **WHEN** a session with the built-in agent profile initializes
- **THEN** the first 512 characters of the instructions name `memory_context`, `memory_recall`, `memory_write` and the skill

#### Scenario: No embedding endpoint
- **WHEN** a session initializes without an embedding endpoint
- **THEN** the instructions explain why recall is keyword-only

#### Scenario: Reader guidance matches the available tools
- **WHEN** the built-in reader initializes without configured scope defaults
- **THEN** instructions explain discovery across allowed scopes without asking it to store, mark used or consolidate records

### Requirement: Get text shows full records

The text rendering of `get` SHALL show each returned memory in full, as labelled lines: ID, scope, kind, state, importance, pinned, topics, entities, summary, metadata as compact JSON, each link or relation with its relation, role, direction, other ID or key, validity and evidence, and the created, updated, consolidated, expires and invalidated times, then the full text. Lines for empty or unset values SHALL be omitted. Missing IDs SHALL be listed last.

#### Scenario: Get text shows the whole memory
- **WHEN** a memory has a two-line text, a summary, kind `fact`, topics, entities, metadata `{"k":"v"}` and an outgoing `related` link, and `memory_get` is called with its ID
- **THEN** the text block contains its ID, scope, kind, state, importance, pinned, topics, entities, summary, `{"k":"v"}`, the link's relation and target ID, `created_at` and both lines of the text, and `structuredContent` equals the output of `memi get <id>`

#### Scenario: Get text lists missing IDs
- **WHEN** `memory_get` is called with a known and an unknown ID
- **THEN** the text block shows the known memory in full and ends with a line naming the unknown ID as missing

#### Scenario: Get text shows relations to things
- **WHEN** a memory has an outgoing `about` relation to `person:alex` and an incoming `worked_on` relation with role `operator` and `since` `2026-12-01` from `session:<id>`, and `memory_get` is called with its ID
- **THEN** the text block has one line per relation with its relation, role, direction, the entity's key and `since`

### Requirement: Built-in compact profiles have fixed tool lists

`reader` SHALL offer the six primary tools other than `memory_write`, read-only and always forcing no-touch on tools, prompts and resources. `contributor` SHALL expose the seven agent tools with ordinary usage tracking and server restrictions. Profile names remain independently configurable.

#### Scenario: Reader stays passive across surfaces
- **WHEN** a reader attempts to enable usage tracking during a record read
- **THEN** usage still does not change

### Requirement: Text distinguishes partial outcomes from success

CLI and MCP text SHALL identify reused IDs, duplicate reasons, unapplied field names, validation issues, retry content mismatch, conflicts and committed recovery IDs when applicable. Recall and context SHALL report degradation and reasons. Context SHALL report budget truncation even when empty. Diagnostics SHALL precede the searched and warning footer outside budgeted Markdown.

#### Scenario: Pin request was not applied
- **WHEN** `memory_write` folds an untyped duplicate requesting a new pin
- **THEN** text reports the original ID, `exact_duplicate` and `pinned` as not applied and structured differences remain available

#### Scenario: A retry used different text
- **WHEN** `memi write --key k "B"` reuses a key bound to "A"
- **THEN** the response reports the original ID and mismatch, not successful storage of B

#### Scenario: Empty text still explains omissions
- **WHEN** the query embedding times out and the only keyword hit exceeds the context budget
- **THEN** both clients report degradation and truncation with empty briefing text
