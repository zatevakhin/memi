## ADDED Requirements

### Requirement: Publish one current scope as OKF 0.3
`memi export --format okf --scope NAME --out FOLDER` SHALL publish only live records on the client from a complete scoped JSONL stream. Omit lifecycle headers, history, packages, scripts, private metadata, usage and vectors. JSONL and `memory_export` stay unchanged.

#### Scenario: Explicit scope only
- **WHEN** scope or folder is omitted, scope is repeated or a wildcard, or stdout, forgotten records or vectors are requested
- **THEN** exit 1 without writing, even with a default scope; refusal or an interrupted stream also leaves the folder untouched

#### Scenario: Browse by type
- **WHEN** both memories and things have type `decision`
- **THEN** root `index.md` declares `okf_version: "0.3"` and lists counts and links under Memories and Things; `memories/decision/` and `things/decision/` each have an `index.md` without frontmatter

### Requirement: Publish readable pages
Pages SHALL show type or kind, title, recorded date, topics as tags and verbatim authored Markdown followed by readable fields and links. Only shortened titles end at a word with `…` and get the original sentence or summary as `description`. Never invent authors or verification. Warn beside the command: publish only what others may read.

#### Scenario: Prose and fields
- **WHEN** publishing a note with lists, paragraphs and fenced code and a typed step with only fields
- **THEN** the note keeps its formatting and the step gets a readable title from its fields, which appear once in the body

#### Scenario: Publish the reference, not the document
- **WHEN** publishing core references to a web address, a path and a shelf location
- **THEN** only an absolute HTTP(S) place goes into `resource`; other places appear in the body only. Show `type: reference`, title, author's words separately from ours and any `[outdated]` mark. Never fetch the target.

### Requirement: Link shared things
A thing SHALL have a page exactly when at least two distinct live records in scope mention it. Use its type and name or full key. Link both ways; print single mentions as plain keys. Use bare links for `related`, words for meaningful current relations between published endpoints.

#### Scenario: Follow a thing back to evidence
- **WHEN** two records mention a service and only one mentions a host
- **THEN** the service links back to both, the host has no page, and a relation alone creates no extra page

### Requirement: Refresh only the publisher's own files
A hidden scope-specific file list SHALL preserve paths and hashes. Update or remove only unchanged owned files. Keep root index frontmatter verbatim. Report counts and name preserved files. Conflicts exit 3 and identify obsolete content still published.

#### Scenario: Refresh a repository
- **WHEN** a title changes, two titles collide and forgetting a record leaves one mention and empties a type index
- **THEN** the old path stays, filenames end at words with short ID suffixes only on collision, obsolete unchanged pages and indexes disappear, links and counts update, and README and license are named as untouched with exit 0

#### Scenario: Linked output folder
- **WHEN** `--out` names an existing folder or a new folder under a linked parent
- **THEN** resolve the existing part of the destination before publication, rejecting dangling links and `..` components

#### Scenario: No unsafe cleanup
- **WHEN** pages or indexes are edited or unowned, a file list is missing, damaged or for another scope, or a publication path escapes the resolved folder or uses a symlink inside it
- **THEN** never adopt, overwrite or delete unowned or edited files, touch anything outside the folder or prune without proof of ownership and unchanged contents

### Requirement: Sync references only by explicit request
`memi sources sync FOLDER --source NAME --scope NAME --format okf` and `memory_sources` sync with `format:okf` SHALL use only core references. Sync owns title (filename fallback), place, optional `author_description` from `description`, tags and `okf:TYPE` topic. Keep `generated`, `verified` and `stale_after` in `metadata.okf` as source claims only. Never copy bodies or headings, follow links, run code or accept settings from a page.

#### Scenario: A page with a description
- **WHEN** a `Metric` in `metrics/Net sales.md` with `tags: sessions, storage` is synced with an HTTPS `--base-url` (`base_url` on MCP)
- **THEN** `memi query --scope finance --topic okf:Metric` in the destination `finance` finds its searchable author description, one tag containing the comma and a place ending `/metrics/Net%20sales.md`; new text is empty and no page body reaches search or embeddings

#### Scenario: A page without a description
- **WHEN** only `type` is supplied and no base URL is given
- **THEN** a filename title and absolute server path suffice, no excerpt fills either description or text, and `--dry-run` previews without writing

