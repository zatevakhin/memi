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

The long number at the start of a line is the ID. Put it where the commands below say `ID`, and choose the one that fits.

## Something has changed: replace it

<!-- tested -->
```sh
memi write --supersede ID 'The shop runs on Postgres 16.'
```

Searches now find only the new sentence. It has an ID of its own: use that one if you change it again. The old one is kept as `superseded`, so you can still see what it said.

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

**Find every place it is in**, also replaced memories and what a memory said before:

<!-- tested: secret -->
```sh
memi export | grep -F 'the old password'
```

With `| jq -r .id` at the end, it prints only the IDs. Memories you have already forgotten are not in there; purge those too. **Delete each memory it finds**, this time with `--vacuum`:

<!-- tested: secret -->
```sh
memi maintenance forget ID
memi maintenance purge ID --yes --vacuum
```

`--vacuum` cleans memi's own database, so that nothing of this memory stays in it. It cleans only this database: it does not search your computer, and it changes no other file.

If the password is only in an earlier version of a memory you want to keep, delete that memory too: its history goes with it. Then write the good sentence again.

If memi answers `managed_by_source`, the memory comes from one of [your files](back-up-and-import.md#bring-in-your-notes). Take the password out of the file first, then use `memi maintenance forget ID --force`, purge it as above, and sync again.

**Replace your backups.** A backup from before still has the password in it. [Make a new one](back-up-and-import.md#make-a-copy), then delete the old files.
