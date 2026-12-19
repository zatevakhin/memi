# memory-cli Specification

## Purpose
The `memi` CLI sends bounded requests over the server's control socket and handles local paths and
files itself. It provides JSON and NDJSON output, stable exit codes and error recovery data, plus
explicit waits, command batches, configuration and `doctor` diagnostics.

## Requirements

### Requirement: Operational commands are clients of the server

Every command except `serve`, `config`, `completions`, `help` and `version` SHALL work by sending requests to the server. Each invocation SHALL connect, send its request, print the result and exit. The help of every command that needs a running server SHALL say so.

#### Scenario: Write returns before background work
- **WHEN** `memi write "x"` runs with a healthy endpoint and no `--wait`
- **THEN** the command exits as soon as the memory is committed, reporting `embedding.state` `pending`

#### Scenario: Help without a server
- **WHEN** no server runs and `memi recall --help` runs
- **THEN** it prints help that says the command needs a running server, and exits 0

### Requirement: Every request is bounded

Each request SHALL have a deadline. Ordinary requests SHALL use `--deadline` (default 30 seconds). Waits and streams SHALL use their own `--wait` or `--timeout`, whose default is 120 seconds, and `--timeout 0` is the only way to wait without a bound. When a deadline passes, the command SHALL exit 4 with `timeout` and recovery data.

#### Scenario: Hung server
- **WHEN** a process listens on the control socket and never answers, and `memi --deadline 2s stats` runs
- **THEN** memi exits 4 with error code `timeout` within 3 seconds

#### Scenario: Default wait bound
- **WHEN** `memi wait --ids <id>` runs with no `--timeout` while the endpoint is down
- **THEN** memi exits 4 after about 120 seconds

### Requirement: The CLI connects to the control socket

The CLI SHALL connect to the socket given by `--socket`, else by `MEMI_SOCKET`, else to the default control socket.

#### Scenario: Socket path override
- **WHEN** a server runs with `--socket /tmp/m.sock`, and `MEMI_SOCKET=/tmp/m.sock memi stats` runs
- **THEN** memi exits 0 with the statistics

### Requirement: Local paths and files are handled by the CLI

Before sending a request, the CLI SHALL resolve relative directory paths against its own working directory, so that the server receives only absolute paths. The CLI SHALL itself read import files and vocabulary files (`package apply --in`) and write export files, streaming their records through the connection. The CLI SHALL read `MEMI_*` environment variables, such as `MEMI_SCOPE`, from its own environment. Scopes SHALL be sent exactly as given.

#### Scenario: Sync from another directory
- **WHEN** the server was started in `/`, and `memi sources sync ./notes --source notes` runs in `/work/app`
- **THEN** the server reads `/work/app/notes`

#### Scenario: Export file is written by the CLI
- **WHEN** `memi export --scope s --out ./s.jsonl` runs in `/work`
- **THEN** `/work/s.jsonl` is written by the `memi` process, and the server writes no file

#### Scenario: Vocabulary file is read by the CLI
- **WHEN** the server was started in `/`, and `memi package apply --in ./software.json` runs in `/work`
- **THEN** the vocabulary in `/work/software.json` is applied, and memi exits 0

### Requirement: Results are JSON on stdout and diagnostics on stderr

By default, a command SHALL print exactly one JSON object on stdout, with `ok` true or false. It SHALL print logs and diagnostics only on stderr. `--quiet` SHALL silence stderr diagnostics other than fatal errors.

#### Scenario: Machine-readable success
- **WHEN** `memi --quiet stats` runs
- **THEN** stdout parses as one JSON object with `ok` true, and stderr is empty

### Requirement: Streams are NDJSON ending in a done line

`events --follow`, `exec`, and `export` without `--out` SHALL print one JSON object per line. Every stream except `export` SHALL end with a line of `type` `done` that summarizes the outcome. `--pretty` SHALL be refused for streams, with a usage error.

#### Scenario: Pretty output on a stream
- **WHEN** `memi --pretty events --follow --timeout 1` runs
- **THEN** memi exits 1 with error code `invalid_argument`, and prints no event

### Requirement: Human-readable output is available on request

`--pretty` SHALL indent the JSON result. `--text` SHALL print, instead of JSON, the concise rendering that the MCP tools return as text: memory IDs, summaries and key fields, with scope and kind on the rows of `recall`, `list` and `similar`, the `searched:` and `warning:` lines of `recall`, `list` and `context`, and full records for `get`. The exit status SHALL be the same in every output mode.

#### Scenario: Text rendering of a recall
- **WHEN** `memi --text recall "postgres"` runs
- **THEN** stdout lists each result with its ID and summary and is not JSON, and memi exits 0

