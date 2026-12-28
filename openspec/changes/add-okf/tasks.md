## 1. Core and publication (ship before sync)
- [ ] 1.1 Add core `reference` and handle pre-existing owners. Cover Core works in an unbound scope, Core cannot be changed, An installed package already owns the name and Keep a web page or file in `tests/vocab.rs`, `tests/server.rs` and `tests/records.rs`. Add the collision check and safe resolution steps to `docs/reference/packages.md`.
- [ ] 1.2 Render scoped JSONL on the client. Cover Explicit scope only, Browse by type, Prose and fields, Publish the reference, not the document and Follow a thing back to evidence in `tests/cli.rs` and `tests/sync.rs`.
- [ ] 1.3 Protect user files. Cover Refresh a repository and No unsafe cleanup in `tests/sync.rs`. Put the privacy warning beside export in `README.md`, `docs/reference/cli.md` and `docs/reference/export-format.md`.
- [ ] 1.4 Add Validate real Markdown exports in `tests/okf.rs` and `.github/workflows/ci.yml`. Download the pinned OKF archive in CI only; run its validator with Python and PyYAML.

## 2. Managed references
- [ ] 2.1 Update sync and the existing MCP action. Check Best effort, not a document importer, First sync creates memories, Frontmatter ID is normalized, A page with a description and A page without a description in `tests/sync.rs`, `tests/mcp.rs` and `tests/embedding.rs` with a fake endpoint.
- [ ] 2.2 Resolve source keys before place. Cover Unchanged resync writes nothing, Edited document updates in place, Move or edit a page, User memories survive a sync and Adopt once, never merge in `tests/sync.rs`.
- [ ] 2.3 Preserve summaries and explicit forgetting. Test Deleted file is deactivated, then reactivated, Layers do not deactivate each other, Confirm or forget a missing page, Direct edit is refused, Pinning is allowed and Review an outdated summary in `tests/sync.rs` and `tests/retention.rs`.
- [ ] 2.4 Show `[outdated]` where a reference is cited. Check A stale summary remains useful in `tests/cli.rs`, `tests/mcp.rs`, `tests/retrieval.rs` and `tests/ui_api.rs`.
- [ ] 2.5 Extend the pinned CI job with Sync all four official bundles and Find services in the published demo in `tests/okf.rs`. Compare paths, not just totals.
- [ ] 2.6 Add backup guidance to `docs/guides/back-up-and-import.md`. Explain place, titles, author descriptions and local summaries in `docs/reference/records.md`, `docs/reference/packages.md`, `docs/reference/query.md` and `docs/reference/mcp.md`. Exercise Keep a web page or file and Review an outdated summary in `tests/docs.rs`.
