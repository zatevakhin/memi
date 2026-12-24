# Deviations

## DEV-1: The look is not agreed on in between
- Ref: tasks.md 2.1
- Planned: Agree on the look with the owner, on the test stores.
- Implemented: The look is decided on the test stores. The owner reviews once, when the change is complete.
- Why: The owner's decision.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted by the owner in the final review of the UI.

## DEV-2: The new UI replaced the old one before all pages existed
- Ref: design.md "Order of work", tasks.md 2.2 and 4.2
- Planned: The SvelteKit UI replaces `web/ui` in one step, with every page; `GET /ui/api/events` is removed at completion.
- Implemented: Foundation, Home and Graph replaced `web/ui`, and `events` was removed. Search, Views with the type tables, the definitions and the entity page followed, then Map, Context and Activity. All pages exist now.
- Why: The later pages were built on the same foundation. Nothing was released in between.
- Contradicts a requirement or design decision: no
- Status: resolved
- Ruling: resolved, and accepted by the owner in the final review of the UI. All pages exist.

## DEV-3: Titles and entity keys in the UI's reads
- Ref: memory-ui / The overview read describes the groups of a store, The entities read orders entities by use, Activity events are recognisable changes
- Planned: Members and events carry the stored summary; entities are found by type, match and scope.
- Implemented: Typed records without a written summary also carry their fields and authored text, and `entities` takes `keys`. Spec and design are changed accordingly.
- Why: The stored summary of such a record is its rendering, which is unreadable as a title. The panel and the Graph need the names of entities they know only by key.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted by the owner in the final review of the UI.

## DEV-4: Six more reads for Search, the tables and the entity page
- Ref: design.md "Reads"; memory-ui / The UI serves a read-only HTTP API
- Planned: The pages use `query`, `recall`, `graph` and the reads of section 1.
- Implemented: `records`, `search`, `tally`, `failed`, `changes` and `relations`, with requirements and tests. For them `QueryRequest` has an internal `by_change`, `recall` runs through `recall_narrowed` with an empty `Narrow`, and `src/ops/graph.rs` has `relations_of`. Spec and design are changed accordingly.
- Why: `query` cannot order by the last change or count, `recall` cannot filter by type or field, `graph` stops at 100 nodes and the feed cannot be read for one entity. New parameters there would change the CLI and MCP.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted by the owner in the final review of the UI.

## DEV-5: Activity can be limited by type
- Ref: memory-ui / The activity read filters before it counts; design.md "Reads"
- Planned: `GET /ui/api/activity` filters by kind of event and scope.
- Implemented: It also takes `type` and `untyped`, and `technical=true` adds the engine's own events to named kinds. Spec and design are changed accordingly, with tests in `tests/ui_reads.rs`.
- Why: The last 200 events of one type cannot be found among the last 200 of all.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted by the owner in the final review of the UI.

## DEV-6: The page itself notices a gap after a break
- Ref: memory-ui / Activity opens with recent events, scenario Activity recovers from a long break
- Planned: The page resumes with `Last-Event-ID`, and an expired cursor marks the gap.
- Implemented: The page opens a new stream after a break and compares its first frame with what it has. Where they meet, the list goes on; where they do not, it is replaced and the page says that changes may be missing.
- Why: A browser cannot send `Last-Event-ID` on a new `EventSource`, and its own retry gives up after an HTTP error such as a proxy's 502. This also finds the gap when more than 200 events happened and the cursor is still retained.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted by the owner in the final review of the UI.

## DEV-7: Plain dates in date-time fields can be off by a day in the filter
- Ref: memory-ui / Date-times are in the reader's zone
- Planned: Date-times are shown, typed and filtered in the reader's time zone.
- Implemented: A value at exactly midnight UTC is shown as its date, because that is how a date without a time is stored. The filter compares it as the moment it is. West of UTC that moment lies on the day before, so there a filter from or up to a day can miss or include such a date by one day.
- Why: The store does not say whether midnight UTC was meant as a time or as a day.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted by the owner in the final review of the UI.

## DEV-8: Regions of the Map are no longer named after a scope
- Ref: design.md "Map"; memory-ui / Map names regions in words people wrote
- Planned: A region without a telling word is called by the scope most of its records are in.
- Implemented: It has no name. Words with digits or underscores, options, addresses and the keys of entities are left out as well.
- Why: A scope name is an identifier, not something the records say. The Map can be coloured by scope instead.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted by the owner in the final review of the UI.

## DEV-9: The status of the server is back
- Ref: proposal.md; memory-ui / The status of the server is in sight
- Planned: The status of the old Overview was dropped without a replacement.
- Implemented: Home, the header and a panel show it, with requirements and tests. For embeddings that fail, the UI says when one last succeeded.
- Why: The owner needs it. The engine does not report when failures began, only the last success since the server started.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted by the owner in the final review of the UI.

## DEV-10: What is not current is set apart, and `graph` changes its order
- Ref: proposal.md "Non-goals"; memory-ui / Graph leads from a type to its neighbours, Map names regions in words people wrote
- Planned: Neighbours of every state stand together, the Map shows every state and says how many records are not live, and no shared operation changes.
- Implemented: `graph` returns live neighbours first in the CLI, MCP and UI, the Graph has one node for each other state, the Map hides them until asked, and Home counts them. Spec and design are changed accordingly.
- Why: The owner found expired and superseded records among the current ones, and these only grow. Without the order, the limit of 100 nodes would cut current records.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted by the owner in the final review of the UI.

## DEV-11: The overview lists every group
- Ref: design.md "Reads"; memory-ui / The overview read describes the groups of a store
- Planned: Its lists are cut at 40 groups and topics and 100 scopes, and give their total.
- Implemented: Every type, kind, entity type, topic and scope is listed. Only pairs of topics are cut. `entities` pages in the order of the overview's members.
- Why: What was cut could not be reached, and the panel of an entity type showed eight entities under a larger number.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted by the owner in the final review of the UI.

## DEV-12: Requirements of the old UI were still in the spec
- Ref: memory-ui / A view runs the same question as an agent, Tables and details retain context, The map API returns label terms for each row, the requirements about Map labels
- Planned: The delta replaces everything that describes the old UI.
- Implemented: It had left these requirements as they were. When the change was archived they were rewritten or removed, so that the spec says what the UI does. The new view page does not show the equivalent `memory_query` JSON, the searched scopes, the warnings and the revision, and the panel does not show the revision of the definition or the engine's rendering of the fields, as the old requirements asked. No code was changed.
- Why: The specs must not contradict each other or promise what the UI does not have.
- Contradicts a requirement or design decision: no, the requirements were changed
- Status: resolved
- Ruling: resolved while archiving, after the review in which the owner accepted the others.
