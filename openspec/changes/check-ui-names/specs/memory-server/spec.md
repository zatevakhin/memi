## MODIFIED Requirements

### Requirement: One HTTP listener serves MCP, the CLI API and the UI

The server SHALL listen on one HTTP port, on `http_host` (default `127.0.0.1`) and `http_port` (default `3040`), each from a flag, then `MEMI_HTTP_HOST`/`MEMI_HTTP_PORT`, then `[server]`. It SHALL serve MCP at `/mcp` and `/mcp/<profile>`, the CLI control API at `/api`, and the web UI at `/` with its reads under `/ui/api/`. A bind failure SHALL fail startup with `invalid_config` naming the address and the settings. Name checks SHALL apply only to the UI.

#### Scenario: One port, three paths
- **WHEN** `memi serve --ui` runs
- **THEN** one port serves the UI at `/`, MCP at `/mcp` and the CLI API at `/api`

#### Scenario: Agent paths are independent of UI names
- **WHEN** a client calls `/mcp` or `/api` with a `Host` that the UI would refuse
- **THEN** the request is handled as before, with the path's own origin and token rules

## ADDED Requirements

### Requirement: The server accepts extra UI names from settings

`[server] ui_hosts` SHALL be a file-only list of additional web UI host names or IP addresses, empty by default. Values SHALL have no scheme, port, path or whitespace. An invalid entry SHALL fail configuration loading with `invalid_config` naming `server.ui_hosts`. The server section of `memi config show` SHALL list the value and source. The list is not authentication.

#### Scenario: Configure another name for the web UI
- **WHEN** a name is added to `[server] ui_hosts` and the server is restarted
- **THEN** the UI accepts that name and `memi config show` lists it with source `file`

#### Scenario: A UI name is not a URL
- **WHEN** a configured UI host includes a scheme, port, path or space
- **THEN** loading fails with `invalid_config` naming `server.ui_hosts`
