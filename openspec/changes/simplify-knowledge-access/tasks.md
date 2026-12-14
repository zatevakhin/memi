## 1. Discovery and deterministic selection

- [ ] 1.1 Implement catalog and scoped package checks. Test An unfamiliar agent discovers a useful question, No accidental domain disclosure and Check a binding without applying it in `tests/vocab.rs`, `tests/mcp.rs` and `tests/cli.rs`.
- [ ] 1.2 Port every list filter and paging rule. Cover Unconsolidated memories, oldest first; Cursor pages through results; List takes the union of several scopes; Single scope field is refused; and existing cursor precision, references, support and policy cases in `tests/records.rs` and `tests/retrieval.rs`.
- [ ] 1.3 Add exact typed comparisons and ordering. Exercise Find every outstanding promise, Invalid filters cannot silently broaden results, Review incomplete knowledge separately, A deadline list is complete and Do not resume a different question in `tests/records.rs`, `tests/usage.rs` and `tests/mcp.rs`.
- [ ] 1.4 Validate and execute named views. Cover One saved definition works for multiple participants, A view cannot be rewritten by its caller and Package bindings constrain a view in `tests/records.rs` and `tests/vocab.rs`.
- [ ] 1.5 Persist and transfer local views with revisions, scope checks and content-free events. Cover A second agent reuses a local question and Local names do not join unrelated scopes in `tests/mcp.rs`, `tests/events.rs` and `tests/sync.rs`.

## 2. One breaking cutover with change 1

- [ ] 2.1 Switch operations and control protocol together. Test Upgrade is explicit across interfaces, Retention is still deliberate, Flags and JSON agree, Never guess intent, Lost reply and a harmless replay and Waiting did not undo an atomic capture in `tests/cli.rs`, `tests/protocol.rs`, `tests/retention.rs` and `tests/embedding.rs`.
- [x] 2.2 Verify Minimal remember, Long text gets a truncated summary, Text from standard input, Text change requires re-embedding, Importance change keeps the embedding and Stale version is refused in `tests/records.rs`, `tests/cli.rs` and `tests/embedding.rs`.
- [x] 2.3 Verify Fact is corrected, Superseded memory cannot be superseded again, Replacement inherits unset fields and Supersede keeps legacy entities in `tests/records.rs` and `tests/graph.rs`.
- [x] 2.4 Replace profile registrations and schemas. In `tests/mcp.rs` cover Configured profile, Profile cannot widen the policy, Profile hides a tool, Bridge profile, Bridge profile from the environment, Reader is passive, Contributor can correct but not administer, Reader stays passive across surfaces, Read-only listing, Read-only tools for plan modes and Admin tool annotations.
- [x] 2.5 Verify Parity check, Same result as the CLI, Split groups map to two tools, Default toolset, All tools, Vocabulary and entity changes are admin tools and Output schema is opt-in in `tests/mcp.rs` and `tests/protocol.rs`.
- [x] 2.6 Refresh text and recovery. Exercise Recall result, Recall rows carry scope and kind, Write results keep their one-line text, Prompts show the same rows, Pin request was not applied, A retry used different text and Empty text still explains omissions in `tests/cli.rs` and `tests/mcp.rs`.

## 3. Consumer migration

- [ ] 3.1 Update instructions, profiles and skills. Test Consolidate prompt, Recall-answer prompt, Session-start prompt, Capture prompt, Skill listing and Skill explains vocabularies in `tests/mcp.rs` and `tests/docs.rs`.
- [ ] 3.2 Port existing UI reads to query/catalog and refresh help, README, documentation, examples, protocol, completions, fixtures and the migration table. Apply the mechanical operation map to all remaining current spec examples at integration, excluding archives. Verify A client author can switch without guesswork and Upgrade is explicit across interfaces in `tests/docs.rs`, `tests/cli.rs`, `tests/ui_api.rs` and `web/ui/e2e/memories.spec.ts`. Run repository checks and record deviations.
