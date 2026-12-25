# Share one memory between several agents

At the end, your agents write down what they learn and what is open, and each of them can go on where another one stopped.

You need memi [running](get-started.md), and each of your agents [connected](connect-your-agent.md), with the skill.

## What you get

- **What your agents have learned:** gotchas (what goes wrong, and what to do instead), decisions with their reason, and procedures, step by step.
- **What is open:** the tasks of each agent, and the questions only you can answer.
- **Your machines:** what each is for, how to reach it and what needs your yes.

You see all of it in the browser, under **Views**. Plain sentences still work as before.

## 1. Set it up

[`agents.txt`](../packages/agents.txt) is a list of commands for memi. The text at its top says what they do and what you may change. Read it first, because memi cannot remove a package again. Then get the files and run the list:

<!-- tested: agents -->
```sh
git clone --depth 1 https://github.com/zatevakhin/memi
cd memi/docs/packages
memi exec --in agents.txt
```

It went well if the last line begins with `{"failed":0`. Your memories stay as they are, and you can delete the folder `memi` again.

## 2. Say who you are

Tell one of your agents your name, once:

> I am Alex. Remember that for all my agents.

The others find it in memi. The skill tells them when to look something up and what to save, and the packages tell them where it goes.

## 3. Try it

Start a new session of one agent, in one of your projects, and say:

> Remember: the payment tests fail when two of them run at the same time. Run them one after the other.

Then start another agent in the same project and ask:

> What must I know before I run the payment tests?

It should answer with your sentence. In the browser, it is under **Views**, in **Known pitfalls**.

For the list of your machines, tell one agent about them:

> Save my machines in memi, each with the type `machine`. The first one is called attic. It keeps the backups, I reach it with `ssh attic`, and nobody restarts it without asking me.

If an agent does not do it, see [Troubleshooting](troubleshooting.md#my-agent-does-not-use-memi).
