# Query and views

`recall` returns the best matches and may leave records out. `query` returns every record that matches, in a fixed order, page by page. It needs no embedding service and records no use.

The examples start with an empty store and the starter package [`commitments`](../packages/commitments.toml), for promises between people:

<!-- tested: saved-json-view -->
```sh
memi package apply --in docs/packages/commitments.toml
memi package bind commitments personal
memi write --scope personal --type commitment --fields '{"responsible":"person:me","beneficiary":"person:alex","due":"2027-01-08"}' "Review the proposal"
memi write --scope personal --type commitment --fields '{"responsible":"person:me","beneficiary":"person:alex","due":"2027-01-02","status":"waiting"}' "Send the notes"
memi write --scope personal --type commitment --fields '{"beneficiary":"person:alex"}' "A promise with no responsible"
```

## See what you can ask

```sh
memi catalog --scope personal --search commitment
memi catalog --scope personal --view commitments.by-person
```

`catalog --scope S --search TEXT` lists the packages, types, kinds and views that match: the fields of a type with their values and defaults, and the parameters of a view. `--package`, `--type` and `--view` narrow it. `catalog --scopes` lists the scopes with live records. What is not in the catalog of a scope is not active there.

## Conditions

```sh
memi query --scope personal --type commitment --where '{"field":"status","op":"not_in","value":["done","cancelled"]}' --order-by due
memi query --scope personal --type commitment --order-by due:desc --limit 1
memi query --scope personal --validation incomplete
```

| Option | Finds or does |
| --- | --- |
| `--kind`, `--topic`, `--entity`, `--entity-type`, `--state` | Records with this value |
| `--text-contains` | Records with these characters in the summary or the text; with a type, in the text made from its fields too. `A` and `a` are the same, but `Ä` and `ä` are not. |
| `--unconsolidated` | Records that are not marked as consolidated, except insights |
| `--validation` | `untyped`, `complete` or `incomplete` records |
| `--type` | Records of this type. `--where` and `--order-by` need it. |
| `--where` | A condition on a field, as JSON. Repeat it; all must be true. |
| `--order` | `newest`, `oldest` or `last_used` |
| `--order-by FIELD`, `FIELD:desc` | Order by a field |
| `--limit`, `--cursor` | One page, and the next one |
| `--in FILE`, `--in -` | The whole query as JSON, with the names of `memory_query` |

Find OKF references by source and page type, for example `memi --text query --scope reading --managed-source handbook --topic okf:Metric`. The title, place, optional author's description, and your summary are searchable; the source body is not. Compact query and recall rows and briefings show `[outdated]` beside any flagged core reference title, whether or not a source manages it. The marker does not hide the reference or change its title. In JSON, query, recall and briefing items include `outdated: true` when the reference summary needs review and omit it otherwise; the stored flag remains `fields.outdated`. See [Sync and review OKF references](records.md#sync-and-review-okf-references).

### Fields

- The operators are `eq`, `ne`, `in`, `not_in`, `lt`, `lte`, `gt`, `gte` and `exists` (`true` or `false`).
- A wrong question fails with `invalid_argument` instead of finding too much: a field the type does not have, a wrong sort of value, a value outside an enum, no list for `in`, an unknown operator.
- A record without a value for the field matches only `exists` `false`.
- Order: numbers by size, dates by calendar, times by moment, entities by key, `false` before `true`, texts and enums by their characters. Records without a value come last in both directions. Equal ones are ordered by ID, ascending in both directions.

### Pages

Each row has `id`, `scope`, `version` and `validation`. That is enough to change it: `memi write --id ID --expected-version N`.

`next_cursor` leads to the next page. It belongs to its question: filters, order, scopes, policy and the versions of type and view. With another question it fails with `invalid_argument`; start again without it.

## Views

A view is a saved question with a name. A package can bring views (`commitments.by-person`), and you can save your own in a scope (`local.NAME`).

```sh
memi query --scope personal --view commitments.by-person --parameters '{"person":"person:alex"}' --limit 1
```

- A declarative view has its own filters, order and type. You may add only `--scope`, `--privacy`, `--limit`, `--cursor` and `--parameters`. Parameters fill in values, nothing else.
- A package view runs only in selected scopes where the package is bound.
- If the view doesn't exist or no selected scope is eligible, `query` returns `not_found` instead of an empty page. Check `--scope`, or `--privacy` if the task needs a higher level.
- A [computed view](lua.md#save-a-program) uses read-only Lua and returns a JSON `value` instead of rows. It does not accept `--limit` or `--cursor`.

### Your own view

<!-- tested: saved-json-view -->
```sh
cat > follow-up.json <<'JSON'
{"name":"follow-up","description":"Promises still open or waiting",
 "query":{"type":"commitment","where":[{"field":"status","op":"in","value":["open","waiting"]}],
          "order_by":{"field":"due","direction":"asc"}}}
JSON
memi saved add follow-up.json --scope personal
memi query --scope personal --view local.follow-up
memi saved show local.follow-up --scope personal > retrieved.json
memi saved remove local.follow-up --scope personal --expected-version 1
```

- It has the form of a package view, plus an unprefixed `name`. Use `local.NAME` to refer to it after adding it. To change or remove it, pass its current `--expected-version`.
- It belongs to one scope that exists, not to a pattern, because the same name may mean something else in another scope.
- Whoever may read the scope may read the view. It is not private, and it gives nobody access.
