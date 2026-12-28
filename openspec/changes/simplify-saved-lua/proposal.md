# 3. One file, one command, one name

## Why

Reviewing `add-luau-runtime` and `add-programmable-views` as a user, before either is released, showed that they work but are awkward. Saving a script needs a second JSON file that describes it. Views and operations have a command each for the same job. A saved script comes back as an escaped string inside JSON. A preview has three names. A script fails on a store with more than 1,024 matching records, and its answer may put 1 MiB into an agent's context. Changing this after a release would break saved scripts.

## What Changes

- **A Lua file describes itself.** It returns a table with `type`, `name`, `description`, `parameters` and `run`. A JSON file is always a plain view. Neither needs a second file.
- **BREAKING: `memi saved add`, `show` and `remove`** replace `memi view` (in 0.3.0) and `memi operation` (unreleased). The tool `memory_saved` replaces `memory_view` and `memory_operation`. `show` prints the file itself.
- **Packages list Lua files** (`lua_files`), and each file says what it is. `lua_file` and inline Lua inside `views` and `operations` go away.
- **Limits fit real data.** Scripts may give `memi.query` a `limit`. The row limit is 10,000 and can be set. The answer limit defaults to 128 KiB and can be overridden per request. The errors say what to do.
- **One name for each thing:** `dry_run` for a preview, `lua` for source and `version` for the number of a saved definition.
- **BREAKING:** results that name a view call its number `version` instead of `revision`, and a JSON view file has its name without `local.`.
- The Docker image contains Lua, switched off as everywhere. Fields that need Lua are hidden while it is off.
- Help, messages, documentation and web UI say "Lua". One page explains that memi runs Luau.
- Replace the unsafe code around `pcall` with a safe wrapper, if tests show that it holds.

## Non-goals

No change to the sandbox, permissions, scopes, transactions or what a script can call. No questions to the user before Lua runs. No editor, list or run command under `memi saved`: `catalog`, `query` and `write` do that. No conversion of old definition files, no change to the export format, no per-call row limit, no change to other commands' limits.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `luau-runtime`: self-describing files, `limit`, configurable limits, answer size, `dry_run`, the word "Lua".
- `knowledge-query`: one way to save views and operations; `version`.
- `memory-vocabularies`: `lua_files` in packages.
- `memory-cli`: `memi saved`, and a file that comes back as a file.
- `memory-mcp`: `memory_saved`, field names, hidden fields.
- `memory-ui`: large answers stay visible to people.

## Impact

Builds on `add-luau-runtime` and `add-programmable-views` and ships with them; archive it after both. External interfaces: the CLI; control JSON-RPC on the socket and `/api` (`saved.add` and `saved.remove` replace `view.*` and `operation.*`; changed fields in `lua.eval`, `lua.write`, `query`, `write` and `catalog`); MCP tools `memory_saved`, `memory_lua_eval`, `memory_lua_write`, `memory_query`, `memory_write`, `memory_catalog` and `memory_package`; `/ui/api/query` and `/ui/api/catalog`; the `Dockerfile`. No database schema change, no new dependency, no foreign database.
