# Changelog

## Unreleased

- Types can set character limits for written summaries and declared string fields. Warnings leave values intact; refusals leave the write unchanged. Automatic summaries fit the configured limit.
- Types can opt out of embeddings with `embed = false`. Keyword and structured reads continue to work. Records show `embedding.reason: type`; status counts excluded records separately.
- Types can expire unpinned records using `expire.after` and optional field matches. `expires_at_source` distinguishes `type` from `manual`. Preview changes to existing records with `--dry-run`; confirm changed dates with `--yes`.
- Types can forget expired records after an additional wait, with an optional lasting-link requirement. `forget_wait` and `forgotten_by` explain the lifecycle, and automatic `memory.forgotten` events carry `reason: type_cleanup`. Optionally drop embeddings while forgotten. The temporary-notes example is opt-in.
- The web UI shows type settings in Packages, and explains expired and forgotten records in Search and the record panel, with the command to restore them. Activity and Home count each clean-up step once. Server details and the Map count records whose type is not embedded separately.
- In the web UI, a dot on Privacy replaces the notice above each page that said which scopes were left out. Open Privacy for the counts and to show them. Home keeps its row below the search.
- Before returning to 0.6.0 or older, reapply definitions without the new type setting keys using the newer server, or restore the pre-update backup. Unknown type keys can cause `store_unavailable` at startup. Without the new keys, 0.6.0 can open otherwise compatible stores. Removing settings does not recover forgotten records.

## 0.6.0

- The web UI now checks `Host` and `Origin` to protect against websites that point their names at memi. If you open it under another name, add it to `[server] ui_hosts` and restart. This is not a login; MCP and the CLI API are unchanged.
- Scopes can be `normal`, `private`, or `confidential`. Broad reads omit private and confidential scopes by default.
- Use the web UI's Privacy boxes to include private or confidential scopes in the current tab. The boxes filter results, not access.
- `memi export` backs up all allowed scopes and levels by default in JSONL. Use `--privacy` to include scopes up to and including that level, or `--scope` to select one literal scope. Repeated selectors and nonexistent scope names now fail instead of silently selecting the wrong data.
- `memi import` processes the whole file and never lowers scope privacy. When restoring a partial backup, it refuses changes that would damage unrelated local data.
- Querying a view with no eligible scope returns `not_found` instead of an empty page.

## 0.5.0

- Keep a standalone `reference` to a web page, local file or other place, with your own summary. Nothing is fetched.
- Publish one scope as linked OKF Markdown with `memi export --format okf`. It does not redact content or replace JSONL backups. Refreshes protect edited and unowned files.
- Sync OKF pages as references with `memi sources sync --format okf` or `memory_sources`. Sync keeps your summaries and pins, and marks summaries `[outdated]` when their pages change or disappear.

## 0.4.2

- Refresh automatic summaries when untyped memory text changes, without replacing authored summaries.
- Reload settings and environment on server restart, retaining only explicit server flags unless overridden.
- Preserve historical memories, version snapshots, and explicit relations on backup import, and report the historical memory count.
- Explain which remote URL blocks `server start`, `stop`, or `restart` and how to start a local server, without exposing credentials or tokens.
- On successful `server start`, show the bound web UI address or how to enable it on stderr unless `--quiet` is set.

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
