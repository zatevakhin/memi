## ADDED Requirements

### Requirement: Four settings belong to a record type

A type MAY declare one `expire`, one `forget`, one `limits` and boolean `embed` (default true). `memi catalog --type`, `memory_catalog` and package files SHALL use the same structure in JSON, YAML and TOML. Omit unset settings. Core and existing ready-made packages keep their behavior. The type's `description` says what it describes, not what a particular record says.

#### Scenario: Invented names work together
- **WHEN** an installed `lumo` type of kind `note` declares string field `tavi` and settings `{"expire":{"after":"1d","when":{"tavi":"blue"}},"forget":{"after":"7d"},"limits":{"fields":{"tavi":{"warn_above":3}}},"embed":false}`, then `memi write --type lumo --fields '{"tavi":"blue"}'` runs in a bound scope
- **THEN** the catalog shows all four settings, the write saves `blue` with a warning and no embedding, the record expires one day later and the first eligible pass after seven more days forgets it

#### Scenario: A temporary note is opt in
- **WHEN** a reader follows the `temporary.toml` example in a fresh store and compares an ordinary note and a temporary note in the same scope
- **THEN** the example alone expires after seven days, waits thirty more days before forgetting, skips embedding and warns above 100 summary characters. It requires no fields. An ordinary note behaves as before.

#### Scenario: Read a package without guessing names
- **WHEN** a reader opens `docs/reference/packages.md` and compares its table with `memi get` and the `commitments` example
- **THEN** the table distinguishes what records already have (`id`, `scope`, `kind`, `summary`, `text`, `topics`, `entities`, `source`, `importance`, links, `state`, `pinned`, `expires_at`, timestamps and version), the type's declared fields (`responsible`, `beneficiary`, `status`, `due`) and the four optional settings. It distinguishes `status` from the record's `state`.

### Requirement: Validate the whole definition before changing it

`expire.after` SHALL be a positive duration. Optional `expire.when` maps declared fields to one typed scalar or a nonempty list of alternatives. No operators or scripts. `forget` accepts optional positive duration `after`, `drop_embedding` and `only_if_linked` (booleans default false). `limits` accepts `summary` and a `fields` map of declared strings. Each limit needs `warn_above`, `refuse_above` or both as positive integers.

#### Scenario: Reject a misspelling with a remedy
- **WHEN** `memi package apply --in FILE` or `memi package apply --in FILE --dry-run` sees `when.statuz` or `when.status = ["done", "cancelld"]` on a copy of `commitments`
- **THEN** both exit 1 with `invalid_argument`, the exact path and a suggestion (`status` or `cancelled`), before any change. An ambiguous spelling lists permitted choices rather than guessing. `memory_package` action `apply` gives the same error with or without `dry_run:true`.

#### Scenario: Invalid settings have no side effects
- **WHEN** a definition supplies an empty `expire`, `forget` or `limits` section, `only_if_linked` without `forget.after`, several `expire` sections, a missing `expire.after`, an overflowing duration, zero delay, empty conditions, an unsupported comparison, a limit on a number or body, a nonpositive threshold or a wrong boolean
- **THEN** reject it with the path and remedy, without changing package, bindings, records, views or embeddings. A `forget` section with only `drop_embedding = true` is valid.

### Requirement: Preview existing records before changing retention

`memi package apply` and `memi package bind` SHALL accept `--dry-run` and `--yes` (`memory_package` actions `apply` and `bind`, `dry_run` and `confirm`). Preview checks permissions and the same proposed change as execution, without writes or events. Before changing existing expiry dates or automatic forgetting require confirmation, otherwise `confirmation_required` (exit 1) with retry guidance. Recalculate at commit.

#### Scenario: Read the consequences first
- **WHEN** the admin previews applying or binding a rule over old and recent records
- **THEN** show counts by scope and type for expiring now, expiring later, returning to live, scheduled forgetting, waiting for a link and already forgotten records losing embeddings. Never count future forgetting as already done. Without required confirmation nothing changes. With confirmation apply the rules atomically.

#### Scenario: Respect privacy without hiding a change
- **WHEN** a wildcard affects scopes at several privacy levels
- **THEN** enforce admin permissions first. Show allowed scope names and levels, counts only where the read level or exact selection includes them, with one omission notice. Confirmation covers all matched scopes. Require confirmation for an expiry or automatic forgetting change covering omitted scopes even when empty, so the prompt cannot reveal a hidden count.

#### Scenario: Bound the preview, not the change
- **WHEN** more than 100 visible scope and type groups match a preview
- **THEN** report the visible total and first 100 groups in stable order by default, flag truncation and accept `--limit` (`limit`) from 1 to 1000. At 1,001 groups and limit 1000, show 1,000 of 1,001. No limit changes how many records receive the setting.

#### Scenario: An unchanged definition stays unchanged
- **WHEN** applying identical settings, rebinding an existing pattern or changing only `limits`, `embed` or `forget.drop_embedding`
- **THEN** no retention confirmation is needed, identical operations still return `changed:false`, and no duplicate binding, restarted delay or extra record version appears
