## MODIFIED Requirements

### Requirement: Insights expose current support

`get`, `query` and `recall` SHALL show `support` on insights and typed records citing evidence. Count live sources and retained sources ended by type, even after clean-up. With none, report `unsupported`; with every source counting, unchanged evidence and supported ancestry, `supported`; otherwise `needs_review`. Unknown baselines and cycles never confirm support. Report each visible source's ID, state, captured version when known and any uncertainty in `derived_from` without writing.

#### Scenario: Superseding one premise changes the conclusion's support
- **WHEN** staging and production both use version 15, they are consolidated into one insight, and the staging fact is superseded with version 16
- **THEN** `memory_get` shows `needs_review` with the superseded source and the remaining live source, without rewriting the insight or substituting a new premise

#### Scenario: Evidence revisions propagate through insights
- **WHEN** a live fact supports insight A, A supports insight B, and the fact is pinned and then its text is corrected in place
- **THEN** the pin alone leaves both supported; after correction both need review and A identifies the edited premise

#### Scenario: Unavailable evidence
- **WHEN** every source of an insight or typed claim has ended manually, been forgotten manually, become inactive, been invalidated, purged or superseded
- **THEN** it is `unsupported`, and no purged text is disclosed. A source retained after type expiry or subsequent clean-up does not belong to this group.

## ADDED Requirements

### Requirement: Type expiry alone does not weaken evidence

For support only, a retained source whose type lifetime elapsed SHALL still count as live, including after this clean-up forgets it. Show its true state. This exception to unavailable evidence applies equally to insights and typed claims. It never excuses a manual end or manual forgetting, invalidation, supersession, removal, missing evidence or a changed assertion. Follow privacy rules before disclosing evidence.

#### Scenario: Age is not a correction
- **WHEN** a temporary note is the only unchanged evidence for a lasting typed record and a pinned insight, and the note first expires by type and then is forgotten by clean-up
- **THEN** `memi get`, `memi query`, `memi recall` and MCP still report both supported, citing the actual source state. The pin stays eligible in `memi context`. The source itself never returns to ordinary search, and its forgotten text is not added to the briefing.

#### Scenario: Errors still matter
- **WHEN** instead the sole premise has an explicit end date that passes, is manually forgotten, invalidated or superseded, or its captured assertion was edited before type expiry
- **THEN** the first four cases remain unsupported; an edited but retained premise still needs review. Neither conclusion leads an automatic briefing, even when pinned. A missing premise cannot be made valid by importing its reason alone.
