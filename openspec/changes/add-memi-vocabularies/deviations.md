# Deviations

## DEV-1: Milestones differ from the suggested split
- Ref: tasks.md, milestones V1 to V7
- Planned: V1 store migration, vocabularies, bindings and check; V2 entities and enforcement; V3 typed relations; V4 reads (neighbour summary, graph read, vocab read, skill); V5 UI; docs.
- Implemented: the graph read moved into V3 with typed relations; export and import format 2 got their own milestone V4; V5 holds the remaining agent reads (neighbours, get text, skill, final toolsets); the vocabulary read is in V1; docs are a task in every milestone; V7 is the clean-check verification on the owner's export.
- Why: a thing-to-thing relation can be observed only through the graph read, so V3 could not be tested alone; export and import touch every new record type and are reviewable on their own; the vocabulary read is needed to review V1.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The suggested split was guidance, not a requirement; every milestone stays usable on its own and each scenario keeps one named test. tasks.md already describes the order; no further change.

## DEV-2: Diagrams are mermaid, not ASCII
- Ref: design.md (D1, D5, D21)
- Planned: ASCII sketches where useful.
- Implemented: mermaid blocks.
- Why: `openspec/config.yaml` requires diagrams as ```mermaid blocks.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The project rule in `openspec/config.yaml` takes precedence; nothing to change.

## DEV-3: No memory-cli delta and no change to the server instructions
- Ref: instructions, "Delta specs" (memory-cli and memory-mcp listed as likely modified); design D14
- Planned: memory-cli likely modified; agents read the vocabulary through MCP, CLI and the skill.
- Implemented: no memory-cli requirement changes (new commands are specified in the capabilities that own them, and no CLI-wide rule changes); the vocabulary resource is a template like `memi://scopes/{scope}/stats` rather than listed per scope, and the server instructions are unchanged. Agents reach the vocabulary through `memory_vocab`, the resource, `memi vocab show`, the skill and every violation error.
- Why: both MCP requirements were at the 500-character limit; adding a line to the instructions or a per-scope listing would exceed it, and the skill and errors already lead agents to the read.
- Contradicts a requirement or design decision: no
- Status: resolved
- Ruling: resolved in review. memory-cli "Local paths and files are handled by the CLI" names only import and export files, while `memi vocab apply --in` is a new file the CLI reads, so a memory-cli delta was added (`specs/memory-cli/spec.md`, scenario "Vocabulary file is read by the CLI", task 2.2). The vocabulary resource was removed as a duplicate of the `memory_vocab` tool (design D14), so the resources requirement is no longer modified. Unchanged server instructions are accepted: the skill and every violation error point agents at `memory_vocab`/`memi vocab show`, which meets the owner's "agents can always read the vocabulary".