#### Scenario: Text rendering of a list
- **WHEN** scope `a` holds a `fact` and `memi --text list --scope a` runs
- **THEN** stdout is the line `<id>\ta\tfact\t<summary>` followed by the line `searched: a`, and memi exits 0

#### Scenario: Text rendering of a get
- **WHEN** `memi --text get <id>` runs on a memory with a multi-line text
- **THEN** stdout equals the text block of `memory_get` for that ID, including the full text, and memi exits 0

### Requirement: Exit codes are stable

memi SHALL exit with one of these codes:
- `0`: success;
- `1`: usage, invalid argument, invalid configuration or missing confirmation;
- `2`: unavailable: no reachable server, a protocol mismatch, a lost connection, a store that cannot be opened, or a required embedding endpoint that cannot be reached;
- `3`: the operation failed or was refused;
- `4`: timeout or interruption.

#### Scenario: Not found
- **WHEN** `memi get <unknown-id>` runs
- **THEN** memi exits 3

#### Scenario: Unknown flag
- **WHEN** `memi recall --bogus "x"` runs
- **THEN** memi exits 1, and opens no connection to the server

### Requirement: Errors carry stable codes and recovery data

A failure SHALL print `{"ok":false,"error":{"code","message","retryable"}}`, with `details` when available. When a mutation's outcome is unknown or only partly done, the error SHALL carry `recovery`, with every ID known to be committed. Examples are a lost connection, a timed-out wait and an interruption. When the connection was lost before an answer, `recovery.outcome` SHALL be `unknown`.

#### Scenario: Wait times out after a committed write
- **WHEN** `memi write --wait 2s "x"` runs while the endpoint is down
- **THEN** memi exits 4 with error code `timeout`, and `recovery` holds the new memory's ID, which `memi get` returns

#### Scenario: Connection lost after sending
- **WHEN** the server dies after receiving `memi write --key k1 "x"` and before answering, and the same command runs again after a restart
- **THEN** the first run exits 2 with error code `connection_lost` and `recovery.outcome` `unknown`, and the store holds exactly one memory with key `k1`

#### Scenario: External lock on the store
- **WHEN** another program holds an exclusive lock on the database for longer than the busy timeout
- **THEN** `memi write "x"` exits 2 with error code `store_busy` and `retryable` true

### Requirement: Bulk operations commit in batches

Import, source sync and purge SHALL run within the request and return their result. Import SHALL send records in batches of at most 1,000, each committed on its own. An import that stops partway SHALL report the number of records committed.

#### Scenario: Sync result inline
- **WHEN** `memi sources sync ./notes --source notes` runs on a directory of 3 files
- **THEN** it prints the sync result with `created` 3, and exits 0

#### Scenario: Interrupted import keeps committed batches
- **WHEN** `memi import --in big.jsonl` with 5,000 records receives SIGINT after its third batch is committed
- **THEN** memi exits 4 with error code `interrupted` and `recovery.committed` 3000, and rerunning the import skips those records

### Requirement: Writes can wait for their embeddings

`--wait` on remember, update, supersede, consolidate and import SHALL return only when one of these happens:
- every memory written is `embedded`, `failed` or `disabled`;
- the timeout expires.

The server SHALL do the waiting. A memory that ends `failed` SHALL make the command exit 3 with `embedding_failed`, with the committed memory in `recovery`.

#### Scenario: Wait succeeds
- **WHEN** `memi write --wait 30s "x"` runs with a healthy endpoint
- **THEN** memi exits 0, and the returned memory has `embedding.state` `embedded`

### Requirement: The wait command observes background embedding

`wait` SHALL wait, within its timeout, until one of these is done:
- the given memories are `embedded`, `failed` or `disabled` (`--ids`);
- the selected scopes have no pending embeddings left (`--pending`).

It SHALL report the final states it observed. Waiting SHALL never change state.

#### Scenario: Wait with embeddings disabled
- **WHEN** no embedding endpoint is configured and `memi write --wait 5s "x"` and then `memi wait --ids <id> --timeout 5s` run
- **THEN** both exit 0 immediately and report the memory's embedding state as `disabled`

#### Scenario: Wait for all pending embeddings
- **WHEN** 20 memories are pending and `memi wait --pending --timeout 60s` runs while the server embeds them
- **THEN** memi exits 0 after the last one is embedded, reporting 20 embedded and 0 failed

### Requirement: Long text can come from standard input

Every argument that takes memory text or an insight SHALL accept `-`, meaning that the value is read from standard input. At most one argument of an invocation SHALL be `-`.

#### Scenario: Two stdin arguments
- **WHEN** `memi maintenance consolidate --source <a> --summary - --insight -` runs
- **THEN** memi exits 1 with error code `invalid_argument`

### Requirement: Batches run commands over one connection

