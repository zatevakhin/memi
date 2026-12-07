# Proposal: scope patterns in reads, forgotten memories out of counts, full text output

## Why

The first day of real use by agents showed three problems.

1. **Reads take only literal scopes.** Agents now keep one scope per machine (`fleet:<machine>`)
   plus `fleet`, and one per project (`project:<name>`). A fleet-wide search must list every
   `fleet:` scope by name, and the list grows with each new machine or project. The access policy
   already has a pattern syntax for this (`fleet:*`, `*`), but the scope arguments of `recall`,
   `list` and `stats` do not accept it.
2. **Forgotten memories still show up.** When every memory of a scope has been superseded into
   other scopes and then forgotten, the scope still appears in `scopes` (with `live` 0) and as a
   row in `stats`. Forgotten memories also count in the `stats` total, the kind counts, the pinned,
   insight and never-used counts, and embedding coverage (`embeddings status`, `server status`,
   `memi://health`). An observed store reported 243 memories and 243/243 embedded while 234 were
   live and 9 forgotten.
3. **Text output hides the record.** Some MCP clients show the agent only the text block of a tool
   result, not `structuredContent`. For `memory_get` that text is one `id<TAB>summary` line per
   memory, so the agent never sees the memory's text. Recall and list rows show no scope or kind,
   so a multi-scope recall cannot tell where each result lives. The CLI's `--text` output and the
   MCP prompts use the same rendering.

## What Changes

- **Scope patterns in reads.** The scope arguments of `recall`, `context`, `similar`, `list` and
  `stats` (CLI `--scope`, MCP and protocol `scopes`/`scope`) accept the access policy's pattern
  syntax: `*` matches every scope, and a value ending in `*` matches every scope starting with the
  text before it. A pattern selects the existing scopes it matches that the access policy allows;
  it never widens the policy and never fails with `permission_denied`. Patterns combine with
  literal scopes as a union. A pattern that matches nothing gives an empty, successful result.
  Literal scopes behave as before, including `permission_denied` for a disallowed one and the
  filtering of the implicit default set (archived DEV-11).
- **Patterns stay out of everything else.** The default scope (`--scope` on writes, `MEMI_SCOPE`,
  `default_scope`, an MCP profile's default scope, a request's `default_scope`), every write, the
  `scope` argument of the MCP prompts, and the scope arguments of `export`, `purge`, `wait`,
  `events`, `sources` and `scopes --prefix` keep taking scopes literally.
- **Forgotten memories leave the counts.** In `stats`, forgotten memories count only in the
  `forgotten` state count: not in `total`, kinds, unconsolidated, insights, pinned, never used or
  embedding coverage. `embeddings status` (and the server status, health resource and `doctor`
  check built on it) report coverage without forgotten memories.
- **Forgotten-only scopes are hidden.** `scopes` lists only scopes holding at least one memory that
  is not forgotten. `stats` leaves such a scope out of its per-scope counts unless the scope is
  named literally; its forgotten memories still count in the totals' `forgotten` state count.
  Forgotten memories stay reachable with `list --state forgotten`, `get --include-forgotten` and
  `stats --scope <scope>`. No new flag or field.
- **Text rendering.** In the text block of MCP tool results and in the CLI's `--text` output:
  - `recall`, `list` and `similar` print one line per memory: ID, scope, kind and summary;
  - `get` prints each memory in full: ID, scope, kind, state, importance, pinned, topics, entities,
    summary, metadata as JSON, links, the set timestamps, and the full text; then missing IDs.

  The MCP prompts `consolidate` and `recall_answer`, which embed list and recall renderings, show
  the new rows. `structuredContent`, the CLI's JSON output and the text of every other tool stay as
  they are.

## Non-goals

- Patterns anywhere except the five read operations above: no patterns in writes, the default
  scope, export, purge, wait, events or sources.
