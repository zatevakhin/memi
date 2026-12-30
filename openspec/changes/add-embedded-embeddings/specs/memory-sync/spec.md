## MODIFIED Requirements

### Requirement: Imported vectors are reused only for the same configuration

`memi import` SHALL reuse vectors only for a proven match to the active embedding identity and record input. An absent, unverified or incompatible identity SHALL cause re-embedding, not data loss. Queue imported live records as `pending` when enabled, or when inference is enabled later. Other records are queued on restore or reactivation. `memi export --include-vectors` SHALL NOT mislabel a previous generation as the pending replacement or include model files or credentials.

#### Scenario: Different model re-embeds
- **WHEN** an export with `embeddinggemma-2` vectors at 768 dimensions is imported into a store configured for 256 dimensions
- **THEN** the imported vectors are not stored, and the imported memories are `pending`

#### Scenario: Matching dimensions are insufficient
- **WHEN** an export carrying 768-dimensional HTTP vectors is imported into a local store with the same model label and length, or a local import differs only by GGUF content
- **THEN** the records survive, no incompatible vector becomes searchable and the live records are queued for fresh embeddings

#### Scenario: Reuse an identical local space
- **WHEN** a vector export is imported with the same effective model artifacts, tokenizer, input rules, dimension and normalization on a verified compatible device
- **THEN** valid vectors for unchanged inputs are reused without inference, without changing the JSONL shape; neither device name, cache paths nor credentials are part of the transfer fingerprint
