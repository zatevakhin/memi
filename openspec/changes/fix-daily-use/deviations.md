# Deviations

None at drafting. Choices made explicit for implementation:

- The three restart reference corrections are one settings passage and two web UI passages.
- `historical` counts accepted noncurrent memories, not their versions or relations.
- The remote error shows only scheme, host and explicit port, and never falls back to raw input.
- The start hint includes the successful `already_running` outcome, using the running server's status.
- Task 1 refreshes an automatic summary only when the untyped body differs. The embedding tests assert the fake endpoint's exact document input, including a title deliberately identical to its original body to verify authored provenance.
- Task 1 Rust checks use existing prebuilt UI assets via `MEMI_UI_DIST` to avoid installing npm dependencies.