#### Scenario: Best effort, not a document importer
- **WHEN** an explicit sync sees an unfamiliar or absent version, unknown keys, 20 plain Markdown files without type, indexes, logs, hidden files and assets
- **THEN** read recognizable concepts, warn on unfamiliar versions, report `missing_type: 20` as non-concepts rather than errors and ignore reserved files at every level

### Requirement: Surface summaries needing review
If `fields.outdated` is true, compact CLI and MCP recall and query text and every briefing citing the reference SHALL show `[outdated]` beside its title. Include the label within the briefing budget, never silently clip it or change the stored title. This is not insight support.

#### Scenario: A stale summary remains useful
- **WHEN** a source changes and the reference is returned by recall, query or context
- **THEN** the record remains findable, the flag is visible in structured results and the warning travels with the citation, including in prompt and UI previews

### Requirement: Interoperate with official OKF
CI SHALL use `open-knowledge-format/open-knowledge-format` at `dfef2d1572aba0f9a1b7d305f6cf02836b62cce1` and the real CLI with isolated stores.

#### Scenario: Validate real Markdown exports
- **WHEN** `skills/okf-generate/scripts/validate.py --strict --json` checks the demo and larger public fixture exports
- **THEN** 80 and 259 Markdown files respectively pass with zero errors, warnings or info. The frozen demo imports `docs/demo/memories.jsonl` without replaying `changes.txt`. The larger export contains one catalog note per non-index/log Markdown page and one fact per ATX heading in the four pinned public bundles.

#### Scenario: Sync all four official bundles
- **WHEN** CI compares each `bundles/` folder with `skills/okf-consume/scripts/scan.py --json`
- **THEN** all 53 paths agree, two deprecated pages are excluded and 51 references remain; repeat is unchanged, editing updates in place, removal without local text inactivates and restoration reactivates the same ID

#### Scenario: Find services in the published demo
- **WHEN** CI syncs the validated demo into `published` in a fresh store
- **THEN** it gets 64 references and no indexes, and `memi query --scope published --topic okf:service` returns exactly three

## MODIFIED Requirements

### Requirement: A Markdown directory syncs as managed memories

`sources sync <dir> --source <name>` SHALL treat each `*.md` file under `<dir>`, recursively, as one managed memory in the target scope. Hidden files and directories are skipped. The memory's source key SHALL be `<name>:<layer>:<id>`. `<layer>` is given with `--layer` (default `workspace`). `<id>` is the frontmatter `id`, else the path relative to `<dir>` without `.md`, trimmed and lowercased. The fingerprint SHALL be the SHA-256 of the file's bytes.

These are the ordinary Markdown rules, even for notes with `type`. If root `index.md` declares `okf_version`, ordinary sync SHALL stop before any change, exiting 1 with a `--format okf` hint. Explicit OKF sync uses the reference rules instead and still skips hidden files and directories.

#### Scenario: First sync creates memories
- **WHEN** `<dir>` holds `style.md` and `infra/db.md`, and `memi sources sync <dir> --source agentdocs --scope myapp` runs
- **THEN** two memories are created in scope `myapp` with source keys `agentdocs:workspace:style` and `agentdocs:workspace:infra/db`, and the result reports `created` 2

#### Scenario: Frontmatter ID is normalized
- **WHEN** a document `notes.md` has frontmatter `id: " Style "` and is synced with `--source agentdocs`
- **THEN** its source key is `agentdocs:workspace:style`

### Requirement: Sync reconciles by key and fingerprint

For every document, sync SHALL do exactly one thing:
- create a managed memory when no memory has the key;
- leave the memory untouched when the fingerprint is unchanged;
- update the memory in place when the fingerprint changed: it keeps its ID, takes a new version, has its embedding and consolidation reset, and stores the new fingerprint;
- reactivate a deactivated memory under the same ID.

OKF uses its own key space and case-sensitive relative path within scope, source and layer. On first discovery apply the adoption exception below before creating. Compare place separately from the file fingerprint: a move alone updates place in place. Preserve our text and pins on every OKF sync. Ignore forgotten OKF records until explicit restore.