- Other pattern forms: no `*` in the middle of a scope, no `?`, no regular expressions, no negation.
- Repeatable `scope` on `list` and `stats`: they keep one scope argument, which may now be a
  pattern.
- Changing which scope names are valid (Decisions for review, item 2).
- Hiding superseded, invalidated, expired or inactive memories from counts: only forgotten
  memories change.
- New flags or fields to show forgotten-only scopes.
- Any change to the web UI or to `add-memi-ui`. The UI reads `stats` and `scopes`, so its Overview
  follows the server.
- Any change to the shape of `structuredContent`, JSON output or protocol results, or to the store
  schema.
- Nothing is taken from the upstream runtime in this change.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `memory-records`: adds scope patterns for reads, the policy rule for patterns and the literal
  scopes elsewhere; changes `stats` and `scopes` for forgotten memories and patterns.
- `memory-retrieval`: recall's scope resolution names patterns.
- `embedding-pipeline`: embedding coverage excludes forgotten memories.
- `memory-mcp`: text renderings of list-like results and of `get`.
- `memory-cli`: `--text` output follows the new renderings.

## Impact

- **CLI arguments:** `memi recall --scope`, `memi context --scope`, `memi similar --scope`,
  `memi list --scope` and `memi stats --scope` accept patterns (`*`, `<prefix>*`). No new flag.
  Shell users must quote patterns (`--scope 'fleet:*'`).
- **CLI output:**
  - `memi stats` JSON: `total`, `kinds`, `unconsolidated`, `insights`, `pinned`, `never_used` and
    `embedding` exclude forgotten memories; the `scopes` map omits forgotten-only scopes unless
    named literally. Field names and shapes are unchanged.
  - `memi scopes` JSON omits forgotten-only scopes.
  - `memi embeddings status`, `memi server status` (pending and failed counts) and `memi doctor`'s
    `embeddings` check exclude forgotten memories.
  - `memi --text recall|list|similar` rows gain scope and kind; `memi --text get` prints full
    records. Any script parsing the old `id<TAB>summary` lines of these commands breaks.
- **MCP tools:**
  - inputs: `memory_recall`, `memory_context` and `memory_similar` (`scopes`), `memory_list` and
    `memory_stats` (`scope`) accept patterns; their input-schema descriptions say so.
    `memory_list` gains the optional `default_scope` input (approved by the owner, see Control protocol).
  - text blocks of `memory_recall`, `memory_list`, `memory_similar` and `memory_get` change as
    above. `structuredContent` is unchanged except for the `stats` and `scopes` counts above.
  - `memory_stats`, `memory_scopes` and `memory_embeddings` (`status`) results change as the CLI's.
- **MCP prompts:** `consolidate` and `recall_answer` show scope and kind in their memory rows. The
  prompts' `scope` argument stays literal (design, Decisions for review, item 8).
- **MCP resources:** `memi://scopes` and the per-scope context resources of `resources/list` omit
  forgotten-only scopes; `memi://scopes/{scope}/stats` and `memi://health` counts exclude
  forgotten memories. `{scope}` in resource URIs stays literal.
- **Control protocol:** no new method. The `recall`, `context`, `similar`, `list` and `stats`
  request fields accept patterns; `stats`, `scopes` and `embeddings.status` results change as
  above. One new optional request field, approved by the owner (design, Decisions for review, item 4):
  `default_scope` on `list`, as `recall`, `context` and `similar` already have, so that the CLI's
  `MEMI_SCOPE` default stays literal. `memory_list` advertises it as an optional input (parity
  rule). The protocol version is unchanged; clients that omit the field keep working.
- **Web UI (`add-memi-ui`):** its `POST /api/stats`, `/api/scopes`, `/api/list` and `/api/recall`
  go through the same operations, so they accept patterns and show the new counts. No UI change.
- **Store:** no schema change and no migration. Stored data is untouched.
- **External interfaces:** none added or changed (embedding endpoint, MCP version and extensions
  as before).
