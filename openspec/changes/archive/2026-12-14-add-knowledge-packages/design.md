# One world, optional structure

## Review by example

A person can record `memi write "Alex prefers messages"` without installing anything. A kind describes meaning, a type describes fields, and behavior controls identity. A package can introduce just a kind: `memi write --kind intention "Visit the coast"`. No package owns a scope or creates another Alex.

A minimal local package, read by `memi package apply --in infrastructure.json`, then `memi package bind infrastructure 'fleet:*'`:

```json
{
  "name": "infrastructure",
  "description": "Current machine inventory",
  "types": {
    "machine": {
      "description": "One inventory per host in this scope",
      "kind": "fact", "behavior": "current", "identity": ["host"],
      "on_match": "patch",
      "fields": {
        "host": {"type":"entity", "accepts":["host"], "required":true},
        "ram_gb": {"type":"integer"},
        "os": {"type":"string"}
      }
    }
  }
}
```

Each line below is one `memory_write` argument object, also accepted as `memi write --in -`. The second call changes one field on the same ID, not its OS or authored text. A future query for the old capacity must not match the previous generated description in the current record.

```json
{"scope":"fleet:home","type":"machine","fields":{"host":"host:desk","ram_gb":64,"os":"NixOS"},"text":"Primary development machine."}
{"scope":"fleet:home","type":"machine","fields":{"host":"host:desk","ram_gb":128}}
```

A commitment is different: two identical promises may both be real. Here is a package fragment (the views section is specified in change 2):

```json
{
  "name":"commitments",
  "description":"Promises and obligations",
  "kinds":{"commitment":{"description":"An agreed responsibility"}},
  "types":{"commitment":{
    "kind":"commitment", "description":"An obligation to another party", "behavior":"record",
    "fields":{
      "responsible":{"type":"entity","accepts":["person","agent","org"],"required":true},
      "beneficiary":{"type":"entity","accepts":["person","agent","org"],"required":true},
      "status":{"type":"enum","values":["open","waiting","done","cancelled"],"default":"open"},
      "due":{"type":"date"}
    }
  }}
}
```

One request captures an event and the promise, with an explicit reference to the first result. An agent recording a request must not infer that the user agreed. A confirmed promise missing the recipient remains findable as incomplete.

```json
{"scope":"personal","writes":[
  {"as":"meeting","kind":"event","text":"At lunch I agreed to review a proposal."},
  {"type":"commitment","text":"Review the proposal.","fields":{"responsible":"person:me"},"evidence":["$meeting"]}
]}
```

Patch the returned commitment with `{"id":"<id>","expected_version":1,"fields":{"beneficiary":"person:alex","due":"2027-01-08"}}`. Later change just `status` to `done`. Both edits retain evidence and appear in history. Completing a promise does not forget it. Recording an actual meeting is distinct from inferring one from a status change.

## Decisions and tradeoffs

