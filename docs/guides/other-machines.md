# Use it from other machines

At the end, your laptop and its agents use the memory on your server.

memi does not encrypt what it sends, so do not open its port to the internet. The simple and safe way is SSH, which you probably have already.

## 1. Open a tunnel

Keep memi on the server as it is. If the laptop runs a memi of its own, stop that one first with `memi server stop`: both would need the same port. Then run this on the laptop and leave it open. `your-server` is the name or address you use with `ssh`:

```sh
ssh -N -L 127.0.0.1:3040:127.0.0.1:3040 your-server
```

Now port 3040 on the laptop leads to memi on the server.

## 2. Use it

- **Browser:** open <http://127.0.0.1:3040>, if the server shows the [page](keep-it-running.md#1-always-show-the-page).
- **Terminal:** `memi --url http://127.0.0.1:3040 recall --text 'commits'`. Both sides need the same version of memi.
- **Agent:** give it the address instead of the command.

For [QueryMT](https://github.com/querymt/querymt), choose **URL** instead of **Command** in the [desktop app](connect-your-agent.md#1-connect-memi), or put this into `~/.agents/mcp.json`:

<!-- tested: address -->
```json
{ "mcpServers": { "memi": { "url": "http://127.0.0.1:3040/mcp" } } }
```

With this file, QueryMT starts a new session only while the tunnel is open.

For Claude Code:

```sh
claude mcp add --scope user --transport http memi http://127.0.0.1:3040/mcp
```

Then [add the skill](connect-your-agent.md#2-add-the-skill) on the laptop too.

## Without a tunnel

In a private network that you trust, memi can also listen for other machines. Give it two tokens, one for agents and one for the terminal. A token is a password that you make up; `openssl rand -hex 32` prints a good one.

On the server, stop memi first if it runs, with `memi server stop`. Then:

<!-- tested: tokens -->
```sh
export MEMI_MCP_TOKEN=a-long-secret MEMI_API_TOKEN=another-long-secret
memi server start --http-host 0.0.0.0 --ui=false
```

On the other machine:

```sh
export MEMI_URL=http://your-server:3040 MEMI_TOKEN=another-long-secret
memi recall --text 'commits'
```

For QueryMT, use the address `http://your-server:3040/mcp`. In the desktop app, click **Add header**: the name is `Authorization`, the value is `Bearer a-long-secret`. In `mcp.json`, put `"headers": { "Authorization": "Bearer a-long-secret" }` beside `url`.

For Claude Code:

```sh
claude mcp add --scope user --transport http memi http://your-server:3040/mcp \
  --header 'Authorization: Bearer a-long-secret'
```

`--ui=false` keeps the page for the browser off, even if your settings turn it on: it has no login, so everybody in the network could read your memories. [Server and network](../reference/server.md) has the details.
