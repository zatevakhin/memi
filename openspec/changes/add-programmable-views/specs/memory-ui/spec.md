## MODIFIED Requirements

### Requirement: A view runs the same question as an agent

A view SHALL ask `POST /ui/api/query` for its name, chosen scopes and form parameters. For a declarative answer, show server rows in order page by page. For `value`, display the bounded result as inert JSON without row pagination. While a required value is missing, offer choices instead of asking. Ignore late replies to earlier questions. Show errors, never an empty or unfiltered fallback.

#### Scenario: Compare a view with an agent
- **WHEN** the UI runs `commitments.by-person` and an agent sends the same request with the same permissions, state and clock
- **THEN** every page has the same IDs, versions, due-date order and warnings, with no usage changes after the flush interval

#### Scenario: The question changes in flight
- **WHEN** a user changes a participant while a page is loading, then the old response arrives last
- **THEN** the rows are those of the new participant from the first one on

#### Scenario: A view changes between pages
- **WHEN** a definition revision invalidates a cursor or a local definition disappears
- **THEN** the stale request fails with an explanation, a fresh request for the revised view succeeds and a missing view is marked unavailable

#### Scenario: Computed output is passive data
- **WHEN** a saved view returns nested objects, false, zero, null and markup-like strings
- **THEN** the result matches a passive query, no markup executes, no fake memory rows or page controls appear and no usage is recorded

## ADDED Requirements

### Requirement: The browser consumes but never authors scripts

The existing catalog and view pages SHALL identify computed views, operations and disabled execution. Source SHALL be inspectable as inert text within policy. Only named reads MAY run, on explicit request. No editor, ad hoc evaluator, operation execution, preview or mutation endpoint SHALL be added to `/ui/api`.

#### Scenario: Inspect unavailable or mutating definitions
- **WHEN** the user inspects an operation or a view whose runtime is disabled
- **THEN** the body and availability are visible but there is no Run control for either; posting a mutation or arbitrary program to the UI does nothing and ordinary views still work
