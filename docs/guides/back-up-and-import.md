# Back up, move and bring in notes

At the end, you have a copy of your memory in a safe place, and your old notes are in it.

## Make a copy

<!-- tested -->
```sh
memi export --out memi-backup-2026-12-24.jsonl
```

By default JSONL backs up every allowed scope at every [privacy level](../reference/records.md#scope-privacy), regardless of your read defaults. Add `--include-forgotten` to include forgotten records or `--include-vectors` to include stored embeddings. This is not a byte-for-byte database copy: it does not carry the event log or runtime caches. Whoever opens the file can read its contents; keep it as safe as the store. memi 0.5.0 and older ignore scope privacy even when the file records it.

Use a dated filename to keep earlier backups. With `--out`, memi stages the export in a private file beside the destination and replaces it only after successful completion. Shell redirection can truncate a file before memi starts; a failed stream is not a backup.

### Make a smaller copy

Only export accepts selectors: `--scope NAME` picks one literal scope, and `--privacy LEVEL` includes scopes at or below that level. With both, the scope must fit the limit. The `partial` header marks a selection (including a restricted server policy). `included` and `omitted` count allowed scopes by level without identifying omissions. An old header without these fields has unknown coverage. A header describes selection, not whether the stream completed.

Selection is not redaction. Included text, inferred content, history, metadata, references, shared definitions and Lua can mention anything. Review the file before sharing it.

### Restore the whole file

To bring a backup back, or to move to another machine:

<!-- tested -->
```sh
memi import --in memi-backup-2026-12-24.jsonl
```

Import processes the whole file, including a partial backup, with no scope or privacy selectors. `memi server status --pretty` shows the destination as `path` under `store`; with `MEMI_URL`, it is the store on the other machine. Restore into an empty store for a faithful copy. In a populated store the default (`skip`) keeps existing records. `--on-conflict replace` overwrites included records, potentially losing local edits, but does not delete omitted records.

Import never lowers a scope's privacy, even with `--on-conflict replace`. Both modes keep the higher level and report it in `retained_privacy` when the file asks for a lower one. To lower a level deliberately, use `memi maintenance describe-scope SCOPE --privacy normal`.

For partial restores, a new thing and its aliases can come in together if they do not collide or change what existing mentions refer to. Import does not add aliases to existing things. Review name conflicts and correct the file if the mapping is wrong. If you mean to add an alias to an existing thing, use `memi entity alias` deliberately before retrying.

The CLI stages the input and checks scope declarations before writing. A later batch failure or interruption does not roll back earlier batches; check `recovery.committed` and retry with `skip` after fixing the problem. The [format reference](../reference/export-format.md#import) describes the limits and conflict rules.

For an exact copy of the database, also with forgotten memories, see [Back up and restore](../reference/server.md#back-up-and-restore).

An [OKF publication](../reference/export-format.md#publish-as-okf-markdown) is for sharing readable text, displayed fields, places and links. **Publish only what others may read.** Syncing it creates [references to the pages](../reference/records.md#sync-and-review-okf-references), not the original IDs, typed records, packages, relationships, history or operational state. Use JSONL to back up and restore a store.

## Bring in your notes

Do you have notes as Markdown files? memi can read a folder:

<!-- tested: notes -->
```sh
memi sources sync ./notes --source notes --scope project:teashop --dry-run
memi sources sync ./notes --source notes --scope project:teashop
```

The first command only says what would happen, for example `"created":2`. Look at that before you run the second one, which does it. Each file becomes one memory. Give each folder its own name after `--source`: with the same name, the notes of the first folder count as deleted.

Your files remain the source of truth. Change a note there, not in memi, and run the second command again: memi then updates the memory. If you delete a file, its memory is no longer found.

An agent can also read old notes and save only what matters, as single sentences. Such memories are easier to find:

> Read the files in `notes`. Save every lasting fact, decision and preference to memi, one per memory. Show me the list first.

Data from another program can come in through the [export format](../reference/export-format.md#write-a-converter).
