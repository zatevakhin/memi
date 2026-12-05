# memory-cli Delta

## ADDED Requirements

### Requirement: Configuration inspection shows the UI settings

When a server is reachable, the server section of `memi config show` SHALL include `ui`, `ui_host` and `ui_port`, each with its source, as it does for the MCP settings. `ui_port` SHALL be the requested port; the bound URL is reported by `memi server status`.

#### Scenario: Server UI settings are shown
- **WHEN** a server is started with `memi server start --ui --ui-port 0` and `memi config show` runs
- **THEN** the server section shows `ui` true and `ui_port` 0, each with source `flag`, and `ui_host` `127.0.0.1` with source `default`
