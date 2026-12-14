## ADDED Requirements

### Requirement: Package files may be JSON, YAML or TOML

`memi package apply --in FILE` SHALL accept JSON (`.json`), YAML (`.yaml`, `.yml`) or TOML (`.toml`), chosen by the extension, case-insensitively. The CLI SHALL parse the file into the JSON object a JSON file gives, keeping integers and floats distinct. The control protocol, MCP, storage, events, export and import SHALL carry JSON only.

#### Scenario: Each format is accepted by its extension
- **WHEN** the same definition is saved as `software.json`, `software.yaml`, `software.yml` and `software.toml` and `memi package apply --in` runs on each in a fresh store
- **THEN** each exits 0 and the stored definition is identical

#### Scenario: The same definition from three formats is one version
- **WHEN** `software.json` is applied, then `software.yaml` and `software.toml` with the same content
- **THEN** the first reports `version` 1 and `changed` true, the other two report `version` 1 and `changed` false

#### Scenario: Starter packages are TOML
- **WHEN** the documented starter packages in `docs/packages/` are applied
- **THEN** they are `.toml` files and define exactly the definitions the former JSON files did

### Requirement: Package file errors are explicit

A syntax error SHALL be reported as `invalid_argument` with the file path, the format and the line and column, and nothing SHALL be applied. Any other extension, including none, SHALL be refused with an error that names the supported extensions. Memi SHALL NOT infer the format from the content, and `package apply` has no standard-input form.

#### Scenario: A parse error names file, format and position
- **WHEN** `memi package apply --in broken.toml` (or `.yaml`, `.json`) names a file with a syntax error
- **THEN** it exits 1 with `invalid_argument` and a message that contains the file path, the format and the line and column, and nothing is applied

#### Scenario: An unknown extension is refused
- **WHEN** `memi package apply --in software.txt` or `--in software` or `--in -` runs
- **THEN** it exits 1 with `invalid_argument` naming `.json`, `.yaml`, `.yml` and `.toml`, and nothing is applied
