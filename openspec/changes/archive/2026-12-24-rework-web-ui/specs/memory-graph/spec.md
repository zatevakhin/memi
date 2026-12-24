## ADDED Requirements

### Requirement: The graph read has current neighbours first

Within each hop, `graph` SHALL return live memories and entities before memories in any other state, and among each typed relations before mentions before near-duplicates, then newest first. The limit of 100 nodes SHALL therefore cut what is not current first, and the same nodes every time. Hops SHALL stay in breadth-first order.

#### Scenario: Graph has live neighbours first
- **WHEN** `person:alex` is mentioned by 60 live memories and by 90 newer ones that are invalidated, one of which also has an `about` relation to it, and `memi graph person:alex` runs twice
- **THEN** all 60 live memories come before the first invalidated one, which is the one with the relation, `truncated` is true, and both results are equal
