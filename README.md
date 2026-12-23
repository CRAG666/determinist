# det

`det` puts deterministic gates around a coding agent. The agent proposes changes; commands decide whether they stand. Model thinking is paid for only when a gate shows the cheap attempt was not enough.

It combines four checks, each a command with an exit code:

- **Model checking** – the TLA+ spec is verified by TLC before any code is written.
- **Spec conformance** – every transition of the code is compared with the state graph TLC exported from the spec.
- **Tests, test first** – code is written only against a failing check.
- **Seeded bugs** – `det` breaks the changed code one small edit at a time and requires some check to notice each one.

## Requirements

- Python 3.13 or newer. `det` is a single file with no dependencies.
- A TLA+ model checker that writes TLC's DOT dump, such as `npx tla` or TLC itself.
- An agent with hooks: Claude Code, opencode or pi (see *Agents*). `det run` can launch any command-line agent, but only edits that pass through the hooks are kept.
- bubblewrap (`bwrap`), for the sandbox of `det run` and for `offline`. Linux only.
- Optional: the Python packages `tree-sitter` and `tree-sitter-<language>`, for `mutation = "syntax"`.

## Use it in a project

1. Put a `det.toml` at the project root (see below).
2. Describe the work in a task file, by default `TASK.md`: what to build and its contract.
3. Add `.det/` to `.gitignore`. It holds the phase, the log and the last verified copy of the code.
4. If the project already has code, run `det trust` once. Bugs are then seeded only in lines that change from that point on. Without it, the first cycle verifies the whole code base, which is slow.
5. Run it:
   - **Autonomous:** `det run` or `det run path/to/task.md`. It runs the phases itself, one short agent session per phase, and stops when nothing is missing or when a person is needed. It can be interrupted and started again; it resumes at the current phase.
   - **Interactive:** `claude --plugin-dir /path/to/Determinist`, then work as usual. The hooks enforce the phases and the `determinist` skill explains them to the agent. For opencode and pi, see *Agents*.

## Agents

The same five hooks exist for three agents. Each integration translates the agent's events and calls `det guard`, `det edited`, `det shell`, `det stop` and `det prompt`.

| Agent | Integration | How it is loaded | `command` under `[agent]` |
|---|---|---|---|
| Claude Code | `hooks/hooks.json` | `--plugin-dir /path/to/Determinist` | `claude -p {prompt} --model haiku --effort {effort} --permission-mode auto --plugin-dir /path/to/Determinist --output-format json` |
| opencode 2 | `opencode/det.ts` | `ln -s /path/to/Determinist/opencode/det.ts .opencode/plugins/det.ts` in the project | `opencode run {prompt} --model provider/model --auto --standalone --format json` |
| pi | `pi/det.ts` | `-e /path/to/Determinist/pi/det.ts` | `pi -p {prompt} --model provider/model --thinking {effort} --mode json --no-session -e /path/to/Determinist/pi/det.ts` |

- **opencode needs `--standalone`.** Without it `opencode run` hands the work to a background service, which runs outside the sandbox and does not see the session's environment.
- **opencode's `patch` tool is refused.** The agent is told to use `edit` or `write`, which the guard can check.
- **Tokens and cost** are read from each agent's JSON output and logged per session.
- `{effort}` is optional in the command; a ladder of efforts still decides how many times a phase is retried.

## det.toml

```toml
spec = ["spec/*"]                 # files only editable in the spec phase
tests = ["tests/**/*.py"]         # files editable in red and refactor
src = ["library.py", "api.py"]    # files editable in green and refactor, and where bugs are seeded
free = ["docs/**"]                # optional: files editable in any phase
fix = "ruff format -q . && ruff check -q --fix-only ."   # optional: a tool repairs format, not the model
mutation = "text"                 # optional: "syntax" seeds bugs on the syntax tree
offline = false                   # optional: true runs the checks without network

[check]
spec = "grep -q '^INVARIANTS' spec/Library.cfg && npx --yes tla@0.0.24 -dump dot,actionlabels .det/spec.dot spec/Library.tla"
test = "python3 -m unittest discover -s tests --failfast"
conformance = "python3 -m spec.conformance"
static = "ruff format --check -q . && ruff check -q . && ty check -q ."
vectors = "python3 -m checks.known_answers"   # optional: any other name is an extra check

[versions]                        # optional: a command and the exact output it must print
"ruff --version" = "ruff 0.17.8"

[agent]                           # only for `det run`
command = "claude -p {prompt} --model haiku --effort {effort} --permission-mode auto --plugin-dir /path/to/Determinist --output-format json"
efforts = ["low", "medium", "high"]
sandbox = true                    # the default; false runs sessions without bubblewrap

[agent.phase_efforts]             # optional: another ladder for one phase
red = ["medium", "high"]          # a wrong test costs the whole green ladder

[limits]                          # optional, these are the defaults
attempts = 3                      # failed checks per session before edits are blocked
step_lines = 80                   # lines of code a green phase may change, net
output_lines = 30                 # lines of a failing check shown to the model
disputes = 2                      # times per cycle a green session may send a test back to red
memory_gb = 6                     # memory each check and session may use; needs systemd
```

