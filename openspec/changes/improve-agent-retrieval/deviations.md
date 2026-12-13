# Deviations

## DEV-1: Reorganize requirements for strict validation
- Ref: `specs/memory-mcp/spec.md` (Sessions use profiles), `specs/memory-retrieval/spec.md` (Recall searches several scopes, Ranking combines relevance with importance, activation and pinning, Context briefings summarize a scope)
- Planned: State the full profile and briefing rules in their respective modified requirements.
- Implemented: Shortened four overlong requirement descriptions, split the compact-profile tool lists and task briefing selection into their own requirements, and made the reader's no-touch exception explicit in the existing read-only requirement.
- Why: Strict OpenSpec validation rejected the original descriptions for exceeding 500 characters. The split preserves the rules and removes ambiguity about passive reads.
- Contradicts a requirement or design decision: no
- Status: open
