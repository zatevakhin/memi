## ADDED Requirements

### Requirement: A saved question cannot raise privacy for its caller

Declarative views, computed views, ad hoc Lua and nested calls SHALL inherit the outer request's `privacy` and eligible scope set. They may narrow but SHALL NOT raise either, including by literal, ID, parameter or binding. Hide local definitions and source outside the effective selection. Keep execution and answer limits. Omission warnings belong to the outer response, not the computed value.

#### Scenario: Nested views and direct Lua reads
- **WHEN** a broad package view, `memory_query` or `memi lua eval --scope '*' --privacy private` calls a nested view, direct lookup, graph and stats under a private outer read
- **THEN** normal and private scopes participate, confidential rows, counts and definitions stay out, and there is only one omission warning; a permitted confidential scope named at the outer level works normally

#### Scenario: Inner calls cannot opt in
- **WHEN** a normal read calls a saved view that asks for `privacy: confidential` or tries an omitted scope by name or record ID
- **THEN** the attempt fails without widening the read, regardless of the script author's profile

#### Scenario: Discovery does not execute a definition
- **WHEN** `memi catalog` and `memory_catalog` search a name found only in omitted bindings, local views, operation descriptions or Lua source
- **THEN** no hidden definition, diagnostic, suggestion or code is returned. Scope discovery still shows allowed names and levels. Shared definitions may describe any topic. The same outer rule holds for reads inside previews and named writes without blocking legitimate mutation checks.

#### Scenario: A view has no eligible scope
- **WHEN** a named view has no eligible scope after selection, policy, privacy and binding checks, even in a store with only normal scopes
- **THEN** return `not_found` with the same scope and privacy guidance as for a nonexistent view, not an empty page with a warning. A view with an eligible scope but no matching records still succeeds.

#### Scenario: Paging across a privacy change
- **WHEN** a query, saved view or thing list resumes with a different read level or a changed visible scope set
- **THEN** reject the stale cursor with `invalid_argument` and restart guidance; a fresh query uses the new selection without skipping or repeating eligible records
