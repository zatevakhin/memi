## Chosen by us

- Reading a record does not make it last longer; changing it does. A popular note can still end.
- One expiry time can depend on several fields. All must match, so the order does not matter.
- Memi refuses a setting that would do nothing so nobody waits for something that never happens.
- A date you set yourself, even `none`, wins so a package cannot undo your choice.
- A pin stops automatic expiry and forgetting, but not a date you set yourself.
- An old note gets the full wait when a new rule ends it so there is time to undo the change.
- Clean-up can follow a date you set yourself because it looks for ended records, not who set the date.
- Clean-up leaves synced documents alone because their source manages them.
- A note that ended by its type or was then put aside still supports what rests on it. Age alone should not remove a conclusion from a briefing.
- With `only_if_linked`, another scope can count. Ignore a more private origin or link so a vanished note cannot give it away.
- Check the link when forgetting. Later changes elsewhere should not bring old records back.
- Restore after clean-up keeps a note until you say otherwise. Undoing your own mistake gives it a fresh lifetime.
- If another record took its place, restore stops rather than overwriting that record.
- Preview old records first. When a change to expiry or automatic forgetting skips private counts, always ask before applying so the prompt gives nothing away.
- Clean-up runs at startup and once a minute, taking at most 100 records of one scope per step so memi stays usable. Each step is one line in Activity.
- Count characters, not bytes. Two limits let you warn first and refuse longer strings. Refusal wins if both apply.
- Limit the record's `summary` and string fields, never its body. `fields.summary` is separate so neither can overwrite the other.
- Memi shortens summaries it makes itself, old ones too. The smaller limit includes the ellipsis so they always fit.
- Keep earlier written values even when too long. A length limit never prevents restoring a backup.
- Explain missing search by meaning, near-duplicate notices and Map points once: the type skips embeddings.
- Show how many forgotten records lose embeddings. Neither embedding switch alone needs confirmation because memi can make them again.
- Restore queues a missing embedding only when allowed. Removing the setting alone does not bring it back.
- Keep dates and reasons in backups so restoring does not restart the wait or change what supports a claim.
- Add one ready-made package for temporary notes. Leave the others alone so nothing disappears for existing users.

## Stays universal

- `expire`: the last change, declared fields and a duration tell us when to expire.
- `forget`: state, age, pin, source and optional links tell us when to forget. A separate choice keeps or drops the embedding.
- `limits`: count characters the same way in every package.
- `embed`: skip embeddings without knowing which model would make them.

| State | Ordinary search | Embedding if enabled | Next step |
| --- | --- | --- | --- |
| `live` | Yes | Made in the background | Expire if due, or forget by hand |
| `expired` | No | Kept | Forget if due and allowed, or edit |
| `forgotten` | No | Kept unless `drop_embedding` | Restore or deliberate purge |

`forgotten` is the last step memi takes by itself. Only confirmed `memi maintenance purge` deletes for good.

## Try a temporary note

`temporary.toml`:

```toml
name = "temporary"
description = "Short-lived notes"

[types.temporary]
kind = "note"
behavior = "record"
description = "A temporary note"
embed = false

[types.temporary.expire]
after = "7d"

[types.temporary.forget]
after = "30d"

[types.temporary.limits]
summary = { warn_above = 100 }
```

```sh
memi package apply --in temporary.toml
memi package bind temporary notes
memi write --scope notes --type temporary "Return the book"
# Seven days later:
memi query --scope notes --state expired
# Thirty more days, then the next pass:
memi query --scope notes --state forgotten
memi maintenance restore <id>
memi write --scope notes --type temporary --summary "Books to return before the library closes on Friday, including the field guide and the illustrated atlas" "Keep the receipt"
# Saved: summary has 104 characters; warning above 100.
```

## What you see

Example only: add these sections to a copy of `commitments.toml`. The type already declares `status` under `fields`. `description` describes the type. Every record already has a `summary`.

```toml
[types.commitment.expire]
after = "7d"
when.status = ["done", "cancelled"]

[types.commitment.forget]
after = "30d"
drop_embedding = true
only_if_linked = true

[types.commitment.limits]
summary = { warn_above = 120 }
```

Kept or cancelled promises expire seven days after their last change. Thirty days later, forget only if a live record without an end points to them. Neither the link nor its origin may be more private. Without `forget.after`, no record is forgotten automatically. `drop_embedding = true` still applies to manual forgetting. `embed = false` always wins.

Preview with `memi package apply --in temporary.toml --dry-run` or `memi package bind temporary notes --dry-run`. Confirm with `--yes` instead when required. Show the total and first 100 visible groups (`--limit` up to 1000). Changes apply to existing typed records too, not to untyped records.

For a type declaring a string field `summary`, set `fields.summary = { warn_above = 40, refuse_above = 80 }` inside `limits`. It does not limit the record's own `summary`. After `--expires-at none` or restoring an automatically forgotten record, only `--supersede` lets the type set a date again.

## Storage and delivery

A schema 4 companion table like `local_references` keeps `expires_at_source`, wait start, due time and automatic forgetting. JSON exposes `expires_at_source`, `forget_wait` and, for forgotten records, `forgotten_by` (`manual` or `type`). One indexed query per step finds due records without opening every waiting note. Recheck identity before revival and ignore automatic summary changes when comparing evidence.

A 768-component embedding uses about 3 KB. Dropping it frees a slot, not necessarily disk space. Blocks reserve 1,024 slots per scope. One measurement: 192 MB reserved for 2,452 embeddings holding about 7 MB. Even emptying a scope may only free space for SQLite to reuse, not shrink the file.

Estimated changed production lines per pull request, including shared work:

1. `limits`, package guide and checks: 250-400.
2. `embed`, both providers after #29: 280-450.
3. `expire`, preview and evidence: 350-550.
4. `forget`, dropping embeddings and restore: 500-800.
5. Read-only web page: 180-320. Show settings, expiry source, waits, Activity, embedding status and forgotten record details with the restore command. Earlier changes deliver their JSON.

No new dependency or upstream code. A fast clock can cause early forgetting. Equal-level links may cross access boundaries; never disclose hidden endpoints. Before returning to 0.6.0 or older, reapply definitions without the new keys using the newer server, or restore the pre-update backup. Without the new keys, 0.6.0 can open otherwise compatible stores. Removing settings does not recover forgotten records.

## Not included

Several `expire` sections per type, smaller embedding blocks and automatic purge.
