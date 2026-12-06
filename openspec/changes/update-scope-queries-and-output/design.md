# Design: scope patterns in reads, forgotten memories out of counts, full text output

## Context

Three findings from the first day of real use by agents (proposal.md). The code facts this design
starts from, at `main` `7b9950a`:

- **Allowlist patterns.** `[policy] allowed_scopes`, `--allow-scope` and MCP profile `scopes` take
  an exact scope, a prefix ending in `*`, or `*`. They are validated in `src/config.rs`
  (`allowed_scopes`, around line 236) and `src/mcp.rs` (profiles, around line 108) by validating the
  text before a trailing `*` as a scope. `ScopePolicy::allows` (`src/server.rs`) matches them;
  `ScopePolicy::narrow` intersects a profile's patterns with the server's.
- **Scope names.** `validate_scope` (`src/model.rs`) accepts any non-empty string of at most 512
  bytes without control characters, so `*` is a valid character anywhere in a scope name, including
  at the end. A store may therefore hold a literal scope `fleet:*`.
- **Read scope resolution.** `recall`, `context` and `similar` share `scopes()` in
  `src/retrieval.rs` (around line 179): explicit scopes are validated and each must pass the policy;
  without one, the implicit default set (default scope, plus `global` for recall and similar) keeps
  only allowed members and fails with `permission_denied` when none is left (archived DEV-11).
  `list` and `stats` (`src/ops/read.rs`) take one optional `scope` and check it with the policy.
- **The CLI's `--scope`** is a global, repeatable flag. `recall`, `context` and `similar` send all of
  them, `stats` and `export` send the last one, and `list` and the writes send
  `config.default_scope`, which is the last `--scope`, else `MEMI_SCOPE`, else the configured
  `default_scope`, else `global`. `recall`, `context` and `similar` send a `MEMI_SCOPE` default as the
  request's `default_scope` field so it stays implicit (DEV-11).
- **Statistics.** `stats` (`src/ops/read.rs`) lists every scope row of the `scopes` table that the
  policy allows, and adds every memory regardless of state to `total`, `kinds`, `pinned`,
  `never_used`, `insights` and `embedding`. `unconsolidated` already counts only live memories.
  The web UI's Overview prints these fields as returned, with no summing: its "All scopes" row is
  the result's totals (`web/ui/src/Overview.tsx`, lines 33 and 39). A reviewer's `TestServer` run
  with one live memory in each of two scopes and three forgotten ones in a third returned `total` 5
  and `never_used` 5 but `unconsolidated` 2, so the owner's observed Unconsolidated figure held no
  forgotten memories; only the other counts did.
  `embeddings status` (`src/ops/embeddings.rs`) takes its embedded, pending and failed counts from
  the all-scopes `stats` totals, and `server status`, `memi://health` and `doctor`'s `embeddings`
  check take theirs from `embeddings status`.
- **Scope listing.** `scopes` (`src/ops/read.rs`) lists every scope row with a `LEFT JOIN` count of
  live memories, so a scope whose memories are all forgotten (or purged) is listed with `live` 0.
  MCP `resources/list` builds one context resource per row of the same operation.
- **MCP prompts** (`src/mcp/workflows.rs`, around line 208) take an optional `scope` argument and,
  without it, use the session's default scope. They send that one scope as the explicit `scope` of
  `list` (`consolidate`) or `scopes` of `recall` (`recall_answer`) and `context` (`session_start`,
  `capture`). `consolidate` and `capture` then tell the agent to write into that scope.
- **Forgotten memories stay reachable** through `list --state forgotten` (`ListRequest.state`
  accepts `forgotten`), `get --include-forgotten` and `export --include-forgotten`.
- **Text rendering.** `render::text` (`src/render.rs`) returns a result's `text` field when it has
  one (context), else one `id<TAB>summary` line per element of `results` or `memories`, else
  `<method>: <json>`. It drives the CLI's `--text` output (`src/cli.rs`, around line 2047), the MCP
  text block through `render_tool` (`src/mcp.rs`, around line 860), and the `consolidate` and
  `recall_answer` prompts (`src/mcp/workflows.rs`, around lines 222 and 236). `render_tool` first
  turns any result with `memory.id` and `memory.summary` (remember, update, supersede, ...) into one
  `id<TAB>summary` line. A `get` result has `memories`, not `memory`, so its text comes from
  `render::text`: one `id<TAB>summary` line per memory, without the memory's text.

