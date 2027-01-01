## MODIFIED Requirements

### Requirement: Memories can expire

A memory remembered or updated with `ttl` or `expires_at` SHALL report `state` `expired` once that time has passed. From then on it SHALL be left out of recall, context and default listings, until an update moves `expires_at` into the future or clears it. Expired memories SHALL stay stored until they are forgotten and purged. `list --state expired` SHALL find them.

#### Scenario: Short-lived note
- **WHEN** `memi write --ttl 1s "temp token rotated"` runs, and recall runs 2 seconds later
- **THEN** recall does not return the memory, and `memi get <id>` shows `state` `expired`

#### Scenario: Expired memories can be cleaned up
- **WHEN** two memories have expired and `memi query --state expired` runs
- **THEN** both are listed, and `memi maintenance forget` followed by `memi maintenance purge --yes` removes them

#### Scenario: Expire a kept promise
- **WHEN** a copy of `commitments.toml` sets `expire.after = "7d"` and `expire.when.status = ["done", "cancelled"]` and a patch changes `status` from `open` to `done`
- **THEN** the committed response has `expires_at` seven days from the change. Seven days later `memi query --state expired` finds it. Reopening it before forgetting removes the type date and restores ordinary visibility.

### Requirement: Forget is reversible

`forget` SHALL mark up to 100 memories `forgotten`, with an optional reason, without deleting records or history. Forgotten memories SHALL be left out of recall, context, similarity and default listings. Keep embeddings unless the type says otherwise. `restore` SHALL restore the prior state, reuse retained compatible embeddings and queue missing ones for live records when enabled. Apply the expiry rules below.

#### Scenario: Forget then restore
- **WHEN** `memi maintenance forget <id> --reason "wrong project"` runs, then `memi maintenance restore <id>`
- **THEN** after the first command recall no longer returns the memory and `memi get <id> --include-forgotten` shows `state` `forgotten`; after the second, the memory is live and recalled, with its previous `embedding.state`

#### Scenario: Forgetting an unknown memory
- **WHEN** `memi maintenance forget <unknown-id>` runs
- **THEN** memi exits 3 with error code `not_found`

#### Scenario: Restore stays restored
- **WHEN** `memi maintenance restore <id>` or `memory_restore` restores an expired record forgotten by automatic clean-up
- **THEN** restore its underlying live state and set manual `none` in one operation. It survives later passes, retaining the ID and eligible search and projections. Help names invalidated and forgotten records. After `--expires-at none` or this restore, only a replacement without an explicit end lets the type set a date again.

#### Scenario: Undo manual forgetting after expiry
- **WHEN** a note with `expire.after = "7d"` is manually forgotten on day one and restored on day ten
- **THEN** restore is a change: the note is live under its original ID, `updated_at` is the restore time and it expires seven days from then. A date set by hand or explicit `none` still wins.

## ADDED Requirements

### Requirement: One expiry rule per type

On write, compute `expires_at` from `updated_at` plus `expire.after` when unpinned and every field in `when` matches. Without `when`, all unpinned records of the type match. Compare valid merged fields: a scalar requires equality, a list any member. A missing or unresolved field does not match. Clear a type date on mismatch. Manual `ttl`, `expires_at` and explicit `none` SHALL take precedence.

#### Scenario: Match the resulting record
- **WHEN** `expire.when` requires `status` in `["done", "cancelled"]` and one specific `responsible` entity, and a patch changes only `status`
- **THEN** both conditions must match, even for an alias of the entity. Reopening removes the type date. `memi get`, `memory_get` and recall activity never renew it. Retrying a keyed write or resubmitting unchanged settings never renews it either.

#### Scenario: Shorter, longer or none
- **WHEN** a type expires after one day and writers set one hour, one week or `--expires-at none` on creation or patch, then change another field and the package
- **THEN** each explicit choice survives, including no end. A pin removes a type date, unpinning computes it from that edit. A pinned record with a manual date can expire but clean-up never forgets it while pinned.

#### Scenario: All write paths agree
- **WHEN** an ordinary create, a batch, an identity patch, formalization, `memory_write` or a Lua write makes the same fields effective at the same instant
- **THEN** each returns the same end in the write itself. A failed batch or Lua preview leaves neither dates nor scheduled work. `memi write --supersede` computes a fresh date from the replacement's inputs and inherited fields, never copying the prior date or override.

### Requirement: Apply settings to old records without editing them

Confirmed apply or bind SHALL evaluate the effective settings for all existing records of the type using each record's own `updated_at`. Preserve manual choices, historical snapshots, versions and timestamps. Only a record otherwise live can expire or return from expiry. Use the existing package change event. Never silently revive forgotten, inactive, superseded or invalidated records.

#### Scenario: Shorten, lengthen or remove
- **WHEN** a month-old temporary note acquires `expire.after = "1d"`, then `expire.after = "60d"`, then no `expire`
- **THEN** it expires immediately with its original change time plus one day, returns to live with the later date, then has no type date. No history version appears. Removing `forget.after` cancels outstanding clean-up, not completed forgetting.

#### Scenario: Remove a binding safely
- **WHEN** one of two matching bindings is removed, then the last binding is removed while records would lose their type
- **THEN** the first leaves settings intact and the second still fails `invalid_state` without changes. Removing the settings from the bound definition is allowed after applicable confirmation checks.

