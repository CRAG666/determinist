# det – deterministic gates for coding agents

A coding agent says the work is done. `det` makes it prove it.

`det` wraps Claude Code, opencode or pi in a cycle of four phases – **spec, red, green,
refactor** – and decides when each phase is complete with commands and exit codes: a
TLA+ model checker, the tests, a strict type check, a naming lint and bugs seeded on
purpose. The model never grades its own work, and "is anything missing?" is a count,
not an opinion.

```
spec ──▶ red ──▶ green ──▶ refactor ──▶ red ──▶ …
 │        │        │           │
 │        │        │           └ every seeded bug must be detected
 │        │        └ tests pass unchanged, code conforms to the spec, types check
 │        └ a new test fails first
 └ the model checker verifies the spec, and bugs seeded in the spec are detected
```

**It is for projects where being correct matters more than being fast:** kernels,
protocols, compilers, payment systems, consensus, cryptography. It is not for moving
tickets quickly: a `det` run spends minutes of machine time to save a wrong line.

## What it enforces

| Rule | How |
|---|---|
| The phase decides what can be edited | A hook refuses any edit outside the phase: only the spec in spec, only tests in red, only code in green. |
| No writes around the hook | A file changed by a shell command (`cat >`, `sed -i`, a script) is restored after the command. Under `det run` the agent works in a bubblewrap sandbox where those files are read-only. |
| Tests first | Red does not advance until a new test fails. A test file that does not parse is refused, so green is never asked to fix a broken test. |
| Red has an end | The task file numbers its behaviours. Red is complete when each number has a test with that number in its name, counted only in tests written for this task. |
| The code does what the spec says | `det` compares every transition of the code with the state graph the TLA+ model checker exported, and names the state and action that differ. |
| Tests that prove nothing are rejected | In refactor, `det` seeds bugs one at a time (`>=` to `>`, `&&` to `||`, `+ 1`, a flipped boolean, an altered string…). A bug that no check detects fails the phase. |
| Small steps | Green may change a bounded number of lines; a larger edit is refused before it happens. |
| No blind retries | Failed checks spend an attempt budget. When it runs out, edits stop until a cause is written down. |
| Wrong tests are corrected, not worked around | From green, `det dispute` sends a test back to red. A cycle has a bounded number of disputes. |
| Readable names | A naming lint is a required check: single letters and abbreviations fail the refactor phase. |
| Pinned tools | `det.toml` pins the version each tool prints; a different version stops the run. |

The cycle itself is specified in TLA+ ([`spec/Det.tla`](spec/Det.tla), 32 states), and
this crate's own gate checks its state machine against that model.

## Evidence

`det` was first a Python script. This Rust version was written by Claude Haiku under
that script, one module at a time, from a spec and one task file per module.

| | |
|---|---|
| Port to Rust | 19 tasks, 102 Haiku sessions, 1 085 705 output tokens, **$1.67** |
| End-to-end acceptance | 116 of 116 checks on two example projects (Python and Elixir) and a scripted agent |
| Tests of the crate | TESTS_ROW |
| Seeding every bug in this crate | SEEDING_ROW |

What the gates caught along the way, each with its evidence in
[`LESSONS.md`](LESSONS.md):

- A test that contradicted the task's sorting rule and one that did not compile. Green
  disputed both instead of bending the code.
- A parser with two untested branches: seeded bugs at two lines survived until tests
  pinned them.
- A spec that let a dispute survive into the wrong phase. A seeded bug in the spec
  showed it.
- `@dataclass(frozen=True)` in the Python example: flipping it to `False` passed every
  test, because nothing tested that a library cannot be changed in place.

What they did not catch is in the same file, and it is the honest limit of the tool:
**`det` verifies what the contract says, also when the contract is wrong.** A reader
built from a made-up example of TLC's output passed every gate and read one state of
265 from the real file. The [orchestrator skill](skills/determinist-orchestrator/SKILL.md)
and the `sample` blocks below exist because of that.

## Install

