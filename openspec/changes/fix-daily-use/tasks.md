## Implementation

For each point, show the closest regression failing before the fix and passing after it. Use nonempty, named fixtures that exercise the risky cases. Run server tests only with a temporary `MEMI_HOME` and free ports (never 42069 or 9001). Add one `Unreleased` changelog line per point during implementation.

- [x] 1. Refresh automatic summaries on untyped text edits. Verify automatic and authored summaries, actual embedding input, and prior text and summary in history.
- [x] 2. Reload settings and environment on restart, merging only explicit server flags. Test changed and removed settings, partial overrides including `false` and port `0`, and both token paths. Correct the three reference passages listed in the design.
- [ ] 3. Import all exported noncurrent memories into an empty store, including legacy untyped entities, history and relations. Verify the count, current rejections, re-export parity and restore parity with the original. Cover decimal and exponent values on the buffered import path.
- [ ] 4. Explain remote lifecycle refusal. Cover start, stop and restart, all three winning URL sources, safe address display and local-start guidance without contacting a server.
- [ ] 5. Show the web UI hint on successful start only. Test the actual bound URL on a free port, UI off, already running and `--quiet`, with unchanged stdout JSON.