`spec` and `test` are required: every project starts in the spec phase. Any other name under `[check]` is an extra check, for what a TLA+ spec cannot model: screenshots, known-answer vectors, an accuracy threshold, a contract test. Extra checks run with the tests in red, green and refactor, in the order they are written, and each seeded bug is run against them too, so keep them fast. Without `conformance` the code is checked by tests and seeded bugs alone. A file that matches no glob cannot be edited with the edit tools; list under `free` the ones the agent may edit in any phase. The Elixir equivalent is in `examples/library_ex/det.toml`.

## The cycle

| Phase | Editable | Complete when |
|---|---|---|
| spec | spec | the model checker verifies the invariants and every bug seeded in the spec is detected |
| red | tests | a check fails: a new test, or the code does not conform to the spec |
| green | code | the tests pass unchanged since red and the code conforms to the spec |
| refactor | code and tests | tests, conformance and static checks pass, and every seeded bug is detected |

Tests come first: red does not advance while there are no test files, even if the code already fails the spec. Refactor returns to red. New tests that already pass skip green.

Every gate does two things before it decides:

- It runs each command under `[versions]` and refuses to go on if one does not print the pinned text.
- It runs every check with `PYTHONHASHSEED=0`, `TZ=UTC` and `LC_ALL=C.UTF-8`, and without network when `offline = true`.

`det run` decides what to launch from the same gates:

- A phase whose gate already passes gets no session.
- A session starts at the first effort in `efforts`. If the gate still fails afterwards, the phase is repeated one level higher, with the failure in the prompt.
- If it fails at the highest effort, `det run` exits with an error: a person has to look.
- A green session that finds a test wrong does not work around it: it runs `det dispute`, and the cycle goes back to red so that the test is corrected.
- Each session is told its limits up front: which files it may edit, how many lines of code it may change and how many failed checks it has.
- Inside a session, the agent cannot stop while the phase's gate fails, up to `attempts` times.
- The run ends when a red session finds nothing to add, or adds only tests that already pass.

### The sandbox

`det run` starts each session inside bubblewrap. `.det/`, `det.toml`, `det` itself and the files the phase may not edit are read-only for everything the session runs. The `det` commands and hooks inside the session do not touch the project: they send the request over a socket to `det run`, which runs it outside the sandbox. An agent cannot rewrite the phase, the log or the sealed copies.

Interactive sessions have no sandbox.

## Spec conformance

The spec check must leave TLC's state graph at `.det/spec.dot` (`-dump dot,actionlabels`). The `conformance` command is an adapter kept with the spec. It explores the code breadth first from the initial state and prints one JSON line per step:

```json
{"init": {"available": {"#map": [["b1", 2]]}, "loans": {"#set": []}}}
{"from": {...}, "action": "Loan(m1,b1)", "to": {...}}
```

States use the shapes TLC prints: objects for records, arrays for tuples, `{"#set": [...]}` for sets, `{"#map": [[key, value], ...]}` for functions. Action names match the spec's. Lines that do not start with `{` are ignored.

`det` reports the first difference with the state and the action:

```
the code accepts Loan(m3,b1) in state {"available":{"#map":[["b1",0],...]},...}; the spec forbids it
```

A passing check reports how many of the spec's states the code reached, such as `265 of 265 spec states reached`. With one initial state and one outcome per action the count is always complete. A spec with several initial states or several outcomes for an action lets the code pick one, and the count shows how much of the spec was left unexercised.

`examples/library_py/spec/conformance.py` and `examples/library_ex/spec/conformance.exs` are adapters of about thirty lines each. One spec is supported per `det.toml`; split a larger system into directories, each with its own.

## Shell writes

Spec, tests, code and `det.toml` change only through the agent's edit tools, which the guard checks. `det` keeps a copy of each of those files as last accepted in `.det/sealed`. After every shell command, before every edit, when the agent stops and after every `det run` session, a file that differs from its copy is put back, and a file that appeared is removed. The agent is told which files were restored, and the rejected version is kept in `.det/rejected` with a `.rejected` suffix.

A person's changes are accepted when they send a prompt or start `det run`. Changes made by hand while the agent is working are restored like any other; recover them from `.det/rejected`.

## Seeded bugs

In refactor, `det` applies one change at a time and runs the tests and the conformance check against it:

- operators: `>=`/`>`, `<=`/`<`, `==`/`!=`, `+`/`-`, `and`/`or`, `&&`/`||`, dropping `not`
- integers: `n` becomes `n + 1`
- strings without spaces, such as `"no_copies"`, and `:atoms`: a character is appended

