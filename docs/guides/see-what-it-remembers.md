# See what it remembers

At the end, you know what is in the memory, what is new, and what your agent gets to read.

## In the browser

Open <http://127.0.0.1:3040>. If nothing is there, [turn the page on](keep-it-running.md#1-always-show-the-page).

![The Activity page: a list of changes with time, what happened, the memory and its scope](../images/activity.png)

- **Home** shows what happened since your last visit.
- **Activity** lists every change, the newest first. Leave it open while your agent works.
- **Search** finds memories. `Why here` says why a result is where it is.
- **Context** shows the exact text your agent gets for a task.

A click on a memory shows everything about it: the full text, where it comes from, and what it said before.

## In the terminal

The newest memories, in all scopes. A scope is the name of the group a memory belongs to, such as `project:teashop`.

<!-- tested -->
```sh
memi query --scope '*' --limit 10 --text
```

The best matches for a question, and what an agent would read for a task:

<!-- tested -->
```sh
memi recall --text 'commits'
memi context --text --query 'prepare a commit'
```

Which scopes there are:

<!-- tested -->
```sh
memi catalog --scopes
```

## Ask your agent

> What do you know about this project from memi? Name the memories you used.

Is something wrong or old? [Correct or remove it](correct-and-remove.md).
