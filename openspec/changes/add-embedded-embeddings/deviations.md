# Deviations

See [archived entries](deviations-archive.md) and [checkpoint verification](checkpoint-verification.md) for the limits of task 5.2.

## DEV-15: Qwen3 4B GGUF Apple CPU exception
- Ref: `tasks.md`, task 5.2; `design.md`, Prototype acceptance and follow-ups.
- Planned: Run the full Qwen3 4B GGUF live case on Apple Silicon CPU and Metal.
- Implemented: Verified Metal inference without fallback in a standalone check. Qwen3 4B GGUF was not run on Apple CPU, so the full live case and CPU/Metal index reuse were not verified for this checkpoint. Intel Macs and Linux ARM were also untested.
- Why: An Apple CPU run would not change the search recommendation: warm recall already averaged about 7.4 s on the faster Linux CPU against the 3 s default budget.
- Decision: arbiter
- Status: resolved

## DEV-17: Reuse the base Lua reference and saved-program interface
- Ref: `design.md`, Where it fits; task 3.4.
- Planned: Preserve the Lua integration tests and CLI reference alongside the embedded provider.
- Implemented: Use the base's self-describing view definitions and `saved.add` in the socket integration tests. Keep Lua examples in `docs/reference/lua.md` and link to provider degradation there rather than duplicating the Lua reference in CLI docs.
- Why: This preserves the tested behavior without bringing back the retired publishing API or its examples.
- Decision: reviewer
- Status: open
