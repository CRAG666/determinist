---
name: determinist-orchestrator
description: Use when you plan work for a project that has a det.toml and hand it to `det run`, alone or with several tasks in parallel. You write the spec and the task contracts, cheaper agents carry them out, and the gates verify what the contract says, so the contract has to be right before anything starts. Covers the interview, the spec, the contract format, the preflight and the operator commands.
---

# Orchestrating with det

`det` verifies with great rigour what the contract says, also when the contract is wrong. In the port that produced this tool, every gate passed on a reader that matched a made-up example and could not read real input, and on a rule that was stated once in general and applied in only one of the two places it was meant for. The gates were right both times; the contract was not. Your job is the part no gate checks.

## 1. Ask before you write

Do not start from your own reading of the request. Ask the person, with the interactive question tool if you have one, until none of these is a guess:

- What the system must never do, and what it must always end up doing. These become invariants and properties of the spec.
- The states and the actions, and for each action when it is refused.
- Every boundary: limits, empty input, the largest and smallest value, what happens exactly at the limit.
- Every literal other programs or people depend on: error codes, key names, file names, exit codes, messages.
- Which values are tuning with no observable effect: waits, retries, buffer sizes. These go to the constants file.
- What is out of scope.
- Which real tools the code talks to, and a real sample of what each one prints.

Ask in batches of two to four questions with concrete options. Stop when an answer would not change the spec or a contract. Write the answers down in the task files; a decision that lives only in the conversation is lost to the workers.

## 2. Write everything a worker needs before the first session

In this order, all before `det run`:

1. **The spec.** A TLA+ module and its `.cfg`. Put the model's numbers in the `.cfg` as constants and count down from them: no invariant can tell one starting number in `Init` from another, and `det` does not seed bugs in those. State what moves between phases or states as action properties (`[][...]_vars`), not as invariants: an invariant looks at one state, and a wrong step can leave every state valid. `det`'s own `spec/Det.tla` is the example.
2. **The constants file.** Name every tuning value in the file listed under `constants` in `det.toml`. Only a person edits it and no bug is seeded in it. A worker that meets an unpinnable number has nowhere to put it and will spend sessions on it.
3. **One task file per unit of work**, each with the parts below.

## 3. The task file

````markdown
---
step_lines: 200
writes: src/reader.rs, tests/reader*.rs
---
# Reading the state graph

What the module is for, in two or three sentences.

- B0301: a node line gives the state its label holds
- B0302: text after the label on a node line is ignored
- B0303: a line that is neither a node nor an edge is refused, with its number

```sample
$ head -2 samples/graph.dot
strict digraph DiskGraph {
node [shape=box,style=rounded]
```

```example
$ reader samples/graph.dot | head -1
265 states
```
````

- **Numbered behaviours** (`- B0301: …`). Red is complete when every number has a test whose name starts with it. Put the task's number in front (`B03…`): a number an older test already carries is refused. One behaviour per line, each one checkable by a test. State each rule where it applies: if two actions must both wait, write it under both.
- **`sample` blocks** are what the tools around the code really print today. `det` runs them before any session and refuses to start when one does not match. Never type the output of a tool from memory: run the tool and paste, or keep the output in a file and show it with `head`.
- **`example` blocks** are what the code must do when the task is done. `det` runs them as a check in every phase.
- **`writes`** lists the files the task may change. Edits outside it are refused, and two open tasks may not share a file. If the task needs something from another module, say so and plan it as its own task.
- **`step_lines`** is the most lines green may change. If a run stops and reports the largest refused edit, split the task or raise it.
- **`kind: refactor`** is for a task that changes no behaviour, such as a rename: it goes straight to refactor with every check as the gate.

Check the file before you launch anything:

```
det task check tasks/03-reader.md
```

## 4. Run

| You want to | Command |
|---|---|
| run one task here | `det run tasks/03-reader.md` |
| run tasks in parallel, each in its own checkout | `det task start reader tasks/03-reader.md`, then `det run` inside the path it prints |
| take a finished task back | `det task accept reader` |
| record what you spent | `det spent TOKENS USD "writing contracts"` |
| see the total | `det cost` |

`det run` prints one line per check and per session. A failing check in red or at the start of green is the cycle working, and the line says so. The raw output of a failed check is in `.det/checks/`.

## 5. When a run stops

- **"A person has to look"** – read the reason on that line. The same seeded bug surviving several sessions usually means the contract asks for code no test can observe: remove the requirement, or move the value to the constants file.
- **Objections.** A worker may run `det object "FILE:LINE why"` on a seeded bug it cannot pin. The phase goes on and the objection waits for you: `det task accept` refuses the task until you have looked at each one and run `det settle` in its checkout. Settle by fixing the contract or the constants file, not by habit.
- **A dispute** sends a wrong test back to red. If the test came from your contract, the contract is what needs correcting.

## 6. After the modules pass

Modules that pass alone can fail together. Keep one end-to-end scenario on real input, list it as a check under `[check]` in `det.toml`, and run it as soon as there is a program, not after the last module.
