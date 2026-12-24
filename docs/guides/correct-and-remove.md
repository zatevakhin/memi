# Correct or remove a memory

At the end, your agent no longer finds the wrong sentence.

The easiest way is to tell your agent: "That is old. The shop runs on Postgres 16 now. Correct it in memi." It can replace memories. Removing them is for you, in the terminal, unless you give the agent the [profile](../reference/mcp.md#profiles) `admin`. The page in the browser only shows them.

## Find it

Say this is in the memory:

<!-- tested -->
```sh
memi write --scope project:teashop --kind fact 'The shop runs on Postgres 15.'
memi recall --text 'Postgres'
```

The long number at the start of a line is the ID. Put it where the commands below say `ID`.

## Something has changed: replace it

<!-- tested -->
```sh
memi write --supersede ID 'The shop runs on Postgres 16.'
```

Searches now find only the new sentence. It has an ID of its own. The old one is kept as `superseded`, so you can still see what it said.

## It is wrong, and nothing replaces it: invalidate it

<!-- tested -->
```sh
memi maintenance invalidate ID --reason 'This was a guess.'
```

`memi maintenance restore ID` takes that back.

## It should be gone: forget it, then purge it

Forgetting hides a memory from searches. `memi query --scope '*' --state forgotten` still lists it, and `memi maintenance restore ID` brings it back.

<!-- tested -->
```sh
memi maintenance forget ID
```

Purging deletes a forgotten memory for good:

<!-- tested -->
```sh
memi maintenance purge ID --yes
```

This deletes this one memory with its history, and nothing else on your computer.

## It was a password or a key

**Change the password or key first**, in the place where you use it. Then the old one opens nothing any more, wherever it is still written down.

**Then delete the memory**, this time with `--vacuum`:

<!-- tested: secret -->
```sh
memi maintenance forget ID
memi maintenance purge ID --yes --vacuum
```

`--vacuum` cleans memi's own database, so that nothing of this memory stays in it. It cleans only this database: it does not search your computer, and it changes no other file.

**Look at the replaced memories.** If this memory replaced an older one, the older one is still there. This lists all replaced ones:

<!-- tested: secret -->
```sh
memi query --scope '*' --state superseded --text
```

If the password is in one of them, delete that one in the same way.

**Replace your backups.** A backup from before still has the password in it. [Make a new one](back-up-and-import.md#make-a-copy), then delete the old files.
