# Querying and views

`recall` ranks candidates by relevance and may leave records out. `query` answers an exact question: it returns every matching record, in a stable order, a page at a time. It needs no embedding endpoint and never reinforces anything. `catalog` shows what you can ask and `write` changes records; see the [migration guide](migration.md) if you are upgrading from the old command names.

The examples below run against an empty store with the starter [`commitments` package](packages/commitments.json) bound to the `personal` scope. They are tested.

```sh
memi package apply --in docs/packages/commitments.json
memi package bind commitments personal
memi write --scope personal --type commitment --fields '{"responsible":"person:me","beneficiary":"person:alex","due":"2027-01-08"}' "Review the proposal"
memi write --scope personal --type commitment --fields '{"responsible":"person:me","beneficiary":"person:alex","due":"2027-01-02","status":"waiting"}' "Send the notes"
memi write --scope personal --type commitment --fields '{"beneficiary":"person:alex"}' "A promise with no responsible"
```

## Discover first

`catalog --scope S --search TEXT` lists the packages, types, kinds and views that match, with each type's fields, accepted values and defaults and each view's parameters. Narrow it with `--package`, `--type` or `--view`. `catalog --scopes` lists the scopes with live memories. The catalog is authoritative for what is active in a scope; a package that is not bound there is not shown.

```sh
memi catalog --scope personal --search commitment
memi catalog --scope personal --view commitments.by-person
```

## Exact queries

Ordinary filters (`--kind`, `--entity`, `--topic`, `--state`, `--text-contains`, `--unconsolidated`, `--order newest|oldest|last_used`, `--limit`, `--cursor`) work as before. A query may also name a `--type` and add typed conditions with `--where '{"field":F,"op":OP,"value":V}'` (repeatable, all must hold). Operators are `eq`, `ne`, `in`, `not_in`, `lt`, `lte`, `gt`, `gte` and `exists` (`true` or `false`). Values are checked against the field's type: an undeclared field, a wrong type, an invalid enum value, a non-array for `in` or an unknown operator fails with `invalid_argument` rather than widening the result. A record that has no value for a field only satisfies `exists:false`.

`--order-by FIELD[:desc]` orders by one declared field: numbers numerically, dates by calendar, datetimes by instant, entities by canonical key, booleans false before true, strings and enums by exact text. Missing values come last in both directions and ties break by ascending ID. The same flags are the JSON of `memory_query`; `--in FILE` (or `-`) reads the whole query as JSON.

`--validation untyped|complete|incomplete` separates ordinary notes from typed records that are complete or have validation issues.

```sh
memi query --scope personal --type commitment --where '{"field":"status","op":"not_in","value":["done","cancelled"]}' --order-by due
memi query --scope personal --type commitment --order-by due:desc --limit 1
memi query --scope personal --validation incomplete
```

Every row carries `id`, `scope`, `version` and `validation`, so a row is enough to patch the record with `memi write --id ID --expected-version N`. A `next_cursor` is opaque and is bound to the question that produced it (the filters, order, searched scopes, policy and the type and view revisions); reusing it for a different question fails with `invalid_argument` and you restart paging.

## Views

A view is a named, parameterized query defined in a package (`commitments.by-person`) or saved locally in one scope (`local.NAME`). A view fixes its own filters, order and type; only `--scope`, `--limit`, `--cursor` and `--parameters` may accompany it. Parameters fill value positions only. A package view runs in the scopes you name that the package is bound to; a scope without the package does not take part, and an empty intersection returns nothing.

```sh
memi query --scope personal --view commitments.by-person --parameters '{"person":"person:alex"}' --limit 1
```

Save a local view in one existing literal scope. It uses the same shape as a package view, plus its `name`; changing or removing it needs its current `expected_version`.

```sh
cat > follow-up.json <<'JSON'
{"name":"local.follow-up","description":"Promises still open or waiting",
 "query":{"type":"commitment","where":[{"field":"status","op":"in","value":["open","waiting"]}],
          "order_by":{"field":"due","direction":"asc"}}}
JSON
memi view save --scope personal --in follow-up.json
memi query --scope personal --view local.follow-up
memi view remove --scope personal local.follow-up --expected-version 1
```

A local view is data owned by its scope and readable by whoever may read the scope; it is not a private per-person setting and it does not grant access. A wildcard scope is refused for a local view because the same name may mean different things in different scopes.
