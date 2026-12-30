# Check web UI names

## Why

A website can point its own name at memi and read the store through the browser.

## What Changes

Check `Host` and any `Origin` on the UI. Accept loopback, the specific listen name, and names in `[server] ui_hosts`. Refuse other names with restart guidance.

## Capabilities

### Modified Capabilities

- `memory-ui`: check names before serving any UI request.
- `memory-server`: configure extra UI names in the settings file.

## Impact

Proxies that preserve another name need it in `ui_hosts`. This is not authentication. MCP and the CLI API stay unchanged.
