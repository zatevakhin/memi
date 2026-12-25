# memi documentation

New here? Read the first two guides. They take you from nothing to an agent that remembers.

## Guides

1. [Get memi running](guides/get-started.md), also with made-up data to look around
2. [Connect your agent](guides/connect-your-agent.md), and what to tell it
3. [See what it remembers](guides/see-what-it-remembers.md)
4. [Correct or remove a memory](guides/correct-and-remove.md)

When you want more:

- [Share one memory between several agents](guides/several-agents.md)
- [Search by meaning](guides/search-by-meaning.md)
- [Keep it running](guides/keep-it-running.md)
- [Use it from other machines](guides/other-machines.md)
- [Back up, move and bring in notes](guides/back-up-and-import.md)
- [Add structure](guides/add-structure.md)

And: [the words](guides/words.md), and [help when something does not work](guides/troubleshooting.md).

## Reference

Exact details, for agents and for people who build tools.

| Page | About |
| --- | --- |
| [Settings](reference/settings.md) | Every setting: file, environment, flag, default |
| [Command line](reference/cli.md) | Commands, output, exit codes |
| [MCP](reference/mcp.md) | Ways to connect, profiles, tool results |
| [Web UI](reference/ui.md) | Every page of it, who can see it, its requests |
| [Server and network](reference/server.md) | Ports, tokens, systemd, NixOS, Docker, backup |
| [Records](reference/records.md) | Scopes, kinds, states, changes, evidence, batches |
| [Retrieval](reference/retrieval.md) | How search and briefings choose and rank |
| [Query and views](reference/query.md) | Exact questions, pages, saved views |
| [Packages](reference/packages.md) | Types, fields, entities, relations, graph |
| [Embedding backends](reference/embeddings.md) | Services and models for search by meaning |
| [Change feed](reference/events.md) | Follow what changes |
| [Export format](reference/export-format.md) | The JSONL file, line by line |
| [Control protocol](reference/protocol.md) | For your own client |
| [Formalizing existing records](reference/formalization.md) | For an agent that adds types to old notes |

Working on memi itself? See [Development](development.md).
