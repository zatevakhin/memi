# Remember something outside memi

**Already available:** the short line (`--summary`) is the title, `text` is what we write, and a type can be unique by one field. **New:** core `reference`, the author's sentence, an outdated mark, and OKF sync and export.

## A web page, repository, file or book

```sh
memi write --scope reading --type reference --summary 'Field guide' --fields '{"place":"https://example.org/guide"}'
memi write --id <returned-id> 'Use the checklist before leaving.'
```

Before: `reference | Field guide | https://example.org/guide`, no summary. After: same record plus our summary, `Use the checklist before leaving.` Nothing is fetched. `place` is free text: `Top shelf, second book` works too. An attachment in `references` supports another record; a `reference` stands on its own.

## An OKF page

```sh
memi sources sync ./bundle --source handbook --scope reading --format okf --base-url https://example.org/docs/
memi query --scope reading --managed-source handbook --topic okf:Metric
memi write --id <page-id> --expected-version 1 'Use this when comparing quarters.'
```

For `metrics/sales.md`, the result is `reference | Net sales | https://example.org/docs/metrics/sales.md`. Only OKF sync automatically fills `fields.author_description` from the author's `description`, here `Sales less returns.` Our `text` starts empty and becomes `Use this when comparing quarters.` For a web page write our summary, not the author's sentence.

If the page changes or disappears, our summary stays searchable with `[outdated]` in query, recall and briefings. Write it again after review to clear the mark. With no summary a missing page goes inactive. Use `memi maintenance forget <id> --force` to set a managed reference aside until explicitly restored.

## Publish one scope

```sh
memi export --format okf --scope reading --out ./published
```

**Publish from a scope that holds only what others may read.** Names, machines and places are not redacted. Open `published/index.md` to browse memories and things by type. A web address goes in OKF `resource`; any other place stays in the body.

## Decisions

- Exact place is unique within a scope. Match managed pages first by source, layer and case-sensitive relative path. A new base URL moves the same record; a relative rename is disappearance plus discovery.
- Adopt a manual reference on an exact first match, reporting it in preview and preserving our text, pin and history. Never merge two IDs or take another source's record.
- Remember the last page digest and whether it is gone, separately from `outdated`. Compare transitions, not every scan. Never let sync revive a forgotten ID.
- Keep `generated`, `verified` and `stale_after` as source claims only. Over 23 pages, the correct page appeared in the first three for 6/10 questions with title and place, 9/10 with the author's sentence and 10/10 with full text.
- `Catalog::load` puts core first and lookup takes the first match. If either name is already owned, omit both new core entries for that store, warn and refuse OKF sync until resolved. Never rewrite a package on startup.
- Track published scope, IDs, paths and hashes in `.memi-pages.json`; hash only the root index body. Use the existing typed writes, not whole-record Markdown replacement. No upstream knowledge-layer code is imported.
- CI uses the pinned official tools with Python and PyYAML, isolated stores and real CLI calls. Freeze the demo at `2026-12-27T16:42:01Z` with `test-hooks` and generate the larger export from public data.

## Backup guidance for the docs

An OKF folder preserves readable published text, displayed fields, places and links. Syncing it creates references to those pages. It does not restore original IDs, typed records, packages, relationships, history or operational state. Use JSONL to back up and restore a memi store.
