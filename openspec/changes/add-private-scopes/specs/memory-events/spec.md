## ADDED Requirements

### Requirement: A live reader follows the current scope levels

Replay, `memi events --follow`, MCP event reads and UI Activity SHALL apply the read's `privacy` and current scope levels before counting or emitting events, including all IDs in cross-scope events. Advance past skipped events without replaying them on a lower scope level. A content-free `scope.updated` may signal an allowed scope's level change. Preserve kind filters, cursors and delivery bounds.

#### Scenario: Toggle while connected
- **WHEN** a broad private subscriber and a literal subscriber stay open while a scope moves from private to confidential, records change, a link crosses scopes and the scope returns to private
- **THEN** only the literal subscriber can see the intervening record changes; neither gets an excluded neighbour ID; the broad subscriber sees subsequent changes once and replay at normal omits all those records

#### Scenario: A scope-less event is not automatically visible
- **WHEN** an entity event lacks a scope or a cross-scope replacement is replayed through `memory_events` or Activity
- **THEN** resolve the affected IDs before returning or enriching the event; skip events with omitted or unresolvable participants on filtered reads, advance the cursor and never backfill excluded details from a broader lookup

#### Scenario: Warn once per feed result
- **WHEN** a feed skips scopes above its level
- **THEN** the page or follow completion reports one `privacy` warning grouped by level, not a warning per event; Activity shows current omissions once without treating them as a new record event
