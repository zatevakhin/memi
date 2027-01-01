# Records

A record is one memory: a text with a short summary, a public ID and exactly one scope. These examples need a running server, `jq`, and an unused scope `notes:work`. Run them in order, in one shell.

```sh
scope=notes:work
preference=$(memi write --scope "$scope" --kind preference --importance high \
  --topic reviews --key preferred-review-size 'Prefer small pull requests' | jq -er '.memory.id')
fact=$(memi write --scope "$scope" --kind fact 'Reviews use two approvals' | jq -er '.memory.id')
memi get --no-touch "$preference" "$fact"
memi query --scope "$scope" --topic reviews --order oldest
```

## Scopes

A scope is a name you choose. memi reads nothing into it: `notes:work` is not a path and has no parent. The first write to a scope creates it.

If you name no scope with `--scope`, memi takes `MEMI_SCOPE`, then `default_scope` from the settings. If neither is set, a write or a `query` takes `global`, and `recall` and `context` search every scope. [Which scopes are searched](retrieval.md#which-scopes-are-searched) has a table.

### Patterns

`recall`, `context`, `similar`, `query`, `stats`, `graph`, `entity list` and `package check` also take patterns. Quote them in a shell.

| Value | Means |
| --- | --- |
| `'*'` | Every scope |
| `'fleet:*'` | Every scope that starts with `fleet:`, so `fleet:a` and `fleet:b`, but not `fleet` |
| `fleet:a` | Exactly this scope |

- Several values add up, except for `stats`, which uses only the last one.
- A pattern finds only scopes that exist and that the server allows. It never fails with `permission_denied`; if nothing matches, the result is empty. A scope you name exactly and may not read is an error.
- Everything else takes a scope literally, also with a `*` at the end: `write --scope 'fleet:*'` creates a scope with that name. This is true for writes, `MEMI_SCOPE`, `default_scope`, `export`, `maintenance purge`, `wait`, `events`, `sources`, `catalog --scopes --prefix` and the `scope` of MCP prompts.

### Which scopes were searched

`query`, `recall` and `context` report `searched_scopes`, sorted and each name once, and `warnings`. If you named no scope and the default ones hold no live record, the read works and warns with `default_scopes_empty`. With `--text`, a line `searched: <scopes>` and one line per warning follow the rows.

In MCP and the protocol, `query` takes a list `scopes`; a field `scope` is refused.

### Scope privacy

Each scope has one level: `normal` (the default), `private`, or `confidential`, in that order. Set the level on an existing scope with `memi maintenance describe-scope SCOPE --privacy LEVEL` or the admin tool `memory_describe_scope`. Setting `normal` clears the override; changing the level does not rewrite the description. Records have no separate level.

Broad reads include scopes up to the request's `--privacy` (JSON: `privacy`), or the MCP profile's default, or `normal`. The request affects only that read. Filtering happens before ranking, counts, limits and paging. An allowed exact scope or the effective default (`MEMI_SCOPE`, `default_scope`, a profile default, or `global` where the read defaults to it) counts as a choice even above the level. An explicit pattern replaces the defaults; an extra `global` searched alongside a different default is not an exact choice. An empty broad result does not fall back to an omitted scope. Views and Lua can narrow the outer selection, not widen it.

Discovery can show allowed scope names and levels even when their descriptions, counts and recent activity are omitted. Missing counts are not zero, and seeing a name is not selecting it. Content reads report one `privacy` warning per result when they skip scopes: counts by level, not names. Policy-denied scopes never contribute. Skipped scopes are absent from `searched_scopes`.

Within policy, `get`, history, a memory resource and a graph root by known ID can open the requested record above the read level. This does not open its scope for other records: excluded neighbours, links, evidence and duplicate previews stay out. A similarity anchor does not widen the results.

Privacy prevents accidental inclusion in broad reads; it is not authentication, access control or redaction. A sensitive note in a normal scope stays visible. Use an authenticating proxy where access needs protection. memi 0.5.0 and older ignore privacy. [JSONL backups](export-format.md#export) do not inherit read defaults.

## Kinds and types

A **kind** says what sort of thing a record is. A **type** adds fields to it, such as a due date. A record needs a kind, but no type.

| Built-in kind | For |
| --- | --- |
| `note` | Anything; the default |
| `fact` | Something believed to be true |
| `preference` | How somebody wants things |
| `procedure` | Steps to do something |
| `event` | Something that happened |
| `insight` | What follows from several other records. Only [consolidation](#consolidation) makes these. |

- [Packages](packages.md) add kinds and types. A kind that no package of the scope defines is refused.
- `write` refuses `--kind insight`, and `write --id` cannot change a kind to or from it. If you supersede an insight without `--kind`, it stays one, and its sources can be reached through the `supersedes` link.
- Records with a type (`--type`, `--fields`, `--evidence`, batches with `writes`) are described in [Typed writes](packages.md#typed-writes). [Formalization](formalization.md) shows how an agent adds types to old notes.
- Every record has `type` (null without one), `fields`, `validation` (`untyped`, `complete` or `incomplete`, with `issues`), `rendered_text` and `authority`.

## Writing the same thing twice

- The same text in the same scope is stored once, if the live record and the new one have no type. (With a type, its [behavior](packages.md#types-and-fields) decides.) The second write returns the first record, and `differences` names the values that it did not apply. `--allow-duplicate` stores it again.
- `--key` gives a write a name within its scope, so a repeated write creates nothing new. The key stays taken until the record is purged.

## Changing a record

```sh
memi write --id "$preference" --pin --expected-version 1
memi history "$preference"
memi maintenance invalidate "$fact" --reason 'Check the review policy'
memi maintenance restore "$fact"
```

| You want to | Use |
| --- | --- |
| Change some values and keep the ID | `write --id ID`; history keeps the version before |
| Replace a statement by a new one | `write --supersede ID TEXT`; the old one stays, linked to the new one |
| Say it is wrong, without a new one | `maintenance invalidate ID` |
| Take that back, also after `maintenance forget` | `maintenance restore ID` |
| Make sure nobody changed it in between | Add `--expected-version N` |
| Have it first in a briefing | `write --id ID --pin` |

- A new text with `--id` keeps the old summary, and lists show the summary. Give `--summary` too, or use `--supersede`. Only a record with a type gets a new summary, if nobody wrote one.
- `--entity` and `--topic` with `--id` replace the whole list. Name every value you want to keep: `memi write --id <id> --topic reviews --topic process`.
- A replacement takes over what you do not set: kind, importance, topics, entities, source, connections, metadata and the pin, but not the expiry. Its summary follows the new text, unless you give `--summary`.

## States

Lists and searches show live records, unless you ask for others with `query --state`.

| State | Means |
| --- | --- |
| `live` | In use |
| `superseded` | Replaced by a newer record |
| `invalidated` | Marked as wrong |
| `expired` | Its end (`--ttl`, `--expires-at`, or the type's `expire` setting) passed |
| `inactive` | A synced document no longer has it; only for managed sources |
| `forgotten` | Hidden unless you ask for this state or, with `get --include-forgotten`, for the ID. `maintenance purge` deletes it for good. Its text can stay in memi's own database (`memi.db` and `memi.db-wal`) for a while; `--vacuum` cleans it out of there at once, and changes no other file. |

`expires_at_source` says `type` for a type date, and `manual` for an explicit date or `--expires-at none`. An expired record with a clean-up rule can report `forget_wait: managed`, `pinned`, `delay`, or `link`. Source-managed records and records with external write authority both report `managed` and are never forgotten automatically. Read a forgotten record with `memi get --include-forgotten ID`; `forgotten_by` distinguishes `type` from `manual`. Restoring automatic clean-up sets manual `none`, so it will not happen again for that record. Only a deliberate confirmed purge deletes it.

### How they are counted

- `stats` counts forgotten records only in `states.forgotten`. The other numbers leave them out, so `total` is the sum of the other states. The same is true for `embeddings status`, `server status` and `doctor`.
- `catalog --scopes` lists scopes with at least one live record. `--all` adds those whose records are all superseded, invalidated, expired or inactive, with `live` 0. In MCP this is `memory_catalog` with `section: "scopes"` and `all: true`. A scope with only forgotten records is never listed, and `stats` shows it only if you name it: `memi stats --scope old`.
- You still reach such records by name: `memi query --scope old --state forgotten` and `memi get --include-forgotten <id>`.

## Links and consolidation

```sh
memi link add "$preference" "$fact" --relation related
insight=$(memi maintenance consolidate --source "$preference" --source "$fact" \
  --summary 'Review process' --insight 'Submit small changes for two approvals' \
  --key review-process | jq -er '.memory.id')
memi get --no-touch "$insight"
memi query --scope "$scope" --unconsolidated --order oldest
memi stats --scope "$scope"
```

A link has a direction, and `get` shows both sides. A link can also join a record and a thing, or two things, such as `person:alex`. Such links may have a role, a time and a record as evidence; `get` lists them in `relations`, and `memi graph` shows what is around a record. See [Relations](packages.md#relations). `derived_from` and `supersedes` are made by memi only.

### Consolidation

An agent can turn several records into one insight. memi checks all sources together: each must be live and in the scope of the insight, which is the scope they share unless you name one. The insight gets `derived_from` links. The sources are marked as consolidated and stay. An insight can be the source of another one.

## Use

memi keeps count of how records are used. This changes [ranking](retrieval.md#ranking), nothing else.

```sh
memi get "$fact"
memi maintenance used "$insight"
memi query --scope "$scope" --order last_used
memi query --scope "$scope" --stale 90d
```

- `get` records an access. `maintenance used` records that a record helped. Being found by `recall` counts only if you [turn that on](settings.md#search).
- Counting changes neither the version nor `updated_at`, makes no event, and also works in read-only mode.
- `--no-touch` turns it off for one command. `query` and `stats` never count.
- `--stale` helps to choose what to look at again. memi never removes a record because nobody used it.

## Origin and evidence

`write` and `maintenance consolidate` can say where something comes from:

| Option (in MCP with `_`) | Means |
| --- | --- |
| `--recorded-by` | Who wrote it down. A claim, not a checked identity. |
| `--origin` | `user`, `observed`, `inferred` or `imported` |
| `--observed-at` | When it was seen, in RFC 3339. The time of writing is stored apart from it. |
| `--references` | What it is based on, as JSON |
| `--change-reason` | With `--supersede`: `changed`, `correction` or `refinement` |

- None of them replaces `source`. A change keeps the values you do not name, and history keeps the old ones. A replacement starts without them.
- References look like `'[{"locator":"notes/manual.md","description":"Service manual"}]'`. memi stores the locator and never opens it. A short note with one reference is a bookmark.
- `--references '[]'` with `--id` removes them; leaving the option out keeps them.
- `memi query --reference notes/manual.md` finds records with exactly this locator.
- `memi maintenance describe-scope <name> --description <text>` (admin tool `memory_describe_scope`) describes a scope that exists. An empty text removes the description.

### Support of an insight

`get`, `query` and `recall` say whether an insight still stands:

| `support` | Means |
| --- | --- |
| `supported` | All its evidence you may see is live and unchanged |
| `unsupported` | None of its sources you may see is live |
| `needs_review` | Anything between |

A pin, a tag or use does not count as a change. Insights in doubt are still found, but briefings leave them out, also when pinned, and say so. `memi query --needs-review` (`needs_review: true`) lists them.

## Entities in a write

An entity is a thing with a name, written `type:key`, such as `person:alex`. Every write checks its entities against the packages of its scope and stores the normal form.

- `memi write --scope global --entity mr:demo!1 "x"` fails with `invalid_argument` and the rule `entity_type_unknown`, as long as no package bound to `global` defines `mr`. For a key with a mistake, such as `project:Tea Shop`, `recovery.suggestions` has the closest valid form, `project:teashop`.
- A write checks only what it sets. An old entity never stops a pin, a new summary or a supersede.
- `--entity` finds a record by the key or an alias, without word stems. `--entity-type T` finds records that mention any entity of type T.
- `memi catalog --scope <scope>` shows the rules of a scope. `memi package check` lists what breaks them, with the closest valid form.
- An admin gives names and aliases with `memi entity add|set|alias|unalias|remove`. `memi entity list|show` finds entities, with their counts in the scopes you may read.
- A read-only server refuses changes of packages and entities with `read_only`.

[Packages](packages.md) has the rest.

## Batches

`memi exec --in FILE`, or standard input without `--in`, runs many commands over one connection. This batch writes two records:

```sh
cat > batch.txt <<'EOF'
# Write two facts in one connection.
write --scope notes:batch --kind fact 'Builds run on every push'
write --scope notes:batch --kind fact --topic reviews "Reviews need one approval"
EOF
memi exec --in batch.txt
```

- Each line is one command without `memi`, quoted as in a shell. Empty lines and lines with `#` are skipped.
- Global options of `exec`, such as `--scope`, apply to lines that do not set them.
- The output has one JSON line per command, with its `line` number, and at the end `{"type":"done",...}` with `succeeded` and `failed`.
- `--stop-on-error` stops at the first failure.
- Reading from standard input (`-`), `--follow` and server commands are refused inside a batch.

## Markdown sources

`memi sources sync` keeps the notes of a folder in memi:

```text
memi sources sync ./notes --source notes --scope myapp --dry-run
```

Leave out `--dry-run` to apply it. `memi sources list` shows the sources. A synced Markdown note belongs to its document: change the document, not the record. A direct change other than pinning is refused with `managed_by_source`, unless you use `--force`. [Back up and bring in notes](../guides/back-up-and-import.md) has an example.

## Keep a reference

A core `reference` stands on its own, unlike a `references` attachment on another record. `summary` is the title, `text` is your own optional summary, and `fields.place` can be a URL, a file path, a repository, or free text such as `Top shelf, second book`. The same exact place in the same scope patches the existing reference. Nothing is fetched.

<!-- tested: keep-a-reference -->
```sh
memi write --scope reading --type reference --summary 'Field guide' --fields '{"place":"https://example.org/guide"}'
memi write --id ID 'Use the checklist before leaving.'
```

Use the ID returned by the first command.

### Sync and review OKF references

Use `--format okf` explicitly for an OKF folder. The folder is read on the server without following symlinks inside it. An HTTP(S) `--base-url` with a host and no query or fragment makes places from that URL and each relative path; omit it for absolute server paths. No page body, links or settings are imported. Sync owns the title (filename if absent), place, tags and `okf:TYPE` topic. It saves the author's `description` separately as `fields.author_description`. Your `text` starts empty.

For example, start with a page and attach your own summary:

<!-- tested: review-okf-reference -->
```sh
mkdir -p bundle/metrics
printf '%s\n' '---' 'type: Metric' 'title: Net sales' 'description: Sales less returns.' '---' > bundle/metrics/sales.md
memi sources sync ./bundle --source handbook --scope reading --format okf --base-url https://example.org/docs/
ID=$(memi query --scope reading --topic okf:Metric | jq -r '.items[0].id')
memi write --id ID 'Use this when comparing quarters.'
```

If the page changes, resync. A changed or missing page with a local summary remains searchable and gets `[outdated]`. A missing page without a local summary goes inactive. Review the page and write your summary back, even if the wording has not changed. Use the version from the query to avoid confirming a concurrent edit. Pinning alone does not clear the mark.

<!-- tested: review-okf-reference -->
```sh
printf '%s\n' 'Updated page body.' >> bundle/metrics/sales.md
memi sources sync ./bundle --source handbook --scope reading --format okf --base-url https://example.org/docs/
memi --text query --scope reading --managed-source handbook --topic okf:Metric
memi write --id ID --expected-version 3 'Use this when comparing quarters.'
```

Preview (`--dry-run`) and sync both report adopted IDs. A place collision is reported for that page without blocking independent changes. OKF sync can adopt a hand-written reference created in this store but not one restored from JSONL; sync into another scope to keep both. Markdown files without a type are counted under `missing_type`, not as errors. Sync recognizes an existing page by its case-sensitive relative path within a source and layer; changing the base URL moves the reference, while a rename is a removal and a new page. `memi maintenance forget ID --force` hides a managed reference until explicit restore, even if the page reappears.
