# memi

A local-first, global memory for AI agents. Agents decide what to keep and in which scope; memi
stores, indexes and retrieves. It is one binary with three faces:

- `memi serve`: the server. It is the only process that opens the SQLite store, and it owns all
  background work: embedding and the change feed. It listens on a private Unix socket.
- `memi …`: the CLI. Each command is a short request to the server, so no command blocks on long work.
- `memi serve --mcp`: adds MCP to the same server. It is reachable over a private `mcp.sock`
  (Streamable HTTP), through the `memi mcp` stdio bridge, or optionally over TCP with an optional
  token.

Everything lives in one SQLite file: memory records with usage counters, an FTS5 keyword index,
sqlite-vec vectors, the embedding queue and the change feed. Recall ranks by relevance, importance,
pinning and activation, a decay model where memories that get used stay strong and unused ones fade. Embeddings come from an external
OpenAI-compatible endpoint, for example llama.cpp serving EmbeddingGemma 2. memi itself runs no model.

**Status:** specification under review, with no code yet. The proposal is in
[`openspec/changes/add-memi-memory-server/`](openspec/changes/add-memi-memory-server/):

| File | Contents |
|---|---|
| [`proposal.md`](openspec/changes/add-memi-memory-server/proposal.md) | Why, what changes, non-goals, capabilities, impact |
| [`design.md`](openspec/changes/add-memi-memory-server/design.md) | Process model; endpoints; control protocol; lifecycle and logging; what is taken from QueryMT; storage and vector extension choice; schema; retrieval, usage and decay; embedding; bulk operations; CLI and MCP; deployment; testing; milestones; risks; follow-ups |
| [`specs/`](openspec/changes/add-memi-memory-server/specs/) | Behaviour contracts for 9 capabilities: `memory-server`, `memory-records`, `memory-retrieval`, `embedding-pipeline`, `memory-retention`, `memory-sync`, `memory-events`, `memory-cli`, `memory-mcp` |
| [`tasks.md`](openspec/changes/add-memi-memory-server/tasks.md) | Implementation plan in four milestones; each spec scenario maps to exactly one named test |

To check the change: `openspec validate add-memi-memory-server --strict`.

## Lineage

- **QueryMT's knowledge tools** (`knowledge_*`): the starting point for the record model,
  consolidation, multilingual keyword processing and Markdown source reconciliation. memi has its own
  tools and formats and is not tied to QueryMT.
- **qmacp:** the CLI output contract: JSON results, exit codes 0 to 4, recovery data, bounded waits.
- **qmcp:** the optional bearer token for MCP over HTTP.

## License

MIT. The `LICENSE` file is added with the scaffold (task 1.1).
