# Add structure

At the end, memi answers the question "Which subscription renews next?" with a complete list in the right order.

You do not need this for normal memories. Plain sentences are fine for most things. But a search returns the best matches, and may leave something out. For a list that must be complete, a memory needs fields, such as a price and a date. A small file, called a package, tells memi which fields there are.

## 1. Describe the fields

<!-- tested -->
```sh
cat > subscriptions.toml <<'EOF'
name = "subscriptions"
description = "What I pay for again and again"

[types.subscription]
kind = "fact"
behavior = "record"
description = "A service that costs money until I cancel it"

[types.subscription.fields]
service = { type = "string", required = true }
euros = { type = "number", required = true }
renews = { type = "date", required = true }

[views.next]
description = "Subscriptions, the next one to renew first"
columns = ["service", "euros", "renews"]
query = { type = "subscription", order_by = { field = "renews", direction = "asc" } }
EOF
```

A **type** is a form with fields. A **view** is a question you want to ask again and again.

## 2. Give it to memi

<!-- tested -->
```sh
memi package apply --in subscriptions.toml
memi package bind subscriptions personal
```

The second command says where it applies: in the scope `personal`.

## 3. Fill it

Tell your agent about your subscriptions. It sees the new type and fills in the fields. By hand it looks like this:

<!-- tested -->
```sh
memi write --scope personal --type subscription \
  --fields '{"service":"Photo storage","euros":24,"renews":"2027-03-01"}'
memi write --scope personal --type subscription \
  --fields '{"service":"Newspaper","renews":"2027-02-01"}'
```

The price of the newspaper is missing. memi keeps the memory anyway and marks it as `incomplete`, so nothing gets lost.

## 4. Ask

<!-- tested -->
```sh
memi query --scope personal --view subscriptions.next --text
```

The newspaper comes first, with the line `issue: euros: a value is required`, then the photo storage. Your agent can ask the same view. In the browser it is under **Views**, where you can also pin it to Home.

## More

- **Things and connections.** Memories can also name people, projects or machines, such as `person:noor`. The Graph then shows what belongs together.
- **Ready-made packages** for promises, birthdays, machines and software work are in [`docs/packages`](../packages/README.md), with how to get one. One command gives you [all that the demo uses](get-started.md#what-the-demo-is-made-of). [Packages](../reference/packages.md) explains everything a file can hold.
- **Old notes.** An agent can add fields to memories you already have. Give it [this page](../reference/formalization.md).

![The Graph around the project Tea shop: its services, its owner and the people and agents who work on it](../images/graph.png)