Linux. Needs a recent Rust to build (edition 2024; built and tested with 1.100),
`bubblewrap` for the sandbox, and whatever your checks run (for TLA+, Java and `npx`; the examples use the `tla` npm
package).

```sh
git clone https://github.com/CRAG666/determinist
cd determinist
cargo install --path .
det version
```

### Hook it into your agent

| Agent | Hooks | `[agent] command` for `det run` |
|---|---|---|
| Claude Code | `--plugin-dir /path/to/determinist` (hooks and skills are in the plugin) | `claude -p {prompt} --model haiku --effort {effort} --permission-mode auto --plugin-dir /path/to/determinist --output-format json` |
| opencode | link `opencode/det.ts` into `.opencode/plugins/` of the project | `opencode run {prompt} --model provider/model --auto --standalone --format json` |
| pi | `-e /path/to/determinist/pi/det.ts` | `pi -p {prompt} --model provider/model --thinking {effort} --mode json --no-session -e /path/to/determinist/pi/det.ts` |

opencode needs `--standalone`: without it `opencode run` hands the work to a background
service that runs outside the sandbox. Its `patch` tool is refused; the agent is told
to use `edit` or `write`, which the guard can check.

## A project's `det.toml`

```toml
spec = ["spec/*"]
tests = ["tests/**/*.py"]
src = ["library.py", "api.py"]
constants = ["settings.py"]
fix = "ruff format -q ."

[check]
spec = "npx --yes tla@0.0.24 -dump dot,actionlabels .det/spec.dot spec/Library.tla"
test = "python3 -m unittest discover -s tests --failfast"
types = "basedpyright library.py api.py"
names = "uvx --quiet pylint@4.2.1 library.py api.py tests"
conformance = "python3 -m spec.conformance"
static = "ruff format --check -q . && ruff check -q ."

[versions]
"ruff --version" = "ruff 0.17.8"

[agent]
command = "claude -p {prompt} --model haiku --effort {effort} --permission-mode auto --plugin-dir /path/to/determinist --output-format json"
efforts = ["low", "medium", "high"]
```

`spec`, `test`, `types` and `names` are required. `types` and `names` take a command
or `false`; leaving one out is an error that names the usual command for the language.
Any other key under `[check]` is a check of your own – screenshots, known-answer
vectors, a fuzzer with a fixed seed – and runs with the tests.

Complete projects: [`examples/library_py`](examples/library_py) and
[`examples/library_ex`](examples/library_ex).

## Two ways to work

**Interactive.** Open your agent in the project. The hooks keep it inside the phase,
and it moves on with `det next`.

**Driven.** `det run TASK.md` runs the whole cycle: one short agent session per phase,
in a sandbox, at the lowest effort level first. The effort rises only when a session
leaves the failure exactly as it was.

```
$ det run          # Claude Haiku builds examples/library_py from its spec and tests
[det] spec: ok
[det] spec mutation: ok, 22 bugs seeded in the spec, all detected
[det] phase: red – only tests can be edited
[det] test: failed
[det] red: the checks fail, as they should – the tests ask for code that is not there yet
[det] phase: green – only src can be edited
[det] green: the checks fail – starting a session at effort low
[det] green: session at effort low – 18 s, 5 turns, 3058 output_tokens, …, 0.007 cost_usd
[det] test: ok
[det] conformance: ok, 265 of 265 spec states reached
[det] types: ok
[det] phase: refactor – only src or tests can be edited
[det] static: ok
[det] names: ok
[det] mutation: ok, 63 bugs seeded in all the code, all detected
[det] phase: red – only tests can be edited
[det] red: nothing fails: write a failing test first – starting a session at effort low
[det] red: session at effort low – 33 s, 6 turns, 5198 output_tokens, …, 0.0087 cost_usd
[det] the new tests already pass: nothing to implement
[det] mutation: ok, 0 bugs seeded in the changed lines, all detected
[det] complete: 2 sessions, 8256 output tokens, $0.0157
```

That run took 105 seconds. The lines are real; repeated checks and the token cache
counts are left out.

## The task file

A task file is the contract a cheap model works from. `det` reads these parts of it:

