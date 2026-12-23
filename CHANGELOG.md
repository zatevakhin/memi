# Changelog

## Unreleased

- breaking: the web UI is new, and `GET /ui/api/events` is replaced by `GET /ui/api/activity`
- web UI: Home with what changed since the last visit, Ctrl+K search, a table for every type, forms for views, entity pages, package definitions
- web UI: all names, colours and letters come from the store and its packages; new ones appear without a reload
- web UI: Home and the header show the status of the server and of the embeddings, with all details in a panel
- graph: live neighbours come before records in any other state, so the limit of 100 nodes cuts those first
- web UI: records that are not current stand apart in the Graph, are hidden on the Map until asked for, and are counted by state on Home
- web UI: the Map no longer shows forgotten records
- web UI: every number leads to all it counts; the Graph lists every entity of a type, also of one that shares its badge with a record type
- web UI: Context shows what does not fit and which size would hold it; Activity opens with the last 200 changes

## 0.2.0

- breaking: the three ports are replaced by http_host/http_port; control_token is now api_token
- breaking: retired command and tool names are gone; only schema 4 stores are supported
- multi-arch Docker image at ghcr.io/zatevakhin/memi (linux/amd64, linux/arm64)
