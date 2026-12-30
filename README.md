# <img src="web/ui/static/assets/memi.svg" alt="The memi logo: a floppy disk with sunglasses" width="40" align="top"> memi

<sub>Say *MEH-mee*, /ˈmɛmi/; it rhymes with "Emmy". *Меми* is Ukrainian for "memes". memi was built for the memes and turned out to be a good memory.</sub>

memi is a memory for your AI agents: they save what you tell them once, and find it again in the next session.

![The memi page in the browser: what changed since the last visit, the open promises, and what the memory holds](docs/images/home.png)

## What you get

- **You say it once.** Your agents save preferences, decisions and facts by themselves, and find them again in the next session. The skill in step 3 tells them how.
- **One memory for all your agents.** [QueryMT](https://github.com/querymt/querymt), Claude Code, Codex, Cursor and others can use it: every agent that supports MCP, the common way to give tools to an agent.
- **You see what they remember**, what changed and why a search found it. One command in the terminal corrects a memory, another removes it.
- **It stays with you.** One program and one database on your machine. No account or model required.

memi 0.5 is young: commands and settings can still change. Before an update, [make a backup](docs/guides/back-up-and-import.md) and read the [changelog](CHANGELOG.md).

## Quick start

You need Linux or macOS, [Rust](https://rustup.rs) 1.89.0 or later, and a C compiler.

**1. Install and start memi**

```sh
cargo install memi --locked
memi server start --ui
```

Open <http://127.0.0.1:3040>. This page shows your memory. It is still empty.

**2. Connect your agent.** In the desktop app of QueryMT, click **+** at the message field, then **MCP servers…** and **New server…**. The name is `memi`, the command is the full path that `command -v memi` shows, and the arguments are `mcp` and `--start-server`. Click **Add and attach**.

For Claude Code:

```sh
claude mcp add --scope user memi -- memi mcp --start-server
```

For [Codex, Cursor and others](docs/guides/connect-your-agent.md#1-connect-memi), add an MCP server with the command `memi` and the arguments `mcp --start-server`. An agent with a terminal can also use the command `memi` without MCP.

**3. Add the skill.** It tells your agent when to look something up, and what to save:

```sh
npx skills add zatevakhin/memi -g
```

With Bun, use `bunx skills add zatevakhin/memi -g` instead. It asks which agents you use. With MCP, QueryMT and Claude Code (2.1.331 or later) can skip this step: they get the skill from memi, and ask you before they use it for the first time.

**4. Try it.** Start a new session and say: "Remember: I like small commits." The page now shows it. In the next session, ask: "How do I like my commits?"

No agent yet? Run `memi write 'I like small commits.'`, or [look around with made-up data](docs/guides/get-started.md#look-around-with-made-up-data).

## A closer look

**Search** finds memories by their words as soon as memi runs, and says why it found them. To search by meaning too, [enable local llama.cpp embeddings or connect an HTTP service](docs/guides/search-by-meaning.md). Local inference uses a GGUF model and can run on CPU, Linux Vulkan or Apple Silicon Metal. Build from this checkout or use Nix `.#full`; the default install includes no local engine or weights.

![Search for "why was the payment page slow": the first result has the answer, with the reasons why it is first](docs/images/search.png)

**Graph** shows how people, projects and memories belong together.

![The Graph around the project Tea shop: its services, its owner, and the people and agents who work on it](docs/images/graph.png)

**Activity** shows every change as it happens. The page only reads. It has no login, so by default only your own machine can reach it.

![Activity: a list of changes with time, what happened, the memory and its scope](docs/images/activity.png)

## Save a question or a change

Save reusable questions as JSON views, or use Lua for computed views and atomic operations. Lua execution is off by default, including in Docker. See the [Lua reference](docs/reference/lua.md).

## I want to ...

- [connect my agent](docs/guides/connect-your-agent.md), or [share one memory between several](docs/guides/several-agents.md)
- [see what it remembers](docs/guides/see-what-it-remembers.md), or [correct and remove something](docs/guides/correct-and-remove.md)
- [keep memi running](docs/guides/keep-it-running.md), or [use it from other machines](docs/guides/other-machines.md)
- [back it up or bring in my notes](docs/guides/back-up-and-import.md)
- [add structure](docs/guides/add-structure.md), such as dates, people and lists
- [understand a word](docs/guides/words.md), or [solve a problem](docs/guides/troubleshooting.md)
- [look up an exact detail](docs/README.md#reference), or [work on memi itself](docs/development.md)

## Publish a scope

**Publish only what others may read.** OKF export does not redact names, machines, places or authored text.

```sh
memi export --format okf --scope reading --out ./published
```

Open `published/index.md` to browse the Markdown. Use [JSONL](docs/reference/export-format.md) to back up and restore your store.

## Built this way on purpose

memi is one long-term memory that you share with all your agents. It keeps and finds; the thinking is yours and theirs. These are decisions, not bugs:

- **It does not decide or guess.** Your agents choose what to keep, where it goes and what it means. memi never works out which project you are in.
- **It does not clean up.** Nothing goes away because it is old or unused. What was replaced stays, so you can see what changed.
- **It takes things as they come.** Plain sentences are enough. If a field is missing, the memory is saved and marked. Order can come later.
- **It points instead of copying.** It keeps what matters and where to find the rest.
- **It is one memory, not many.** Work, home and projects overlap. Scopes keep order; they are not locks.
- **You read, your agents write.** The web page shows everything and changes nothing.

If one of these is in your way, [open an issue](https://github.com/zatevakhin/memi/issues) before you send a fix.

## License

[MIT](LICENSE)

Built with [QueryMT](https://github.com/querymt/querymt).
