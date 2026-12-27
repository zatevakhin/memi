# Deviations

See [closed entries](deviations-archive.md) and [checkpoint verification](checkpoint-verification.md) for the limits of task 5.2.

## DEV-17: Reuse the base Lua reference and saved-program interface
- Ref: `design.md`, Where it fits; task 3.4.
- Planned: Preserve the Lua integration tests and CLI reference alongside the embedded provider.
- Implemented: Use the base's self-describing view definitions and `saved.add` in the socket integration tests. Keep Lua examples in `docs/reference/lua.md` and link to provider degradation there rather than duplicating the Lua reference in CLI docs.
- Why: This preserves the tested behavior without bringing back the retired publishing API or its examples.
- Decision: reviewer
- Status: open
