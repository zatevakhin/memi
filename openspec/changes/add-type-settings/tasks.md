## 1. Limits and shared package support

- [x] 1. Extend type files, catalog and checks. Add the three-part table to `docs/reference/packages.md` in this first change. Cover Read a package without guessing names, Invalid settings have no side effects and Return to an older binary deliberately in `tests/package_files.rs`, `tests/vocab.rs`, `tests/server.rs` and `tests/docs.rs`. Update the Update section of `docs/guides/keep-it-running.md` and `CHANGELOG.md`. Repeat for each setting as it ships, omitting unset keys.
- [x] 2. Implement limits and summary regeneration across writers. Test The caller can fix a long summary, Two limits and two summaries, Refusal is atomic across writers, Earlier values survive, Generated summaries at the boundary and An old automatic summary fits on apply in `tests/typed.rs`, `tests/cli.rs`, `tests/mcp.rs`, `tests/lua.rs`, `tests/sync.rs`, `tests/records.rs`, `tests/embedding.rs` and `tests/retrieval.rs`. Check keyword results, evidence and no new provider calls.

## 2. Embedding switch

- [x] 3. Gate queue, completion, retries, reindex, restore and imported embeddings. Exercise An excluded note still works by words, Explain the missing signal once, Turn off during indexing and back on, Coverage during a provider switch and An unchanged definition stays unchanged in `tests/embedding.rs`, `tests/retrieval.rs`, `tests/sync.rs`, `tests/graph.rs`, `tests/vocab.rs` and `tests/mcp.rs`. Use the fake HTTP endpoint and a controlled local provider. Document `embedding.reason` and counts in `docs/reference/embeddings.md`.

## 3. Expiry and evidence

- [x] 4. Implement `expire`, checks, manual overrides and `expires_at_source`. Test Reject a misspelling with a remedy, Undo manual forgetting after expiry, Short-lived note, Expired memories can be cleaned up, Expire a kept promise, Match the resulting record, Shorter, longer or none, All write paths agree, Shorten, lengthen or remove, Remove a binding safely and Another record owns the identity in `tests/vocab.rs`, `tests/retention.rs`, `tests/typed.rs`, `tests/lua.rs`, `tests/records.rs` and `tests/sync.rs`.
- [x] 5. Exercise Read the consequences first, Respect privacy without hiding a change, Bound the preview, not the change and An unchanged definition stays unchanged in `tests/vocab.rs`, `tests/cli.rs` and `tests/mcp.rs`. Cover Restore a full backup, Merge with a different definition and Export a subset in `tests/sync.rs`. Repeat for `forget` in change 4.
- [x] 6. Verify Superseding one premise changes the conclusion's support, Evidence revisions propagate through insights, Unavailable evidence, Age is not a correction and Errors still matter for insights and typed claims in `tests/retrieval.rs`, `tests/typed.rs` and `tests/mcp.rs`. Repeat after automatic forgetting. Update `README.md` exactly as proposed, `docs/reference/records.md` and `docs/reference/export-format.md`.

## 4. Forgetting and restoring

- [x] 7. Implement indexed maintenance, active links, `forget_wait`, `forgotten_by`, restore and scoped events together. Check both `forgotten_by` values and omission after restore. Test Forget then restore, Forgetting an unknown memory, Restore stays restored, No skipped stage, Nothing is purged by age alone, A link is checked at the moment of forgetting, A lasting record in another scope counts, Cycles and hidden links do not qualify, Catch up without blocking or starving, A wrong clock is not a new edit, Preserve the path back and Read expiry and wait details in `tests/retention.rs`, `tests/graph.rs`, `tests/events.rs`, `tests/lifecycle.rs` and `tests/mcp.rs`. Check both privacy directions and the selection plan with many blocked records. Correct restore help and `docs/reference/events.md`.
- [x] 8. Drop chunks, queue and pairs in the same commit, including on apply and bind. Test Drop without automatic forgetting, Automatic forgetting during inference, Apply to already forgotten records, Restore with and without a stored embedding and Transfer only retained embeddings in `tests/retention.rs`, `tests/embedding.rs`, `tests/sync.rs` and `tests/retrieval.rs`. Check rollback and a late reply across forget and restore with identical content. Document actual storage savings and block reuse, not a file-size promise.
- [x] 9. Add `docs/packages/temporary.toml` only once all its settings work. Verify Invented names work together and A temporary note is opt in in `tests/typed.rs`, `tests/retention.rs` and `tests/docs.rs`. Check the example in a temporary home. Document the JSON additions in the changelog and skill.

## 5. Web page only

- [ ] 10. Consume the shipped JSON in the read-only UI. Verify See the settings of a type, Review an expired record on the web, Open a forgotten record and Understand missing embeddings in `tests/ui_reads.rs`, `tests/ui_map.rs`, `web/ui/e2e/views.spec.ts`, `web/ui/e2e/search.spec.ts`, `web/ui/e2e/detail.spec.ts`, `web/ui/e2e/activity.spec.ts`, `web/ui/e2e/map.spec.ts` and `web/ui/e2e/server.spec.ts`. Update `docs/reference/ui.md`.

## Gates and overlap

Each of the first four pull requests includes its own complete non-web behavior, storage, JSON, docs and tests or stays unmerged. Do not edit the web page in those four. Use isolated homes and sockets. Gate every clock or fault hook with `#[cfg(feature = "test-hooks")]`, and optional provider, Lua and UI cases by their features. Run normal Nix tests without hooks as well as repository checks with hooks after implementation approval. Require no hardware, downloads or live store.

| MODIFIED requirement | Privacy levels | Embedded embeddings (#29) |
| --- | --- | --- |
| Memories can expire | No direct edit; filter reads and preview | No direct edit; retain embeddings on expiry |
| Forget is reversible | No direct edit; scoped events and counts | No direct edit; restore respects the switch |
| Insights expose current support | No direct edit; keep hidden evidence hidden | No direct edit; shared retrieval module |

The added restore requirement complements Unchanged content is not re-embedded; no existing scenario is replaced. Check HTTP and local preparation, `stats_on`, status and imported embeddings. Keep existing packages and provider-specific requirements intact.