Nothing in this change is taken from QueryMT.

## Goals / Non-Goals

Goals:
- one pattern syntax for scope allowlists and for the scope arguments of reads;
- patterns that can never widen an access policy or disclose a disallowed scope;
- `stats`, `scopes` and embedding coverage that match what an agent can still recall;
- text output from which an agent can read a whole memory without `structuredContent`.

Non-goals: see proposal.md. In particular no patterns in writes or defaults, no new pattern forms,
no UI change, no schema change.

## D1. Pattern syntax and resolution

A scope argument of `recall`, `context`, `similar`, `list` or `stats` is a **pattern** when it is
`*` or ends in `*`; otherwise it is a **literal scope**, handled exactly as today. This is the
allowlist syntax: only a trailing `*` is special, a `*` elsewhere is an ordinary character, and
there is no escape.

Validation: `*` is valid; any other pattern is valid when the text before the trailing `*` passes
`validate_scope`. An invalid pattern fails with `invalid_argument`, like an invalid scope.

Resolution replaces `scopes()` in `src/retrieval.rs` with one resolver shared by the five reads
(`list` and `stats` call it with a one-element list):

```text
resolve(requested, default, include_global, policy, conn):
  if requested is empty:
      unchanged DEV-11 path (implicit default set, filtered by the policy,
      permission_denied when nothing is left)
  literals = [s for s in requested if not is_pattern(s)]
  patterns = [p for p in requested if is_pattern(p)]
  validate every literal and pattern            -> invalid_argument
  policy.check(each literal)                    -> permission_denied (as today)
  matched = { name in scopes table
              | some p in patterns matches name and policy.allows(name) }
  return sorted, deduplicated (literals ∪ matched)   # may be empty
```

- The pattern is matched against the names in the `scopes` table, in the same read transaction
  that runs the query. A scope created after that transaction is not included.
- An empty result set is a valid answer: `recall` and `similar` return no results, `context` an
  empty briefing, `list` an empty page, `stats` zero totals and an empty `scopes` map. It never
  falls back to the default scope: an empty set came from an explicit request.
- Hybrid recall with an empty resolved set may skip the query embedding; the result is the same
  either way.
- `list` with a pattern pages across all selected scopes in its usual order; the cursor stays valid
  as long as the filters, including the pattern, are the same.
- For `stats` with a pattern, the per-scope map holds the selected scopes (minus forgotten-only
  ones, D5) and the totals sum them.
- A literal scope whose name ends in `*` cannot be selected alone by a read; the pattern equal to
  its name selects it together with every other scope sharing the prefix (Decisions for review,
  item 2).

**Edge cases (owner's list):**
1. *A pattern that matches nothing* selects no scope; the call succeeds with an empty result.
2. *A pattern with literal scopes* gives the union, each scope searched once. Every literal is still
   checked against the policy; one disallowed literal fails the whole request with
   `permission_denied`.
3. *Patterns under a narrowing policy or profile* select only allowed scopes (D2).
4. *The default scope and `MEMI_SCOPE`* are always literal, also where MCP prompts use them (D3).
5. *`*` in scope names* is valid today, so a trailing `*` is ambiguous on reads; on reads it always
   means a pattern (Decisions for review, item 2).
6. *Writes* keep taking literal scopes (D3).

## D2. Patterns and the access policy

A pattern is intersected with the session's effective policy (the server's policy, narrowed by
the MCP profile through `ScopePolicy::narrow`) by keeping only the matched names that
`policy.allows`. So:

- a pattern never widens a policy: `*` under a policy that allows `work:*` selects only `work:`
  scopes;
- a pattern never fails with `permission_denied`. Its result depends only on the allowed scopes,
  so it is identical whether or not disallowed scopes match it, and it discloses nothing about
  them (memory-records "An access policy restricts scopes"; archived DEV-10);
- a literal scope keeps DEV-11's behaviour: a disallowed literal fails with `permission_denied`,
  and the implicit default set drops its disallowed members.

The alternative, refusing a pattern that cannot overlap the policy (for example `home:*` under
`work:*`) with `permission_denied`, is computable from the patterns alone and would disclose nothing
either. It adds a second rule for little gain (Decisions for review, item 3).

