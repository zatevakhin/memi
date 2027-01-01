## ADDED Requirements

### Requirement: A live reader follows the current scope levels

Replay, `memi events --follow`, MCP event reads and UI Activity SHALL apply the read's `privacy` and current scope levels before counting or emitting events, including all IDs in cross-scope events. On normal server completion, advance past skipped events without replaying them if the scope level is later lowered. A content-free `scope.updated` may signal an allowed scope's level change. Preserve kind filters, cursors and delivery bounds.

#### Scenario: Toggle while connected
- **WHEN** a broad private subscriber and a literal subscriber stay open while a scope moves from private to confidential, records change, a link crosses scopes and the scope returns to private
- **THEN** only the literal subscriber can see the intervening record changes; neither gets an excluded neighbour ID; the broad subscriber sees subsequent changes once and replay at normal omits all those records

#### Scenario: A scope-less event is not automatically visible
- **WHEN** an entity event lacks a scope or a cross-scope replacement is replayed through `memory_events` or Activity
- **THEN** resolve the affected IDs before returning or enriching the event; skip events with omitted or unresolvable participants on filtered reads, advance the cursor and never backfill excluded details from a broader lookup

#### Scenario: Warn once per feed result
- **WHEN** the server completes a page or follow after skipping scopes above the read level
- **THEN** its final cursor advances past skipped events and it reports one `privacy` warning grouped by level, not a warning per event; Activity shows current omissions once without treating them as a new record event

### Requirement: Interrupted follow reports only delivered progress

On Ctrl-C before server completion, `memi events --follow` SHALL report interrupted and incomplete, retaining the last delivered cursor or the starting cursor if nothing was delivered. Omission counts are unknown, not zero. Do not issue a grouped omission warning without server completion. Document that a resumed read uses current levels, so previously skipped events after this cursor may now appear. No new protocol is required.

#### Scenario: Interrupt before the first delivery
- **WHEN** a follow starts at cursor 20, skips event 21 and receives Ctrl-C before any delivery or completion
- **THEN** it reports interrupted and incomplete at 20, with unknown omission counts and no grouped warning

#### Scenario: Resume after a skipped event becomes visible
- **WHEN** a follow delivers 21, skips 22 and is interrupted before completion, then the scope of 22 is lowered into view
- **THEN** the client reports interrupted and incomplete at 21 with unknown omissions and no grouped warning; resuming from 21 can deliver 22, whereas resuming from a normal server completion covering 22 does not replay it
