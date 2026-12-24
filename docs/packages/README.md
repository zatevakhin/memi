# Ready-made packages

A package is a small file that tells memi which types, fields and views there are, so that it can keep more than plain sentences.

| Package | What it adds |
| --- | --- |
| [`commitments`](commitments.toml) | Promises: who owes what to whom, and until when. |
| [`infrastructure`](infrastructure.toml) | Machines, with their system and their RAM. |
| [`personal`](personal.toml) | Birthdays, and things you mean to do. |
| [`software`](software.toml) | Names for repositories, pull requests, services and agents, and how they belong together. |

You do not need any of them, and you can take more than one.

## Get one

**1. Download the file.** Click the name of a package in the table. On the page that opens, click **Download raw file**, the arrow pointing down above the text. The link on the Packages page of your memi opens the files of the version you run, so they fit.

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

## More

- [Add structure](../guides/add-structure.md) shows how to write a package of your own.
- [Packages](../reference/packages.md) explains everything a file can hold.
- `demo.txt` is not a package. It is a list of commands for a checkout of this repository and belongs to the [demo](../guides/get-started.md#what-the-demo-is-made-of).
