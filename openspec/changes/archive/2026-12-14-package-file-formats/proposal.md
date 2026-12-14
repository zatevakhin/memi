# 4. Package file formats

## Why

Package definitions are written and reviewed by people. JSON is awkward for that (no comments, quoting, trailing-comma errors), while TOML and YAML are what operators already use for configuration. The repository's starter packages should be readable and commentable, yet users should be free to keep their own definitions in whichever of the three common formats they prefer.

## What Changes

- `memi package apply --in FILE` accepts JSON, YAML or TOML, chosen by the file extension (`.json`, `.yaml`/`.yml`, `.toml`). The file is parsed by the CLI into the same JSON object as today and then follows the unchanged path.
- A parse error names the file, the format and the line and column.
- Any other extension is refused with an error that names the supported extensions.
- The starter packages under `docs/packages/` and the embedded `core` package are kept in TOML. The tests check that each TOML file parses to exactly the JSON object the old file held.

## Non-goals

No format sniffing beyond the extension, no `--format` flag, no conversion command, no new configuration. Internals stay JSON: the control protocol, MCP, storage, events, export and import still carry JSON objects. Only package definition files change; query, write and view inputs stay JSON.

## Capabilities

### Modified Capabilities

- `memory-vocabularies`: package files may be JSON, YAML or TOML.

## Impact

Uses the `toml` and `yaml_serde` crates, which memi already depends on (configuration and Markdown front matter); no new dependency. `docs/packages/*.json` and `src/core.json` become `.toml`. Existing JSON package files keep working unchanged.
