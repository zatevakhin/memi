## MODIFIED Requirements

### Requirement: The core vocabulary applies to every scope

Memi SHALL embed and version `core` in the same format as user packages, always active, not editable, removable, bindable or exported. It defines note, fact, preference, procedure, event and insight kinds; person, org, place, host, device, project and event entities; about, part_of, related, contradicts, elaborates, depends_on, owned_by, member_of, happened_at, located_at, supersedes and derived_from relations. The last two remain engine-managed.

Core also defines the `reference` kind and type unless an installed package already owns either name, as specified in One reference per place.

#### Scenario: Core works in an unbound scope
- **WHEN** `memi write --scope global --entity person:Alex "x"` runs with no local packages
- **THEN** it exits 0 with kind `note`, `entities` `["person:alex"]` and a discoverable core definition

#### Scenario: Core cannot be changed
- **WHEN** a caller attempts `memi package apply` with name `core` or `memi package unbind core '*'`
- **THEN** both fail with `invalid_argument` identifying the embedded package

## ADDED Requirements

### Requirement: One reference per place

Core `reference` SHALL be a `current` record of kind `reference`, with required free-text `place` as exact identity per scope, `on_match: patch` and boolean `outdated` default false. The catalog SHALL explain: `summary` is the title, `text` our initially empty summary, optional string `author_description` the author's words, filled automatically only by OKF sync. Never fetch the target.

#### Scenario: Keep a web page or file
- **WHEN** `memi write --type reference --summary "Field guide" --fields '{"place":"https://example.org/guide"}'` runs, `memory_write` adds text by ID, then a write updates the same place's title
- **THEN** the same ID keeps our text, another scope can keep its own summary, and a repository or a book identified by shelf position needs no URL

#### Scenario: An installed package already owns the name
- **WHEN** an existing store defines a kind or type called `reference` in any package, bound or not
- **THEN** open normally and retain its rules and readable records; withhold both new core entries store-wide, warn the operator naming the owner, and refuse OKF sync with migration guidance until resolved. Do not treat custom records as core references or permit new collisions.
