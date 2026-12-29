# Deviations

See [archived entries](deviations-archive.md) and [checkpoint verification](checkpoint-verification.md) for the limits of task 5.2.

## DEV-15: Qwen3 4B GGUF Apple CPU exception
- Ref: `tasks.md`, task 5.2; `design.md`, Prototype acceptance and follow-ups.
- Planned: Run the full Qwen3 4B GGUF live case on Apple Silicon CPU and Metal.
- Implemented: Verified Metal inference without fallback in a standalone check. Qwen3 4B GGUF was not run on Apple CPU, so the full live case and CPU/Metal index reuse were not verified for this checkpoint. Intel Macs and Linux ARM were also untested.
- Why: An Apple CPU run would not change the search recommendation: warm recall already averaged about 7.4 s on the faster Linux CPU against the 3 s default budget.
- Decision: arbiter
- Status: resolved

## DEV-16: Remove the explicit GPU device preference
- Ref: `design.md`, Model and device choices; `specs/embedding-pipeline/spec.md`, Device selection is observable and recoverable; tasks 2.3 and 5.2.
- Planned: Accept `auto`, `cpu` and `gpu`, with visible fallback for an unmet explicit GPU request or a recoverable accelerator failure.
- User decision: Only auto default and cpu valid; gpu rejected same as unknown, error names auto and cpu, no alias. Keep actual device gpu backend cuda/metal in status and UI. auto in accelerator builds must warn and show fallback reason for missing accelerator or failure incl formerly silent cases; normal CPU-only auto silent. cpu bypasses accelerator.
- Implemented: Use `auto` to verify accelerator execution in the live harness and retain `gpu` only as an actual execution device or rejected input. Preserve historical checkpoint measurements.
- Why: Automatic selection already prefers the supported accelerator; the explicit preference did not require GPU execution.
- Decision: user
- Decided by: user
- Status: resolved

## DEV-17: Reuse the base Lua reference and saved-program interface
- Ref: `design.md`, Where it fits; task 3.4.
- Planned: Preserve the Lua integration tests and CLI reference alongside the embedded provider.
- Implemented: Use the base's self-describing view definitions and `saved.add` in the socket integration tests. Keep Lua examples in `docs/reference/lua.md` and link to provider degradation there rather than duplicating the Lua reference in CLI docs.
- Why: This preserves the tested behavior without bringing back the retired publishing API or its examples.
- Decision: user
- Status: resolved
- Decided by: user
  > User explicitly requires new Lua names and wording everywhere, memi saved, memory_saved, version, lua, dry_run, max_answer_bytes, self-describing files instead of retired API, Lua docs in docs/reference/lua.md.

## DEV-19: Gate embedding tests that require test hooks
- Ref: `tasks.md`, tasks 2.3 and 3.1–3.4; `tests/embedding.rs`, local fixtures.
- Planned: Exercise fault injection, a controlled clock, and batch instrumentation with synthetic inputs.
- Implemented: Compile the hook-dependent cases only with `test-hooks`; keep CPU and HTTP cases that need no hooks in release-feature test runs. All gated cases still run in the full hook-enabled Cargo suite.
- Why: The CPU Nix build and check phases intentionally enable only `fastembed`. Without this gate, tests wait for clocks, faults, and traces that the release binary does not implement.
- Decision: user
- Status: resolved
- Decided by: user
  > Verify only genuinely injected hook tests are gated.
