# memory-server Specification

## Purpose
One long-running memi server owns each store and resumes pending embeddings after a restart.
Its private Unix control socket serves concurrent JSON-RPC requests and streams with bounds,
deadlines and cancellation. One HTTP listener (127.0.0.1:3040 by default) serves MCP at `/mcp`, the
CLI API at `/api` and, when enabled, the embedded read-only web UI. This capability also covers
startup, status, logging, graceful shutdown,
store migrations, and builds with or without the UI.

## Requirements

### Requirement: memi serve runs the server in the foreground

`memi serve` SHALL run the server in the foreground until it receives SIGINT or SIGTERM, or a client asks it to stop. The server SHALL own the store, embedding and the change feed. It SHALL write logs only to stderr, and SHALL exit 0 after a graceful shutdown.

#### Scenario: Runs until stopped
- **WHEN** `memi serve` is running and another shell runs `memi server stop`
- **THEN** `memi serve` exits 0, and its socket file no longer exists

#### Scenario: Logs stay off stdout
- **WHEN** `memi serve` answers 10 requests
- **THEN** nothing is written to its stdout

### Requirement: Log level and format are configurable

Log filtering SHALL come from `MEMI_LOG`, else `RUST_LOG`, using `tracing-subscriber` env-filter syntax. The default SHALL be `info` for `memi serve` and `warn` for other commands. `-v` and `-vv` SHALL raise a command's level to `info` and `debug`. `--log-format json` SHALL write one JSON object per line instead of text. Per-request lines SHALL be at `debug`, with the method, duration and error code. Logs SHALL never contain memory text, summaries, tokens or API keys.

#### Scenario: Debug request lines
- **WHEN** `MEMI_LOG=debug memi serve` runs and a client remembers the text "zebra-canary-42"
- **THEN** stderr has a `debug` line naming method `remember` and its duration, and no line contains "zebra-canary-42"

#### Scenario: JSON logs
- **WHEN** `memi serve --log-format json` starts and answers a request
- **THEN** every stderr line parses as a JSON object with `timestamp`, `level`, `target` and `fields`

#### Scenario: Quiet by default for commands
- **WHEN** `memi stats` runs with no `MEMI_LOG`, `RUST_LOG` or `-v`
- **THEN** its stderr is empty

### Requirement: server start keeps the previous log

Before it launches the server, `memi server start` SHALL rename an existing `server.log` to `server.log.1`, replacing any older `server.log.1`. `server.log` SHALL thus hold only the current run, and `server.log.1` the run before. memi SHALL not rotate logs while a server runs; under systemd, logs go to the journal.

#### Scenario: One previous run is kept
- **WHEN** `memi server start` runs, then `memi server stop`, then `memi server start` again
- **THEN** `server.log` contains only the second run's start-up lines, and `server.log.1` the first run's

### Requirement: One server owns each store

A server SHALL hold an exclusive lock on its store and on its control socket path for its whole life. A second `memi serve` for the same store or the same socket SHALL exit 2 with `daemon_running`, naming the lock. It SHALL do so before opening the store or touching the live socket.

#### Scenario: Second server refused
- **WHEN** a server is running and `memi serve` starts again with the same `MEMI_HOME`
- **THEN** the second process exits 2 with error code `daemon_running`, and the first server keeps answering requests

#### Scenario: Stale socket after a crash
- **WHEN** a server was killed with SIGKILL, leaving its socket file behind, and `memi serve` starts again
- **THEN** the new server takes the lock, replaces the stale socket and answers requests

### Requirement: Only the server opens the store

No `memi` command other than `memi serve` SHALL open the store. Every other command that reads or changes memories SHALL send a request to the server. When no server is reachable, the command SHALL exit 2 with `daemon_unavailable` and a hint naming `memi serve` and `memi server start`, and SHALL create no store and start no server.

#### Scenario: No server running
- **WHEN** no server runs and `memi write "x"` runs in an empty `MEMI_HOME`
- **THEN** memi exits 2 with error code `daemon_unavailable`, and no database file exists afterwards

### Requirement: Clients start a server only when asked

A client SHALL start a server only when given `--start-server`, or when `MEMI_START_SERVER` is `1`. It SHALL then do what `memi server start` does, and send its request once the server is ready. Without that option, no command SHALL start a server, and `memi server status` SHALL never start one.

