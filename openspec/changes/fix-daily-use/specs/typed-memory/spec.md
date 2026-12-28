## MODIFIED Requirements

### Requirement: Rendering never makes agents maintain a duplicate description

`text` SHALL be the only optional authored body on a typed record. `rendered_text` SHALL combine deterministic labeled valid fields in name order with that body once. Typed summaries, default search snippets, full-text matches, briefings and embedding inputs SHALL use current rendered content, not a second editable copy. Untyped text and summary behavior SHALL follow memory-records.

#### Scenario: Capacity changes without rewriting prose
- **WHEN** an agent updates `ram_gb` from 64 to 128 on `machine` with text "Development host" and no other mentions of 64
- **THEN** `memi get` still shows the authored text, the new rendering contains 128 instead of 64, keyword search no longer matches 64, and only the old version retains the original rendering

#### Scenario: A record made only of fields
- **WHEN** a valid machine is written without `text` and later only its pin changes
- **THEN** its generated description is searchable, only changed embedding inputs require re-embedding and the pin edit does not queue new vectors
