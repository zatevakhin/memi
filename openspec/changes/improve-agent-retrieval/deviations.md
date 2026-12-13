# Deviations

## DEV-1: Reorganize requirements for strict validation
- Ref: `specs/memory-mcp/spec.md` (Sessions use profiles), `specs/memory-retrieval/spec.md` (Recall searches several scopes, Ranking combines relevance with importance, activation and pinning, Context briefings summarize a scope)
- Planned: State the full profile and briefing rules in their respective modified requirements.
- Implemented: Shortened four overlong requirement descriptions, split the compact-profile tool lists and task briefing selection into their own requirements, and made the reader's no-touch exception explicit in the existing read-only requirement.
- Why: Strict OpenSpec validation rejected the original descriptions for exceeding 500 characters. The split preserves the rules and removes ambiguity about passive reads.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: OpenSpec 2.4.1 strict validation at `8e5b308` fails on exactly the four descriptions named above. The split preserves every original rule and scenario, and the passive exception does not change ordinary read-only tracking. The task plan now records the requirement split under 3.4.

## DEV-2: Semantic candidates were cut before checking briefing fit
- Ref: `design.md`, decision 3; `specs/memory-retrieval/spec.md` (Task briefings select relevant matches)
- Planned: Skip oversized lines and try smaller matches in rank order.
- Implemented: Task briefings expanded the keyword and structured candidate sets beyond the recall page but retained a 400-memory semantic cutoff per scope.
- Why: Reusing the bounded nearest-neighbour path silently omitted smaller matches beyond the cutoff.
- Contradicts a requirement or design decision: yes, before the review fix
- Status: resolved
- Ruling: Briefings now reuse the exact vector scan for all positive matches in the selected scopes, with no change to ordinary recall. The regression test verifies a fitting semantic match after 400 oversized matches.
