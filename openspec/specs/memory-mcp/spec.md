# memory-mcp Specification

## Purpose
The memi server's optional MCP interface serves Streamable HTTP on a private Unix socket and,
opt-in, over TCP (with an optional bearer token), and provides a stdio bridge. Every memi
operation is a tool with the CLI's inputs and results. Session profiles govern tool access, scope
and read-only policy; tools have concise descriptions and return structured content with a text
rendering that stands on its own (rows with ID, scope, kind and summary; full records for
`memory_get`), while `outputSchema` is advertised only when enabled. The interface also serves
resources (including server health), prompts and the memi skill.

## Requirements

### Requirement: MCP is an add-on of the server

`memi serve --mcp`, or `mcp = true` in the server configuration, SHALL enable MCP in the server process that serves the CLI. MCP sessions SHALL use the same store and change feed as CLI requests. When MCP is not enabled, the server SHALL open no MCP socket or port, and SHALL refuse MCP sessions with `mcp_disabled`.

#### Scenario: MCP disabled
- **WHEN** the server runs without `--mcp` and `memi mcp` starts
- **THEN** `memi mcp` exits 2 with error code `mcp_disabled` on stderr and writes nothing to stdout, and no `mcp.sock` exists

#### Scenario: Shared store
- **WHEN** an MCP client calls `memory_remember`, and `memi recall` then runs for the same text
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
- **WHEN** a client starts `memi mcp`, initializes, lists tools and calls `memory_remember`
- **THEN** every line on stdout is a JSON-RPC message, and the call returns the new memory

#### Scenario: Server goes away
- **WHEN** the server is stopped while a `memi mcp` session is open
- **THEN** `memi mcp` exits 2 with `daemon_unavailable` on stderr, and closes stdout without writing a partial message

#### Scenario: Bridge with opt-in start
- **WHEN** no server runs and a client starts `memi mcp --start-server`
- **THEN** a server is started with MCP enabled, and the session works

### Requirement: MCP over TCP is opt-in with an optional token

When an MCP port is set (`--mcp-port`, `MEMI_MCP_PORT` or `mcp_port` in the configuration), the server SHALL also serve MCP Streamable HTTP over TCP, with the same paths, on the host set by `--mcp-host`, `MEMI_MCP_HOST` or `mcp_host` (default `127.0.0.1`). When a token is set (`--mcp-token`, `MEMI_MCP_TOKEN` or `mcp_token`), every TCP request SHALL carry it as a bearer token. Without a token, TCP requests SHALL need no authentication.

#### Scenario: Loopback listener without a token
- **WHEN** `MEMI_MCP_PORT=3040 memi serve --mcp` runs and a client connects to `http://127.0.0.1:3040/mcp` without credentials
- **THEN** the session works

#### Scenario: Host from the environment
- **WHEN** `MEMI_MCP_HOST=0.0.0.0 MEMI_MCP_PORT=3040 memi serve --mcp` runs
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

Each session SHALL select one profile by URL path or, for `memi mcp`, by `--profile`, then `MEMI_MCP_PROFILE`, then `default`. Profiles set tools, read-only mode, allowed scopes and default scope within server policy. Unless explicitly configured, the server SHALL provide `default` (agent tools), `admin` (all tools), `reader` (passive reads) and `contributor` (reads with usage tracking and limited writes), as defined below.

#### Scenario: Configured profile
- **WHEN** configured profile `notes` has `read_only = true` and `scopes = ["notes:*"]` and a client uses `/mcp/notes`
- **THEN** only read-only tools are listed and recall on `global` fails with `permission_denied`

#### Scenario: Profile cannot widen the policy
- **WHEN** the server allows only `work:*` and a profile allowing `*` recalls from `global`
- **THEN** the call fails with `permission_denied`

#### Scenario: Profile hides a tool
- **WHEN** a configured profile lists the `agent` toolset without `memory_used`
- **THEN** `memory_used` is absent and calls fail as unknown tool

