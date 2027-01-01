## ADDED Requirements

### Requirement: Read the settings and their effects on the web

Using the existing passive JSON reads, the web UI SHALL show configured type settings, expiry and wait reasons, clean-up activity and whether an embedding is excluded or pending. Use the server's `summary` within the type limit. Follow the reader's privacy level. No new mutation controls or inference requests.

#### Scenario: See the settings of a type
- **WHEN** a reader opens Packages for a type with all four settings
- **THEN** it distinguishes the type's description, its fields and the settings, including `when`, both limits and the difference between never embedding and dropping on forget. Omitted settings on other types do not appear as configured.

#### Scenario: Review an expired record on the web
- **WHEN** a reader filters Search to Expired and opens a record waiting for a lasting link
- **THEN** the wait is visible and Expires in the panel identifies who set the date, using `forget_wait` and `expires_at_source`. Activity shows the visible count and reason for each clean-up step without revealing hidden origins. Nothing in the browser can apply, preview or change settings.

#### Scenario: Open a forgotten record
- **WHEN** a reader selects Forgotten in Search and opens a visible record
- **THEN** the panel requests that ID with `include_forgotten:true` and shows its content, when it was forgotten, whether manually or by its type, whether its embedding is still stored and `memi maintenance restore <id>` with the actual ID. Ordinary reads stay unchanged.

#### Scenario: Understand missing embeddings
- **WHEN** the same store contains a type with `embed = false` and a restored record awaiting a new embedding
- **THEN** the first is explained once and excluded from expected totals and Map, never shown as failed. The restored record is found by words, shows pending and becomes available to search by meaning after indexing. An automatic summary stays within its limit.