#### Scenario: Opt-in start
- **WHEN** no server runs and `memi --start-server remember "x"` runs
- **THEN** memi exits 0 with the new memory, and `memi server status` then reports `running`

#### Scenario: Status never starts a server
- **WHEN** no server runs and `memi server status` runs
- **THEN** it exits 0 with `state` `stopped`, and no server process or store is created

### Requirement: The control socket is private

By default, the server SHALL listen for control requests only on a Unix socket:
- `$MEMI_HOME/run/memi.sock` when `MEMI_HOME` is set;
- else `$XDG_RUNTIME_DIR/memi/memi.sock`;
- else `run/memi.sock` under memi's state directory.

`--socket` or `MEMI_SOCKET` SHALL override the path. The server SHALL create the socket's directory with mode 0700 and set the socket to mode 0600.

#### Scenario: Default path and modes
- **WHEN** `XDG_RUNTIME_DIR` is `/run/user/1000`, `MEMI_HOME` is unset, and `memi serve` starts
- **THEN** the socket is `/run/user/1000/memi/memi.sock` with mode 0600, in a directory with mode 0700

#### Scenario: Path too long
- **WHEN** the socket path is longer than the platform's limit for Unix socket paths
- **THEN** `memi serve` exits 1 with error code `invalid_config` naming the path and the limit

### Requirement: One HTTP listener serves MCP, the CLI API and the UI

The server SHALL listen on one HTTP port, on `http_host` (default `127.0.0.1`) and `http_port` (default `3040`), each from a flag, then `MEMI_HTTP_HOST`/`MEMI_HTTP_PORT`, then `[server]`. It SHALL serve MCP at `/mcp` and `/mcp/<profile>`, the CLI control API at `/api`, and the web UI at `/` with its reads under `/ui/api/`. A bind failure SHALL fail startup with `invalid_config` naming the address and the settings.

#### Scenario: One port, three paths
- **WHEN** `memi serve --ui` runs
- **THEN** one port serves the UI at `/`, MCP at `/mcp` and the CLI API at `/api`

### Requirement: Each service on the HTTP listener has a switch

`mcp` and `api` SHALL default on and `ui` off; a path whose service is off SHALL answer 404. `http = false` SHALL turn the listener off, leaving the Unix sockets, and the UI SHALL then be a configuration error. Switches SHALL come from `--http`, `--mcp`, `--api`, `--ui` (each `[=BOOL]`), then `MEMI_HTTP`, `MEMI_MCP`, `MEMI_API`, `MEMI_UI` (`true`, `false`, `1` or `0`), then `[server]`.

#### Scenario: A switch turns its path off
- **WHEN** `memi serve --mcp=false` runs, or `MEMI_API=false memi serve`
- **THEN** `/mcp`, respectively `/api`, answers 404 and the other paths are served

### Requirement: Each HTTP path has its own token

`mcp_token` SHALL be required as a bearer token on `/mcp` only, and `api_token` on `/api` only; a path without a token is open, and the UI has no login. `/mcp` and `/api` SHALL refuse non-loopback browser origins. The server SHALL warn once at start when the UI, or `/api` without a token, is reachable beyond loopback.

#### Scenario: Each token guards its own path
- **WHEN** the server runs with `MEMI_MCP_TOKEN=a` and `MEMI_API_TOKEN=b`
- **THEN** `/mcp` refuses requests without `Bearer a`, `/api` refuses requests without `Bearer b`, and neither accepts the other's token

### Requirement: Remote CLI access uses /api

`/api` SHALL accept an HTTP/1.1 `GET` with `Connection: Upgrade` and `Upgrade: memi-control`, answer `101`, and then run the control protocol on the upgraded connection exactly as on the Unix socket. A request without that upgrade SHALL get 426.

#### Scenario: Remote round trip
- **WHEN** a client with `--url http://host:port` and the server's API token writes, recalls and exports
- **THEN** each command succeeds over the upgraded connection, the export streaming its records

#### Scenario: Wrong token
- **WHEN** the server has an API token and a client sends no token or a wrong one
- **THEN** the CLI exits 3 with error code `unauthorized`

### Requirement: A client URL replaces the socket