#### Scenario: Bridge profile
- **WHEN** a client starts `memi mcp --profile admin`
- **THEN** `tools/list` includes the admin tools

#### Scenario: Bridge profile from the environment
- **WHEN** `MEMI_MCP_PROFILE=admin` is set and clients start `memi mcp` and `memi mcp --profile default`
- **THEN** the first lists admin tools and the second only the agent toolset

#### Scenario: Reader is passive
- **WHEN** the built-in reader recalls, gets a record with `no_touch=false`, reads its resource and requests a recall prompt
- **THEN** exactly the five reader tools are listed, writes and `memory_used` are unavailable and no usage counter changes

#### Scenario: Contributor can correct but not administer
- **WHEN** a session uses `/mcp/contributor` on a writable server
- **THEN** exactly nine tools are listed, `memory_supersede` works and `memory_vocab_admin` and `memory_forget` are unavailable

### Requirement: Every CLI operation is an MCP tool

Every memi operation SHALL be an MCP tool named `memory_` plus the CLI command name, with dashes as underscores. A command group (`link`, `sources`, `embeddings`, `entity`) SHALL be one tool with an `action`; `vocab` SHALL be two, reads in `memory_vocab`, changes in `memory_vocab_admin`. Arguments SHALL be the request fields, named like the CLI's long options, dashes as underscores. Only `serve`, `server`, `mcp`, `exec`, `config`, `completions`, `version` and `help` SHALL be CLI-only.

#### Scenario: Parity check
- **WHEN** the test suite enumerates the operation catalog and calls `tools/list` in a session with the `admin` profile
- **THEN** every operation except the CLI-only commands has exactly one tool, and every tool maps to an operation

#### Scenario: Same result as the CLI
- **WHEN** `memi stats --scope s` and the tool `memory_stats` with `{"scope":"s"}` run against the same server
- **THEN** the tool's `structuredContent` equals the CLI's JSON output

#### Scenario: Split groups map to two tools
- **WHEN** an `admin` session lists tools, calls `memory_vocab` with `{"action":"list"}` and `memory_vocab_admin` with `{"action":"bind","vocabulary":"software","pattern":"project:*"}`
- **THEN** both tools are listed, each result equals the matching `memi vocab list` and `memi vocab bind` JSON output, and `memory_vocab` has no `bind` action

### Requirement: Tools are grouped into toolsets

Every tool SHALL belong to the `agent` or the `admin` toolset. The `agent` toolset holds:
- remember, recall, context, get, list, update, history, used;
- supersede, invalidate, restore, forget;
- link, consolidate, similar, stats, scopes;
- vocab, graph.

The `admin` toolset holds every other tool.

#### Scenario: Default toolset
- **WHEN** a session uses the `default` profile
- **THEN** `tools/list` returns the 19 `agent` tools and no `admin` tool

#### Scenario: All tools
- **WHEN** a session uses the `admin` profile
- **THEN** `tools/list` also includes `memory_purge`, `memory_embeddings` and `memory_doctor`

#### Scenario: Vocabulary and entity changes are admin tools
- **WHEN** a `default` session and an `admin` session list tools
- **THEN** both list `memory_vocab` and `memory_graph`, and only the `admin` session lists `memory_vocab_admin` and `memory_entity`

### Requirement: Tools describe their purpose and inputs

Every tool SHALL have a concise description of its purpose and key behaviour. Every property in its input schema SHALL have a description.

#### Scenario: Tools describe themselves
- **WHEN** a client lists tools in an admin session
- **THEN** each tool has a concise, non-placeholder description, and every input property, including properties in referenced schemas, has a description

### Requirement: Tool results are structured with a text rendering

