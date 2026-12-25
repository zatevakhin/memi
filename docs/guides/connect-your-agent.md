# Connect your agent

At the end, your agent saves what matters by itself, and looks in memi before it asks you again. You connect memi, add the skill, and try it.

You need memi [installed](get-started.md).

## 1. Connect memi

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

**[QueryMT](https://github.com/querymt/querymt)**

In the desktop app, click **+** at the message field, then **MCP servers…** and **New server…**. The name is `memi`, the command is the full path that `command -v memi` shows, and the arguments are `mcp` and `--start-server`. Click **Add and attach**. The app keeps the server in its list; for each new session, choose it there again.

Or put the JSON above into `~/.agents/mcp.json`. QueryMT reads it if your profile has this:

```toml
[dotagents]
enabled = true
```

[Its page](https://docs.query.mt/latest/agent/dotagents/) says more. You can also add memi to the [profile](https://docs.query.mt/latest/agent/profiles/) itself. In both cases, if the profile has a list `tools`, add `"memi.*"` to it. The desktop app does not need that.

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

**Others**

Clients that want an address instead of a command use `http://127.0.0.1:3040/mcp` while memi runs; see [MCP](../reference/mcp.md#http).

**Without MCP**

An agent with a terminal can use the command `memi` instead. It needs the skill from step 2, and nothing else.

## 2. Add the skill

A skill is a text that an agent reads when it needs it. This one says when to look something up, what to save and where it goes:

```sh
npx skills add zatevakhin/memi -g
```

With Bun, use `bunx skills add zatevakhin/memi -g` instead. It asks which agents you use. The skill goes into `~/.agents/skills/memi`, which QueryMT and Codex read, and is linked for Claude Code and others.

**Who can skip this:** QueryMT, and Claude Code since 2.1.331, if you connected them in step 1. They get the skill from memi, and ask you before they use it for the first time.

## 3. Try it

Start a new session of your agent and say:

> Remember: I like small commits, one change per commit.

It should save that in memi. Your client may ask you to allow it. Then start another **new** session and ask:

> What do you know about how I like my commits?

It should look in memi and answer with your sentence.

If your agent has a memory of its own, it may use that one instead. Claude Code has one, and `/memory` turns it off.

Next: [see what it remembers](see-what-it-remembers.md), or [share one memory between several agents](several-agents.md). If it does not work, see [Troubleshooting](troubleshooting.md#my-agent-does-not-use-memi).
