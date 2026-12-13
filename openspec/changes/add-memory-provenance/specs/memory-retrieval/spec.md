## ADDED Requirements

### Requirement: Insights expose current support

`get`, `list` and `recall` SHALL expose `support` on insights. It is `supported` when every source is live with unchanged evidence and supported ancestry, `unsupported` when no direct source is live, otherwise `needs_review`. `derived_from` SHALL report each visible source's ID, state, captured version when known and reason for uncertainty. Unknown baselines or cycles SHALL NOT count as confirmed support. Status SHALL be computed without mutating records.

#### Scenario: Superseding one premise changes the conclusion's support
- **WHEN** staging and production both use version 15, they are consolidated into one insight, and the staging fact is superseded with version 16
- **THEN** `memory_get` shows `needs_review` with the superseded source and the remaining live source, without rewriting the insight or substituting a new premise

#### Scenario: Evidence revisions propagate through insights
- **WHEN** a live fact supports insight A, A supports insight B, and the fact is pinned and then its text is corrected in place
- **THEN** the pin alone leaves both supported; after correction both need review and A identifies the edited premise

#### Scenario: Unavailable and legacy evidence
- **WHEN** all sources of one insight are expired, forgotten, inactive, invalidated, purged or superseded and another migrated insight has live sources but no captured versions
- **THEN** the first is `unsupported`, the second `needs_review`, and no purged text is disclosed

### Requirement: Agents see support warnings before relying on an insight

`memi recall` and `memory_recall` SHALL keep affected insights searchable, rank supported evidence ahead of equally relevant questionable insights, and include a warning naming each returned affected ID and status in JSON and text. `get` and `list` text SHALL also identify affected IDs and status. `context` SHALL exclude affected insights even if pinned and warn about excluded candidates within the selection, without revealing restricted sources.

#### Scenario: A stale summary does not lead a briefing
- **WHEN** a pinned insight still says both environments use version 15 but its staging source was replaced and `memi context --query "staging version"` runs
- **THEN** the matching live replacement is eligible, the insight is absent from `items` and `text`, and the CLI and `memory_context` warning identifies the excluded insight

#### Scenario: Text-only clients can investigate
- **WHEN** `memory_recall` returns an unsupported insight and a text-only client reads it with `memory_get`
- **THEN** both renderings identify `unsupported` and the get output explains which visible premises became unavailable

#### Scenario: Review is actionable without modifying evidence
- **WHEN** `memi list --needs-review` or `memory_list` with `needs_review:true` runs
- **THEN** it pages only matching insights with `needs_review` or `unsupported` under the normal state and scope filters without changing usage
