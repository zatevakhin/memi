# The words

You need only the first three to begin.

| Word | Meaning | Example |
| --- | --- | --- |
| **Memory** or **record** | One thing that is remembered. Both words mean the same. | "Noor wants plain words in the shop." |
| **Scope** | The group a memory belongs to. You choose the names. | `global`, `project:teashop` |
| **Kind** | What sort of memory it is | `fact`, `preference`, `procedure`, `event`, `note` |

**About a memory**

| Word | Meaning |
| --- | --- |
| **State** | Whether it is in use: `live`, `superseded` (replaced), `invalidated` (marked as wrong), `expired` (its time is over) or `forgotten` (hidden) |
| **Pinned** | Comes first in the text an agent gets at the start of a session |
| **Topic** | A word to group memories, such as `payment` |
| **Insight** | What follows from several other memories, written by an agent |
| **History** | How the memory was before each change |

**How it is found**

| Word | Meaning |
| --- | --- |
| **Recall** | A search for the best matches |
| **Query** | A complete list of all that match |
| **Context** or **briefing** | A short text with what matters for a task |
| **Embedding** | Numbers that stand for the meaning of a text. They let memi [search by meaning](search-by-meaning.md). |

**Structure, if you want it**

| Word | Meaning | Example |
| --- | --- | --- |
| **Entity** or **thing** | A person, a project, a machine: anything with a name that memories are about | `person:noor` |
| **Relation** | How two things or memories belong together | `service:shop-api` is `part_of` `project:teashop` |
| **Type** | A form with fields for memories of one sort | `birthday`, with a day and a month |
| **View** | A saved question | Open promises, the earliest first |
| **Package** | A file that defines types, kinds, relations and views | `commitments` |

**Around it**

| Word | Meaning |
| --- | --- |
| **Server** | The program in the background that keeps the memories |
| **Store** | The file that holds them |
| **MCP** | Model Context Protocol, the way an agent talks to memi. [Set it up](connect-your-agent.md). |
| **Profile** | Which tools and scopes an agent gets |
