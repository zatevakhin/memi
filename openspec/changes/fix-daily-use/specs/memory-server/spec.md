## MODIFIED Requirements

### Requirement: Stop and restart are graceful and verified

`memi server stop` SHALL ask the server to stop through the control protocol, then wait until the store lock is released, within `--timeout` (default 30 seconds). With no server running, it SHALL report `already_stopped`. memi SHALL never signal a process because of a PID file. `memi server restart` SHALL stop and start the server using the current settings file and the restart invocation's environment. It SHALL retain only previously explicit server flags, overriding each with its new value if supplied on restart. Lifecycle options such as `--timeout` SHALL NOT be retained as server flags. Existing bearer-token rules SHALL remain in effect.

#### Scenario: Stale PID file
- **WHEN** no server runs and the PID file names an unrelated live process
- **THEN** `memi server stop` exits 0 with `outcome` `already_stopped`, and that process is not signalled

#### Scenario: Restart turns MCP off
- **WHEN** a server runs with explicit HTTP host and port flags and `memi server restart --mcp=false` runs
- **THEN** the new server has a new process ID, MCP disabled, the same host and port flags, and every memory the old server held

#### Scenario: Restart keeps options
- **WHEN** a server started with an explicit `--http-port` is restarted without options
- **THEN** the new server uses that port again

#### Scenario: Restart reloads unflagged settings
- **WHEN** a server is started with a UI setting from the file and an HTTP port from the environment, and those values are changed or removed before restart
- **THEN** the restarted server uses the new values or their normal fallbacks; no old resolved value is carried forward as a flag

### Requirement: Detached lifecycle includes the UI listener

`memi server start` and `memi server restart` SHALL accept `--ui`, `--http-host` and `--http-port`, and SHALL report readiness only after the HTTP listener accepts connections. Restart SHALL apply the same flag retention and fresh settings to these options as to other server options. A bind failure SHALL fail startup with `invalid_config` naming the address. Shutdown SHALL close the HTTP listener and end the UI's event streams with `server_stopping`.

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

### Requirement: A client URL replaces the socket

When a client URL is configured (`--url`, `MEMI_URL` or `[client] url`), the CLI SHALL connect to `<url>/api` with the client token (`--token`, `MEMI_TOKEN` or `[client] token`) as a bearer token, instead of the socket, and SHALL NOT start a local server automatically. `server start`, `stop` and `restart` SHALL refuse a remote URL with the existing error code and exit status, without contacting the remote server or acting on a local one. The error SHALL name the winning URL source and show the parsed scheme, host and explicit port, omitting raw input, credentials, path, query and fragment. If the address cannot be safely parsed, the diagnostic SHALL identify its source without echoing the value. The error SHALL explain that ordinary client commands go to that address, that lifecycle commands run on the server machine, and how to clear the URL override(s) and run `memi server start` locally.

#### Scenario: No automatic start
- **WHEN** `memi --start-server --url http://host:port write ...` runs and nothing listens there
- **THEN** it exits 2 with `daemon_unavailable` and no local server starts

#### Scenario: Remote settings explain the lifecycle refusal
- **WHEN** `server start`, `stop` or `restart` runs with a URL from a flag, the environment or the settings file
- **THEN** the error names the winning source, shows only the safe address, gives local-start guidance, and exposes no token or other sensitive URL component

## ADDED Requirements

### Requirement: Server start reports where to open the web UI

On successful `memi server start`, including `already_running`, the CLI SHALL leave stdout JSON unchanged and print one web UI hint line to stderr. It SHALL show the bound `ui.url` when enabled, or say that the UI is off and give `[server] ui = true` as the enabling setting. `--quiet` SHALL suppress the hint. Failed starts SHALL NOT print a UI hint.

#### Scenario: Start reports the bound URL
- **WHEN** `memi server start --ui --http-port 0` succeeds
- **THEN** stdout carries the existing result and the stderr hint shows the actual `ui.url`, not port 0

#### Scenario: Start reports the UI is off unless quiet
- **WHEN** `memi server start` succeeds with the UI off, with and without `--quiet`
- **THEN** stdout retains its existing JSON shape; only the non-quiet invocation prints the stderr line naming the enabling setting
