# Deviations

## DEV-1: `package apply` has no standard-input form to keep
- Ref: task instructions "stdin (`--in -`, if supported) stays JSON as today"; design "Standard input"
- Planned: standard input stays JSON.
- Implemented: `package apply --in` never read standard input (it opens a file), so there is nothing to keep. `--in -` is treated as a path without a supported extension and refused with the error naming the extensions. The other `--in -` inputs (`query`, `write`, `view save`) are not package files and stay JSON.
- Why: adding standard input to `package apply` would be a new feature, and a format could not be chosen for it without a flag or sniffing.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. `package apply` opened a file at 82287e4 and never read standard input; the orchestrator decision (stdin stays as today, no `--format`) is met by refusing `-` like any path without a supported extension, and the delta spec says `package apply` has no standard-input form. `query`, `write` and `view save` keep `--in -` as JSON (`json_on_standard_input_still_works_for_other_inputs`). Design "Standard input" already matches.

## DEV-2: JSON repeated keys are detected by the loader
- Ref: task 1.1; `vocab::Definition` field maps (`duplicate name`)
- Planned: the loader returns the parsed `serde_json::Value`, then the unchanged path.
- Implemented: the JSON and YAML branches parse through a small strict value deserializer that refuses a repeated object key (`duplicate name \`a\``, with line and column). Parsing straight into a `serde_json::Value` would silently keep the last key and drop the existing check "a duplicate field is refused" (`tests/vocab.rs`). The TOML parser already refuses repeated keys; YAML into a plain value would also keep the last, so the YAML branch uses the same strict deserializer.
- Why: keeps the behaviour of the unchanged path for JSON files.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. Parsing into a plain `serde_json::Value` would have dropped the existing "duplicate field is refused" behaviour for JSON, and YAML would keep the last key. The strict visitor is small (one `Visitor` building a `Value`), checked on nested objects inside arrays, large integers (u64 max, i64 min), floats and Unicode; out-of-range YAML integers, tags and sequence/mapping keys are refused. The reviewer also made it refuse non-finite floats (YAML `.nan`/`.inf` previously became null). Design "Repeated keys" already describes it.

## DEV-3: Definition-shape errors no longer carry a file position
- Ref: `cli.rs` `package apply`
- Planned: unchanged path after parsing.
- Implemented: a well-formed file whose content is not a valid definition (unknown field, wrong type) is reported as `invalid package file PATH: MESSAGE` without line and column, because the check now runs on the parsed value for every format. Previously serde_json added a position for JSON. Definition-level errors that name a path (`types.t.fields.a`) are unchanged.
- Why: a parsed value has no source positions; the spec asks for positions on parse (syntax) errors.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The spec asks for a position on syntax errors only; shape errors still name the file and the problem (and definition-level errors keep their `types.t.fields.a` path). Keeping a JSON-only position would mean a second, typed parse for one format, against the single loader in the design.

## DEV-4: No new dependency; YAML crate is the existing `yaml_serde`
- Ref: task 2 "pick a maintained, widely used YAML crate"
- Planned: evaluate and add a YAML crate.
- Implemented: `yaml_serde` 0.10 and `toml` 1 were already dependencies (Markdown front matter, configuration); both are used. `Cargo.toml`, `Cargo.lock` and the Nix build are unchanged. See design.md for the evaluation.
- Why: a second YAML crate would be redundant, and `yaml_serde` is the maintained successor of `serde_yaml` published by the YAML organization.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. Verified locally: `Cargo.lock` has `yaml_serde` 0.10.7 (crates.io) already used for front matter in `src/ops/sources.rs`; its `Cargo.toml` names authors "YAML Organization", repository `https://github.com/yaml/yaml-serde`, description "serde_yaml maintained by The YAML Organization"; the registry holds `serde_yaml-0.9.34+deprecated`; the local RustSec database has `crates/serde_yml/RUSTSEC-2025-0068.md` (unsound and unmaintained, no patched version) and no advisory for `yaml_serde` or `libyaml-rs`. `Cargo.toml`, `Cargo.lock` and `flake.nix` are unchanged by the change.

## DEV-5: Bare TOML dates and times are read as strings
- Ref: task "YAML/TOML to JSON mapping"
- Planned: same JSON object as the JSON file.
- Implemented: a native TOML date, time or datetime value becomes its RFC 3339 text, the string the JSON file would hold (an unquoted `default = 2026-01-02` works). No repository package uses one or a null. TOML has no null; JSON and YAML keep it.
- Why: the alternative is an internal wrapper object that no definition accepts.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The JSON object a JSON file would hold is a string for a date; a TOML date read as its RFC 3339 text keeps the three formats equal, and TOML cannot express null, which only matters for definitions no repository file uses. Documented in design "Mapping" and docs/packages.md.

## DEV-6: Error message layout differs from the design wording
- Ref: design "Errors"
- Planned: `invalid package file PATH (FORMAT, line L, column C): MESSAGE`.
- Implemented: `invalid package file PATH (FORMAT): line L, column C: MESSAGE` (found in review). The YAML branch also left libyaml's own problem position inside MESSAGE while removing its context position; the reviewer changed the loader to remove exactly the reported position once.
- Why: the tests and docs already use the implemented layout; the spec requires only that the message contains the path, the format and the line and column.
- Contradicts a requirement or design decision: no (wording of the design only)
- Status: accepted
- Ruling: accepted. design.md "Errors" updated to the implemented layout.
