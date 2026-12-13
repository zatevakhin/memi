## MODIFIED Requirements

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

### Requirement: Server instructions describe this memory

Initialization `instructions` SHALL describe the effective profile, read-only status, allowed scopes when restricted, search and write defaults, semantic availability and any degradation reason. They SHALL recommend only tools the session can call. Guidance SHALL distinguish task briefing from lookup, cite IDs, and, where available, recommend recording durable facts, correcting changed knowledge and marking helpful records used. An unconsolidated count alone SHALL NOT mandate consolidation.

#### Scenario: No embedding endpoint
- **WHEN** a session initializes without an embedding endpoint
- **THEN** the instructions explain why recall is keyword-only

#### Scenario: Reader guidance matches the available tools
- **WHEN** the built-in reader initializes without configured scope defaults
- **THEN** instructions explain discovery across allowed scopes without asking it to store, mark used or consolidate records

### Requirement: Read-only sessions hide mutating tools

A session SHALL be read-only when its profile or server is read-only. It SHALL list only tools with `readOnlyHint` true and refuse calls to mutating tools with `read_only` when otherwise available in its profile. Usage recording SHALL continue unless the read is passive, including all reads by the built-in `reader`. Read-only sessions SHALL NOT stop server background work.

#### Scenario: Read-only listing
- **WHEN** a configured profile selects all tools and `read_only = true`, and a session with it lists tools and calls `memory_remember`
- **THEN** `tools/list` contains no tool with `readOnlyHint` false, and the call fails with `read_only`

## ADDED Requirements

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
