# Troubleshooting

Start with these two. They say whether the server runs and what is wrong:

<!-- tested -->
```sh
memi doctor
memi server status --pretty
```

If embeddings are disabled, `warn` for `endpoint`, `dimension` and `embeddings` is expected. For local llama.cpp there is no endpoint to probe: check `memi embeddings status` for `model_state`, the actual `device`, `backend`, `device_name` and `fallback_reason`. Set `device = "cpu"` under `[embedding]` and restart to bypass GPU initialization. An unloaded model is idle, not broken. A working CPU fallback is a warning; failed preparation is an error. Neither diagnostics command wakes the model.

## My agent does not use memi

| What you see | What to do |
| --- | --- |
| The tools are not there | Start a new session. Check the list: **+** and **MCP servers…** in the [QueryMT](https://github.com/querymt/querymt) app, `claude mcp list`, `codex mcp list`, or the settings of your client. Try the full path of `memi`. |
| `claude mcp list` says `Not checked` | Claude Code does not trust this folder yet. Start `claude` in it once and accept, or run the check in a folder it trusts. |
| The tools are there, but it does not use them | [Add the skill](connect-your-agent.md#2-add-the-skill) and start a new session. If your client asks whether it may use the skill, say yes. |
| It says "I will remember", and memi has nothing | It used its own memory. Say "with memi", or turn its own memory off. |
| It saves, but does not look | Say: "Search memi first." Check that it has [the skill](connect-your-agent.md#2-add-the-skill). |
| It cannot remove a memory | By default, only you can: [remove it in the terminal](correct-and-remove.md). |

## I cannot find a memory

| What you see | What to do |
| --- | --- |
| `memi query` shows nothing | Without a scope it lists only `global`. Add `--scope '*'`. |
| `memi context` is empty | Without a task it has only pinned, important and derived memories. Add `--query 'your task'`, or pin a memory: `memi write --id ID --pin`. |
| `degraded: semantic: not_configured` | Only words are searched. Use a word of the memory, or set up [search by meaning](search-by-meaning.md). |
| `degraded: semantic: reembedding` | memi is reading your memories again for the search by meaning. `memi embeddings status` shows how far it is. |
| `degraded: semantic: circuit_open` | The embedding service failed several times, and memi pauses for a moment. If it stays, `memi doctor` says why. |
| `degraded: semantic: model_downloading` or `model_loading` | Local preparation is still running. Check status and try again after the model is ready; keyword search still works. |
| `degraded: semantic: model_unavailable` | Check `memi embeddings status` for a missing asset, unsupported checkpoint or device failure. With downloads off, [prepare or copy the complete cache](../reference/embeddings.md#prepare-the-cache-and-check-status). |
| `degraded: semantic: endpoint_timeout` | Either provider can exceed the search budget, including during local cold load. Try again once ready, or [choose a smaller CPU model](../reference/embeddings.md#checkpoints-and-resource-limits). For NVIDIA, allow 10–20 seconds of shader compilation on the first one or two starts. If it persists on every start, check that the service user can write its [driver cache](../reference/server.md#gpu-driver-cache). |
| `degraded: semantic: input_too_large` | Shorten the question to fit the local model's rendered token limit. |
| `degraded: semantic: endpoint_unavailable` | Check the HTTP service with `memi doctor`. |
| The list shows the old sentence after a change | You changed the text, but the summary is still the old one. Use `--supersede`, or give `--summary` too. |

## The server

| What you see | What to do |
| --- | --- |
| `no memi server` | `memi server start` |
| `invalid_config` naming the `llama` feature | Install a [local-capable server build](../reference/embeddings.md#local-inference), or select HTTP or leave embeddings off. |
| `invalid_config` naming `preset` | [Migrate to model selection](../reference/embeddings.md#migrating-from-presets), including any old environment override. |
| The page in the browser does not open, or is empty | The page is off. [Turn it on for good](keep-it-running.md#1-always-show-the-page). `memi server restart --ui` does it once, and forgets options you gave before. |
| `cannot bind the HTTP listener` | Another program has the port. Use another one: `memi server start --ui --http-port 3041`. |
| `already_running` | Fine. To change options, use `memi server restart` with all options you want. |
| `protocol_mismatch` | The command and the server have different versions. Restart the server after an update. |
| `unauthorized` | The server wants a token: [set `MEMI_TOKEN`](other-machines.md#without-a-tunnel). |
| `schema_unsupported` | Another version of memi made this database. Your memories are still in it, unchanged. Use the version that made it, or [update memi](keep-it-running.md#update). |

The log is `~/.local/state/memi/server.log` on Linux. With systemd, use `journalctl --user -u memi.service`.

## A write is refused

| What you see | What to do |
| --- | --- |
| `kind ... is not active` | Use one of the kinds in the message, or [add your own](add-structure.md). |
| `entity_type_unknown` | No package defines this type of thing for the scope. Leave it out, or bind a [package](../reference/packages.md). |
| `managed_by_source` | The memory comes from a file. Change the file and [sync again](back-up-and-import.md#bring-in-your-notes). |
| `conflict` | Somebody changed it in between. Read it again, then write. |

A timeout after `write --wait` does not undo a committed write. Use its recovery ID to read the record instead of writing it again.

Still stuck? [Open an issue](https://github.com/zatevakhin/memi/issues) with the message and the output of `memi doctor`. Everybody can read an issue, and the output has names of folders on your computer. Take out what others should not see.