`exec` SHALL read commands from a file or standard input, one per line, with shell-like quoting and no expansion; it SHALL skip blank lines and `#` comments. It SHALL send the commands in order over one connection, print one NDJSON result per command, then a `done` line. Before running anything, it SHALL reject:
- `-` arguments;
- the commands `exec`, `serve`, `server` and `mcp`;
- `--follow`.

#### Scenario: Batch of reads and writes
- **WHEN** `memi exec` receives `remember "a"`, `recall "a"` and `stats` on standard input
- **THEN** it prints three result lines in order and a `done` line with `succeeded` 3, and memi exits 0

#### Scenario: Forbidden line is rejected up front
- **WHEN** the batch contains `remember -`
- **THEN** memi exits 1 and runs no command of the batch

#### Scenario: Failure inside a batch
- **WHEN** the second of three commands fails with `not_found` and `--stop-on-error` is not set
- **THEN** all three results are printed, the `done` line has `failed` 1, and memi exits 3

### Requirement: Configuration has a fixed precedence and can be inspected

Each setting SHALL come from, in order of precedence: command-line flags, `MEMI_*` environment variables, the configuration file, then built-in defaults. The server SHALL resolve its settings this way when it starts, and the CLI its own on each run. `config show` SHALL print the CLI's effective settings, and the server's when one is reachable. Each setting SHALL show its source, with secrets redacted.

#### Scenario: Flag beats environment
- **WHEN** the configuration file sets `default_scope = "a"`, `MEMI_SCOPE=b` is set, and `memi config show --scope c` runs
- **THEN** `default_scope` is `c`, with source `flag`

#### Scenario: Server settings are shown
- **WHEN** the server was started with `--mcp=false` and `memi config show` runs
- **THEN** the server section shows `mcp` false, with source `flag`

### Requirement: config init writes a starter configuration

`config init` SHALL write a commented configuration file. It SHALL fill in the given preset and endpoint URL. It SHALL not overwrite an existing file without `--force`.

#### Scenario: Init with the EmbeddingGemma 2 preset
- **WHEN** `memi config init --preset embeddinggemma-2 --url http://127.0.0.1:8091/v1` runs where no configuration file exists
- **THEN** a configuration file is written with that preset and URL, and `memi config show` reports them

### Requirement: Files live in platform directories or under MEMI_HOME

When `MEMI_HOME` is set, the store, configuration, state, logs and sockets SHALL live under it. Otherwise they SHALL follow the platform's data, configuration, state and runtime directories: the XDG directories on Linux, and `~/Library/Application Support/memi` on macOS. For `memi serve`, `--db` or `MEMI_DB` SHALL override the store path. For every command, `--config` or `MEMI_CONFIG` SHALL override the configuration path.

#### Scenario: MEMI_HOME isolates everything
- **WHEN** `MEMI_HOME=/tmp/m` is set, `memi serve` starts, and `memi write "x"` runs
- **THEN** the store is `/tmp/m/memi.db`, the socket is `/tmp/m/run/memi.sock`, and nothing is written outside `/tmp/m`

### Requirement: Interruption stops waiting and keeps the work

On SIGINT or SIGTERM, a waiting command SHALL stop waiting and exit 4 with error code `interrupted`, with recovery data. The server SHALL keep every change it has committed.

#### Scenario: Interrupted wait for an embedding
- **WHEN** `memi write --wait 60s "x"` receives SIGINT while waiting for its embedding
- **THEN** memi exits 4 with error code `interrupted`, and the memory exists

### Requirement: Doctor reports health

`doctor` SHALL report each check as `ok`, `warn` or `fail`, with details, and SHALL exit 0 without failures and 3 with any. It SHALL always check the configuration, and the server's reachability and protocol. When the server is reachable, `doctor` SHALL also check through it the store and extensions, the embedding endpoint within 5 seconds, the embedding dimension and the embedding queue.

#### Scenario: Healthy store
- **WHEN** the endpoint is up, returns the configured dimension, and no embedding failed
- **THEN** `memi doctor` reports the checks `config`, `server`, `store`, `sqlite`, `fts5`, `sqlite_vec`, `endpoint`, `dimension` and `embeddings`, each `ok`, and exits 0

#### Scenario: Unreachable endpoint
- **WHEN** the endpoint refuses connections
- **THEN** `memi doctor` reports the endpoint check as `fail` within 6 seconds, and exits 3

#### Scenario: No server
- **WHEN** no server runs and `memi doctor` runs
- **THEN** the `server` check fails with `daemon_unavailable`, the configuration check still runs, and memi exits 3

#### Scenario: No configuration file
- **WHEN** no configuration file exists and `memi doctor` runs
- **THEN** the `config` check is `ok` and its details include `exists: false` and the path it checked