## DEV-4: Import accepts only the current export format; V7 checks a migrated copy
- Ref: design.md D18, D21, "Decisions" 5; specs/memory-sync "Import restores an export"; tasks.md 13.2 and V7 (18.1, 18.2); proposal.md "What Changes", "Non-goals" and "Impact"
- Planned: import reads export formats 1 and 2, with format 1 `link` records turned into relations, so that the owner's existing backups and exports from the old binary restore; scenario `memory-sync / Version 1 export imports`; the V7 rehearsal imports an export made by the old binary into a fresh store and runs `check`.
- Implemented: import accepts only the current format (version 2, schema 2) and refuses any other format, version or schema with `invalid_argument` before writing; the format 1 path and anything that exists only to restore old exports or backups are dropped. The scenario is replaced by `memory-sync / Older export format is refused`. The in-place store migration (decision 1, with its automatic `VACUUM INTO` backup) is kept, because it carries the live data. V7 runs `check` on a rehearsal copy of the store migrated to schema 2 by the new binary (18.1), or on an export made by the new binary after migration (18.2); memi never reads the live store.
- Why: owner decision: "we don't need useless compat stuff, or broken restore, there's nothing to restore, no one uses this, we're developing it now."
- Contradicts a requirement or design decision: no (the design and specs were changed to match the owner's decision)
- Status: accepted
- Ruling: owner decision, accepted.

## DEV-5: Two kept scenarios are edited, not quoted unchanged
- Ref: specs/memory-records "Scopes can be listed" (scenario "Forgotten-only scope is hidden") and "Reads accept scope patterns" (scenario "Patterns work over MCP"); tasks 0.1, 0.6
- Planned: MODIFIED blocks keep the main scenarios unchanged.
- Implemented: "Forgotten-only scope is hidden" runs `memi scopes --all` instead of `memi scopes`, because `kept` (superseded only) is now hidden by default; "Patterns work over MCP" calls `memory_list` with `{"scopes":["fleet:*"]}` instead of `{"scope":"fleet:*"}`, because `scope` is refused. Their WHEN/THEN intent and their existing tests stay; the tests change only in those inputs. The requirement text of "Reads accept scope patterns" is unchanged; the block is MODIFIED only for that scenario.
- Why: V0 fixes 1 and 6 change exactly the inputs these scenarios used.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. Owner fixes 1 and 6 (no `scope` alias, live-only default) make the old inputs invalid, so a MODIFIED block is the correct place and each scenario keeps its intent and test. In review the same applied to two more kept scenarios, now MODIFIED: `memory-mcp / Recall rows carry scope and kind` (`memory_list` with `scopes`, plus the trailing `searched:` lines) and `memory-cli / Text rendering of a list` (followed by `searched: a`), because fix 3's text lines contradicted their "each line"/"one line" outcomes. tasks.md 0.1, 0.3 and 0.6 list them.

## DEV-6: Coverage items 7 to 9 are in V2 and V3, not in V0
- Ref: tasks 6.1, 7.1, 7.2, 10.1; specs/memory-graph "Recall recognises entities in the query", "Entity filters match keys and aliases", "Relations connect memories and things"
- Planned: milestone V0 "Fixes from real use" covers fixes 1 to 6; items 7 to 9 (entity recognition in the query, alias-aware filters, `worked_on` with role and validity) are coverage to confirm.
- Implemented: their scenarios are tested where their machinery is built: query recognition in new task 7.2 (V2), alias filters in 7.1 (V2, existing scenario "Short ID filter matches through an alias"), work history in 10.1 (V3). `memory-records / Supersede keeps legacy entities` is tested in 6.1 (V2), since legacy strings exist only after the migration. V0's task groups are numbered `0` and `0b` so that later task ids stay stable.
- Why: aliases, entity rows and typed relations with roles do not exist before V2 and V3; V0 has no schema change.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. Items 7 to 9 were coverage to confirm, not V0 fixes; each has a scenario (`memory-graph / Query names an entity with or without its type`, `Query names an alias`, `Short ID filter matches through an alias`, `Work history is written and read back`) with a named test in tasks 7.1, 7.2 and 10.1, the earliest milestone where its machinery exists. Numbering V0 as `0`/`0b` keeps later task ids stable; design "V0" already says where they live.

## DEV-7: Superseding an insight keeps kind `insight`
- Ref: specs/memory-records "Supersede replaces a memory with a corrected one"; design V0.2; task 0.2; `src/ops/changes.rs` `supersede`
- Planned: supersede copies the kind the call does not set; `kind insight is reserved for consolidation`.
- Implemented: the inherited kind is copied as is, so superseding an insight without `--kind` creates an insight (without `derived_from` links); only an explicitly set `kind: insight` is refused. Before V0 the replacement fell back to `note`.
- Why: V0.2 says every unset field, kind included, is inherited and unchecked; refusing an inherited value would make every insight unsupersedable without `--kind`. `docs/records.md` still says "Only consolidation creates insights", which is now true only of explicit kinds.
- Contradicts a requirement or design decision: no (it follows V0.2; the reviewer may prefer a `note` fallback for insights)
- Status: accepted
- Ruling: accepted. The memory-records requirement copies kind "unchecked", and a `note` fallback would silently drop the kind that V0.2 keeps. Provenance is not lost: the replacement's `supersedes` link reaches the old insight, which keeps its `derived_from` links. Only an explicit `kind: insight` is refused, as in remember. `docs/records.md` now says so ("Only consolidation creates insights" is qualified), and design V0.2 notes it.

## DEV-8: Prompts and context resources that name a scope carry no `default_scopes_empty` warning
- Ref: specs/memory-records "Reads report the scopes they searched"; design V0.3; `src/mcp/workflows.rs`
- Planned: the warning applies when no scope was named.
- Implemented: the `consolidate`, `session_start` and `capture` prompts and the `memi://scopes/{scope}/context` resource read their scope through `default_scope` to keep it literal (design D3), which the server cannot tell from an unnamed default. When the prompt's `scope` argument or the resource URI names the scope, the workflow clears `warnings` before rendering; a prompt without a `scope` argument keeps the warning. `searched:` lines are always rendered.
- Why: a scope named in a prompt argument or URI is named, so the warning's "no scope was named" would be wrong.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. memory-records "Reads report the scopes they searched" warns only "when no scope was named"; a prompt `scope` argument or a resource URI names one, so clearing the warning there follows the requirement. `searched_scopes` and the `searched:` line are kept. The prompt without a `scope` argument keeps the warning. No spec or design change is needed.

## DEV-9: Kept UI scenarios change only in their request inputs
- Ref: specs/memory-ui "The scope picker scales with many scopes"; tasks 0.1, 0.6; `web/ui/e2e/scopes.spec.ts`, `memories.spec.ts`, `overview.spec.ts`, `detail.spec.ts`, `graph.spec.ts`; `web/ui/src/memories.test.ts`
- Planned: the kept e2e scenarios pass unchanged.
- Implemented: as in DEV-5, their inputs follow fixes 1 and 6: `list` requests and assertions use `scopes: [...]` instead of `scope`, and `memory-ui / Picker filters and groups scopes` reads the fixture's scope rows with `{ all: true }` (zero-live rows are now hidden by default) and also asserts that the picker requests `scopes` with `{ all: true }`. Their WHEN/THEN intent is unchanged.
- Why: the `scope` field is refused and `scopes` hides zero-live scopes by default.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. Same ground as DEV-5. memory-ui "The scope picker scales with many scopes" requires the folded row to be "read with the `scopes` option `all`", so the new assertion tests the requirement. The diff of `web/ui` changes only the request inputs (`scopes: [...]`, `{all:true}` in Memories and Recall); the picker's folding code is unchanged. tasks 0.1 and 0.6 already list these scenarios.