1. **One definition path.** Use JSON initially. Embed core as versioned data using the same parser, validator, kind lookup and catalog as local packages. Move existing vocabulary `types` (entity rules) to `entities`; the new `types` map defines memories. Keep entity and relation rules and global canonical keys. Names are unique per category across the store; kinds and record types may share a name. Compose by binding, not overriding. Entity alternatives are names, not an installer dependency: `agent` is supplied by the existing software package; `person` works without it. Catalog shows active choices. Do not silently add software to core.
2. **Do not type the entire store.** A nullable type and typed field values coexist with free text, metadata and old entity strings. Metadata never becomes fields automatically. Keep the original assertion and any supplementary text separate from a deterministic derived rendering. Reuse that rendering for retrieval and embedding inputs. No template language. An explicit editor can remove repeated prose during formalization, preserving it in history; memi cannot determine whether arbitrary prose is outdated.
3. **Record, current, event.** Only `current` has a natural key, initially per literal scope and type. Normalize entity aliases before matching. Serialize lookup, conflict checks, history and projection updates within the store transaction. Enforce at most one live owner across concurrent writers, restore, expiry, supersession, reactivation and import. A strict type asks for an ID and current version before overwriting an existing key; opt-in `patch` permits last committed supplied values to win. No global upsert or hidden cross-scope update. Incomplete keys stay unkeyed. Correct a key explicitly; never merge two IDs. Version history is evidence of recorded changes, not invented real-world events.
4. **Capture versus enforcement.** A type mismatch on a declared field is a recoverable issue. Preserve the submitted value under validation issues, never use it as a valid fact. Reject unknown names, broken structural requests and ambiguous identifiers with actionable errors. Unknown information is not a typo. An explicitly empty date stays unknown. Partial birthdays use month/day and optional year rather than a fabricated ISO date. Existing hard entity, scope, managed-source and lifetime invariants stay in force.
5. **Relationships are projections.** Explicit mentions and links stay distinct. For example, an employment definition can declare `{"from":"person","relation":"works_at","to":"organization"}` in `derive`, using two entity fields and a declared relation. Keep the supporting memory ID for each contribution. Changing one support must not delete another or a hand-written edge. Derive on read or maintain an atomic projection; never ask an agent to mirror a field with a second write. Evidence links carry captured versions and use the existing visibility and support rules without converting extracted claims into consolidated insights.
6. **Evolution.** Keep revisions and the original definition version on write snapshots. Check current validity against active definitions. Adding a required field is allowed; defaults apply to new records, not historical assertions. Refuse destructive changes in use, including a change to identity semantics. Use a distinct type and explicit conversion instead. Keep declarative package views and local saved views in the schema 4 plan so change 2 needs no second upgrade.

## Migration and rollback

Use the existing backup-before-listen migration registry. Convert custom vocabulary definitions, history and bindings as data; do not reapply a bundled software file over local edits. No new kind or type is inferred. Preserve original IDs, lifecycle, timestamps, evidence, versions, graph, usage, managed keys, idempotency, events and usable vectors. Do not make any model calls as part of conversion. Rehearse on an isolated consistent backup with distinct home/socket and no real integrations. Compare sampled record contents and counts, not just schema versions. Verify the backup with the previous binary. Stop writers for cutover. Rollback means stop the new server, retain its store separately, restore the verified original without stale sidecars and run the previous binary. Later writes are not in the backup.

## Stage 2: instructions for a formalization agent

This optional workflow uses the proposed interface from change 2, not the current binary. It belongs in the shipped agent guide. Do not copy data into a shared package or infer that every memory needs a type.

1. Confirm the target store, allowed scopes and approved domains with the owner. Verify a recoverable backup before writes. Start passive: `memi catalog --scopes`, then `memi catalog --scope S`. Do not install definitions or broaden scopes without permission.
2. Inventory `memi query --scope S --validation untyped`, following every cursor. Record IDs and versions before editing; do not page a shrinking result set while updating it. Use recall only to find examples, not as the inventory. Check for an existing current owner by its typed key, including aliases.
3. Propose a small sample with one disposition per source: promote in place, split with evidence, leave unstructured, or defer for clarification. Show the proposed changes, omissions, handling of managed and external records and any key collisions. Wait for approval of the mapping. Never guess people, dates, source authority or whether a request was accepted.
4. Re-read each candidate passively. Promote by ID with `expected_version`, retaining original history. Preserve supplementary prose and remove repeated facts only when the mapping is clear. For splits, keep the source and use one atomic batch with a distinct stable retry key per child based on the source ID, mapping and child role. Never retry a conflict as a blind identity patch. Skip anything changed, inaccessible or ambiguous for review.
5. Verify by ID, history, exact queries and representative views. Check references, mentions, projected relations and validation. Compare source dispositions, not just row totals: a split can create several rows and intentionally leave the source untyped. On surprises, stop further batches and report rather than deleting records. Replays must not duplicate children.

Example report: `12 sources inspected = 4 promoted + 1 split (3 children) + 5 left plain + 2 deferred; 1 incomplete child; 0 lost references`. Keep IDs and conflict details in the owner's report only.

## Existing code

Adapt memi's `src/vocab.rs`, `src/store/migrate.rs`, `src/store/schema.sql`, `src/model.rs`, `src/ops/records.rs`, `src/ops/changes.rs` and retrieval/graph readers. No additional upstream knowledge-layer component is carried over. Keep the existing server as sole database owner.