## D3. Literal scopes everywhere else

Only the five read arguments above are patterns. Literal, with a trailing `*` being part of the
name:
- the scope of every write: `remember`, `update` (which cannot change a scope), `supersede`,
  `consolidate`, `import` records, `sources sync`;
- the default scope from `MEMI_SCOPE`, `default_scope`, an MCP profile's `default_scope`, the CLI's
  `--scope` on a write, and a request's `default_scope` field;
- the scope arguments of `export`, `purge`, `wait --pending`, `events` and `sources`;
- `scopes --prefix` (already a literal prefix) and the `{scope}` of MCP resource URIs;
- the `scope` argument of the MCP prompts, given or defaulted (Decisions for review, item 8).

`purge` stays literal on purpose: a destructive operation should not widen by a typo.

**The CLI's `list` default.** Today `memi list` without `--scope` sends its default scope (possibly
from `MEMI_SCOPE`) as the request's `scope`. Once `scope` accepts patterns, `MEMI_SCOPE=fleet:*`
would silently become a pattern. To keep the default literal, `list` gets the optional
`default_scope` request field that `recall`, `context` and `similar` already have, with the same
meaning: the literal scope to use when `scope` is absent. The CLI sends `--scope` as `scope` and
otherwise its resolved default as `default_scope`. Per the parity rule, `memory_list` advertises the
same optional input (Decisions for review, item 4). `stats` needs no such field: without `--scope`
it covers every scope.

**MCP prompts.** A prompt's scope names the one scope that `consolidate` and `capture` ask the
agent to write into, and it defaults to the session's default scope, which must stay literal. The
prompts therefore pass their scope to `list`, `recall` and `context` without pattern resolution,
through an internal path that adds no protocol field (for `list` and `context`, the request's
`default_scope` already does this). `recall_answer` keeps searching only that scope, without
`global`.

## D4. Forgotten memories in counts

In `stats`, a forgotten memory counts only in `states.forgotten`, for its scope and in the totals.
It is left out of `total`, `kinds`, `unconsolidated` (already the case), `insights`, `pinned`,
`never_used` and `embedding`. `latest_memory_at` and `latest_insight_at` are times, not counts, and
stay as they are. Superseded, invalidated, expired and inactive memories keep counting as today:
the owner asked only about forgotten ones.

Implementation: in the grouped count query, keep the `effective_state` group for forgotten
memories but add their `count` only to `states`; equivalently, `Counts::add` skips every other
counter when `group.state == "forgotten"`. `total` then equals the sum of the non-forgotten state
counts.

Because `embeddings status` reads the `stats` totals, its `embedded`, `pending` and `failed`, the
`reembedding` flag derived from `pending`, `server status`'s pending and failed counts,
`memi://health` and `doctor`'s `embeddings` check all exclude forgotten memories with no further
code. `wait --pending` counts on its own (`src/ops/wait.rs`) and is not changed.

## D5. Forgotten-only scopes

A **forgotten-only scope** is a scope with no memory other than forgotten ones. This includes a
scope whose memories were all purged, since the `scopes` row outlives its memories.

- `scopes` lists only scopes with at least one memory that is not forgotten (`EXISTS` on a
  non-forgotten memory, instead of the plain `LEFT JOIN`). A scope with only superseded or
  invalidated memories is still listed, with `live` 0, because recall can still reach those with
  `include`.
- `stats` leaves a forgotten-only scope out of its per-scope map unless the request names it as a
  literal scope. With no scope or a pattern, the scope is omitted from `scopes`, but its forgotten
  memories still count in the totals' `states.forgotten`, so per-state totals are unchanged.
- `memi://scopes` and `resources/list` follow `scopes`; `memi://scopes/{scope}/stats` names its
  scope literally and keeps reporting it.
- Nothing new is needed to reach forgotten memories: `memi stats --scope <scope>`,
  `memi list --scope <scope> --state forgotten`, `memi get --include-forgotten <id>` and
  `memi export --scope <scope> --include-forgotten` all exist.

No flag to show hidden scopes is added (Decisions for review, item 5).

## D6. Text renderings

All changes are in `render::text`; `render_tool` keeps its one-line form for results with a single
`memory` (remember, update, supersede, consolidate, ...), and keeps the export note.

**Rows** for `recall`, `list` and `similar` (any result with `results` or `memories`, except `get`):