When a client URL `http://host:port` is configured (`--url`, `MEMI_URL` or `[client] url`), the CLI SHALL connect to `<url>/api` with the client token (`--token`, `MEMI_TOKEN` or `[client] token`) as a bearer token, instead of the socket, and SHALL NOT start a local server automatically. `server start`, `stop` and `restart` SHALL refuse a remote URL.

#### Scenario: No automatic start
- **WHEN** `memi --start-server --url http://host:port write …` runs and nothing listens there
- **THEN** it exits 2 with `daemon_unavailable` and no local server starts

### Requirement: The control protocol is JSON-RPC over newline-delimited JSON

On either control transport, clients and the server SHALL exchange JSON-RPC 2.0 messages, one JSON object per line. Each method SHALL be a memi operation name. A result SHALL be the object the CLI prints, without `ok`. `docs/protocol.md` SHALL document the protocol, with examples for a client using a raw socket.

#### Scenario: Third-party client
- **WHEN** a script connects to the control socket, sends `hello`, then `{"jsonrpc":"2.0","id":2,"method":"stats","params":{}}`
- **THEN** it receives one line with `id` 2 whose `result` equals the output of `memi --quiet stats` without its `ok` field

#### Scenario: Errors use JSON-RPC error objects
- **WHEN** a client calls `get` with an unknown ID
- **THEN** the response has an `error` whose `data.code` is `not_found`, with the message the CLI prints for the same failure

### Requirement: Every connection starts with hello

The first request on a connection SHALL be `hello`, carrying the client's protocol number. The server SHALL answer with its version, protocol number and enabled features. In both of these cases the server SHALL answer with an error and close the connection:
- a different protocol number: `protocol_mismatch`, naming both versions;
- any other first request: `hello_required`.

#### Scenario: Old server after an upgrade
- **WHEN** the running server speaks protocol 1 and a client speaking protocol 2 runs `memi stats`
- **THEN** memi exits 2 with error code `protocol_mismatch`, naming both versions and suggesting `memi server restart`

#### Scenario: Request before hello
- **WHEN** a client sends `stats` as its first request
- **THEN** it receives error code `hello_required`, and the connection is closed

### Requirement: Frames and connections are bounded

A line longer than 8 MiB SHALL get `frame_too_large`, and its connection SHALL then be closed. The server SHALL accept at most 256 control connections and SHALL refuse more with `busy`. A client that stops reading SHALL be disconnected after 30 seconds, without delaying other clients.

#### Scenario: Oversized line
- **WHEN** a client sends a 9 MiB line
- **THEN** it receives error code `frame_too_large`, its connection is closed, and other connections keep working

### Requirement: Streams send items before one final response

Streaming methods (`events.follow` and `export`) SHALL send their items, in order, as `stream` notifications carrying the request's ID. Each SHALL end with exactly one response to that ID. A client SHALL be able to have several requests in flight on one connection, and each SHALL get exactly one response with its ID.

#### Scenario: Export stream
- **WHEN** a client calls `export` for a scope with 3 memories
- **THEN** it receives the header and the scope, memory and link records as `stream` notifications, then one response with the record counts

### Requirement: Requests have deadlines and can be cancelled

When a request carries `_meta.timeout_ms`, the server SHALL stop working on it that many milliseconds after receiving it, and answer `timeout`. A `cancel` notification naming a request's ID, or the connection closing, SHALL stop that request's waiting or streaming. Cancelling SHALL never undo committed changes.

#### Scenario: Client leaves during a wait
- **WHEN** `memi write --wait 60s "x"` is killed while waiting for the embedding
- **THEN** the memory stays stored, and the server embeds it afterwards

### Requirement: Many clients are served concurrently

The server SHALL serve requests from different connections concurrently. It SHALL apply writes one at a time, and reads SHALL not wait for writes. Background embedding SHALL commit in small batches, so that no request waits for it.

#### Scenario: Parallel writers
- **WHEN** 8 processes each run 50 `memi write` commands with distinct texts at the same time
- **THEN** all 400 commands exit 0, and the store holds exactly 400 new memories

#### Scenario: Embedding does not block requests
- **WHEN** 10,000 memories are pending against a slow embedding endpoint, and `memi write "x"` and `memi recall --mode keyword "x"` run
- **THEN** each of the two commands returns within 1 second

