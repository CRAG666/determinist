---
name: determinist
description: Use when working interactively in a project that has a det.toml file, before editing code, tests or specs. Explains the spec, red, green, refactor cycle that the det hooks enforce. Not needed in a session started by `det run`, whose prompt already states the phase.
---

# det

The project has a `det.toml`. A hook rejects edits that do not belong to the current phase, so follow the cycle instead of running into it. Run `det` from the project directory; the task gives its path. All work happens inside the project: edits outside it are rejected.

| Phase | You may only edit | The phase is complete when |
|---|---|---|
| spec | the spec | the model checker verifies the invariants and every bug seeded in the spec is detected |
| red | tests | a check fails: a new test, or the code does not conform to the spec |
| green | code | the tests pass unchanged since red and the code conforms to the spec |
| refactor | code and tests | tests, spec conformance, types, static and names checks pass, and every seeded bug is detected |

Tests come first: red does not advance until there is at least one test file. After refactor the cycle returns to red for the next behaviour. New tests that already pass skip green.

`det.toml` names the checks under `[check]`. `types` (a strict type check) runs in green and refactor. `names` (a linter that refuses short and abbreviated names) and `static` run in refactor: write every name as full words from the start. A project may add its own checks, such as screenshots or known-answer vectors; they run with the tests in red, green and refactor, and `det test` names the one that fails.

When the task file numbers its behaviours (`- B0301: …`), red is complete when each number has a test whose name starts with it in lowercase, such as `b0301_refuses_an_empty_name`. Only tests written for this task count.

## Commands

- `det status` – phase, attempts used and how many lines of code green may still change. Check it before you write in green.
- `det test` – runs the checks of the current phase without advancing and shows only the first failure. Use it instead of the project's own commands.
- `det next` – runs the same checks and advances if they pass.
- `det spec` – from red, goes back to the spec phase if the spec is wrong.
- `det dispute "test: why"` – from green, when a test is wrong: sends the cycle back to red so the test can be corrected.
- `det hypothesis "cause"` – resets the attempt budget.
- `det object "file:line why"` – in refactor, when a seeded bug survives, the contract requires that code and no test can tell the difference. The bug stops blocking the phase and a person settles it later. A task has few of these.
- `det run` – drives the whole cycle itself, one short agent session per phase, raising the effort only when a session leaves the failure as it was. Inside such a session `det test` gives the quick answer (every check, and only the seeded bugs that already survived); the full verdict comes after the session.

## Spec conformance

When `det.toml` has a `conformance` command, `det` compares every transition of the code with the state graph the model checker exported from the spec. A difference names the state and the action, for example "the code accepts Loan(m3,b1) in state …; the spec forbids it". Fix the code so that it behaves as the spec says in that state.

The conformance command is an adapter kept with the spec. It explores the code breadth first from the initial state and prints one JSON line per step: `{"init": state}` once, then `{"from": state, "action": "Name(args)", "to": state}`. States use the model checker's shapes: objects for records, arrays for tuples, `{"#set": [...]}` for sets and `{"#map": [[key, value], ...]}` for functions. Action names match the spec's.

## Seeded bugs

In refactor, `det` changes the code one small edit at a time, each in a copy of the project so your files are never touched, and runs the tests and the spec conformance against each change: it swaps an operator (`>=` to `>`, `==` to `!=`, `+` to `-`, `and` to `or`, drops a `not`), adds one to an integer, flips a boolean, or alters a string without spaces such as `"no_copies"` or an `:atom`. For Rust and Python it works on the syntax tree and also swaps `min` and `max`, `is_some` and `is_none`, and turns `Some(x)` into `None`. If every check still passes with one of them, the phase fails and lists every such change with its file and line. Consequences:

- Code that no check tells apart from a broken version is rejected: remove it, or add the test that pins it.
- Tests should pin the boundary of each condition and the exact value of each code, key and constant the code returns.
- Weakening the tests shows.
- A value with no observable effect, such as a wait or a retry count, belongs in the constants file named in `det.toml`. Only a person edits that file and nothing in it is seeded; use its names and do not copy its numbers.

After the first accepted cycle only the changed lines are seeded. In red, a test file that was already accepted cannot be edited: put new tests in a new file. Changing one in refactor makes `det` seed the whole code base again.

## Seeded bugs in the spec

In the spec phase `det` also changes the `.tla` files one small edit at a time and runs the model checker on each. If the model checker still passes and the changed spec allows the same behaviour or more, the phase fails and names the line and the change. Add the invariant that forbids the new behaviour, or remove the text if it changes nothing. Keep the model's constants in the `.cfg` file.

## Rules

- Put the tests for one behaviour, with its boundary cases, in one cycle. Green limits how many lines of code may change in a cycle; an edit that would pass the limit is rejected.
- Every failed `det test` or `det next` outside red spends an attempt. Once the budget is spent, edits are blocked: read the failure, record the cause with `det hypothesis`, or stop and ask. Do not try variants blindly.
- If a test contradicts the task or the spec, do not work around it and do not break the code to please it: dispute it.
- Never edit `det.toml` or `.det/`, and do not edit the spec outside the spec phase.
- A file that matches no glob in `det.toml` cannot be edited. If the work needs one, stop and ask a person to list it. The same goes for a file outside the `writes` list of the task file.
- Code accepted in an earlier cycle is part of the contract: a test that contradicts it is the wrong one.
- Change spec, tests and code only with the edit tools. A change made by a shell command (`cat >`, `sed -i`, a script) is undone after the command.
- When several agents are involved, one writer per det project at a time (see the `agents-strategy` skill, section 8).
- Do not end your turn in green or refactor: close the cycle with `det next`.
