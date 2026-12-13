## 1. Compare existing paths and optional evidence

- [ ] 1.1 Record the baseline for An entity bridges different wording and No automatic expansion with the manual guide. Build synthetic cases in `tests/graph.rs` and `tests/retrieval.rs`.
- [ ] 1.2 Implement opt-in lead selection and rendering. Test Many paths do not flood the answer, An entity bridges different wording and Hidden or expired evidence cannot influence a suggestion in `tests/graph.rs`, `tests/mcp.rs` and `tests/usage.rs`.

## 2. Carry qualifications and assist writers

- [ ] 2.1 Surface explicit qualifications without additional calls. Cover An exception is not full supersession and Contradiction survives a tight budget in `tests/retrieval.rs`, `tests/graph.rs` and `tests/mcp.rs`.
- [ ] 2.2 Improve format diagnostics; cover Correctable width error and Ambiguity is not silently repaired in `tests/vocab.rs` and `tests/mcp.rs`.
- [ ] 2.3 Update `docs/vocabularies.md`, `docs/retrieval.md` and the agent skill with the distinction between mention, qualification and replacement. Recheck No automatic expansion and An exception is not full supersession in `tests/docs.rs` and `tests/graph.rs`; compare cost and usefulness, then run repository Rust checks.