### Requirement: Pending embeddings resume after a restart

When it starts, the server SHALL resume embedding every pending memory. A batch interrupted by a stop or crash SHALL never give a memory duplicate vectors.

#### Scenario: Crash during embedding
- **WHEN** the server is killed with SIGKILL while embedding 50 pending memories, and is started again
- **THEN** all 50 memories become `embedded`, each with exactly one set of vectors

### Requirement: Server status is observable without starting a server

Without a reachable server, `memi server status` SHALL report `stopped`. Otherwise it SHALL report `running` or `degraded`, with:
- the process ID, version, protocol number and start time;
- the store path and schema version;
- the control socket and the MCP endpoints;
- `ui.enabled` and `ui.url` (the bound URL, or null);
- the embedding worker state, and the pending and failed counts;
- each subsystem's health: `store`, `embedding` and `mcp`.

It SHALL exit 0 in each case.

#### Scenario: Healthy server
- **WHEN** a server with a reachable embedding endpoint is running
- **THEN** `memi server status` reports `state` `running`, the server's process ID and socket path, and every subsystem `ok`

#### Scenario: Endpoint down
- **WHEN** the embedding endpoint is unreachable
- **THEN** status reports `state` `degraded` with the `embedding` subsystem's error, and `memi write` and keyword recall still succeed

#### Scenario: Status reports the live UI URL
- **WHEN** `memi server status` runs for a server started with `--ui --ui-port 0` and for one started without `--ui`
- **THEN** the first reports `ui.enabled` true and a `ui.url` with the allocated port, and the second `ui.enabled` false and a null `ui.url`

### Requirement: server start launches a detached server and waits for readiness

`memi server start` SHALL accept every `memi serve` option, and run `memi serve` with those options in a new session. The new process's standard input SHALL be `/dev/null`, and its output SHALL go to `server.log` in the state directory. The command SHALL return only after the new server answers a status request through the socket, within `--timeout` (default 10 seconds).

#### Scenario: Start and return
- **WHEN** no server runs and `memi server start` runs
- **THEN** it exits 0 with `outcome` `started` and a status showing MCP enabled, and the server keeps running after the command exits

#### Scenario: Already running
- **WHEN** a server is running and `memi server start` runs
- **THEN** it exits 0 with `outcome` `already_running`, and starts no process

#### Scenario: Server fails before readiness
- **WHEN** the configuration file is invalid and `memi server start` runs
- **THEN** it exits 1 with error code `invalid_config`, giving the child's exit status and the path of `server.log`

#### Scenario: Does not hold the terminal
- **WHEN** `memi server start | cat` runs
- **THEN** `cat` sees end of file as soon as `memi server start` exits, while the server keeps running

### Requirement: A detached server gets a flag token through its environment

When `memi server start` or `memi server restart` is given `--mcp-token` or `--api-token`, the token SHALL reach the detached server through `MEMI_MCP_TOKEN` or `MEMI_API_TOKEN` in its environment, never on its command line. The server SHALL still report that token's source as `flag`. A foreground `memi serve --mcp-token` is unaffected.

#### Scenario: Detached server token stays off the command line
- **WHEN** `memi server start --mcp-token s3cret` runs, or `memi server restart --mcp-token s3cret`
- **THEN** the new server's command line does not contain `s3cret`, and `/mcp` requires `s3cret` as the bearer token

### Requirement: Stop and restart are graceful and verified

`memi server stop` SHALL ask the server to stop through the control protocol, then wait until the store lock is released, within `--timeout` (default 30 seconds). With no server running, it SHALL report `already_stopped`. memi SHALL never signal a process because of a PID file. `memi server restart` SHALL stop and start the server, with the options given to `restart` or else the old server's, except a flag-only bearer token, which must be supplied again.

#### Scenario: Stale PID file
- **WHEN** no server runs and the PID file names an unrelated live process
- **THEN** `memi server stop` exits 0 with `outcome` `already_stopped`, and that process is not signalled

#### Scenario: Restart turns MCP off
- **WHEN** a server runs with MCP and `memi server restart --mcp=false` runs
- **THEN** the new server has a new process ID, MCP disabled, and every memory the old server held

#### Scenario: Restart keeps options
- **WHEN** a server started with `--http-port 3040` is restarted without options
- **THEN** the new server serves MCP over HTTP on port 3040 again

