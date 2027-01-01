## ADDED Requirements

### Requirement: Count the characters supplied by the writer

`limits.summary` applies to the record's `summary`; `limits.fields.<name>` applies only to a declared string field. Count Unicode scalar values. Writers SHALL check each threshold independently. Above `warn_above` save and warn; above `refuse_above` reject with `invalid_argument` (exit 1). Refusal wins. Never cut supplied content. Check only explicitly supplied values, including identity patches, not untouched or inherited ones. Body text and untyped records keep existing behavior.

#### Scenario: The caller can fix a long summary
- **WHEN** the ready-made temporary note receives the design's 104-character summary and `warn_above = 100`
- **THEN** exit 0 with the complete summary and a warning naming `summary`, length 104, threshold 100 and how to shorten it; `memory_write` reports the same facts in text and structured output, without repeating the value

#### Scenario: Two limits and two summaries
- **WHEN** a test type declares a string field also named `summary`, sets `limits.summary.warn_above = 120` and `limits.fields.summary = { warn_above = 40, refuse_above = 80 }`
- **THEN** the record summary and `fields.summary` are independent. `fields.summary` accepts 40 silently, warns from 41 through 80 and refuses 81. A record summary of 121 warns only about `summary`. The catalog and messages distinguish the two paths.

#### Scenario: Refusal is atomic across writers
- **WHEN** a declared string field `label` has only `refuse_above = 2`, a two-character non-ASCII label is supplied, then three characters are tried via CLI, MCP, a batch or a Lua write
- **THEN** two fit regardless of byte length; three fail naming field, length and threshold. Neither the rejected change nor any sibling write, event or queued embedding survives. Batch errors identify the item. Existing incomplete-value handling is unchanged for other violations.

#### Scenario: Earlier values survive
- **WHEN** a stricter limit is applied to an already long field or written summary, then an unrelated field is changed or an oversized value imported
- **THEN** the original or imported value remains intact, an unrelated patch works and the limit alone never rejects an import. `memi package check` and `memory_catalog` with `check:true` report only visible overlong written summaries and field values, with length, threshold and remedy. These findings do not prevent applying the setting.

### Requirement: Automatic summaries fit without losing evidence

When generating a summary under a limit, memi SHALL use the normal source and fit the smallest configured threshold and the ordinary bound, counting any final ellipsis. Preserve original fields, authored body, prior versions and searchable content. Regenerate existing automatic summaries on apply or bind, never written summaries.

#### Scenario: Generated summaries at the boundary
- **WHEN** a temporary note would get a longer automatic summary than `warn_above = 40` and `refuse_above = 80`, or the only threshold is 1
- **THEN** the summary fits 40 or 1 respectively, including the ellipsis, without refusal or warning. `memi get` and `memory_query` retain the underlying values. Without a limit keep existing behavior.

#### Scenario: An old automatic summary fits on apply
- **WHEN** a threshold of 200 is applied over a 201-character automatic summary and an equally long written summary
- **THEN** only the automatic summary changes, to 199 characters and an ellipsis. No confirmation, version, `updated_at` change, stale evidence warning or new embedding results. Search and listings reflect it. `memi package check` lists only the written summary. Relaxing the setting regenerates from the original content, not the shortened summary.
