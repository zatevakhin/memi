# memory-mcp Delta

## ADDED Requirements

### Requirement: Get text shows full records

The text rendering of `get` SHALL show each returned memory in full, as labelled lines: ID, scope, kind, state, importance, pinned, topics, entities, summary, metadata as compact JSON, each link with its relation, direction and other ID, and the created, updated, consolidated, expires and invalidated times, then the full text. Lines for empty or unset values SHALL be omitted. Missing IDs SHALL be listed last.

#### Scenario: Get text shows the whole memory
- **WHEN** a memory has a two-line text, a summary, kind `fact`, topics, entities, metadata `{"k":"v"}` and an outgoing `related` link, and `memory_get` is called with its ID
- **THEN** the text block contains its ID, scope, kind, state, importance, pinned, topics, entities, summary, `{"k":"v"}`, the link's relation and target ID, `created_at` and both lines of the text, and `structuredContent` equals the output of `memi get <id>`

#### Scenario: Get text lists missing IDs
- **WHEN** `memory_get` is called with a known and an unknown ID
- **THEN** the text block shows the known memory in full and ends with a line naming the unknown ID as missing

## MODIFIED Requirements

### Requirement: Tool results are structured with a text rendering

Tools SHALL declare an `outputSchema` only when `[mcp] output_schema` is enabled (off by default). A successful call SHALL always return the operation's JSON result as `structuredContent` and one text block: a concise rendering, citing memory IDs, for clients that do not read structured output. In the text of `recall`, `list` and `similar`, each memory SHALL be one line with its ID, scope, kind and summary, tab-separated.

#### Scenario: Output schema is opt-in
- **WHEN** a client lists and calls tools with the default configuration, then with `[mcp] output_schema` enabled
- **THEN** only the enabled server lists output schemas, successful calls in both return structured content and text, and the enabled server's structured result conforms to its schema

#### Scenario: Recall result
- **WHEN** `memory_recall` returns two results
- **THEN** `structuredContent.results` holds both, and the text block lists both IDs with their summaries

#### Scenario: Recall rows carry scope and kind
- **WHEN** `memory_recall` with `{"scopes":["a","b"],"query":"x"}` returns a `fact` from `a` and a `note` from `b`, and `memory_list` with `{"scope":"a"}` returns the fact
- **THEN** each text line is `<id>`, scope, kind and summary separated by tabs, such as `<id>\ta\tfact\t<summary>`

#### Scenario: Write results keep their one-line text
- **WHEN** `memory_remember` stores a memory
- **THEN** the text block is the single line `<id>\t<summary>`

#### Scenario: Prompts show the same rows
- **WHEN** a scope has three unconsolidated memories and the client gets prompt `consolidate` with that scope
- **THEN** the returned messages contain one line per memory with its ID, scope, kind and summary
