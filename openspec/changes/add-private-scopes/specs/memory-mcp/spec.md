## ADDED Requirements

### Requirement: A profile supplies a read default, not a ceiling

An MCP profile MAY set `privacy` to `normal`, `private` or `confidential`. Effective privacy SHALL be the outer request's explicit value, else the selected profile's value, else `normal`. Honor it for tools, prompts and resources over HTTP and stdio. A read override SHALL NOT change the next request, tool availability, read-only status or hard scope policy. Initialization instructions SHALL explain the effective default and exact scope choice.

#### Scenario: An agent works across private scopes
- **WHEN** a profile has `privacy = "private"` and `memory_query` selects `{"scopes":["*"]}`
- **THEN** it includes all allowed normal and private scopes without enumerating them, omits confidential ones and gives one warning identifying the `privacy` argument to include them

#### Scenario: Override in both directions
- **WHEN** the same connection makes broad reads with `privacy` set first to `confidential`, then `normal`, then omitted
- **THEN** the results cover all three levels, normal only, then normal and private; a disallowed scope never contributes to a result or warning and naming it is still refused

#### Scenario: A profile is not a request to change a scope
- **WHEN** an admin with a confidential profile uses `memory_describe_scope` with only `name` and `description`
- **THEN** the stored level does not change; malformed profile settings fail configuration and unknown read values fail with `invalid_argument` rather than falling back

#### Scenario: Prompt and resource parity
- **WHEN** a reader uses `session_start`, reads `memi://health`, lists `memi://scopes` and opens a literal scope resource
- **THEN** the profile applies where no request override exists, the literal scope works even above that level, usage stays passive and no tool or resource can widen the allowed scopes
