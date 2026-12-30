# Back up, move and bring in notes

At the end, you have a copy of your memory in a safe place, and your old notes are in it.

## Make a copy

<!-- tested -->
```sh
memi export --out memi-backup-2026-12-24.jsonl
```

Put the date of today into the name, because a file with the same name is overwritten. The answer says how many memories are in the file. It is a text file with everything except forgotten memories. Whoever opens it can read them, so keep it where only you can.

To bring it back, or to move to another machine:

<!-- tested -->
```sh
memi import --in memi-backup-2026-12-24.jsonl
```

This adds them to the memory your terminal uses now. `memi server status --pretty` shows which one that is, as `path` under `store`. If you have set `MEMI_URL`, it is the one on the other machine. Memories that are already there stay as they are and count as `skipped`.

Import never lowers a scope's privacy, even with `--on-conflict replace`. The result reports the existing level when it is higher than the file's. To lower a level deliberately, use `memi maintenance describe-scope SCOPE --privacy normal`.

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
