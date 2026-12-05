# memory-events Specification

## Purpose

Defines memi's durable change feed: a sequence-numbered log of every change, readable from a cursor
and followable with a bound. It lets watchers and schedulers in other processes
react to memory changes, for example to start a consolidation after a number of new memories.

## ADDED Requirements

### Requirement: Every change appends an event atomically

Every operation that changes stored state SHALL append its events in the same transaction as the change. A committed change SHALL always have its events, and a rolled-back change SHALL have none. Each event SHALL get a sequence number, `seq`, greater than that of every event committed before it.

#### Scenario: Remember emits one event
- **WHEN** `memi remember "x"` succeeds
- **THEN** `memi events --since <previous-last-seq>` returns exactly one `memory.created` event carrying the new memory's ID and scope

#### Scenario: Rejected write emits nothing
- **WHEN** `memi consolidate` fails because a source is unknown
- **THEN** no event is appended

### Requirement: Events carry identifiers, not content

An event SHALL have `seq`, `time`, `kind`, `scope`, the affected memory, link or source IDs, and a small `data` object: counts, states, reasons, relation names, error codes. Events SHALL never contain memory text, summaries, topics, entities or metadata.

#### Scenario: No content in events
- **WHEN** a memory with the text "zebra-canary-42" is remembered, updated and forgotten
- **THEN** none of the three events contains "zebra-canary-42"

### Requirement: Event kinds cover the memory lifecycle

memi SHALL emit these kinds:
- `memory.created`, `memory.updated`, `memory.superseded`, `memory.invalidated`, `memory.restored`, `memory.forgotten`, `memory.purged`, `memory.near_duplicate`;
- `insight.created`, with the IDs it was derived from;
- `link.added`, `link.removed`;
- `embedding.completed`, `embedding.failed`, `embedding.reindexed`;
- `source.synced`, `import.completed`.

Usage changes (access, use, recall) SHALL emit no events.

#### Scenario: Consolidation event
- **WHEN** three memories are consolidated into an insight
- **THEN** an `insight.created` event carries the insight's ID and `data.derived_from` with the three source IDs

#### Scenario: Embedding completion
- **WHEN** the worker embeds a batch of memories
- **THEN** an `embedding.completed` event lists their IDs and the model

### Requirement: Events are read from a cursor

`events` SHALL return the events whose `seq` is greater than `since`, in ascending `seq` order; without `since`, from the oldest kept event. Up to `limit` events are returned (1 to 1000, default 100), optionally filtered by kind and scope. The result SHALL carry `next_since`, the cursor for the next call. Reading events SHALL never change them.

#### Scenario: Paging through the feed
- **WHEN** 150 events exist and `memi events --since 0` runs, then runs again with the returned `next_since`
- **THEN** the first call returns events 1 to 100, and the second returns 101 to 150 with `next_since` 150

#### Scenario: Kind filter
- **WHEN** `memi events --kind memory.created` runs
- **THEN** every returned event has kind `memory.created`, and `next_since` still advances past the events that did not match

### Requirement: Following the feed is bounded

`events --follow` SHALL stream matching events as NDJSON lines, each within 1 second of its commit, whichever client or background task made the change. It SHALL stop at `--timeout` (default 120 seconds; `0` means no bound) or when `--until-count` events have matched. It SHALL then print a final `done` line with `next_since` and its `reason`.

#### Scenario: Wait for ten new memories
- **WHEN** `memi events --follow --kind memory.created --until-count 10 --timeout 600` runs while another client remembers 10 memories
- **THEN** the stream prints 10 event lines and a `done` line with reason `count`, and memi exits 0

#### Scenario: Events arrive promptly
- **WHEN** `memi events --follow --timeout 30` is running and another client remembers a memory
- **THEN** the follower prints the `memory.created` event within 1 second of the remember command's exit

#### Scenario: Count not reached in time
- **WHEN** the same command sees only 3 matching events before its timeout
- **THEN** it prints the 3 events and a `done` line with reason `timeout`, and memi exits 4

#### Scenario: Time window without a count
- **WHEN** `memi events --follow --timeout 5` runs and its window ends
- **THEN** it prints a `done` line with reason `timeout`, and memi exits 0

### Requirement: Old events are pruned and expired cursors are reported

memi SHALL keep events for a retention window: 30 days and at most 100,000 events by default, both configurable. It SHALL prune older events in the background. Reading from a cursor that is older than the oldest kept event SHALL fail with `cursor_expired` and report `oldest_seq`, rather than silently skipping events.

#### Scenario: Expired cursor
- **WHEN** events up to `seq` 500 were pruned and `memi events --since 10` runs
- **THEN** memi exits 3 with error code `cursor_expired` and `oldest_seq` 501

#### Scenario: No cursor starts at the oldest kept event
- **WHEN** events up to `seq` 500 were pruned and `memi events` runs without `--since`
- **THEN** memi exits 0, and the first returned event has `seq` 501