### Requirement: Restart needs a flag-only token again

The running server never reveals its bearer tokens. When a token came only from a flag, `memi server restart` SHALL be given it again with `--mcp-token` or `--api-token`. Otherwise `restart` SHALL refuse with exit 1 and error code `invalid_argument`, before stopping anything, and leave the running server untouched. A token from the environment or the file SHALL be read again from that source.

#### Scenario: Restart refuses to drop flag token
- **WHEN** a server started with `--mcp-token s3cret` is restarted without `--mcp-token`
- **THEN** `memi server restart` exits 1 with error code `invalid_argument` and the same server keeps running; with `--mcp-token s3cret` the restart succeeds and the new server requires that token

### Requirement: Shutdown is graceful

On SIGINT or SIGTERM, or when asked to stop, the server SHALL stop accepting connections and finish the requests in progress, within 10 seconds. It SHALL end open waits and streams with reason `server_stopping`, and leave unfinished embeddings pending. It SHALL then close the store cleanly and remove its sockets.

#### Scenario: Follower is told
- **WHEN** `memi events --follow --timeout 0` is running and the server is stopped
- **THEN** the follower prints a `done` line with reason `server_stopping`, and exits 2

### Requirement: Configuration is read at start

The server SHALL read its configuration and environment when it starts; later changes SHALL take effect only after a restart. An invalid configuration SHALL make `memi serve` exit 1 with `invalid_config` naming the problem, before listening. The file SHALL stay unchanged.

#### Scenario: Invalid configuration
- **WHEN** the configuration file is not valid TOML and `memi serve` starts
- **THEN** it exits 1 with error code `invalid_config` naming the file and line, and the file is unchanged

### Requirement: The store is migrated when the server starts

Before listening, the server SHALL migrate a store created by an older memi to the current schema, in one transaction, after writing a consistent copy of the store beside it as `<store>.schema<old>-<UTC time>.bak`. If the copy or the migration fails, the server SHALL exit and the store file SHALL stay unchanged. A store whose schema is newer than this memi knows SHALL make `memi serve` exit 2 with `schema_too_new`, and the file SHALL stay unchanged.

#### Scenario: Newer store is refused
- **WHEN** a store's schema version is greater than the binary's and `memi serve` starts
- **THEN** it exits 2 with error code `schema_too_new`, and the file is unchanged

#### Scenario: Schema 1 store is migrated with a backup
- **WHEN** `memi serve` starts on a schema 1 store holding memories with entities `person:Alex` and `Node1` and a `related` link
- **THEN** a `memi.db.schema1-<time>.bak` file opens as the unchanged schema 1 store, the server answers `memi get` with both memories unchanged and the link, and `memi entity show person:alex` returns the entity

#### Scenario: Failed migration leaves the store unchanged
- **WHEN** the migration of a schema 1 store fails part-way through
- **THEN** `memi serve` exits with an error, and the store file still has schema 1 and the same bytes as before the start

### Requirement: The web UI is opt-in on the HTTP listener

`memi serve --ui`, `MEMI_UI=true` or `[server] ui = true` SHALL serve the UI on the server's HTTP listener, at `/`. Port 0 SHALL select an ephemeral port. Without UI enablement `/` and `/ui/api/` SHALL answer 404.

#### Scenario: UI is off by default
- **WHEN** `memi serve` starts without enabling the UI
- **THEN** `ui.enabled` is false and `/` answers 404

#### Scenario: UI binds to loopback by default
- **WHEN** `memi serve --ui` starts with no HTTP host or port override
- **THEN** the UI is served at `http://127.0.0.1:3040/`, not on other interfaces

### Requirement: Detached lifecycle includes the UI listener

`memi server start` and `memi server restart` SHALL accept `--ui`, `--http-host` and `--http-port`, and SHALL report readiness only after the HTTP listener accepts connections. `memi server restart` without options SHALL keep the old server's options and the HTTP settings it had from its environment. A bind failure SHALL fail startup with `invalid_config` naming the address. Shutdown SHALL close the HTTP listener and end the UI's event streams with `server_stopping`.

