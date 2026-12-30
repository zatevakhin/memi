## MODIFIED Requirements

### Requirement: The status of the server is in sight

Home SHALL say in words whether the server runs and for how long, how the embeddings are, and the version and size of the store, in sight without scrolling on a desktop and on a phone. A problem SHALL stand out and say what is wrong and, as far as the server reports it, since when. That the section opens the details SHALL be visible without hovering. The header of every page SHALL say when the page is disconnected or the server reports a problem, and nothing otherwise.

#### Scenario: All is well
- **WHEN** a user opens Home while the server runs and every record is embedded
- **THEN** Home says how long the server has run and that the embeddings are up to date, and the header shows nothing

#### Scenario: The embedding endpoint is down
- **WHEN** the HTTP embedding endpoint does not answer
- **THEN** Home says so, how many records wait and when an embedding last succeeded, and the header of every page says `Embeddings down` and opens the details

#### Scenario: Embeddings are switched off
- **WHEN** no embedding provider is configured
- **THEN** Home says that embeddings are switched off, and the header shows nothing

## ADDED Requirements

### Requirement: Show the actual execution device

The existing Home status and server details SHALL distinguish provider, model state and indexing progress. For local inference identify local llama.cpp and show the actual device, backend and reported device name, including a visible warning and reason when automatic selection falls back to CPU. Distinguish idle unloading, preparation, reindexing and failure. Do not equate absence of an endpoint with disabled search or infer hardware for HTTP. Reading status SHALL NOT load the model.

#### Scenario: Accelerator to CPU fallback
- **WHEN** a local model initially runs on Vulkan or Metal and then falls back to CPU
- **THEN** the UI changes from the reported GPU and backend to `CPU` with a warning and reason, preserving the model, dimensions and coverage in details

#### Scenario: Loading is not a broken endpoint
- **WHEN** the local model is downloading, loading, unloaded or failed
- **THEN** the UI names the reported state, shows an actionable error only on failure, and an idle model is not reported as disabled or disconnected; while downloading or loading, counts include retained vectors only for a potentially reusable local index, without claiming a rebuild or usable semantic results

### Requirement: Off means no unusable semantic controls

With embeddings disabled the UI SHALL hide semantic-only choices and Map navigation, including command search. A direct Map URL SHALL explain that embeddings are disabled. Keep ordinary Search, Context, Graph, records and structured views usable. Base visibility on the running server's provider, not the client build or whether a model is currently resident.

#### Scenario: Intentional keyword-only deployment
- **WHEN** a user opens a store with no configured provider, including one with vectors left from an earlier configuration
- **THEN** no semantic-only action is offered, the Map URL explains how to enable embeddings and ordinary search and graph navigation still work

#### Scenario: Temporary unavailability is not off
- **WHEN** a configured provider is reloading or reindexing
- **THEN** Map remains discoverable, shows only usable current vectors or an explanation, and Search describes any fallback rather than hiding the configured feature
