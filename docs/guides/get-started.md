# Get memi running

At the end, memi runs on your machine, holds its first memory, and you see it in your browser.

## 1. Install

You need Linux or macOS, [Rust](https://rustup.rs) 1.89.0 or later, and a C compiler.

```sh
cargo install memi --locked
```

You can also use [Docker](../reference/server.md#docker) or [NixOS](../reference/server.md#nixos).

## 2. Start

<!-- tested -->
```sh
memi server start --ui
```

This starts the memi server in the background. It answers with one long line that begins with `{"ok":true,"outcome":"started"`. `--ui` turns on the page for your browser. Only your own machine can reach it. It has no login, and it only shows things: it cannot change them.

## 3. Write something and find it

<!-- tested -->
```sh
memi write --kind preference 'Small commits: one change per commit.'
memi recall --text 'commits'
```

The second command shows your sentence with its ID. The line `degraded: semantic: not_configured` is normal: memi searches by words until you set up [search by meaning](search-by-meaning.md).

## 4. Look at it

Open <http://127.0.0.1:3040>. Your sentence is on the page. From now on, this page shows what your agents remember.

Next: [connect your agent](connect-your-agent.md).

## Look around with made-up data

No agent at hand? The repository has a small invented world: Robin, who builds an online tea shop and a dinner app with four agents. In a checkout of [the repository](https://github.com/zatevakhin/memi), copy this as a whole:

<!-- tested: demo -->
```sh
env -i PATH="$PATH" MEMI_HOME="$(mktemp -d)" sh -ec '
  trap "memi server stop" EXIT
  memi server start --ui --http-port 3041
  memi import --in docs/demo/memories.jsonl
  memi exec --in docs/demo/changes.txt
  echo "Open http://127.0.0.1:3041 and press Enter here when you are done."
  read -r enter
'
```

This starts a second memi with a temporary folder. It ignores your settings, so your own memories stay as they are. If a line fails, it stops there.

Open <http://127.0.0.1:3041>. Try the search `payment`, or the Graph.

### What the demo is made of

Plain sentences need no preparation. For promises, birthdays and machines, the demo also uses four ready-made packages. A package is a small file that tells memi which fields and names there are.

| Package | What it adds | Used in the scopes |
| --- | --- | --- |
| [`software`](../packages/software.toml) | Names for repositories, pull requests, services and agents, and how they belong together | all |
| [`commitments`](../packages/commitments.toml) | Promises: who owes what to whom, and until when. Its view `open-promises` lists the open ones, the earliest first. | `project:*` (every project), `personal` |
| [`personal`](../packages/personal.toml) | Birthdays, and things you mean to do | `personal` |
| [`infrastructure`](../packages/infrastructure.toml) | Machines: what each is for, how to reach it and what needs your yes | `homelab` |

You can have the same structure in your own memory, without the made-up memories. The names of the scopes come from the demo: open [`docs/packages/demo.txt`](../packages/demo.txt) and put your own into the lines with `package bind`. Then run this in the checkout:

<!-- tested: structure -->
```sh
cd docs/packages
memi exec --in demo.txt
```

Your memories stay as they are. Running it again changes nothing. [Add structure](add-structure.md) shows how to write a package of your own.
