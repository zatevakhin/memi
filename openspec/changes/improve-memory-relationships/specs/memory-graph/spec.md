## ADDED Requirements

### Requirement: Related leads are distinct from direct answers

`memi recall --related` and `memory_recall` with `related:true` SHALL add a `leads` preview per hit, identifying memory IDs, scopes and either a direct relation with direction or a shared canonical entity. These leads SHALL NOT change direct ranks, scores, limits, usage or stored links. No leads SHALL be computed for leads. The normal neighbour summary SHALL remain unchanged.

#### Scenario: An entity bridges different wording
- **WHEN** a match for "service manual" and a separate maintenance event both mention `host:node1` via a key or alias and both scopes are selected
- **THEN** a related recall limited to the manual as its only direct hit identifies the event by ID via `host:node1`, without claiming a typed relationship or recording a recall for the event

#### Scenario: Many paths do not flood the answer
- **WHEN** a hit has a direct `depends_on` edge and two shared entities with the same memory, plus six other related memories
- **THEN** at most five distinct leads appear, explicit edges before shared mentions, newest then ID within a tier, the dependency appears once and `leads_truncated` is true

#### Scenario: No automatic expansion
- **WHEN** `memory_recall` omits `related` and its result shares a project with other records
- **THEN** no `leads` preview is added and the usual result IDs and neighbour summaries are unchanged

### Requirement: Explicit qualifications travel with the rule

Recall and task context SHALL warn about an active incoming `elaborates` link or either direction of `contradicts` on a returned memory, even without `related`. Structured and text warnings SHALL identify the two IDs and relation. Task context SHALL include the qualifying summary and citation when it fits after direct matches, otherwise retain the warning and report truncation. Neither link SHALL change lifecycle state or decide which claim is true.

#### Scenario: An exception is not full supersession
- **WHEN** a general release rule has a live weekend exception attached by `memi link add <exception> <rule> --relation elaborates` and the task matches only the rule
- **THEN** `memory_context` with room for both cites both once, explains the qualification and both remain live

#### Scenario: Contradiction survives a tight budget
- **WHEN** an active `contradicts` link connects two facts, only one fits in the task briefing and the link is outside the first five neighbours
- **THEN** the warning identifies the conflict in both CLI and MCP output, `truncated` is true and neither fact is automatically invalidated

### Requirement: Relationship suggestions respect current visibility

Leads and qualifications SHALL use only live, allowed records in the searched scopes, eligible under the request filters and support rules. They SHALL exclude future and ended links, respect evidence visibility, never suggest the original hit itself and never include a restricted endpoint in counts, text or overflow indicators.

#### Scenario: Hidden or expired evidence cannot influence a suggestion
- **WHEN** the only connections are via an excluded scope, a forgotten memory, an unsupported insight and an expired link
- **THEN** the lead and qualification output matches a run without those connections