```text
<id>\t<scope>\t<kind>\t<summary>
```

One line per memory, tab-separated, in result order. The summary is printed as stored.

**`get`** prints each memory as labelled lines, memories separated by one blank line, then the
missing IDs:

```text
id: 0199...
scope: fleet:lstr
kind: fact
state: live
importance: 0.8
pinned: false
topics: backup, zfs
entities: lstr
summary: Nightly ZFS snapshots on lstr
metadata: {"source_file":"notes.md"}
link: supersedes -> 0198...
link: related <- 0197...
created_at: 2026-12-05T10:00:00Z
updated_at: 2026-12-05T10:00:00Z
text:
<the full text, verbatim, possibly several lines>

missing: 0196..., 0195...
```

- `importance` and `pinned` are always printed; `topics`, `entities`, `metadata` (`{}`), links,
  and `consolidated_at`, `expires_at` and `invalidated_at` are printed only when set or non-empty.
- `metadata` is the stored object as compact JSON, unchanged.
- Links show the relation, the direction (`->` outgoing, `<-` incoming) and the other memory's ID,
  as `get` returns them (already filtered by the access policy).
- `text:` comes last so that a multi-line text cannot be mistaken for a label.
- `missing:` appears only when IDs are missing.
- Not printed: `version`, `source`, `connections`, `managed`, `embedding`, `usage`,
  `near_duplicates` (Decisions for review, item 6).

**Where it shows:** the MCP text block of `memory_recall`, `memory_list`, `memory_similar` and
`memory_get`; `memi --text recall|list|similar|get`; and the rows embedded in the `consolidate`
(list) and `recall_answer` (recall) prompts. `session_start` and `capture` embed context briefings,
which have their own `text`, and do not change. `structuredContent` and JSON output do not change.

## D7. Testing

Each new scenario has one test named after it in snake_case, in the file tasks.md gives. Tests run
against their own `memi serve` started by `TestServer` (`tests/support/server.rs`) in a temporary
`MEMI_HOME`, with ephemeral ports and the fake embedding server where embeddings are needed. Policy
scenarios start the server with `--allow-scope`; profile scenarios configure a profile in the
temporary configuration. No test touches a real memi home, server, socket or port.

## Interaction with add-memi-ui

`add-memi-ui` is open and is not edited by this change.
- It MODIFIES `memory-records` "Get returns memories by ID" and `memory-server` "Server status is
  observable without starting a server", and ADDS `memory-records` "List can filter by literal
  text" and `memory-cli` "Configuration inspection shows the UI settings". This change MODIFIES none
  of those, and its ADDED requirement names do not collide, so there is no archive-order
  dependency.
- Its UI calls `stats`, `scopes`, `list` and `recall` through the operation catalog, so the UI
  Overview stops showing forgotten-only scopes and forgotten counts, and its scope inputs accept
  patterns, without a UI change. Its "Overview describes the current store and server" requirement
  says the Overview shows the `stats` counts, which stays true.
- Its `list` `text_contains` field and this change's `list` `default_scope` field are independent
  optional fields.

## Risks / Trade-offs

- [A script parses `memi --text` rows as `id<TAB>summary`] → the row gains two columns; `--text` is
  documented as human-readable, and JSON output is the stable interface.
- [A literal scope ending in `*` cannot be read alone] → no such scope is expected; the pattern
  equal to its name still includes it, and `get` by ID always works. Rejecting such names is
  item 2 of the decisions.
- [An agent writes to `fleet:*` meaning a pattern] → it creates the literal scope `fleet:*`, which
  `scopes` then lists. The memi skill should say patterns are for reads only (docs task).
- [`total` no longer equals the sum of `states`] → documented: `total` is the sum of the
  non-forgotten states.
- [A forgotten memory still pending embedding] → it no longer counts as pending, so `reembedding`
  may turn false while the worker still embeds forgotten memories; the worker is unchanged.
- [Large `get` texts in the MCP text block] → bounded by the 256 KiB text limit and 100 IDs per
  `get`; the same data is already in `structuredContent`.

## Migration Plan

**No schema change and no migration are needed.** Patterns are resolved against the existing
`scopes` table, the forgotten-only rule and the count changes are query changes, and renderings are
output only. The store's data stays intact; nothing is rewritten, moved or deleted. The control
protocol version does not change: the only added field is the optional `default_scope` on `list`
(item 4), and old clients that omit it keep working. Upgrading is `memi server restart`.

