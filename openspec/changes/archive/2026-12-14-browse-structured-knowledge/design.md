# Inspect the same questions agents ask

## User journey

Choose **Views**, search for "promises", select **Open promises to this person or agent**, choose the scope and provide `person:alex`. The page explains the parameter and shows status and due date in server order. Open a row to see who recorded it, what is missing and where the claim came from. Return to the same page. A changed record drops out only when a fresh query says it no longer matches. The UI never tries to maintain a private task list.

## Decisions

- Keep `#views` a single destination, not a navigation item per package. Use the existing scope picker; label package, binding, revision and local ownership. Search packages, kinds, types and saved questions (one passive `catalog` read, filtered by name and description in the page; records are only ever filtered by the server). Show a short description first; reveal the effective fields, allowed values, defaults, required flags and behavior on demand. A type without views can still open a filtered Memories list. No package is necessary to browse plain records.
- Derive controls from parameter definitions. Accept canonical entity keys or aliases, show effective alternatives, validate dates and numbers without guessing, and surface server feedback. Render definitions and locators as inert text. Never execute package content. Keep sensitive input out of route strings and persisted settings; a page reload can ask for parameters again.
- Use the exact server query and cursor. Provide a copyable `memory_query` JSON request for reproducing a view, omitting transport state and page cursor. Distinguish an empty result from an unavailable definition, a rejected parameter and an expired cursor. Reset paging on any request change. Cancel or ignore stale responses. Use the existing detail drawer/column, Back, Escape and focus handling.
- Display explicit `columns` first or fall back to declared fields. Keep ID and version accessible. Distinguish zero, false, missing values and rejected input. Labels for known domain terms come from the catalog (its names, with descriptions on Views); unfamiliar kinds still display as text even if a color is unavailable. Overflow should scroll inside the table, not push controls or detail off screen.
- Show incomplete records separately from support warnings, age and lifecycle. Use passive server filters, not a count of the first page. Link an issue to a read-only explanation of what would complete it. Indicate the source of a projected relation; keep direct mentions, explicit links and projections distinct. Do not fetch an external authority or imply it was verified.

## Rollout and checks

Change 2 switches `/api/list` to `/api/query` and `/api/scopes` to `/api/catalog` with `section:scopes` in the same build as the updated consumers. No stale UI shim. Use an isolated browser fixture with two scopes, one restricted, one newly installed kind, incomplete and untyped records and a local view. Test desktop and narrow layouts, light and dark themes, keyboard-only navigation, forced no-touch and builds without the UI. Adapt `src/ui.rs` and `web/ui/src`; no upstream knowledge-layer code is imported.
