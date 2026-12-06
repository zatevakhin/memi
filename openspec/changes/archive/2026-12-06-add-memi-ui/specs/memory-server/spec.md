# memory-server Delta

## ADDED Requirements

### Requirement: The web UI is an opt-in listener in the server process

`memi serve --ui` or `[server] ui = true` SHALL start the UI's HTTP listener in the same process, defaulting to `127.0.0.1:3041`. Host and port SHALL come from `--ui-host`/`--ui-port`, then `MEMI_UI_HOST`/`MEMI_UI_PORT`, then `[server] ui_host`/`ui_port`, then defaults. Port 0 SHALL select an ephemeral port. Without UI enablement no UI listener SHALL open.

#### Scenario: UI is off by default
- **WHEN** `memi serve` starts without `--ui` or `[server] ui = true`
- **THEN** it opens no UI listener even if only `MEMI_UI_PORT` is set

#### Scenario: UI binds to loopback by default
- **WHEN** `memi serve --ui` starts with no UI host or port override
- **THEN** the UI binds to `127.0.0.1:3041`, not to other interfaces

#### Scenario: UI host and port follow precedence
- **WHEN** a server starts with UI host and port set in configuration, then in separate runs overridden by environment and by flags
- **THEN** the listener follows flag over environment over configuration, and port 0 is reported as the actual allocated port

### Requirement: Detached lifecycle includes the UI listener

`memi server start` and `memi server restart` SHALL accept `--ui`, `--ui-host` and `--ui-port`, and SHALL report readiness only after an enabled UI listener accepts connections. `memi server restart` without options SHALL keep the old server's UI options. A UI bind failure SHALL fail startup with `invalid_config` naming the address. Shutdown SHALL close the UI listener and end its event streams with `server_stopping`.

#### Scenario: Start and restart keep the web UI available
- **WHEN** `memi server start --ui --ui-host 127.0.0.1 --ui-port <port>` succeeds and `memi server restart` runs without options
- **THEN** both commands return with a reachable UI at that address, and restart serves it from a new server PID

#### Scenario: Restart can enable or move the UI
- **WHEN** a server without the UI is restarted with `memi server restart --ui --ui-port 0`
- **THEN** the new server serves the UI on the allocated port it reports

#### Scenario: UI bind failure prevents readiness
- **WHEN** another listener owns the address requested by `memi server start --ui --ui-port <port>`
- **THEN** start exits 1 with error code `invalid_config` instead of reporting readiness, and `server.log` names the UI address

#### Scenario: Stopping the server closes the UI
- **WHEN** a UI event stream is open and `memi server stop` succeeds
- **THEN** the stream ends with `server_stopping`, and the UI listener no longer accepts requests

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

## MODIFIED Requirements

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
- **THEN** status reports `state` `degraded` with the `embedding` subsystem's error, and `memi remember` and keyword recall still succeed

#### Scenario: Status reports the live UI URL
- **WHEN** `memi server status` runs for a server started with `--ui --ui-port 0` and for one started without `--ui`
- **THEN** the first reports `ui.enabled` true and a `ui.url` with the allocated port, and the second `ui.enabled` false and a null `ui.url`