Tools SHALL declare an `outputSchema` only when `[mcp] output_schema` is enabled (off by default). A successful call SHALL always return the operation's JSON result as `structuredContent` and one text block: a concise rendering, citing memory IDs, for clients that do not read structured output. In the text of `recall`, `list` and `similar`, each memory SHALL be one line with its ID, scope, kind and summary, tab-separated, and `recall` and `list` text ends with `searched:` and `warning:` lines.

#### Scenario: Output schema is opt-in
- **WHEN** a client lists and calls tools with the default configuration, then with `[mcp] output_schema` enabled
- **THEN** only the enabled server lists output schemas, successful calls in both return structured content and text, and the enabled server's structured result conforms to its schema

#### Scenario: Recall result
- **WHEN** `memory_recall` returns two results
- **THEN** `structuredContent.results` holds both, and the text block lists both IDs with their summaries

#### Scenario: Recall rows carry scope and kind
- **WHEN** `memory_recall` with `{"scopes":["a","b"],"query":"x"}` returns a `fact` from `a` and a `note` from `b`, and `memory_list` with `{"scopes":["a"]}` returns the fact
- **THEN** each memory line is `<id>`, scope, kind and summary separated by tabs, such as `<id>\ta\tfact\t<summary>`, and the last lines are `searched: a, b` and `searched: a`

#### Scenario: Write results keep their one-line text
- **WHEN** `memory_remember` stores a memory
- **THEN** the text block is the single line `<id>\t<summary>`

#### Scenario: Prompts show the same rows
- **WHEN** a scope has three unconsolidated memories and the client gets prompt `consolidate` with that scope
- **THEN** the returned messages contain one line per memory with its ID, scope, kind and summary

### Requirement: Operation failures are tool errors

A failure of the operation itself, such as `not_found`, `conflict`, `invalid_argument` or `permission_denied`, SHALL return a tool result with `isError` true. Its `structuredContent` SHALL be the error object the CLI prints. Only unknown tools and malformed JSON-RPC SHALL produce JSON-RPC errors.

#### Scenario: Unknown memory
- **WHEN** `memory_get` is called with an unknown ID
- **THEN** the result has `isError` true and `structuredContent.error.code` `not_found`

### Requirement: Tools carry accurate annotations

A tool SHALL set `readOnlyHint` true exactly when it changes no memory, link, source or setting; updating usage counters does not count as a change. `destructiveHint` SHALL be true for `memory_forget`, `memory_purge`, `memory_invalidate`, `memory_supersede` and `memory_entity`. `idempotentHint` SHALL be true for read-only tools other than `memory_used`, and for `memory_link`, `memory_restore`, `memory_vocab_admin` and `memory_entity`. `openWorldHint` SHALL be false.

#### Scenario: Read-only tools for plan modes
- **WHEN** a client lists the `agent` tools
- **THEN** recall, context, get, list, history, used, similar, stats, scopes, vocab and graph have `readOnlyHint` true, and the others have it false

#### Scenario: Admin tool annotations
- **WHEN** an `admin` session lists tools
- **THEN** `memory_vocab_admin` and `memory_entity` have `readOnlyHint` false and `idempotentHint` true, and only `memory_entity` of the two has `destructiveHint` true

### Requirement: Read-only sessions hide mutating tools

A session SHALL be read-only when its profile or server is read-only. It SHALL list only tools with `readOnlyHint` true and refuse calls to mutating tools with `read_only` when otherwise available in its profile. Usage recording SHALL continue unless the read is passive, including all reads by the built-in `reader`. Read-only sessions SHALL NOT stop server background work.

#### Scenario: Read-only listing
- **WHEN** a configured profile selects all tools and `read_only = true`, and a session with it lists tools and calls `memory_remember`
- **THEN** `tools/list` contains no tool with `readOnlyHint` false, and the call fails with `read_only`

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

The server SHALL offer four prompts, each filled with current data from the store:
- `consolidate`, with arguments `scope` and `limit`;
- `recall_answer`, with `question` and `scope`;
- `session_start`, with `scope`;
- `capture`, with `text` and `scope`.

