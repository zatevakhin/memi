# Deviations

## DEV-1: The route switch shipped in change 2
- Ref: tasks 1.1, 1.2 (Replace the old HTTP list and scopes callers and allowlist; move Memories and scope picker to query and catalog)
- Planned: this change replaces `/api/list` and `/api/scopes` callers and the allowlist.
- Implemented: nothing to replace. `simplify-knowledge-access` DEV-7 (commit 2c11243) already switched the allowlist, the Memories and scope-picker callers, the e2e specs, the browser fixture and `docs/ui.md`. Tasks 1.1 and 1.2 here only add the named scenario coverage (stronger `tests/ui_api.rs` checks, new e2e cases) and are ticked once those pass.
- Why: the proposal's Impact says to ship the minimum route switch with change 2.
- Contradicts a requirement or design decision: no
- Status: open

## DEV-2: "stats equal the catalog result" is checked against the CLI `stats`
- Ref: memory-ui spec, scenario "Embedded page and catalog reads"
- Planned: the stats equal the catalog result for the same request.
- Implemented: `POST /api/stats` is compared with `memi stats`, as before. `catalog` has no stats section and returns packages, types, views and scopes, so there is no catalog value to compare counts with. The catalog read itself is covered by `POST /api/catalog` assertions in the same test file.
- Why: the sentence appears to mean "the passive read for the same request".
- Contradicts a requirement or design decision: no
- Status: open
