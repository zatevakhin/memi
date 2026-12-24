# Retrieval

Use `memi recall` for a question or a phrase. Use [`memi query`](query.md) to list every record that matches exact conditions. These examples need a running server with an [embedding service](embeddings.md):

```sh
memi write --scope retrieval-demo --wait 5s 'A car is parked in the garage.'
memi recall --scope retrieval-demo --mode keyword 'car'
memi recall --scope retrieval-demo --mode semantic 'automobile'
memi recall --scope retrieval-demo --explain 'automobile'
```

## Which scopes are searched

| You give | `recall` searches | `context` searches |
| --- | --- | --- |
| Nothing | Every scope the server allows | The same |
| A default scope (`MEMI_SCOPE`, the settings or a profile) | That scope and `global` | That scope only |
| `--scope`, once or more | These scopes | The same |
| `--scope 'fleet:*'` | Every allowed scope that starts with `fleet:`, and not `global` | The same |

A default scope that is not allowed is skipped. If no scope is left, the request fails with `permission_denied`. A scope you name and may not read makes the request fail. `query`, `recall` and `context` report what they searched; see [Records](records.md#which-scopes-were-searched).

## Modes

| Mode | Finds | Order |
| --- | --- | --- |
| `hybrid` (default) | The same words, topics and entities, and the same meaning in other words | All signals together, with weights |
| `keyword` | The same words (SQLite FTS5 with BM25), topics and entities. It never asks the [embedding service](embeddings.md). | Words and names together, with weights |
| `semantic` | Records with a similar meaning | Cosine similarity of the best part of each record, without weights |

In `hybrid` and `keyword`, an empty question lists the newest records that match the filters. Otherwise a record must be found by a signal. A pin or a high importance alone never brings a record into the result.

## Ranking

A score is made of these parts. The weights are [settings](settings.md#search).

| Part | Weight | Is high when |
| --- | --- | --- |
| Relevance | 0.70 | The record fits the question |
| Importance | 0.15 | Somebody marked it as important |
| Activation | 0.10 | It is new or was used recently |
| Pinned | 0.05 | It is pinned |

In `keyword` and `hybrid`, the last three are multiplied by the relevance, so they cannot lift a weak match far. With an empty question they count in full. With equal scores the newer record comes first, then the higher ID.

### Relevance

- **Words** count by how much of the question a record covers, squared. A word and its other forms count once. Literal terms count more.
- **Names** count when the question has a topic or entity of the record, up to what the words leave free.
- **Meaning** has 30% of the relevance in `hybrid`: the squared similarity of the best part of the record. A similarity of zero or less does not bring a record in. Without vectors, words and names can use all of it.
- The keyword candidates are cut by the same measure as they are scored, so BM25 alone cannot push out a strong match. The reported keyword rank orders them by the number of literal terms, then by BM25.

A **literal term** is a word of the question such as `--version`, `0.1.0`, `a@b` or `x/y`: it has a letter or digit and one of `.`, `#`, `!`, `@`, `/` or `:` inside, or starts with `-`. Characters around it (`,;?()"'` and a last `.`) are ignored. It is searched as it is in summary and text, without regard to ASCII case, in addition to the full-text search.

### Activation

Activation fades from the time of creation and grows with each `used` mark. Changes and `get` do not raise it. It only changes the order: memi never expires or deletes a record because nobody used it.

- Run `memi maintenance used <id>` after a record really helped.
- `recall` records that a record was found. That counts only with `[retrieval] recall_counts_as_use`.
- `--no-touch` and `recall --explain` record nothing.

### What a result says

| Field | Holds |
| --- | --- |
| `score`, `parts` | The score and what makes it up: `keyword`, `semantic`, `structured`, `importance`, `activation` and `pinned`. A signal that did not find the record has 0. In `semantic` mode, `score` and `parts.semantic` are the similarity. |
| `matched_by` | The signals that found it |
| `neighbours` | A short list of its [relations](packages.md#graph) |
| `explain` (with `--explain`) | Keyword rank and score; semantic rank, similarity and best part; matched topics and entities; relevance; weights; importance, activation and pin |

In `explain`, activation comes with its value before the weight, the number of uses that count (creation, `used` marks, and recalls if turned on) and the time of the last one. A signal that is missing has the rank `null`.

## Briefings

`context` returns text that an agent can read at once.

- **Without a question** it holds what is always useful: pinned records, then insights, then important records of the last 30 days. Anything else is not in it. A pinned record is missing only if it does not fit or its evidence is in doubt.
- **With a question** it holds the best matches. The best one that fits comes first, and other scopes get a turn before one comes again. A pin alone earns no place here.

`--budget` is the size of `text` in characters. A line that is too long is left out, not cut. `used_chars` is the size, and `truncated` says that something did not fit. The page limit of `recall` does not apply. A briefing records no use.

## Degradation and re-embedding

A new text can be found by its words at once. Its vector follows in the background. `--wait` waits for it; without an embedding service it returns at once and says `disabled`.

`hybrid` waits up to `semantic_budget_ms` (3000) for the vector of the question. If there is none, it answers by words and names, and `degraded` says why:

| Reason | Means |
| --- | --- |
| `not_configured` | No embedding service is set |
| `endpoint_unavailable` | The service does not answer or answers with an error |
| `endpoint_timeout` | It took too long; `degraded[].message` has the limit |
| `circuit_open` | It failed several times, and memi pauses. `degraded[].retry_after_ms` says when a question can try again; nothing is tried by itself. |
| `reembedding` | The vectors are being made again; only the finished ones are searched |

The command line also warns on standard error, unless you use `--quiet`. `semantic` mode does not switch to words: it fails with `embedding_unavailable`.

After a change of the model, its dimensions or its templates, a restart makes all vectors again. If the service changed the model behind the same name, start it yourself:

```sh
memi embeddings reindex
memi wait --pending --scope retrieval-demo --timeout 5s
memi embeddings status
memi doctor
```

`embeddings status` shows how far it is. `doctor` checks the service and the length of its vectors.

## Relationship follow-ups

`recall` does not follow relations by itself. With `--related` (`related: true` in MCP) each result also has `leads`: up to five IDs that may be worth a look. A service manual and an event may both mention `host:node1`, even by different aliases, and share no word.

```sh
memi --no-touch recall --scope demo --scope shared --mode keyword --limit 1 'service manual'
memi --no-touch recall --scope demo --scope shared --mode keyword --limit 1 --related 'service manual'
```

- Each lead has its scope and a reason. Direct links come first, then shared entities; within each, the newest first, then the higher ID. `leads_truncated` says that there are more.
- Leads are one step away. They are not answers, and they change no rank, score, limit, count or link.
- A shared entity is a mention. It does not prove that two records belong together.
- Both ends must be live and in the searched scopes. Links that are over, have not begun, or rest on evidence that is gone do not count.

### Warnings about other records

`elaborates` and `contradicts` are different. When a result has an incoming `elaborates` link, or a `contradicts` link in either direction, `recall` and `context` warn with both IDs, also without `--related`.

A briefing adds the summary of the other record after the direct matches, if it fits and is not there yet. If it does not fit, `truncated` is set and the warning stays outside the text. Neither link changes a state or decides who is right. [Relations](packages.md#relations) says when to use a link and when to supersede.

## Compare two builds

This is for work on memi itself: it shows whether a change made search better or worse.

1. **Prepare.** Make a private `MEMI_HOME` outside the repository, without other `MEMI_*` variables or real services. Fill it once with a small invented sample: facts, pins or words that compete, and a superseded fact with its replacement. Keep the IDs and use the same store for both builds. Stop the first server before you start the second, and use each build's own binary for server and commands.
2. **Write down what you expect** before you search: the right and the wrong IDs for each question, also outdated ones. Include a question without an answer, a task that needs two scopes, and one where the budget is too small. Keep scopes, weights, mode, limits and budget the same. Use a test clock, or run both close together, so that decay and expiry do not differ.
3. **Ask, without recording use.** For example with a Postgres fact about staging in `demo`, a deployment rule in `shared` and an empty `global`:

```sh
memi --no-touch recall --mode keyword --limit 3 'Which Postgres version runs on staging?'
memi --no-touch recall --scope demo --scope shared --mode keyword --limit 3 'Which Postgres version runs on staging?'
memi --no-touch recall --scope demo --scope shared --limit 3 'favourite pizza topping'
memi --no-touch context --scope demo --scope shared --query 'staging' --budget 160
```

4. **Repeat with embeddings** if you test search by meaning: the same model and dimensions, all records embedded. Without a service, compare keyword runs apart from degraded hybrid runs.
5. **Read the results with care.** Look at `degraded`, errors and `searched_scopes` before you call an empty result a miss. Keep timeouts, missing signals and cut briefings apart from bad ranking. `--explain` shows where a score comes from. Read `text` and `items` together to see which lines fit. A question without an answer is not answered because some record came first.

Write one row per case and build, with the IDs in their order, and `n/a` for what does not apply. Keep the report and the sample outside the repository.

```text
Build / evaluation time:
Store schema / fixture / allowed scopes / default:
Weights / model and embedded coverage / mode / limit / context budget:
Case | expected IDs | forbidden IDs | first hit | top three | stale hits | no-answer outcome | briefing IDs / expected coverage | truncated / used_chars | degraded reason / error
Regressions and explanations:
```
