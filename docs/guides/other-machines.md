# Use it from other machines

At the end, your laptop and its agents use the memory on your server.

memi does not encrypt what it sends, so do not open its port to the internet. The simple and safe way is SSH, which you probably have already.

## 1. Open a tunnel

Keep memi on the server as it is. On the laptop, run this and leave it open:

```sh
ssh -N -L 127.0.0.1:3040:127.0.0.1:3040 your-server
```

Now port 3040 on the laptop leads to memi on the server. If the laptop runs a memi of its own, stop that one first with `memi server stop`: both would need the same port.

## 2. Use it

- **Browser:** open <http://127.0.0.1:3040>, if the server shows the [page](keep-it-running.md#1-always-show-the-page).
- **Terminal:** `memi --url http://127.0.0.1:3040 recall --text 'commits'`. Both sides need the same version of memi.
- **Agent:** give it the address instead of the command. For Claude Code:

```sh
claude mcp add --scope user --transport http memi http://127.0.0.1:3040/mcp
```

Do not forget to [tell it to use the memory](connect-your-agent.md#2-tell-it-to-use-them).

## Without a tunnel

In a private network that you trust, memi can also listen for other machines. Give it two tokens, one for agents and one for the terminal. A token is a password that you make up; `openssl rand -hex 32` prints a good one.

On the server:

<!-- tested: tokens -->
```sh
export MEMI_MCP_TOKEN=a-long-secret MEMI_API_TOKEN=another-long-secret
memi server start --http-host 0.0.0.0
```

On the other machine:

```sh
export MEMI_URL=http://your-server:3040 MEMI_TOKEN=another-long-secret
memi recall --text 'commits'
claude mcp add --scope user --transport http memi http://your-server:3040/mcp \
  --header 'Authorization: Bearer a-long-secret'
```

Leave the page for the browser off here. It has no login, and the tokens do not protect it. [Server and network](../reference/server.md) has the details.
