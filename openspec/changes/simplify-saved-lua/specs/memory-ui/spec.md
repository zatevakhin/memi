## ADDED Requirements

### Requirement: People see the whole answer

The page of a computed view SHALL ask for the largest allowed answer, because the default limit protects the context of agents. Its number SHALL be called version, as for records and packages.

#### Scenario: A long answer in the browser
- **WHEN** a person runs a view whose answer is 200 KB, on a server with the default settings
- **THEN** the page shows all of it as inert JSON
