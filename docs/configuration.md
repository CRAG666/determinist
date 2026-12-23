# `det.toml`

One file at the root of the project. Only a person edits it: the edit hook refuses the
agent, and the sandbox mounts it read-only.

## Top level

| Key | Default | Meaning |
|---|---|---|
| `spec` | none | globs of the specification files |
| `tests` | none | globs of the test files |
| `src` | none | globs of the code |
| `free` | none | globs anyone may edit in any phase, such as documents |
| `constants` | none | globs of files that hold values with no observable effect. Only a person edits them and no bug is seeded in them |
| `fix` | none | a command that formats the code; run in refactor before the static check |
| `mutation` | `"syntax"` | `"syntax"` seeds bugs on the syntax tree where a grammar exists (Rust, Python) and on text elsewhere; `"text"` uses the text rules everywhere |
| `compile_once` | `true` | Rust: build once with every bug inside and switch one on per run. Set to `false` when a check reads the source text instead of running the code |
| `offline` | `false` | run every check without network |

A file that matches none of `spec`, `tests`, `src` and `free` cannot be edited by the
agent.

## `[check]`

Each value is a shell command; exit code 0 passes.

| Key | Required | Runs in | Meaning |
|---|---|---|---|
| `spec` | yes | spec | the model checker. For conformance it must leave the state graph at `.det/spec.dot` |
| `test` | yes | red, green, refactor | the tests |
| `types` | yes: a command or `false` | green, refactor | a strict type check |
| `names` | yes: a command or `false` | refactor | a lint that refuses short and abbreviated names |
| `conformance` | no | red, green, refactor | prints the code's transitions for comparison with the spec's state graph (see `spec-patterns.md`) |
| `static` | no | refactor | format and lint |
| `parse` | no | red | reads the syntax of the tests. Without it `det` reads Rust and Python test files itself; `false` turns that off |
| `focus` | no | seeding | the quick check for one source file; `{stem}` is the file's name without its suffix. A seeded bug it detects needs no full run |
| `build` | no | seeding | the cheapest command that tells whether the code compiles; used to find seeded bugs that do not |
| any other key | no | red, green, refactor | a check of your own |

The `example` blocks of the task file run after `test` in the same three phases.

## `[versions]`

```toml
[versions]
"ruff --version" = "ruff 0.17.8"
```

Each command must print exactly the pinned text, or every gate refuses to run.

## `[limits]`

| Key | Default | Meaning |
|---|---|---|
| `attempts` | 3 | failed checks before edits are blocked until `det hypothesis` |
| `disputes` | 2 | disputes per cycle |
| `step_lines` | 80 | lines of code green may change in a cycle, and refactor since the last verified cycle; a task file may set its own |
| `output_lines` | 30 | lines of a failed check shown to the agent |
| `check_seconds` | 600 | time limit of a check |
| `session_seconds` | 900 | time limit of an agent session under `det run`; time `det` spends answering the session does not count |
| `sessions` | 10 | sessions one visit to a phase may take under `det run` |
| `objections` | 3 | seeded bugs a task may leave to a person |
| `mutant_timeout_factor` | 10 | a seeded bug may take this many times the slowest check |
| `mutant_timeout_floor` | 10 | and at least this many seconds |
| `jobs` | 4 | seeded bugs tried at the same time, each in its own copy of the project |
| `memory_gb` | 6 | memory limit of every command `det` starts; 0 turns it off |

## `[agent]`

Only `det run` reads it.

| Key | Default | Meaning |
|---|---|---|
| `command` | required | the agent's command line; `{prompt}` and `{effort}` are replaced |
| `efforts` | required | effort levels, lowest first |
| `phase_efforts.PHASE` | `efforts` | levels for one phase, such as `red = ["medium", "high"]` |
| `sandbox` | `true` | run sessions in bubblewrap with the files of other phases read-only |
| `task` | `"TASK.md"` | the task file when `det run` is given none |
