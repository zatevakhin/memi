# Deviations

## DEV-1: Verify fresh and migrated parity in two stages
- Ref: tasks.md 1.1 and 3.3; memory-server spec, Fresh and migrated stores agree
- Planned: Exercise the scenario in 1.1 and verify it end to end in 3.3.
- Implemented: Task 1.1 checks identical schema objects after both upgrade paths and preservation of old data. The scenario's new public writes and reads are deferred to the end-to-end check in 3.3.
- Why: Scope descriptions, attachments and support checks are implemented after the migration milestone.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: Keep the two-stage verification. Task 1.1 checks schema parity for both upgrades; task 3.3 verifies the public-write and read scenario on fresh stores and on both upgrade paths. No requirement or design decision changes.

## DEV-2: Keep the v2 transfer header until the transfer milestone
- Ref: tasks.md 1.1 and 3.3; memory-sync spec, Export writes portable JSONL
- Planned: Bump the database schema in 1.1 and the current JSONL contract in 3.3.
- Implemented: During the intermediate milestones, the unchanged JSONL layout keeps the existing version 2 / schema 2 header. One temporary transfer constant separates that header from the database version; no second format is accepted. New attribution fields, replacement reasons and attachments are omitted from that intermediate format, including from exported snapshots. Task 3.3 removes the temporary constant and accepts only version 3 / schema 3.
- Why: This keeps unchanged JSONL examples and import/export working until the change can emit and restore all schema 3 fields.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: Accept the intermediate header as milestone sequencing only. Task 3.3 removes it; the completed change writes and accepts only format 3 / schema 3 and rejects format 2 before writing.
