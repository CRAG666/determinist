# det - deterministic gates for coding agents

[![Release](https://img.shields.io/github/v/release/CRAG666/determinist)](https://github.com/CRAG666/determinist/releases)
[![Licence: AGPL-3.0-or-later](https://img.shields.io/badge/licence-AGPL--3.0--or--later-blue)](LICENSE)
![Rust](https://img.shields.io/badge/built%20with-Rust-orange)
![Agents](https://img.shields.io/badge/agents-Claude%20Code%20%7C%20opencode%20%7C%20pi-informational)

A coding agent says the work is done. `det` makes it prove it.

`det` wraps Claude Code, opencode or pi in a cycle of four phases - **spec, red, green,
refactor** - and decides when each phase is complete with commands and exit codes: a
TLA+ model checker, the tests, a strict type check, a naming lint and bugs seeded on
purpose (mutation testing). The model never grades its own work, and "is anything missing?" is a count,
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

## Evidence: det wrote det

`det` was first a Python script. This Rust version was written by Claude Haiku under
that script, one module per task, from the TLA+ spec and one contract per module. Once
the Rust `det` passed acceptance it took over and drove the next tasks on its own
source.

| | |
|---|---|
| The port, under the Python `det` | 19 tasks, 102 Haiku sessions, 1 085 705 output tokens, **$1.67** |
| The next ten tasks, under the Rust `det` on its own source | 50 Haiku sessions, **$0.69** |
| The crate today | 30 modules, 6 304 lines of code; 72 test files, 18 021 lines, 1 117 tests, all passing |
| End-to-end acceptance | 116 of 116 checks on two example projects (Python and Elixir) and a scripted agent |
| Seeding every bug in this crate | 1 470 bugs. 1 046 of them (71%) go into one build and are switched on one at a time, with no recompilation; the other 424 are seeded the plain way |

The port, task by task:

| Task | Sessions | Output tokens | Cost |
|---|---|---|---|
| 01 state machine | 3 | 10 953 | $0.024 |
| 02 TLC state parser | 7 | 47 487 | $0.071 |
| 03 state graph and conformance | 3 | 45 106 | $0.052 |
| 04 seeding bugs in text | 6 | 88 070 | $0.099 |
| 05 reading det.toml | 14 | 84 604 | $0.142 |
| 06 files and sealing | 5 | 65 043 | $0.083 |
| 07 running commands | 5 | 52 947 | $0.074 |
| 08 session prompt, sandbox, usage | 10 | 52 245 | $0.092 |
| 09 state on disk | 4 | 16 227 | $0.033 |
| 10 running a project's checks | 3 | 29 121 | $0.045 |
| 11 the seeding loop | 5 | 71 494 | $0.093 |
| 12 the edit guard | 3 | 15 715 | $0.027 |
| 13 the relay | 3 | 14 324 | $0.022 |
| 14 verifying a cycle | 4 | 69 985 | $0.084 |
| 15 the gates | 5 | 76 750 | $0.096 |
| 16 the commands | 4 | 43 132 | $0.076 |
| 17 the hooks | 6 | 91 607 | $0.163 |
| 18 det run | 6 | 130 162 | $0.196 |
| 19 the det program | 6 | 111 733 | $0.196 |
| **Total** | **102** | **1 085 705** | **$1.67** |

The ten tasks the Rust `det` drove on itself:

| Task | Sessions | Cost |
|---|---|---|
| 21 focused checks and remembered verdicts | 3 | $0.062 |
| 23 executable examples in a task file | 4 | $0.042 |
| 24 numbered behaviours | 3 | $0.023 |
| 25 a checkout per task; the orchestrator's cost | 4 | $0.062 |
| 26 a memory limit on everything det runs | 6 | $0.076 |
| 27 seeding bugs on the syntax tree | 10 | $0.130 |
| 29 the task file drives the cycle | 7 | $0.123 |
| 30 the operator's commands | 6 | $0.073 |
| 31 approvals per tool call, a limit in refactor | 3 | $0.044 |
| 32 one place for a write that build tools must notice | 4 | $0.050 |
| **Total** | **50** | **$0.69** |

What these numbers leave out:

- **The orchestrator.** A more expensive model wrote the spec and the 32 contracts,
  watched the runs and merged the branches. Its tokens were not measured and are
  surely several times the workers'.
- **The last round.** Wiring the syntax-tree rules into the gates, seeding in copies
  for the spec, compile once, objections, write sets and renaming 627 identifiers were
  written directly by the orchestrating model and by agents it briefed, not under
  `det run`. The owner had seen enough of the cycle and asked for it.
- **Two tasks that did not finish on their own.** Task 22 stopped after six sessions on
  a seeded bug in a wait that nothing required; a person removed the wait. Task 28's
  code was merged before its own refactor gate passed.

A real run on the Python example, with the current version, is in
[Two ways to work](#two-ways-to-work): 2 sessions, 105 seconds, $0.0157.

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
Any other key under `[check]` is a check of your own - screenshots, known-answer
vectors, a fuzzer with a fixed seed - and runs with the tests.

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
[det] phase: red - only tests can be edited
[det] test: failed
[det] red: the checks fail, as they should - the tests ask for code that is not there yet
[det] phase: green - only src can be edited
[det] green: the checks fail - starting a session at effort low
[det] green: session at effort low - 18 s, 5 turns, 3058 output_tokens, …, 0.007 cost_usd
[det] test: ok
[det] conformance: ok, 265 of 265 spec states reached
[det] types: ok
[det] phase: refactor - only src or tests can be edited
[det] static: ok
[det] names: ok
[det] mutation: ok, 63 bugs seeded in all the code, all detected
[det] phase: red - only tests can be edited
[det] red: nothing fails: write a failing test first - starting a session at effort low
[det] red: session at effort low - 33 s, 6 turns, 5198 output_tokens, …, 0.0087 cost_usd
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

- [`LESSONS.md`](LESSONS.md) - what building `det` with `det` showed, with the evidence and the cost of every task.
- [`docs/configuration.md`](docs/configuration.md) - every key of `det.toml`.
- [`docs/spec-patterns.md`](docs/spec-patterns.md) - writing TLA+ that survives seeded bugs.
- [`skills/determinist/SKILL.md`](skills/determinist/SKILL.md) - what a worker agent is told.
- [`skills/determinist-orchestrator/SKILL.md`](skills/determinist-orchestrator/SKILL.md) - how to write the spec and the contracts.
- [`tasks/`](tasks) - the 32 contracts this crate was built from.

## Licence

AGPL-3.0-or-later. See [`LICENSE`](LICENSE).
