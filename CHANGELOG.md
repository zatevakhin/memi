# Changelog

## Unreleased

- breaking: embedding configuration uses `model` instead of `preset`. HTTP vectors from 0.4.0 and earlier are re-embedded because their fingerprint cannot verify compatibility. See [Migrating from presets](docs/reference/embeddings.md#migrating-from-presets).
- opt-in [local embeddings](docs/reference/embeddings.md#local-inference) with FastEmbed: a separate embedding service is no longer required. Default builds and keyword-only setup are unchanged. Status reports local loading, device, CPU fallback and indexing progress.
- a failed replacement embedding probe no longer discards the previous vector index; switching local backends keeps the index only if a compatibility check passes on that server
- JSONL vector imports now verify both the embedding space and the record input with the existing fingerprint field; unverifiable vectors are re-embedded

## 0.4.1

- Fix a regression in 0.4.0 that refused writes with decimal `importance` in JSON or over MCP.

## 0.4.0

- Optional, sandboxed [Lua](docs/reference/lua.md) runs ad hoc scripts, computed views and transactional operations. Docker includes it; execution still defaults to off.
- breaking: use `memi saved add FILE`, `saved show NAME` and `saved remove NAME` instead of `memi view` or `memi operation`. Use `memory_saved` (`add` or `remove`) instead of `memory_view` or `memory_operation`.
- breaking: write unprefixed names in JSON view files (use `local.NAME` to invoke them). Packages list self-describing programs under `lua_files`, not inline under `views` or `operations`.
- breaking: saved-definition results and change events use `version`, not `revision`. Export/import and record `definition_revision` are unchanged. Lua requests use `lua` for source and `dry_run: true` for a preview.
- Lua can select up to 10,000 rows by default. Use `limit` on `memi.query` to select fewer. Answers default to 128 KiB, overridable up to 1 MiB.

## 0.3.0

- breaking: the web UI is new, and links to its old pages, such as `#memories/ID`, no longer open them
- breaking: `GET /ui/api/events` is gone; use `GET /ui/api/activity`, or `memi events --follow` in scripts
- `memi graph` and `memory_graph` list current neighbours first, so the limit of 100 nodes cuts expired, superseded and invalidated records before them
- web UI: Home shows what changed since your last visit, what the store holds, what needs attention and the views you pin
- web UI: Ctrl+K finds records, entities, types, views and pages from every page
- web UI: Search replaces Memories and Recall, and filters by the fields of a type
- web UI: every type has a table, every view a form, every entity a page, and the page Packages explains the definitions of all packages
- web UI: Views lists the packages of the store, and links to ready-made ones on GitHub
- web UI: Graph opens with the types in the store and how they are connected, and leads from there to every record and entity
- web UI: records that are not current stand apart in the Graph, are hidden on the Map until you ask for them, and are counted by state on Home
- web UI: the Map no longer shows forgotten records, and names its regions after words people wrote, not after keys or scopes
- web UI: Context shows what does not fit and which size would hold it
- web UI: Activity opens with the last 200 changes instead of an empty list
- web UI: Home shows the status of the server and of the embeddings, and every page says when something is wrong
- web UI: pages follow the store without a reload, and types of a new package appear with their own names, colours and letters
- web UI: a view no longer shows its `memory_query` request
- `memi maintenance purge --vacuum` also removes the words of a purged memory from the search index in memi's database
- the README and the documentation are new: guides for people in `docs/guides`, exact details in `docs/reference`
- the starter package `commitments` has the view `open-promises`
- new starter packages: `knowhow` for known pitfalls, decisions and procedures, and `work` for tasks and questions; `infrastructure` also says what a machine is for, how to reach it and what needs your yes, and has the view `machines`
- one command sets up several starter packages: `docs/packages/agents.txt` for [several agents that share one memory](docs/guides/several-agents.md), `docs/packages/demo.txt` for what the demo uses
- the skill `memi` has all instructions for agents, over MCP and in the terminal: `npx skills add zatevakhin/memi -g` installs it, and nothing needs to be copied into `AGENTS.md` or `CLAUDE.md`
- the MCP `instructions` begin with when to look something up and what to save, and the descriptions of `memory_context` and `memory_write` say it too
- the starter package `work` no longer merges two tasks with the same name: the second write answers `conflict` with the task that is there
- the Docker Compose example also starts an embedding service, so search by meaning works at once
- `cargo install memi --locked` installs memi with its web UI and needs no Node.js
- every build names the commit with seven characters, also the Docker image

## 0.2.0

- breaking: the three ports are replaced by http_host/http_port; control_token is now api_token
- breaking: retired command and tool names are gone; only schema 4 stores are supported
- multi-arch Docker image at ghcr.io/zatevakhin/memi (linux/amd64, linux/arm64)