#### Scenario: Unchanged resync writes nothing
- **WHEN** the same directory is synced twice with no file change
- **THEN** the second result reports `unchanged` equal to the number of files, and no memory's `version` changes

#### Scenario: Edited document updates in place
- **WHEN** `style.md` is edited and synced again
- **THEN** its memory keeps its ID, has an incremented `version` and the new text, and is unconsolidated and `pending`

#### Scenario: Move or edit a page
- **WHEN** the folder or base URL changes, then a later sync detects an edit anywhere in the file
- **THEN** moving alone updates place on the same ID without marking our text; any byte change marks a nonempty summary outdated, never an empty one

### Requirement: Removed and disabled documents are deactivated

Sync SHALL deactivate each managed memory of the same source name, layer and scope whose document is missing or has `enabled: false`, except as limited by Removals wait for a complete scan. A deactivated memory SHALL have `state` `inactive`: it is kept for reactivation and left out of recall and default listings. The result SHALL list each deactivated ID with its reason, `removed` or `disabled`.

For OKF, missing, renamed, deprecated or unknown-status pages without local text go inactive. As an exception, live OKF references with local text stay live, searchable and marked outdated once when lost. Never infer removals from a failed scan or change a forgotten OKF record.

#### Scenario: Deleted file is deactivated, then reactivated
- **WHEN** `style.md` is deleted and the directory is synced, then the file is restored and synced again
- **THEN** the first sync reports its memory deactivated with reason `removed`, and the second reports it `reactivated` under the same ID

#### Scenario: Layers do not deactivate each other
- **WHEN** `~/.agents/memories` is synced with `--source agentdocs --layer global --scope s`, then `.agents/memories` with `--source agentdocs --layer workspace --scope s`
- **THEN** the memories of both layers are live, and the second sync deactivates none of the first sync's memories

#### Scenario: Confirm or forget a missing page
- **WHEN** a page disappears, a writer confirms the retained summary by resubmitting its text, and the page stays absent
- **THEN** repeated syncs leave the mark clear; `memi maintenance forget <id> --force` hides it even if the page returns, until explicit restore

### Requirement: Sync touches only its own source

Sync SHALL never create, change or deactivate a memory that is not managed by the same source name and layer in the same scope. This includes memories created by remember, by import, or by another source name or layer.

The only exception is first discovery of an OKF key with one live, hand-written, unmanaged core reference at the exact same place and scope. Report adoption in preview and sync; retain ID, history, local text and pin. Only source-owned fields change. Never merge IDs or take a record from another managed key.

#### Scenario: User memories survive a sync
- **WHEN** a scope holds a remembered memory and a directory with no files is synced into it with `--source agentdocs`
- **THEN** the remembered memory stays live and unchanged

#### Scenario: Adopt once, never merge
- **WHEN** the first sync matches a hand-written reference and another page targets a place managed elsewhere or a move collides with an existing ID
- **THEN** the manual record gains source fields in place; report `conflict` for the collision without changing either owner

### Requirement: Managed memories are changed only through their source

`supersede`, `forget`, `invalidate`, and any `update` that changes more than `pinned`, SHALL fail with `managed_by_source` on a managed memory, naming its source key, unless the request sets `force`. A forced change SHALL be overwritten the next time the document's fingerprint changes. Pinning, linking and consolidating managed memories SHALL be allowed.

For managed OKF references only, writers may also patch our `text` by ID without force. Retain the title and clear `outdated` atomically, respecting `expected_version`. A pin alone never clears the mark. Without force, reject the entire edit if it also changes title, place, author description or flag. Sync never overwrites our OKF text or revives a forgotten OKF record.

#### Scenario: Direct edit is refused
- **WHEN** `memi write --id <managed-id> "x"` runs
- **THEN** memi exits 3 with error code `managed_by_source`, and the memory is unchanged

#### Scenario: Pinning is allowed
- **WHEN** `memi write --id <managed-id> --pin` runs, and the document is later edited without a `pinned` key and synced
- **THEN** the memory is pinned after both commands; only a `pinned` key in the frontmatter changes the pin

#### Scenario: Review an outdated summary
- **WHEN** a writer supplies text on the managed ID via `memi write` or `memory_write`
- **THEN** no force is needed, the summary survives sync and the mark clears even for identical wording; a stale version fails with `conflict` and leaves both intact