Each prompt SHALL name the memi tools that the model is asked to call next.

#### Scenario: Consolidate prompt
- **WHEN** a scope has three unconsolidated memories and the client gets prompt `consolidate` with that scope
- **THEN** the returned messages contain the three IDs and summaries, and name the tool `memory_consolidate`

#### Scenario: Recall-answer prompt
- **WHEN** two memories match a question and the client gets prompt `recall_answer` with that question
- **THEN** the returned messages contain both memories' IDs, ask for an answer that cites them, and name the tool `memory_used`

#### Scenario: Session-start prompt
- **WHEN** a scope has a pinned memory and the client gets prompt `session_start` with that scope
- **THEN** the returned messages contain the scope's context briefing, starting with the pinned memory

#### Scenario: Capture prompt
- **WHEN** the client gets prompt `capture` with a text
- **THEN** the returned messages contain the text, ask for durable facts to be extracted from it, and name the tool `memory_remember`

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

When the client negotiates the MCP Skills extension, the server SHALL list one skill, `memi`. Its files SHALL be readable through the extension, and SHALL be those in the repository's `skills/memi/` directory. The skill explains when to recall, remember, mark memories used, supersede and consolidate, and how to write `type:key` entities and relations after reading the vocabulary with `memory_vocab`, and to read the graph.

#### Scenario: Skill listing
- **WHEN** a client with skills support lists skills
- **THEN** it sees `memi`, and reading its `SKILL.md` returns the file `skills/memi/SKILL.md`

#### Scenario: Skill explains vocabularies
- **WHEN** a client reads the `memi` skill's `SKILL.md`
- **THEN** it names `memory_vocab`, `memory_graph` and `memory_link`, and shows an entity written as `type:key`

### Requirement: Server instructions describe this memory

Initialization `instructions` SHALL describe the effective profile, read-only status, allowed scopes when restricted, search and write defaults, semantic availability and any degradation reason. They SHALL recommend only tools the session can call. Guidance SHALL distinguish task briefing from lookup, cite IDs, and, where available, recommend recording durable facts, correcting changed knowledge and marking helpful records used. An unconsolidated count alone SHALL NOT mandate consolidation.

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

The built-in `reader` SHALL offer only `memory_recall`, `memory_context`, `memory_get`, `memory_scopes` and `memory_list`. It SHALL be read-only and force `no_touch` on all reads, including prompts and resources. `contributor` SHALL add only `memory_remember`, `memory_supersede`, `memory_update` and `memory_vocab` to that list, with ordinary usage tracking and server restrictions.

#### Scenario: Reader stays passive across surfaces
- **WHEN** a caller explicitly requests touching a record through the reader profile
- **THEN** it remains a passive read

### Requirement: Text distinguishes partial outcomes from success

MCP and CLI `--text` SHALL preserve rows. For `remember` with `created:false` they SHALL identify the reused ID, reason and differing field names or `content_matches:false`. Recall and context SHALL report degraded signals and reasons; context SHALL report budget truncation even when empty. Diagnostics SHALL precede the `searched:` and warning footer and stay outside budgeted Markdown.

#### Scenario: Pin request was not applied
- **WHEN** `memory_remember` folds a duplicate requesting `pinned:true` for an unpinned memory
- **THEN** the text names the reused ID, `exact_duplicate` and `pinned` as not applied, structured differences remain available and no pin is set

#### Scenario: A retry used different text
- **WHEN** `memi remember --text --key k "B"` reuses a key bound to "A"
- **THEN** it reports the original ID and content mismatch rather than claiming to store "B"

#### Scenario: Empty text still explains omissions
- **WHEN** semantic search times out and a task's only keyword match exceeds its context budget
- **THEN** CLI and MCP text report both degradation and truncation, and structured output has empty `text`, `degraded` and `truncated:true`
