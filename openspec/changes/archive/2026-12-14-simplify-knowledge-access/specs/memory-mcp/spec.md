## MODIFIED Requirements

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

Every operational request SHALL map to a tool in the unrestricted admin catalog. Primary tools use `memory_<command>`. Groups use an `action`; maintenance keeps individual `memory_<subcommand>` tools. Package reads use `memory_catalog`, package changes `memory_package`, saved view changes `memory_view`. CLI-only commands remain serve, server, mcp, exec, config, completions, version and help. Request names use snake case. Retired tools SHALL NOT remain aliases.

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

### Requirement: Built-in compact profiles have fixed tool lists

`reader` SHALL offer the six primary tools other than `memory_write`, read-only and always forcing no-touch on tools, prompts and resources. `contributor` SHALL expose the seven agent tools with ordinary usage tracking and server restrictions. Profile names remain independently configurable.

#### Scenario: Reader stays passive across surfaces
- **WHEN** a reader attempts to enable usage tracking during a record read
- **THEN** usage still does not change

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

### Requirement: The memi skill is served

Clients negotiating the MCP Skills extension SHALL see the repository `memi` skill. It SHALL explain when to use context, recall, query, catalog, get, history and write; how to reuse views, handle incomplete captures and conflict recovery, and where to find the optional agent formalization guide. Distinguish admin tasks from normal agent work.

#### Scenario: Skill listing
- **WHEN** a skills client reads `memi` and its `SKILL.md`
- **THEN** the file matches `skills/memi/SKILL.md`

#### Scenario: Skill explains vocabularies
- **WHEN** a client reads the skill
- **THEN** it demonstrates `type:key`, package discovery, plain and typed writes and use of an existing view without relying on retired tools
