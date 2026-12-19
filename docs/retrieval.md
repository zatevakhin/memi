# Retrieval

Use `memi recall` when you have a question or phrase. Use `memi query` to browse
without ranking by a query. Without selected scopes or a supplied default,
recall and context discover across all allowed scopes. With a supplied default
(even `global`), recall searches that scope and `global`, skipping disallowed
implicit scopes, and context searches the default alone. Catalog reads and
writes keep their existing defaults. Repeat `--scope` to choose scopes. An explicitly disallowed scope
makes the request fail. A `--scope` value of `*` or ending in `*` is a pattern
(quote it in a shell): `memi recall --scope 'fleet:*' backup` searches every
allowed scope starting with `fleet:`, and no default scope or `global` unless
named too. Patterns work the same in `context`, `similar`, `query` and `stats`;
see [Records](records.md).

## Choose a mode

| Mode | Finds | Ranking |
| --- | --- | --- |
| `hybrid` (default) | Literal matches, topic/entity matches, and paraphrases | Fuses the signals and applies ranking weights |
| `keyword` | Literal matches through SQLite FTS5 (BM25), plus topic/entity matches | Fuses keyword and structured signals; never calls the [embedding endpoint](embeddings.md) |
| `semantic` | Memories with vectors close to the query vector | Cosine similarity of the best matching chunk per memory; no ranking weights |

With a configured embedding endpoint and a running server, try:

```sh
memi write --scope retrieval-demo --wait 5s 'A car is parked in the garage.'
memi recall --scope retrieval-demo --mode keyword 'car'
memi recall --scope retrieval-demo --mode semantic 'automobile'
memi recall --scope retrieval-demo --explain 'automobile'
```

A blank query lists recent matching memories instead. In other cases, ranking
only returns candidates found by the selected signals: pinning or marking a
memory important does not make an otherwise unrelated memory appear.

## Ranking and usage

Keyword and hybrid ranking score the strength of the evidence, not the
position relative to the best candidate. Keyword evidence is squared query-term
coverage; word and stem variants count once, and literal identifiers get
extra weight. Exact topic and entity matches add evidence up to the remaining
lexical share. When vectors are available, hybrid reserves 30% of relevance for
the squared positive cosine similarity of the best chunk. A nonpositive cosine
alone does not qualify a hybrid result. Without vectors, the lexical signals
can use the full relevance share.

The default `[retrieval].weights` are `relevance = 0.70`, `importance = 0.15`,
`activation = 0.10`, `pinned = 0.05`. For nonblank keyword/hybrid queries,
importance, activation and pinning are scaled by relevance, so they cannot
turn weak evidence into a high score. Equal scores break by newest creation
time, then descending public ID.

