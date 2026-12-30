# Deviations archive

## DEV-1: Use measured publication fixture counts
- Ref: `specs/memory-sync/spec.md`, Validate real Markdown exports; task 1.4.
- Planned: 80 demo and 276 larger public Markdown files. The draft did not identify a reproducible larger corpus.
- Implemented: The frozen demo without `changes.txt` yields 48 memories, 16 things and 16 indexes = 80 files. The four pinned bundles yield 53 catalog notes plus 147 heading facts.
- Why: Assert reproducible counts without padding the export.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter — “(Accept 259) The independently verified fixture yields 200 memories, 54 things and 5 indexes, and both exports pass strict validation with zero findings. Retain the corrected specification and existing assertions in `tests/okf.rs:168`; the original 276 has no reproducible corpus, and the user explicitly authorized verified count corrections.”

## DEV-2: Preflight the whole publication on conflicts
- Ref: `specs/memory-sync/spec.md`, Refresh only the publisher's own files; task 1.3.
- Planned: Preserve conflicting paths, report counts, and identify obsolete content still published.
- Implemented: Any preflight collision with a generated or owned path stops the whole refresh with exit 3, names the conflicts, and lists obsolete paths from the valid manifest that remain published. Unrelated files are named without blocking. An unreadable, invalid or wrong-scope manifest stops the refresh without attempting to infer which files are obsolete. No empty directory is pruned.
- Why: Avoid regenerating links or indexes against a partly refreshed bundle, and never infer ownership from a filename.
- Decision: reviewer
- Status: accepted
- Decided by: reviewer

## DEV-3: Require local creation for adoption
- Ref: `specs/memory-sync/spec.md`, Sync touches only its own source; task 2.2.
- Planned: Adopt only a live hand-written core reference and do not touch imported records outside their own source.
- Implemented: Require a local creation row in addition to live, unmanaged ownership. An internal `local_references` table is added on store open. Local reference inserts record their row ID; JSONL import does not. Deletion or replacement cascades. Preview and apply both report a conflict without this proof.
- Why: Import events can be pruned. Do not infer local authorship from missing provenance, including on pre-existing rows. JSONL, attribution and schema version stay unchanged.
- Decision: reviewer
- Status: resolved
- Decided by: reviewer

## DEV-4: Mark all flagged core reference citations
- Ref: `specs/memory-sync/spec.md`, Surface summaries needing review; task 2.4.
- Planned: Render the marker when `fields.outdated` is true on a reference.
- Implemented: Compact rows and briefings use the catalog to mark flagged core references, managed or not. See DEV-7 for the rendering signal.
- Why: A legacy package can own both names. The original managed-only check excluded valid unmanaged citations.
- Decision: arbiter
- Status: resolved
- Decided by: arbiter
- RULING DEV-4: (Distinguish all core references) Show `[outdated]` beside every flagged core reference title, including unmanaged references, but never custom definitions. Preserve briefing selection and budget accounting; the managed-only checks at `src/render.rs:177` and `src/retrieval.rs:1884` are narrower than the specification.

## DEV-5: Preview and sync check the same place ownership
- Ref: `specs/memory-sync/spec.md`, Adopt once, never merge; task 2.2.
- Planned: Report collisions without replacing either ID.
- Implemented: Check all places against the pre-write snapshot. An independently valid move can still apply, but its vacated place is unavailable to another page until a later sync. Managed inactive and forgotten owners also block a different key. Report conflicts as per-page diagnostics with code `conflict`; the CLI exits 3 while unrelated valid pages can still reconcile.
- Why: Preview and apply must agree independent of path order, and a different key must not take over a managed record's place during the scan.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter
- RULING DEV-5: (Accept snapshot-based per-page handling) Preserve pre-write ownership checks and per-page conflicts, allowing independent valid changes to proceed. This keeps preview and apply consistent and permits the successful adoption alongside a collision required by `openspec/changes/add-okf/specs/memory-sync/spec.md:148`.

## DEV-6: Explicit OKF input defaults
- Ref: `specs/memory-sync/spec.md`, Sync references only by explicit request; task 2.1.
- Planned: Use explicit OKF sync with optional base URL and ignore reserved files and links.
- Implemented: Do not follow filesystem symlinks inside the OKF scan. Accept HTTP(S) base URLs with a host and without a query or fragment. Report `missing_type` separately from errors and include adopted IDs in results when applicable.
- Why: Keep each scanned place tied to its path and make adoption and non-concepts visible without changing ordinary Markdown sync.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter
- RULING DEV-6: (Accept implemented rules) Skip symlinks inside the scan, require an HTTP(S) base URL with a host and no query or fragment, count missing types separately from errors, and report adopted IDs in preview and sync. These defaults satisfy the existing requirements without revising the input contract or result shape.

## DEV-7: Carry the review marker in query, recall and briefing results
- Ref: `specs/memory-sync/spec.md`, Surface summaries needing review; task 2.4.
- Planned: Show the marker in compact text and keep the stored flag visible in structured results.
- Implemented: Query and recall rows and structured briefing items add `outdated: true` only when the marker applies. The stored flag is still `fields.outdated`; titles and JSONL are unchanged.
- Why: CLI and MCP text need to distinguish core from custom definitions without trying to infer ownership from record fields or making a separate request outside the read snapshot.
- Decision: user
- Status: accepted
- Decided by: user
- RULING DEV-7: (Option 1) `outdated: true` on query, recall and briefing items, only when the mark applies, left out otherwise. The stored flag stays `fields.outdated`.

## DEV-8: Expiration releases an OKF place consistently
- Ref: `specs/memory-sync/spec.md`, Sync touches only its own source; task 2.2 and DEV-5.
- Planned: Preserve owners and disallow place takeovers. The plan names inactive and forgotten owners but does not specify expired ones.
- Implemented: An expired live row no longer reserves its place in OKF preview or apply, matching typed writes and JSONL restore. The expired record keeps its ID, history and source key. Inactive and forgotten managed references still reserve their places.
- Why: JSONL already omits the derived identity key for expired live rows; a competing source could claim that place only after restore. Reuse typed-write expiry semantics without changing the backup format or the live uniqueness index.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter
- RULING DEV-8: (Accept release) Expired live references release their places in both preview and apply, matching typed writes and preserving parity across JSONL backup and restore. Inactive and forgotten managed references continue to reserve their places.

## DEV-9: Resolve links in the selected output folder
- Ref: `specs/memory-sync/spec.md`, No unsafe cleanup; task 1.3.
- Planned: Do not follow symlinks in paths used for publication.
- Implemented: Resolve the caller's `--out` path before publication, including existing linked parents of new folders. Keep rejecting symlinked entries within the resolved folder, dangling links and `..`.
- Why: The output path itself can be an intentional alias, including macOS's system `/tmp` link. Ownership and containment checks still apply inside the selected folder.
- Decision: user
- Status: accepted
- Decided by: user
- RULING DEV-9: "OKF resolve existing path, reject symlinks inside"

## DEV-10: Use distinct sync fixture names on macOS
- Ref: task 2.2, `okf_sync_resolves_path_before_place_and_never_merges`.
- Planned: Exercise case-sensitive relative keys and place conflicts with `x.md` and `X.md` as separate pages.
- Implemented: Keep those names on Linux; use `Y.md` for the third page on macOS so the existing adoption and conflict checks still run.
- Why: A case-insensitive volume silently overwrites `x.md` when the test writes `X.md`.
- Decision: user
- Status: accepted
- Decided by: user
- RULING DEV-10: "case fixture distinct on macOS"
