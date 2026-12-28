## ADDED Requirements

### Requirement: Saved programs use ordinary tools

`memory_query`, `memory_write` and `memory_catalog` SHALL run views, invoke operations and inspect definitions under caller policy. Publishing via `memory_view`, `memory_operation` and `memory_package` SHALL stay outside primary toolsets. `memory_operation` maps `operation.save` and `operation.remove` to `save` and `remove`. Readers SHALL NOT mutate or preview.

#### Scenario: Same everyday interface after installation
- **WHEN** a package with both kinds of program is bound
- **THEN** the six reader tools and seven contributor tools are unchanged, readers can run allowed views, contributors can also invoke allowed operations and neither can install definitions or submit source by default

#### Scenario: Publishing and evaluating are independent
- **WHEN** one custom profile can publish a local view but not run ad hoc scripts, and another can evaluate but not save
- **THEN** neither gains the missing tool or access to definitions outside its effective scopes

### Requirement: Computed JSON has an explicit rendering

For computed views and operations only, `--text` and MCP text SHALL render the result object as JSON rather than record lines. The structured response and opt-in `outputSchema` SHALL distinguish computed `value`, ordinary `items` and normal write results. Operation errors remain tool errors. Updating packages SHALL NOT require regenerating a tool schema per definition.

#### Scenario: Non-record results survive transport
- **WHEN** a view returns null or a nested array and an operation returns a count
- **THEN** CLI and MCP convey the values and revision, with parseable text, schema-valid structured content when enabled and no fabricated record, and declarative views still use record rows and footers