### Requirement: Version and help work without a server

`--version`, `-V`, `--help`, `-h` and `help` SHALL not contact a server, open a store or read the configuration file. Version output SHALL be `memi <version> (<short git sha>)`.

#### Scenario: Version in an empty home
- **WHEN** `MEMI_HOME=/tmp/empty memi --version` runs
- **THEN** it prints `memi <version> (<sha>)`, and `/tmp/empty` stays empty

### Requirement: Configuration inspection shows the HTTP settings

When a server is reachable, the server section of `memi config show` SHALL include `http`, `http_host`, `http_port`, `mcp`, `api` and `ui`, each with its source, and the presence (not the value) of `mcp_token` and `api_token`. `http_port` SHALL be the requested port; the bound address is reported by `memi server status`.

#### Scenario: Server UI settings are shown
- **WHEN** a server is started with `memi server start --ui --http-port 0` and `memi config show` runs
- **THEN** the server section shows `ui` true and `http_port` 0, each with source `flag`, and `http_host` `127.0.0.1` with source `default`

### Requirement: One public operation map replaces the old commands

`memi --help` SHALL group `context`, `recall`, `get`, `write`, `query`, `catalog` and `history` as primary. `write` replaces remember, update and supersede; `query` replaces list; `catalog` replaces scopes and vocabulary discovery. `package` replaces vocabulary administration and `view` manages local views. `used`, `consolidate`, `invalidate`, `restore`, `forget`, `purge` and `describe-scope` SHALL move under `memi maintenance` with the same protections. No retired aliases SHALL run.

#### Scenario: Upgrade is explicit across interfaces
- **WHEN** a user upgrades, reads help and completions, invokes `memi remember` or `memi list`, or sends a retired RPC method after a successful protocol 2 hello
- **THEN** current guidance uses the replacements, old CLI names fail before writes with exit 1, removed methods are unknown, and a protocol 1 peer is refused at hello with `protocol_mismatch`

#### Scenario: Retention is still deliberate
- **WHEN** `memi maintenance purge` is attempted without the existing confirmation
- **THEN** no records are removed and the command explains the required confirmation

### Requirement: A write distinguishes intent by its target

`memi write [TEXT]` creates, `memi write --id ID` patches and `memi write --supersede ID` replaces. The JSON equivalents are no target, `id` or `supersede`. `--type`, `--kind`, `--fields` JSON and `--expected-version` SHALL map to request properties. `--in FILE` or `--in -` supplies the whole request, including `writes` for an atomic batch. Ambiguous forms SHALL fail before committing. `memi write -` SHALL preserve plain-text stdin support.

#### Scenario: Flags and JSON agree
- **WHEN** `memi write --id <id> --expected-version 2 --fields '{"status":"done"}'` and its JSON equivalent run against identical initial states
- **THEN** both change just status, return the same ID and version 3 and preserve unrelated fields and attribution

#### Scenario: Never guess intent
- **WHEN** `id` and `supersede` appear together, a batch includes another batch, or input file mode is mixed with inline mutation options
- **THEN** the request fails with `invalid_argument` before any mutation

### Requirement: Shared write outcomes support recovery

A single result SHALL include `result`, `created`, `memory` with public ID and version, and validation; `result` distinguishes created, updated, formalized, superseded, reused and unchanged. Batch `items` SHALL use that shape in request order. Existing retry, error, wait and committed-ID reporting SHALL apply to write. An incomplete commit SHALL succeed with issues visible in JSON and text. A rejected request SHALL NOT be described as committed.

#### Scenario: Lost reply and a harmless replay
- **WHEN** a keyed create loses its reply after commit and the caller retries with the same scope and key
- **THEN** the retry reports the original ID, `result:reused` and whether content matched, not a second capture

#### Scenario: Waiting did not undo an atomic capture
- **WHEN** a write with two items commits and an explicit embedding wait subsequently times out
- **THEN** the CLI exits 4 with both committed IDs in recovery and both are readable

### Requirement: The breaking release teaches the new surface

The release SHALL update README, command examples, help, completions, HTTP consumers, MCP prompts and skill, control protocol, configuration samples, test fixtures and current spec examples. A migration table SHALL name retired commands, JSON selectors, RPC methods, profile entries, new counterparts and intentional removals. Historical material SHALL NOT be rewritten. An obsolete configured tool name SHALL fail configuration with an actionable hint, never widen a profile.

#### Scenario: A client author can switch without guesswork
- **WHEN** an agent follows the published map for a prior list, remember, supersede, scopes and vocabulary workflow
- **THEN** it can run the equivalent query, write, catalog and package workflow without old tools, including reading `.items[].id`, `.items[].version` and `.memory.id`
