# embedding-pipeline Delta

## MODIFIED Requirements

### Requirement: Embedding status reports coverage

`embeddings status` SHALL report:
- the configured model, dimension and endpoint;
- the counts of embedded, pending and failed memories, not counting forgotten memories;
- the last error;
- the endpoint's circuit state;
- the state of the server's embedding worker: `running`, `idle`, `backoff` or `disabled`.

#### Scenario: Status after failures
- **WHEN** 10 memories are embedded, 2 are pending and 1 failed
- **THEN** `memi embeddings status` reports those counts, with the failure's error

#### Scenario: Forgotten memories are not covered
- **WHEN** 5 memories are embedded, 2 of them are then forgotten, and `memi embeddings status` and `memi server status` run
- **THEN** both report 3 embedded memories, and `memi stats` reports `embedding.embedded` 3 and `states.forgotten` 2
