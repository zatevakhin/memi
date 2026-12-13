## Context

The same server serves agents that do not know scope names and agents that deliberately set a default. A caller selecting `global` must not accidentally opt into a broader search. A pin is a request to surface a rule, not proof it answers every question.

## Decisions

1. Preserve whether a default was supplied from client, environment, profile or server configuration through scope resolution. Only the built-in fallback, not the string `global`, triggers discovery. Resolve once for the whole briefing. Reuse wildcard policy filtering rather than enumerating scopes in clients.
2. Use the existing keyword, structured and semantic candidates. Prototype a relevance score that distinguishes multi-term coverage and exact identifiers from a single shared word; bound the weight of importance, activation and pins relative to that evidence. Do not select a global cosine threshold from a single model. Preserve weight settings, deterministic ties, `parts` and `explain`; test both with and without vectors. Use creation as the baseline, explicit uses for reinforcement and recall appearances only under the existing opt-in. Access counts remain useful telemetry.
3. For a task, take the best fitting match first. Give distinct scopes with fitting matches a turn before repeats, then fill by rank. Pins can supply relevant rules but cannot enter solely because they are pinned. With no task, keep the standing briefing order. Assemble whole cited lines; skip oversized lines and try smaller ones. Only response `text` spends the character budget. Keep transport diagnostics outside it. Use passive recall internally, not a second query per scope.
4. Extend the existing profile registry, not the tool catalog. `reader` forces no-touch across tool, resource and prompt paths. Intersect every profile with server policy; keep existing named configuration precedence. Share outcome rendering with CLI text. Keep the broad default during evaluation: shrinking it silently would break existing agents.
5. Keep the exact sort key in pagination; validate imported timestamps without reformatting the boundary differently from the query. No mutation of imported data.

## Evaluation and rollout

Document manual comparison before and after the change on the same isolated store, clock assumptions, embedding configuration and query set. Record expected and forbidden IDs before searching, inspect failures, and distinguish degraded runs. Use synthetic fixtures in tests. No benchmark binary or committed user data. Rollback is a binary restart against the unchanged schema; ranking and discovery behavior revert.

No new upstream knowledge-layer code is carried over. Adapt memi's own `src/retrieval.rs`, `src/ops/read.rs`, `src/render.rs` and `src/mcp.rs`.
