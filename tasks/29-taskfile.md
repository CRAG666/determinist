# Task 29: the task file drives the cycle

Tasks 23 and 24 can read executable examples and numbered behaviours from a task file.
This task makes the gates use them, and lets a task file set its own step limit. With
it, the red phase ends on a count, a contract that contradicts itself is refused before
any session, and the examples are a check like any other.

It changes `det::gates`, `det::run`, `det::hooks` and `det::commands`, adds
`det::taskfile`, and uses `det::examples` and `det::behaviours`. Existing tests stay as
they are; new tests go in new files. No crate may be added.

## Contract

### `det::taskfile` in `src/taskfile.rs`

```rust
pub fn remember(root: &Path, task: &str) -> std::io::Result<()>
pub fn current(root: &Path) -> Option<String>
pub fn step_lines(text: &str) -> Option<u64>
pub fn step_limit(root: &Path, config: &Config) -> u64
```

- `remember` writes the task file's path, relative to `root`, to `root/.det/task`,
  creating `root/.det` if needed. `current` returns the text of the task file that
  path names, or `None` when `root/.det/task` or the task file is missing.
- `step_lines` reads the limit a task file sets for itself. A task file may begin with
  a block between two lines that are exactly `---`; inside it, a line `step_lines: N`
  with `N` a whole number of 1 or more gives `Some(N)`. Anything else gives `None`.

  ```
  ---
  step_lines: 400
  ---
  # Task …
  ```
- `step_limit` is the task's own limit when `current(root)` has one, and
  `config.limits.step_lines` otherwise.

### `det::run`

Before the loop, after the task file is known to exist, `run` calls `remember` with its
path. Then it reads the examples of the task file; if `det::examples::contradictions`
finds any, it refuses with the first message.

In a round whose verdict is `Fail("nothing fails: write a failing test first")`: when
the task file lists behaviours (`det::behaviours::listed` is not empty), the run is
complete at once, whatever the level. No session starts to ask whether something is
missing. A task file without behaviours keeps today's rule.

The prompt's `lines` uses `step_limit` in place of `config.limits.step_lines`.

### `det::gates`

`judge` reads the current task with `det::taskfile::current`. With none, nothing below
applies.

**The contract check.** When the task file has examples, the checks used by red, green
and refactor gain one, right after `test`: `det::examples::failures` with the time
limit `config.limits.check_seconds`. No failures reports `[det] contract: ok`. Failures
report `[det] contract: failed` followed by one entry holding the messages, one per
line, and count as a failed check. It is logged as a plain check named `contract`,
with `raw_chars` and `shown_chars` both the length of that text. Contradictions among
the examples are `Refuse` with the first message, before any check runs.

**Behaviours in red.** When the task file lists behaviours, rule 4 of red changes. With
every check passing:

- some behaviours have no test (`det::behaviours::missing` is not empty):
  `Fail("these behaviours have no test yet: B02, B05")`, with the identifiers joined by
  `, `, whether or not the test files changed;
- none is missing and the test files did not change:
  `Fail("nothing fails: write a failing test first")`, as today;
- none is missing and the test files changed: `Advance(NewTestsPassed)`, as today.

### `det::hooks` and `det::commands`

The `guard` and `edited` hooks, and `det status`, use `det::taskfile::step_limit` where
they used `config.limits.step_lines`.

## Tests

Integration tests go in `tests/`, in new files, each in its own `tempfile::tempdir()`.
Use tiny projects whose checks are shell commands and `types = false`. Cover each
function of `taskfile`; `run` remembering the task, refusing contradictory examples,
and completing without a session when behaviours are listed and nothing fails; the
contract check passing and failing in red and in green, with its report and log entry;
each case of behaviours in red; and the task's own step limit in `status`, in the
prompt, and in `guard` refusing an edit that the project's limit would allow.