````markdown
---
step_lines: 200
writes: src/reader.rs, tests/reader*.rs
---
# Reading the state graph

- B0301: a node line gives the state its label holds
- B0302: text after the label on a node line is ignored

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

| Part | What `det` does with it |
|---|---|
| `- B0301:` numbered behaviours | Red is complete when each number has a test named after it. A number an older test already carries is refused. |
| `sample` blocks | What the tools around the code print today. Run before any session; a sample that does not match stops the run. |
| `example` blocks | What the code must do when the task is done. Run as a check in every phase. |
| `writes` | The files the task may change. Two open tasks may not share one. |
| `step_lines` | The most lines green may change in this task. |
| `kind: refactor` | A task that changes no behaviour: straight to refactor, every check as the gate. |

`det task check FILE` checks a contract before anything runs.

## Seeded bugs

| | |
|---|---|
| Where | In copies of the project, several at a time. The working tree is never changed. |
| Rules | Rust and Python: on the syntax tree (tree-sitter). Other languages: on text, skipping comments and strings. `.tla` files have their own rules. |
| Compile once | Rust: every bug is compiled into one build, switched off, and a test run turns one on through `DET_BUG`. Bugs that do not compile are found by halving, remembered, and seeded the plain way. |
| Scope | After the first accepted cycle, only the lines that changed. |
| Memory | A verdict is kept under the hash of the seeded code and its tests, and reused. |
| Time limits | A bug that only ran out of time is tried again alone with twice the time before it counts. |
| Constants | Files listed under `constants` hold values with no observable effect. Only a person edits them and nothing in them is seeded. |
| Objections | A session may say that a surviving bug cannot be told apart by any test (`det object`). The phase goes on, and a person settles it before the task is accepted. |

## Commands

| Command | |
|---|---|
| `det status` | phase, attempts used, lines green may still change |
| `det test` | run the checks of the phase without advancing |
| `det next` | run them and advance |
| `det spec` | from red, reopen the spec |
| `det dispute "test: why"` | from green, send a wrong test back to red |
| `det hypothesis "cause"` | write down a cause and get the attempt budget back |
| `det object "file:line why"` | leave a surviving bug to a person |
| `det settle` | a person takes the objections as looked at |
| `det mutate` | seed every bug in all the code |
| `det trust` | a person takes the current code as verified |
| `det run [TASK]` | drive the whole cycle with agent sessions |
| `det task start NAME [TASK]` | open a task in its own git worktree |
| `det task accept NAME` | merge it back |
| `det task check TASK` | check a contract |
| `det spent TOKENS USD [NOTE]`, `det cost` | count the orchestrator's cost next to the workers' |

## Limits

- **Slow in wall-clock time.** Cheap in money, but each gate runs real checks, and
  seeding re-runs them once per bug.
- **It does not judge design.** It checks behaviour, types, format and names. Whether
  the module boundaries are the right ones is still a person's call.
- **The contract is yours.** A wrong spec or task file is verified as rigorously as a
  right one. Ask the questions first; write `sample` blocks from real output.
- **Linux only**, because of bubblewrap and `systemd-run`.
- **Syntax-tree rules exist for Rust and Python.** Other languages get the text rules.
- **Compile once assumes checks run the code.** A check that reads the source text
  sees the switches; set `compile_once = false` for such a project.

## Documents

- [`LESSONS.md`](LESSONS.md) – what building `det` with `det` showed, with the evidence and the cost of every task.
- [`docs/configuration.md`](docs/configuration.md) – every key of `det.toml`.
- [`docs/spec-patterns.md`](docs/spec-patterns.md) – writing TLA+ that survives seeded bugs.
- [`skills/determinist/SKILL.md`](skills/determinist/SKILL.md) – what a worker agent is told.
- [`skills/determinist-orchestrator/SKILL.md`](skills/determinist-orchestrator/SKILL.md) – how to write the spec and the contracts.
- [`tasks/`](tasks) – the 32 contracts this crate was built from.

## Licence

AGPL-3.0-or-later. See [`LICENSE`](LICENSE).
