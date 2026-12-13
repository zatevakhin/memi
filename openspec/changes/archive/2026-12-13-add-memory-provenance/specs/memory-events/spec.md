## ADDED Requirements

### Requirement: Evidence edits emit identifiers only

A changed scope description SHALL emit one `scope.updated` event naming the scope in the same transaction. Attribution and attachment edits SHALL use ordinary memory events. Events SHALL NOT include descriptions, attribution values or locators. Reading computed support SHALL emit no events.

#### Scenario: Activity identifies the change without copying evidence
- **WHEN** an admin sets a scope description, an agent updates a locator and recorder, and a reader checks an insight's support
- **THEN** the feed contains `scope.updated` and `memory.updated` in order, neither contains the new values and there is no support-read event