#### Scenario: Another record owns the identity
- **WHEN** a `current` record expires, another takes its key and a write, pin, package change, import or restore would bring back the original
- **THEN** recheck ownership from the fields even when the old key was cleared. Refuse with `conflict` without merging or changing either owner. A package change fails as a whole; unrelated import rows follow normal rules.

### Requirement: Forget only after the second interval

Without `forget.after` the server SHALL NOT forget automatically. Otherwise only expired records, including those with a manual end, can qualify. Exclude pinned and source-managed records. Wait the full delay after the later of expiry and activation of the effective timing rule. Recompute on a changed timing rule, never on a restart, change of `drop_embedding` alone or unrelated edit. Automatic clean-up stops at `forgotten`.

#### Scenario: No skipped stage
- **WHEN** confirmed settings immediately expire an old record and specify `forget.after = "7d"`
- **THEN** it is expired, not forgotten. After six days it is still expired; the first eligible pass at or after seven days forgets it. A superseded or invalidated record, inactive record and managed document are untouched.

#### Scenario: Nothing is purged by age alone
- **WHEN** many maintenance passes run after automatic forgetting
- **THEN** `memi get <id> --include-forgotten` and history retain the record and reason. Only the existing deliberate purge with `--yes` or `confirm:true` can delete it for good.

### Requirement: Require a lasting record only when asked

With `forget.only_if_linked = true`, automatic forgetting SHALL require a live record with no end pointing to the candidate by an active explicit record link or same-scope `derived_from` evidence. At commit neither the link's scope nor its originating record's scope may be more private than the expired record's scope. Exclude reversed links, projections, mentions, proximity and automatic supersession.

#### Scenario: A link is checked at the moment of forgetting
- **WHEN** before the deadline the only lasting record is replaced, forgotten, given an end date or loses its link
- **THEN** `memi query --state expired` reports the missing lasting link once due. A new qualifying link or evidence allows the next pass. After forgetting, later changes to the lasting record never restore the source automatically.

#### Scenario: A lasting record in another scope counts
- **WHEN** a normal lasting record links to a private expired record in another scope, or both scopes are private
- **THEN** the link counts. Raising the origin or link above the target before commit blocks forgetting. Manually lowering it back lets that existing link count at the next pass without rewriting it or restarting the wait. Replacing, forgetting or giving the lasting record an end after commit never reverses forgetting. Evidence still requires the same scope.

#### Scenario: Cycles and hidden links do not qualify
- **WHEN** two expired normal notes point to each other and the only lasting link has a more private origin or link scope
- **THEN** neither is forgotten. At normal, the expired list, preview, counts, Activity and clean-up events match the run without that link. Only readers whose level includes both scopes and whose policy allows both can see that the link was too private. Naming the expired scope alone never reveals that reason.

CLI and MCP get and query SHALL keep `forget_wait: "link"` and MAY add `forget_wait_detail: "privacy"` only when link is the winning wait reason and an otherwise qualifying active lasting link fails solely because its origin or link scope is more private than the target. Both scopes must be within the reader's privacy level and effective scope policy, including any further narrowing. Naming the record or a scope does not grant that access. The detail is read-time only and conveys no identifiers, names, counts or other hidden data. Omit it otherwise. In text, render it as “Waiting for a lasting link: an existing link is more private than this record.” The detail does not change clean-up, counts, events, Activity or previews.

### Requirement: Bounded clean-up is visible and reversible

At writable startup and once a minute, maintenance SHALL use one indexed query per step to select up to 100 due records in one scope, not open every waiting record. Yield between steps and recheck at commit. Cover all levels. Emit one `memory.forgotten` per nonempty step with IDs and reason `type_cleanup`, no text or link IDs. Apply privacy to counts and events. Empty passes and read-only servers make no changes.

#### Scenario: Catch up without blocking or starving
- **WHEN** a store offline for a month reopens with 10,000 due records, blocked candidates first and an unrelated concurrent write
- **THEN** eligible records are forgotten once across steps of at most 100, including later scopes. The write can complete between steps. A restart continues without duplicate events. A read-only reopen does no clean-up. Events report the visible count and reason for each step.

#### Scenario: A wrong clock is not a new edit
- **WHEN** the server clock is an hour fast or slow, then corrected
- **THEN** ordinary expiry follows the clock unless the record already lost its identity to another owner. An early forget remains reversible, never duplicated or silently undone; a late pass catches up and the same identity never has two live owners.

#### Scenario: Preserve the path back
- **WHEN** a typed record with `derive` is forgotten by the server
- **THEN** its projected contribution disappears, other supports and explicit links remain and a successful restore returns its eligible projections

### Requirement: Explain expiry without exposing another record

`get` and `query` SHALL return `expires_at_source` when set. With `forget.after`, blocked expired records have `forget_wait`: `managed`, `pinned`, `delay` or `link` in priority order; otherwise omit it. Forgotten records show `forgotten_at` and `forgotten_by` (`type` for automatic clean-up, `manual` otherwise) from stored state, not reason text. Omit `forgotten_by` after restore. CLI and MCP text SHALL explain these reasons without hidden IDs.

#### Scenario: Read expiry and wait details
- **WHEN** a type-expired note first waits for time and then a lasting link
- **THEN** `memory_get` shows `expires_at_source: type` and `forget_wait: delay`, then `memory_query` reports `forget_wait: link` with the original date. Explicit `none` instead shows `manual` and no wait.
