# Changelog

## Unreleased

- graph: live neighbours come before records in any other state, so the limit of 100 nodes cuts those first
- web UI: the Map no longer shows forgotten records

## 0.2.0

- breaking: the three ports are replaced by http_host/http_port; control_token is now api_token
- breaking: retired command and tool names are gone; only schema 4 stores are supported
- multi-arch Docker image at ghcr.io/zatevakhin/memi (linux/amd64, linux/arm64)
