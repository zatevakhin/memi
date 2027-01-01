## ADDED Requirements

### Requirement: One Privacy button controls the tab

The top bar beside the theme choice SHALL offer Privacy on desktop and phone. Show exactly two checkboxes, `Show private` and `Show confidential`. Send one `privacy` value on reads. Neither checked means `normal`, private alone means `private`, and both mean `confidential`. Highlight the button whenever either is checked. No UI action changes a stored level or authenticates the user.

#### Scenario: Checkboxes keep the order
- **WHEN** a user checks Show confidential, unchecks it, checks it again and unchecks Show private
- **THEN** the tab goes from normal to both checked, private only, both checked, then both off, without an impossible confidential-only selection

#### Scenario: A reload is not a new tab
- **WHEN** a private tab reloads, a new tab opens from it or a user duplicates it
- **THEN** the reload remains private; new and duplicated tabs start normal, independent of the original, even if the browser copied session storage. A missing, inaccessible or invalid saved value defaults to normal. Restored broad searches, pins and recent items are not explicit scope or ID choices.

### Requirement: Every page respects the same read level

All UI reads SHALL apply the tab's level, including pages without a scope picker. Display a small `private` or `confidential` label on every such scope and record shown, including direct IDs. When data is omitted, show one notice with distinct scope counts by level. Clicking it SHALL raise the tab to the highest omitted level needed to show the listed groups, never bypassing server policy.

#### Scenario: From Home to a single record
- **WHEN** Home, Search, Context, Views, Packages, things, Graph, Map, Activity, server details and record detail read a mixed store at each level
- **THEN** only eligible records contribute to results, counts, status coverage, suggestions, layouts and links; included higher-level data is labeled, known IDs follow the CLI rule and usage remains unchanged

#### Scenario: Show what the page left out
- **WHEN** a phone or desktop page omits two private scopes and no confidential scopes, and the user clicks its notice
- **THEN** the tab switches to private and refreshes the page, the button stays highlighted and the notice disappears; when both groups were omitted the same action selects confidential

#### Scenario: An exact choice is local
- **WHEN** a user with both boxes off ticks one confidential scope in the picker
- **THEN** its records appear labeled, other confidential scopes remain excluded, the boxes stay off and a page using All still reads at normal

#### Scenario: An open tab stays current
- **WHEN** a user changes the tab setting or another client changes a scope's privacy while results or live updates are in flight
- **THEN** refresh affected results and subscriptions, discard stale replies and clear newly excluded counts, plots, suggestions, cached detail and Activity; reconnect with the current level and restore eligible data when included again

### Requirement: Web selection hints cannot widen a read

Only the web API MAY accept optional `exclude_scopes`, `get.scopes` and `query.pin`. They SHALL only subtract scopes, constrain detail to a selection or identify a restored pin. None grants an exact choice, raises `privacy` or overrides server policy. Keep deliberate exact choices unchanged. Do not expose these inputs as CLI options or MCP tool arguments.

#### Scenario: The picker does not turn a group into consent
- **WHEN** at normal a user selects All or a mixed group and unchecks one normal member using `exclude_scopes`
- **THEN** only that member drops out; no private, confidential or policy-denied records enter rows, counts or detail. `get.scopes` cannot expand the selection. Deliberately ticking a permitted higher scope still selects just that exception.

#### Scenario: Restoring a pin is not a deliberate choice
- **WHEN** a normal tab restores a previously visible confidential item through `query.pin` and requests detail with `get.scopes`
- **THEN** neither read opens the item or its neighbours or reveals their content in counts or previews; explicitly choosing its allowed exact scope still works. A policy-denied scope remains inaccessible either way.

### Requirement: Web detail uses the original selection

Only the web Graph response SHALL add `memories` for exactly the admitted record nodes. Only the web overview SHALL add `scope` to each record member. Use each response's filtered snapshot without a second lookup. Neither response may expose omitted IDs, scope names or counts anywhere except the existing grouped omission counts. Neither addition changes CLI or MCP output.

#### Scenario: Mixed graph at every level
- **WHEN** a web graph has a shared thing linked to one record per level and a policy-denied neighbour
- **THEN** raw JSON at normal, private and confidential contains respectively one, two and three matching record nodes and `memories` entries. No omitted ID or scope name appears anywhere. Only the omission notice counts skipped scopes; it never counts the denied neighbour.

#### Scenario: Overview labels without a second read
- **WHEN** the same records appear in the web overview at each level
- **THEN** raw JSON gives each admitted record member its own `scope`, with no omitted ID, name or contribution to totals beyond the permitted notice. An explicit allowed scope still works without admitting its denied neighbour.
