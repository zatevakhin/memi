# Share one memory between several agents

At the end, your agents write down what they learn and what is open, and each of them can go on where another one stopped.

You need memi [running](get-started.md), and each of your agents [connected](connect-your-agent.md#1-give-it-the-tools) to it.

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

## 2. Tell your agents

Copy this into the file that each of your agents reads at the start of every session. [Which file that is](connect-your-agent.md#2-tell-it-to-use-them) depends on the agent. If the shorter text from there is in it, replace it.

**Put your own name in place of `alex`**, with small letters from a to z and without spaces. Otherwise each agent makes up a name for you.

```markdown
## Memory

You share a long-term memory with me and the other agents: the tools of the MCP server `memi`. Use it without being asked.

I am `person:alex` there. You are the program you run in, such as `agent:claude` or `agent:codex`, unless I give you another name.

**When you start**

- Call `memory_context` without a `query`, for the scopes `global` and `project:NAME`. It brings the rules that always apply.
- Look up your open tasks: `memory_query` with the view `work.tasks-of`, the scope `work` and yourself as `owner`.
- Call `memory_context` again, now with the task as `query`. It brings the procedures, gotchas and decisions that fit.

**Where things go**

- `global`: what holds everywhere
- `project:NAME`: one project, with the name of its folder
- `machine:NAME`: one machine
- `work`: tasks and questions, nothing else

**What to save, one thing per memory**

- I give you a rule for all work: kind `preference` and `pinned`, so that every agent gets it at the start
- Something went wrong, and you know how to avoid it: kind `gotcha`
- Something was decided: type `decision`, with the reason, the date and who decided it
- Something is done the same way every time: type `procedure`, and a `procedure_step` for each step
- Name what it is about, such as `project:NAME`, `host:NAME` or `task:NAME`

**While you work**

- Work that goes on after this session, or that another agent could start too, gets one `task`. A quick question or a small job that you finish now gets none.
- Before you stop, write what comes next into the task.
- Is it my decision, or does a step say `ask_me_first`? Write a `question` with your recommendation, and go on with what does not depend on it.
- When something has changed, replace the old memory with `supersede`. Do not add a second one.
- Never save passwords or keys.
```

`NAME` stays as it is: your agents fill in the project, machine or task. If an agent has a memory of its own, as Claude Code does, add this line: `When I say "remember", use memi and not another memory.`

## 3. Try it

Start a new session of one agent, in one of your projects, and say:

> Remember: the payment tests fail when two of them run at the same time. Run them one after the other.

Then start another agent in the same project and ask:

> What must I know before I run the payment tests?

It should answer with your sentence. In the browser, it is under **Views**, in **Known pitfalls**.

For the list of your machines, tell one agent about them:

> Save my machines in memi, each with the type `machine`. The first one is called attic. It keeps the backups, I reach it with `ssh attic`, and nobody restarts it without asking me.

If an agent does not do it, see [Troubleshooting](troubleshooting.md#my-agent-does-not-use-memi).
