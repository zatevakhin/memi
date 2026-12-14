# Design

## Decisions

- **One loader.** `package_file::load(path)` reads the file, picks the format from the extension and returns a `serde_json::Value`. `package apply` deserializes that value as before. The server, the control protocol and MCP never see a file or a format; they receive the definition object.
- **Extension only.** `.json`, `.yaml`, `.yml` and `.toml` (case-insensitive). Anything else, including no extension, is refused with an error naming the supported extensions. There is no sniffing and no `--format`.
- **Standard input.** `package apply` reads a file only; it has no standard-input form today and gains none. A path such as `-` has no supported extension and is refused. Other `--in` inputs (`query`, `write`, `view save`) are not package files and stay JSON.
- **Errors.** `invalid package file PATH (FORMAT, line L, column C): MESSAGE`. serde_json and yaml_serde report a line and column; for TOML the position is computed from the parser's byte span.
- **Mapping.** TOML and YAML integers stay integers and floats stay floats, so the same definition from the three formats serializes identically and stores the same version. TOML has no null, and no repository package uses one; a null stays valid in JSON and YAML. A bare TOML date or time value is read as its text (`2026-01-02`), the same string JSON holds, so an unquoted `default = 2026-01-02` works.
- **YAML crate.** `yaml_serde` (the YAML organization's maintained fork of the archived `serde_yaml`), already a dependency for front matter. Alternatives considered: `serde_yaml` (archived, deprecated), `serde_yml` (RUSTSEC-2025-0068, unsound and archived), `serde_yaml_ng` and `serde_norway` (community forks, fine but a second YAML dependency would be redundant). Using `yaml_serde` adds nothing to `Cargo.lock` or the Nix build.
- **Repository files.** `docs/packages/*.toml` and `src/core.toml` (embedded with `include_str!` and parsed with the same loader code). Tests hold the expected JSON as literals, so the conversion is checked without the old files.
- **Repeated keys.** A repeated key is refused in every format (the TOML parser does it; the JSON and YAML branches use a strict value deserializer) so a package never silently loses a field.