Comments, docstrings and strings with spaces are left alone. If every check still passes with a change, the phase fails and names the file, the line and the change.

A check that runs out of time on a seeded bug is run again with ten times the limit. Only a bug that still hangs counts as detected by timeout.

By default the changes are found in the text of each line. With `mutation = "syntax"` they are found on the syntax tree, for `.py`, `.ex`, `.exs`, `.js`, `.go`, `.rs` and `.rb` files: operators are matched as tokens, so spacing does not matter and nothing inside a string or a comment is touched. Other files keep the text rules. Python and Elixir are the two that have been tried.

After the first accepted cycle, bugs are seeded only in the lines that changed. Changing a test file that was already accepted makes the next gate seed the whole code base again, so new tests belong in new files. `det mutate` seeds everything on demand.

## Seeded bugs in the spec

In the spec phase, after the model checker passes, `det` seeds bugs in each `.tla` file the same way: comparison and arithmetic operators, `=`/`#`, `\in`/`\notin`, `/\`/`\/` between two expressions, and integers. For each one it runs the model checker again and reads the state graph. A bug is detected when:

- the model checker fails, because an invariant is violated or the spec no longer parses; or
- the graph only lost states or transitions, which the conformance check would notice in the code.

A bug survives when the model checker passes and the graph is the same or has new behaviour. That is behaviour no invariant forbids, or text that changes nothing in the model. The phase fails and names the line and the change.

Keep the model's constants in the `.cfg` file. A constant defined in the `.tla` file is seeded too, and no invariant written in terms of it can notice.

## Commands

| Command | What it does |
|---|---|
| `det run [task]` | runs the whole cycle with one agent session per phase |
| `det status` | phase, attempts used, lines changed in green against the limit |
| `det test` | runs the current phase's gate without advancing |
| `det next` | runs the gate and advances (interactive use) |
| `det spec` | from red, reopens the spec phase |
| `det dispute "test: why"` | from green, sends a wrong test back to red |
| `det hypothesis "cause"` | resets the attempt budget (interactive use) |
| `det mutate` | seeds bugs in all the code and reports the first survivor |
| `det trust` | takes the current code and tests as verified |

`.det/log.jsonl` records every check, denied edit, surviving bug and session, with tokens and cost when the agent reports them.

## Limits

- **Interactive sessions can forge `.det/`.** Without the sandbox of `det run`, an agent that deliberately rewrites `.det/` can cheat. The agent's own permission system is the defence there.
- **Shell writes outside the globs are not seen.** The edit tools refuse a file that matches no glob, but a shell command can still create or change one. Only files matched by `spec`, `tests` and `src`, and `det.toml`, are sealed.
- **A seeded bug that cannot alter behaviour blocks the gate** until that line is rewritten, in either mutation mode. Code that no check can run, such as a program's entry point, should live outside `src`.
- **Unstable tests are not detected.** Each gate runs the tests once, so a test that depends on time, order or chance can pass a gate it should fail.
- **Cost of seeding.** The test command runs once per seeded bug. Keep it fast and fail-fast. Suites that take under a second cost about a second per bug, because `det` waits for the clock so that build caches notice each change.
- **The first green after a spec implements the whole specified component**, because conformance compares the full state graph. Set `step_lines` to fit it.
- **The spec decides what conformance means.** Seeded spec bugs show behaviour that no invariant forbids, but not behaviour the spec should allow and does not.
- **Details outside the spec** are only as verified as the tests the agent writes for them.

## What it costs

Measured on the library task in `eval/`, one run per row, Claude Haiku, same task file: These runs predate the sandbox and the seeded spec bugs, which add time to each gate but no tokens.

| Setup | Output tokens | Sessions | Result |
|---|---|---|---|
| No det, effort max | 104 247 | 1 | correct |
| No det, effort low | 6 268 | 1 | correct |
| `det run`, tests first, red at medium and green at low | 14 644 | 3 | correct, and verified against the spec and by seeded bugs; no gate failed |

"Correct" means the code passes a reference test suite that reaches the 265 states TLC finds, and the tests written detect four hand-seeded bugs. On a task this easy the model is right at low effort without help, so `det` costs a bit more than twice the tokens of the plain low-effort run and about a seventh of the max-effort one. What it adds is that nothing has to be taken on trust.

One earlier run shows the other side. With red at low effort, the test session wrote a test that the spec forbids. Green could not satisfy it at any effort, the conformance check rejected the attempt to bend the code, and `det run` stopped for a person after 20k tokens. That is why red starts at medium effort and green can dispute a test.

## Checking det itself

```
python3 eval/scenario.py
```

It drives every gate on the Python and Elixir examples, and a full `det run` with a scripted agent that is wrong at low effort and right at medium.
