# Deviations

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