## Follow-ups (not in this change)

- Repeatable `scope` on `list` and `stats` (several patterns or literals in one call).
- A way to show forgotten-only scopes in `scopes`, if the owner wants one (item 5).
- Patterns in `export`, `wait --pending` or `events --scope`.
- A note in `skills/memi/SKILL.md` and `docs/` on scope patterns (included as a task here only as
  documentation of the new behaviour).

## Decisions for review

1. **Which reads take patterns.**
   - Options: (a) `recall`, `list` and `stats` only, as asked; (b) also `context` and `similar`,
     which share recall's scope resolver.
   - Recommendation: (b), which applies the owner's "add context and similar if cheap": they use
     the same resolver, so excluding them would take extra code. No answer is needed unless the
     owner wants (a).
2. **Scope names ending in `*`.** `validate_scope` accepts them, so `fleet:*` can be a stored scope.
   - Options: (a) keep names as they are; on reads a trailing `*` always means a pattern, which
     still includes the literal scope of that name; (b) also reject new scope names ending in `*`
     for writes, `MEMI_SCOPE`, `default_scope` and profile defaults, with `invalid_argument` or
     `invalid_config`, leaving existing data untouched; (c) add an escape syntax.
   - Recommendation: (a). It changes no write behaviour and no requirement on scope names, and no
     such scope is expected. (b) is the clean option if the owner prefers that an agent's
     `remember --scope 'fleet:*'` fail rather than create a literal scope; it would MODIFY
     memory-records "Every memory belongs to one scope" and touch import and sync.
3. **A pattern that cannot overlap the policy.**
   - Options: (a) treat it like any pattern: success with empty results; (b) fail with
     `permission_denied` when the pattern cannot match any scope the policy allows, decided from
     the patterns alone.
   - Recommendation: (a). One rule for all patterns, and no question of what "cannot overlap"
     means for nested prefixes. Neither option discloses disallowed scopes.
4. **Keeping the CLI's `list` default literal.**
   - Options: (a) add the optional `default_scope` field to the `list` request (and so to
     `memory_list`), as `recall`, `context` and `similar` have; (b) no new field: the CLI keeps
     sending its default as `scope`, so a `MEMI_SCOPE` ending in `*` acts as a pattern for `list`
     only; (c) item 2(b), which makes a default ending in `*` impossible.
   - Recommendation: (a). It is the existing mechanism from DEV-11 and keeps defaults literal
     everywhere. It is a new optional protocol field and MCP input, so it needs the owner's
     approval.
5. **Showing forgotten-only scopes.**
   - Options: (a) hide them with no flag; they stay reachable by naming the scope (`stats`, `list
     --state forgotten`, `export`) and by ID; (b) add `scopes --include-forgotten` and an
     `include_forgotten` field to `scopes` and `stats`.
   - Recommendation: (a), the minimal option. (b) is a follow-up if needed.
6. **Fields in the `get` text.**
   - Options: (a) the owner's list plus the ID: text, summary, scope, kind, state, importance,
     pinned, topics, entities, metadata, links and the set timestamps; (b) also `version` (useful for
     `update --expected-version`) and `source`; (c) every field of the JSON.
   - Recommendation: (a), as ruled. Adding `version` and `source` is two lines if wanted.
7. **Row format for recall, list and similar.**
   - Options: (a) `id<TAB>scope<TAB>kind<TAB>summary`; (b) keep `id<TAB>summary` and add
     `[scope, kind]` after the summary.
   - Recommendation: (a): fixed columns, easy for agents and `cut`, and the ID stays first.
   `similar` is included because it shares the renderer; excluding it would need extra code.
8. **The `scope` argument of MCP prompts.** Today the prompts send it (or the session's default
   scope) as an explicit scope, so with patterns it would become one, including a profile default
   ending in `*`.
   - Options: (a) literal, like the default scope: `consolidate` and `capture` tell the agent to
     write into that scope, which only a literal scope can be; (b) a pattern for `consolidate` and
     `recall_answer` only, literal for `session_start` and `capture`, with the session default
     always literal.
   - Recommendation: (a). One rule for prompts, and the default stays literal everywhere.