Every result carries `parts`, also without `--explain`: the `keyword`,
`semantic`, `structured`, `importance`, `activation` and `pinned`
contributions, which sum to `score`; a signal that did not find the result
contributes 0. In semantic mode `score` and `parts.semantic` are the
similarity. Every result also carries `neighbours`, the summary of its
relations described in [packages](packages.md#graph).

The keyword candidate cut uses the same weighted coverage as scoring, so a
strong match cannot be displaced by BM25 alone. The reported keyword rank
orders those candidates by literal token count, then by BM25. A literal
token is a whitespace-separated query word, stripped of surrounding `,;?()"'`
and a trailing `.`, that holds a letter or digit and an inner `.`, `#`, `!`,
`@`, `/` or `:`, or starts with `-`: `--version`, `0.1.0`, `a@b` or `x/y`. It is
matched as a substring of the summary or text, ignoring ASCII case. The
full-text tokenizer still splits such words; the literal bonus supplements, but
does not replace, full-text matching.

`query`, `recall` and `context` also report `searched_scopes` and `warnings`;
see [Records](records.md).

Activation decays from creation and is reinforced by explicit `used` marks.
Edits and `get` accesses do not reinforce it. It only changes ranking; memi does not
expire or delete a memory because it was not used. Recall records appearances,
but they do not count toward activation unless `[retrieval].recall_counts_as_use`
is enabled. Use `memi maintenance used <id>` after a memory actually helped. `--no-touch`
suppresses usage recording, and `recall --explain` records no usage either.

The `explain` field on a result shows its keyword rank and score; semantic
rank, similarity and best chunk; matched topics and entities; fused relevance;
ranking weights; and the contributions of importance, activation and pinning.
Activation includes its unweighted value, the number of counted uses (creation,
explicit uses and opt-in recall appearances), and the last of those timestamps.
A missing signal's rank is `null`. `matched_by` names the contributing signals
on a result even without `--explain`.

## Standing and task briefings

Use `context` without a query for standing knowledge: pins, then insights,
then important recent memories. With a task query, it uses passive recall
instead. The best fitting match comes first, different matching scopes get a
turn before repeats, and an unrelated pin does not get a place just for being
pinned. Only the cited lines in `text` spend the character budget. An oversized
line is skipped, not cut; `used_chars` counts the returned text and `truncated`
reports any lines omitted for budget. The recall page limit does not apply to
briefings. Briefings do not record usage.

## Degradation and re-embedding

Writes make new text visible to keyword recall immediately; vectors arrive in
the background. `--wait` explicitly waits for a write's embedding; without an
embedding endpoint it returns at once and reports `disabled`.

Hybrid recall gives query embedding up to `[retrieval].semantic_budget_ms`
(default 3000 ms). It still answers from keyword and structured signals when
semantic search cannot run. Inspect `degraded` for the semantic reason:
`not_configured`, `endpoint_unavailable`, `endpoint_timeout` or `circuit_open`.
The JSON CLI also warns on stderr unless `--quiet`; piping stdout to a JSON
reader does not hide a fallback. A query budget expiry reports its budget in
`degraded[].message`. For `circuit_open`, `degraded[].retry_after_ms` says when
another query can try again, not that any retry is scheduled.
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

## Relationship follow-ups

Ordinary recall does not expand through the graph. Use `--related` (MCP
`memory_recall` with `related: true`) when a direct hit is useful but you want
IDs for follow-up. For example, a service manual and an event written in
unrelated words may both mention `host:node1`, even through different aliases.

```sh
memi --no-touch recall --scope demo --scope shared --mode keyword --limit 1 'service manual'
memi --no-touch recall --scope demo --scope shared --mode keyword --limit 1 --related 'service manual'
```

Each hit then has `leads`: up to five distinct IDs with scopes and reasons.
Direct links come before shared entities, newest then descending ID within a
category. `leads_truncated` indicates more eligible leads. These are one-step
pointers, not additional answers: no rank, score, direct limit, usage count or
stored link changes. A shared mention is not a typed relationship or proof of
relevance. Both endpoints must be live and eligible in the searched scopes;
future or ended links and links relying on unavailable evidence do not qualify.

Explicit qualifications are different. With a matching rule and an authored
incoming `elaborates` link, or a `contradicts` link in either direction, recall
and task context warn with both IDs and the relation, even without `--related`.
Context includes a qualification's summary and citation after the direct
matches if it fits and is not already cited. Otherwise it sets `truncated` and
keeps the warning outside the Markdown budget. Neither relation changes the
lifecycle state or decides which claim is correct. See
[Relations](packages.md#relations) for when to use a link or supersession.

## Compare two builds

1. Make a private, disposable `MEMI_HOME` outside the repository. Run only a
   test-owned server, with no inherited `MEMI_*` overrides or real service
   endpoints. Seed a small synthetic sample once; keep its IDs and reuse the
   unchanged store for both builds. Include facts, competing pins or shared
   words, and a superseded fact with its live replacement. Stop the first server
   before starting the second. Use each build's binary for both server and CLI.
2. Before searching, write down the expected and forbidden IDs per question,
   including stale IDs and a question with no answer. Include a task that needs
   facts from more than one scope and a task where the budget cannot fit all the
   relevant lines. Record the scope policy, default and explicit selectors,
   ranking weights, retrieval mode, limits and context budget. Hold these fixed.
   Use the same evaluation time with a test clock, or record both run times and
   keep them close enough that decay and expiry do not confound the comparison.
3. Run passive probes. For example, seed `demo` with a current staging Postgres
   fact and `shared` with a staging deployment rule. Leave `global` empty to
   check discovery, and choose a no-answer question absent from your sample:

```sh
memi --no-touch recall --mode keyword --limit 3 'Which Postgres version runs on staging?'
memi --no-touch recall --scope demo --scope shared --mode keyword --limit 3 'Which Postgres version runs on staging?'
memi --no-touch recall --scope demo --scope shared --limit 3 'favourite pizza topping'
memi --no-touch context --scope demo --scope shared --query 'staging' --budget 160
```

4. Repeat with the same model, dimensions, and embedded coverage if testing
   semantic search. Wait for the sample's embeddings before taking results.
   If there is no endpoint, compare keyword runs separately from degraded
   hybrid runs. Check `degraded` and any error before treating an empty result
   as a miss. Keep timeouts, disabled signals and truncation separate from
   ranking failures. Use `--explain` to inspect unexpected scores, without
   touching usage, and compare `searched_scopes` before attributing a miss to
   ranking.

Use a report like this; keep one row per case and build. List the actual IDs in
rank or briefing order, and mark whether the first hit and the top three contain
an expected answer. Record `n/a` for measurements that do not apply.

```text
Build / evaluation time:
Store schema / fixture / allowed scopes / default:
Weights / model and embedded coverage / mode / limit / context budget:
Case | expected IDs | forbidden IDs | first hit | top three | stale hits | no-answer outcome | briefing IDs / expected coverage | truncated / used_chars | degraded reason / error
Regressions and explanations:
```

Read `text` and `items` together to check which cited lines fit. A no-answer
case should not claim a match merely because some memory ranked first. Keep the
reports and sample outside the repository.
