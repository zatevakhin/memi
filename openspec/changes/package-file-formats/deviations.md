# Deviations

## DEV-1: `package apply` has no standard-input form to keep
- Ref: task instructions "stdin (`--in -`, if supported) stays JSON as today"; design "Standard input"
- Planned: standard input stays JSON.
- Implemented: `package apply --in` never read standard input (it opens a file), so there is nothing to keep. `--in -` is treated as a path without a supported extension and refused with the error naming the extensions. The other `--in -` inputs (`query`, `write`, `view save`) are not package files and stay JSON.
- Why: adding standard input to `package apply` would be a new feature, and a format could not be chosen for it without a flag or sniffing.
- Contradicts a requirement or design decision: no
- Status: open

## DEV-2: JSON repeated keys are detected by the loader
- Ref: task 1.1; `vocab::Definition` field maps (`duplicate name`)
- Planned: the loader returns the parsed `serde_json::Value`, then the unchanged path.
- Implemented: the JSON and YAML branches parse through a small strict value deserializer that refuses a repeated object key (`duplicate name \`a\``, with line and column). Parsing straight into a `serde_json::Value` would silently keep the last key and drop the existing check "a duplicate field is refused" (`tests/vocab.rs`). The TOML parser already refuses repeated keys; YAML into a plain value would also keep the last, so the YAML branch uses the same strict deserializer.
- Why: keeps the behaviour of the unchanged path for JSON files.
- Contradicts a requirement or design decision: no
- Status: open

## DEV-3: Definition-shape errors no longer carry a file position
- Ref: `cli.rs` `package apply`
- Planned: unchanged path after parsing.
- Implemented: a well-formed file whose content is not a valid definition (unknown field, wrong type) is reported as `invalid package file PATH: MESSAGE` without line and column, because the check now runs on the parsed value for every format. Previously serde_json added a position for JSON. Definition-level errors that name a path (`types.t.fields.a`) are unchanged.
- Why: a parsed value has no source positions; the spec asks for positions on parse (syntax) errors.
- Contradicts a requirement or design decision: no
- Status: open

## DEV-4: No new dependency; YAML crate is the existing `yaml_serde`
- Ref: task 2 "pick a maintained, widely used YAML crate"
- Planned: evaluate and add a YAML crate.
- Implemented: `yaml_serde` 0.10 and `toml` 1 were already dependencies (Markdown front matter, configuration); both are used. `Cargo.toml`, `Cargo.lock` and the Nix build are unchanged. See design.md for the evaluation.
- Why: a second YAML crate would be redundant, and `yaml_serde` is the maintained successor of `serde_yaml` published by the YAML organization.
- Contradicts a requirement or design decision: no
- Status: open

## DEV-5: Bare TOML dates and times are read as strings
- Ref: task "YAML/TOML to JSON mapping"
- Planned: same JSON object as the JSON file.
- Implemented: a native TOML date, time or datetime value becomes its RFC 3339 text, the string the JSON file would hold (an unquoted `default = 2026-01-02` works). No repository package uses one or a null. TOML has no null; JSON and YAML keep it.
- Why: the alternative is an internal wrapper object that no definition accepts.
- Contradicts a requirement or design decision: no
- Status: open