#### Scenario: Start and restart keep the web UI available
- **WHEN** `memi server start --ui --http-host 127.0.0.1 --http-port <port>` succeeds and `memi server restart` runs without options
- **THEN** both commands return with a reachable UI at that address, and restart serves it from a new server PID

#### Scenario: Restart can enable the UI
- **WHEN** a server without the UI is restarted with `memi server restart --ui`
- **THEN** the new server serves the UI on the HTTP port it reports

#### Scenario: Bind failure prevents readiness
- **WHEN** another listener owns the address requested by `memi server start --ui --http-port <port>`
- **THEN** start exits 1 with error code `invalid_config` instead of reporting readiness, and `server.log` names the address and the settings

#### Scenario: Stopping the server closes the UI
- **WHEN** a UI event stream is open and `memi server stop` succeeds
- **THEN** the stream ends with `server_stopping`, and the HTTP listener no longer accepts requests

### Requirement: Builds can omit the UI and Node

The default binary SHALL contain UI assets and SHALL NOT need Node at runtime. Building without the `ui` Cargo feature SHALL need neither Node nor UI assets. In that build, an attempt to enable the UI by flag or config SHALL fail before readiness with exit 1 and `invalid_config`, naming the missing `ui` feature.

#### Scenario: Embedded assets need no runtime frontend
- **WHEN** the default binary is run from a directory without UI assets or Node on its runtime path
- **THEN** `memi serve --ui` serves its page and bundled assets

#### Scenario: Featureless build rejects UI enablement
- **WHEN** memi is built with `--no-default-features` without Node or `dist/`
- **THEN** it serves the existing non-UI interfaces normally, but rejects UI enablement by flag or configuration with exit 1 and a missing-feature diagnostic

### Requirement: Builds embed the current UI

The default build SHALL build the UI from `web/ui` and embed it, rebuilding when UI sources change. `MEMI_UI_DIST` SHALL name a prebuilt UI directory to embed instead. Compressible assets SHALL be embedded gzip-compressed and served with `Content-Encoding: gzip` to clients that accept gzip and uncompressed otherwise, with ETag revalidation.

#### Scenario: Changed UI sources are rebuilt
- **WHEN** a file under `web/ui/src` changes and the default build runs again
- **THEN** the new binary serves the changed UI

#### Scenario: Prebuilt UI directory is embedded
- **WHEN** `MEMI_UI_DIST` names a directory with `index.html`
- **THEN** that directory is embedded without running npm, and a directory without `index.html` fails the build with a clear message

#### Scenario: Assets are served compressed
- **WHEN** a client requests a compressible asset with and without `Accept-Encoding: gzip`
- **THEN** it receives gzip with `Content-Encoding: gzip`, or the identical uncompressed bytes, and a matching `If-None-Match` gets 304

### Requirement: Schema 4 upgrades structure without interpreting content

Fresh and upgraded stores SHALL report schema 4. Every schema 3 memory and historical version SHALL remain untyped with empty fields. Preserve IDs, scopes, states, timestamps, text, summary, metadata, history, usage, keys, sources, provenance, references, evidence, entities, aliases, links, event sequence and reusable vectors. Convert vocabularies with their names, definitions, versions, history and bindings into packages. No agent or model SHALL be needed.

#### Scenario: An existing domain survives startup
- **WHEN** a schema 3 store contains a customized software vocabulary, overlapping bindings, a forgotten record, an insight, a note with metadata matching a new type and embedded records
- **THEN** the server exposes the original knowledge, custom rules and support, the note is still untyped, duplicate keys still resolve, and no existing vector rebuild is requested solely because of migration

#### Scenario: One backup for the full chain
- **WHEN** a schema 1, 2 or 3 store is upgraded and then restarted
- **THEN** one consistent pre-upgrade backup opens with its original server, all intermediate conversion guarantees hold, only schema 4 is served and the restart creates no further backup

#### Scenario: Upgrade failure is recoverable
- **WHEN** the backup fails, conversion cannot preserve a custom definition or a failure is injected in the last migration step
- **THEN** startup fails before serving, identifies the failure, leaves the original store unchanged and preserves any completed backup

#### Scenario: Fresh and migrated behavior agree
- **WHEN** the same package, typed writes, corrections and evidence links are applied to a fresh and a migrated store with equivalent inputs
- **THEN** both support the same validation, identity conflicts, history, searches and graph reads
