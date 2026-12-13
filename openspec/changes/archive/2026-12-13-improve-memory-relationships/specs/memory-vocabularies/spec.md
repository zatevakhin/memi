## ADDED Requirements

### Requirement: Fixed-width numeric keys get a safe suggestion

For an active type requiring exactly N decimal digits, a shorter digit-only key SHALL receive a zero-padded suggestion if it is valid and unambiguous. CLI and MCP `entity_key_invalid` messages SHALL state the active key pattern when defined, even without a suggestion. Show any suggested form in text and existing structured recovery fields. The original write SHALL still fail with `invalid_argument`. Suggestions SHALL NOT depend on invisible entities.

#### Scenario: Correctable width error
- **WHEN** a bound `decision` type requires `^[0-9]{4}$` and an agent tries `memi remember --entity decision:101 "Check the release"` or equivalent `memory_remember`
- **THEN** `entity_key_invalid` shows `^[0-9]{4}$` in the message and `decision:0101` in the message, violation suggestion and `recovery.suggestions`, nothing is stored and an explicit corrected retry succeeds

#### Scenario: Ambiguity is not silently repaired
- **WHEN** a type accepts either three or five digits, no matching visible entity exists and the supplied key has two digits
- **THEN** the error shows the pattern without choosing a width or creating an entity
