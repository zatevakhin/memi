## MODIFIED Requirements

### Requirement: Sessions use profiles

Each MCP session SHALL use one profile, chosen by the URL path or, for `memi mcp`, by `--profile`, then the `MEMI_MCP_PROFILE` environment variable, then `default`. A profile sets the toolset or tool list, read-only mode, allowed scopes and default scope. The built-in profiles are:
- `default`: the `agent` toolset;
- `admin`: all tools.

A profile SHALL never widen the server's own policy or read-only mode.

#### Scenario: Configured profile
- **WHEN** the configuration defines profile `notes` with `read_only = true` and `scopes = ["notes:*"]`, and a client uses `/mcp/notes`
- **THEN** `tools/list` lists only read-only tools, and `memory_recall` on scope `global` fails with `permission_denied`

#### Scenario: Profile cannot widen the policy
- **WHEN** the server allows only `work:*`, a configured profile allows `*`, and a session with that profile recalls from `global`
- **THEN** the call fails with `permission_denied`

#### Scenario: Profile hides a tool
- **WHEN** a configured profile lists the `agent` toolset without `memory_used`
- **THEN** `tools/list` has no `memory_used`, and a call to it fails as an unknown tool

#### Scenario: Bridge profile
- **WHEN** a client starts `memi mcp --profile admin`
- **THEN** `tools/list` includes the `admin` tools

#### Scenario: Bridge profile from the environment
- **WHEN** a client starts `memi mcp` with `MEMI_MCP_PROFILE=admin`, then `memi mcp --profile default` with the same variable
- **THEN** the first session's `tools/list` includes the `admin` tools, and the second lists only the `agent` tools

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

### Requirement: Tools carry accurate annotations

A tool SHALL set `readOnlyHint` true exactly when it changes no memory, link, source or setting; updating usage counters does not count as a change. `destructiveHint` SHALL be true for `memory_forget`, `memory_purge`, `memory_invalidate`, `memory_supersede` and `memory_entity`. `idempotentHint` SHALL be true for read-only tools other than `memory_used`, and for `memory_link`, `memory_restore`, `memory_vocab_admin` and `memory_entity`. `openWorldHint` SHALL be false.

#### Scenario: Read-only tools for plan modes
- **WHEN** a client lists the `agent` tools
- **THEN** recall, context, get, list, history, used, similar, stats, scopes, vocab and graph have `readOnlyHint` true, and the others have it false

#### Scenario: Admin tool annotations
- **WHEN** an `admin` session lists tools
- **THEN** `memory_vocab_admin` and `memory_entity` have `readOnlyHint` false and `idempotentHint` true, and only `memory_entity` of the two has `destructiveHint` true

### Requirement: The memi skill is served

When the client negotiates the MCP Skills extension, the server SHALL list one skill, `memi`. Its files SHALL be readable through the extension, and SHALL be those in the repository's `skills/memi/` directory. The skill explains when to recall, remember, mark memories used, supersede and consolidate, and how to write `type:key` entities and relations after reading the vocabulary with `memory_vocab`, and to read the graph.

#### Scenario: Skill listing
- **WHEN** a client with skills support lists skills
- **THEN** it sees `memi`, and reading its `SKILL.md` returns the file `skills/memi/SKILL.md`

#### Scenario: Skill explains vocabularies
- **WHEN** a client reads the `memi` skill's `SKILL.md`
- **THEN** it names `memory_vocab`, `memory_graph` and `memory_link`, and shows an entity written as `type:key`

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
