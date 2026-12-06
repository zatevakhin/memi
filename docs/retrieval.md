# Retrieval

Use `memi recall` when you have a question or phrase. Use `memi list` to browse
without ranking by a query. By default recall searches the configured default
scope and `global`, skipping implicit scopes disallowed by policy. Repeat
`--scope` to choose the exact scopes to search. An explicitly disallowed scope
makes the request fail. A `--scope` value of `*` or ending in `*` is a pattern
(quote it in a shell): `memi recall --scope 'fleet:*' backup` searches every
allowed scope starting with `fleet:`, and no default scope or `global` unless
named too. Patterns work the same in `context`, `similar`, `list` and `stats`;
see [Records](records.md).

## Choose a mode

| Mode | Finds | Ranking |
| --- | --- | --- |
| `hybrid` (default) | Literal matches, topic/entity matches, and paraphrases | Fuses the signals and applies ranking weights |
| `keyword` | Literal matches through SQLite FTS5 (BM25), plus topic/entity matches | Fuses keyword and structured signals; never calls the embedding endpoint |
| `semantic` | Memories with vectors close to the query vector | Cosine similarity of the best matching chunk per memory; no ranking weights |

With a configured embedding endpoint and a running server, try:

```sh
memi remember --scope retrieval-demo --wait 5s 'A car is parked in the garage.'
memi recall --scope retrieval-demo --mode keyword 'car'
memi recall --scope retrieval-demo --mode semantic 'automobile'
memi recall --scope retrieval-demo --explain 'automobile'
```

A blank query lists recent matching memories instead. In other cases, ranking
only returns candidates found by the selected signals: pinning or marking a
memory important does not make an otherwise unrelated memory appear.

## Ranking and usage

Hybrid ranking uses Reciprocal Rank Fusion (RRF): a result at rank `r` adds
`1 / (60 + r)` for each of the keyword and semantic lists it appears in, and
`0.5 / (60 + r)` for topic/entity matches. Ranks start at 1. The fused score is
normalized relative to the strongest candidate. The same calculation applies
in keyword mode with no semantic list. The default `[retrieval].weights` are
`relevance = 0.70`, `importance = 0.15`, `activation = 0.10`, `pinned = 0.05`.
The final score is the weighted sum of those four values. Equal scores break
by newest creation time, then descending public ID.

Activation rises with creation, updates, `get` accesses and explicit `used`
marks, then fades with time since use. It only changes ranking; memi does not
expire or delete a memory because it was not used. Recall records appearances,
but they do not count toward activation unless `[retrieval].recall_counts_as_use`
is enabled. Use `memi used <id>` after a memory actually helped. `--no-touch`
suppresses usage recording, and `recall --explain` records no usage either.

The `explain` field on a result shows its keyword rank and score; semantic
rank, similarity and best chunk; matched topics and entities; normalized fused
score; ranking weights; and the contributions of importance, activation and
pinning. Activation includes its unweighted value, use count and last-use time.
A missing signal's rank is `null`. `matched_by` names the contributing signals
on a result even without `--explain`.

## Degradation and re-embedding

Writes make new text visible to keyword recall immediately; vectors arrive in
the background. `--wait` explicitly waits for a write's embedding; without an
embedding endpoint it returns at once and reports `disabled`.

Hybrid recall gives query embedding up to `[retrieval].semantic_budget_ms`
(default 1500 ms). It still answers from keyword and structured signals when
semantic search cannot run. Inspect `degraded` for the semantic reason:
`not_configured`, `endpoint_unavailable`, `endpoint_timeout` or `circuit_open`.
Semantic mode instead returns `embedding_unavailable` when it cannot obtain a
query embedding; it does not silently switch modes.

Changing the model, dimensions or templates and restarting the server rebuilds
vectors in place. If you replace the model behind the same configuration, run
`memi embeddings reindex` to queue a rebuild. During a rebuild, recall reports
`reembedding` for modes that use semantics. Hybrid can still find pending
memories by keyword; the semantic leg searches only vectors already rebuilt.
`embeddings status` shows progress, and `doctor` checks the endpoint and dimension.

```sh
memi embeddings reindex
memi wait --pending --scope retrieval-demo --timeout 5s
memi embeddings status
memi doctor
```
