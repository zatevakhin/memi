# Ready-made packages

A package is a small file that tells memi which types, fields and views there are, so that it can keep more than plain sentences.

| Package | What it adds |
| --- | --- |
| [`commitments`](commitments.toml) | Promises: who owes what to whom, and until when. |
| [`infrastructure`](infrastructure.toml) | Machines: what each is for, how to reach it and what needs your yes. |
| [`knowhow`](knowhow.toml) | What your agents have learned: known pitfalls, decisions, and procedures with their steps. |
| [`personal`](personal.toml) | Birthdays, and things you mean to do. |
| [`software`](software.toml) | Names for repositories, pull requests, services and agents, and how they belong together. |
| [`temporary`](temporary.toml) | Opt-in temporary notes: seven days live, thirty more days before reversible forgetting, no document embeddings. |
| [`work`](work.toml) | Open tasks, and questions only you can answer. It needs `knowhow` and `software`. |

You do not need any of them, and you can take more than one.

## Get one

**1. Download the file.** Click the name of a package in the table. On the page that opens, click **Download raw file**, the arrow pointing down above the text.

**2. Give it to memi.** Open a terminal in the folder with the file. For `commitments`:

<!-- tested -->
```sh
memi package apply --in commitments.toml
memi package bind commitments personal
```

The second command says where the package applies: here in the scope `personal`, a group of memories. `'*'` instead of `personal` means everywhere.

**3. Try it.** This saves a promise and lists the open ones:

<!-- tested -->
```sh
memi write --scope personal --type commitment --fields '{"responsible":"person:me","beneficiary":"person:alex","due":"2027-03-01"}' 'Send Alex the photos'
memi query --scope personal --view commitments.open-promises --text
```

The Packages page in your browser now lists `commitments`, and your agent can use it too. Your other memories stay as they are.

## Get several at once

Two files in this folder are not packages. Each is a list of memi commands that gives memi several packages and says where to use them.

| List | What it sets up |
| --- | --- |
| [`agents.txt`](agents.txt) | One memory for several agents: what they have learned, what is open, and your machines. It uses `software`, `knowhow`, `work` and `infrastructure`. [The guide](../guides/several-agents.md) shows the whole setup. |
| [`demo.txt`](demo.txt) | What the [demo](../guides/get-started.md#what-the-demo-is-made-of) uses, without its made-up memories: promises, birthdays, machines and software work. It uses `software`, `commitments`, `personal` and `infrastructure`. |

Open the list first. The text at its top says what you have afterwards and what you may change. memi cannot remove a package again. Then, with memi running:

<!-- tested: agents -->
```sh
git clone --depth 1 https://github.com/zatevakhin/memi
cd memi/docs/packages
memi exec --in agents.txt
```

For the other list, write `demo.txt` in the last line. Your memories stay as they are, and running a list again changes nothing.

Without git, download the list and its four packages into one folder, as above, and run the last line there.

## If memi refuses a package

These files are for the newest memi. An older one refuses a package that has something it does not know yet, and says what that is. Nothing of that package is left behind. A list goes on with its other packages, and its last line then begins with `{"failed":2`, for example. [Update memi](../guides/keep-it-running.md#update) and run it again.

## More

- [Add structure](../guides/add-structure.md) shows how to write a package of your own.
- [Packages](../reference/packages.md) explains everything a file can hold.
