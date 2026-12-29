# Deviations archive

## DEV-1: Verify mixed reads at the selection seam in step 1
- Ref: task 1; memory-records / Broad reads include levels up to the request and Explain an omission once
- Planned: Exercise the latest, literal/policy and overlapping/empty-page scenarios with mixed levels.
- Implemented: Use the production scope selector, policy and SQL scope predicate with disposable scope and record rows. Supply levels from the fixture and assert distinct omissions before applying record predicates. The inventory reads the actual MCP listings and the UI router's registered-operation inventory.
- Why: Persisted levels arrive in step 2; applying them to request paths and rendering warnings arrive in step 3. This verifies selection and omission counts without a temporary protocol field or a second selection implementation. End-to-end privacy replies and warning text are not yet verified.
- Decision: reviewer
- Status: accepted
- Decided by: reviewer
