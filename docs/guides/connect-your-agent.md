# Connect your agent

At the end, your agent saves what matters by itself, and looks in memi before it asks you again. This takes two steps: give it the tools, and tell it to use them. Without the second step, most agents rarely use them.

You need memi [installed](get-started.md).

## 1. Give it the tools

Agents use memi through MCP, a common way to give tools to an agent. It works with every client that can start an MCP server as a command. Most of them read a JSON file like this:

<!-- tested: client -->
```json
{
  "mcpServers": {
    "memi": { "command": "memi", "args": ["mcp", "--start-server"] }
  }
}
```

`--start-server` starts memi if it is not running. If the client does not find `memi`, write the full path, which `command -v memi` shows.

**QueryMT**

Put this at the end of your [profile](https://docs.query.mt/latest/agent/profiles/), such as `~/.qmt/profiles/coder.toml`:

<!-- tested: querymt -->
```toml
[[mcp]]
name = "memi"
transport = "stdio"
command = "memi"
args = ["mcp", "--start-server"]
```

If the profile has a list `tools`, add `"memi.*"` to it. Without that, your agent gets none of memi's tools.

**Claude Code**

```sh
claude mcp add --scope user memi -- memi mcp --start-server
```

`--scope user` is an option of Claude Code and means: in all your projects. It has nothing to do with the scopes in memi. `claude mcp list` should show `memi` as connected.

**Codex**

```sh
codex mcp add memi -- memi mcp --start-server
```

`codex mcp list` shows it.

**Cursor**

Put the JSON above into `~/.cursor/mcp.json`.

Start a new session of your agent after this. Clients that want an address instead of a command use `http://127.0.0.1:3040/mcp` while memi runs; see [MCP](../reference/mcp.md#http).

## 2. Tell it to use them

Copy this into the file your agent reads at the start of every session:

| Agent | For all projects | For one project |
| --- | --- | --- |
| QueryMT | `system` in your profile | `system` in a profile for it |
| Claude Code | `~/.claude/CLAUDE.md` | `CLAUDE.md` |
| Codex | `~/.codex/AGENTS.md` | `AGENTS.md` |
| Others | Their rules or instructions | Often `AGENTS.md` |

```markdown
## Memory

You have a long-term memory: the tools of the MCP server `memi`. Use it without being asked.

- At the start of a session, call `memory_context` once without a `query`. It brings the pinned
  memories: the rules that always apply.
- Then, at the start of every task, call `memory_context` with the task as `query`.
- Before you ask me about something I may have told you before, search with `memory_recall`.
- When you learn something that will matter in a later session, save it with `memory_write`:
  what I prefer (kind `preference`), facts and decisions with their reason (`fact`), how
  something is done (`procedure`), what happened (`event`).
- Write one thing per memory, in one or two sentences that make sense on their own.
- Use the scope `project:NAME` for one project, with the name of its folder, and `global`
  for what is true everywhere.
- When something has changed, replace the old memory with `supersede`. Do not add a second one.
- Never save passwords, keys, or things that matter only today.
- When I say "remember", use memi and not another memory.
```

The last line matters for agents with a memory of their own. Claude Code has one, and `/memory` turns it off.

For QueryMT, you can save the text as `memory.md` beside the profile and name the file in `system`, under `[agent]`:

<!-- tested: querymt-system -->
```toml
system = ["You are a coding agent.", { file = "memory.md" }]
```

## 3. Try it

Say to your agent:

> Remember: I like small commits, one change per commit.

It should call `memory_write`. Your client may ask you to allow that. Then start a **new** session and ask:

> What do you know about how I like my commits?

It should call `memory_recall` or `memory_context` and answer with your sentence.

Next: [see what it remembers](see-what-it-remembers.md), or [share one memory between several agents](several-agents.md). If it does not work, see [Troubleshooting](troubleshooting.md#my-agent-does-not-use-memi).
