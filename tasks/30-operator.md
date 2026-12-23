# Task 30: the operator's commands

Task 25 built, as library functions, a checkout per task and a record of what the
orchestrator spends. This task makes them commands, so that an orchestrator decides and
`det` acts the same way every time.

It changes `det::commands` and `src/main.rs`, and uses `det::worktasks` and
`det::cost`. Existing tests stay as they are; new tests go in new files. No crate may
be added.

## Contract

### `src/main.rs`

Three more commands are known: `task`, `spent` and `cost`. For every command that is
not a hook and not `run`, the argument given to `det::commands::command` is all the
words after the command's name, joined by one space; with no such words there is no
argument. So `det task start parser` passes `start parser`, and
`det dispute "wrong test"` still passes `wrong test`.

### `det::commands`

Three more names in `command`. A refusal is as for the other commands: `[det] REASON`
on `stderr`, code 1.

**`task`** – the argument is `start NAME` or `accept NAME`.

- `start NAME`: `det::worktasks::start(root, NAME)`. On success, one line:
  `[det] task NAME: work in PATH`, with the path it returned. Code 0.
- `accept NAME`: `det::worktasks::accept(root, config, NAME)`. On success, one line:
  `[det] task NAME: accepted`. Code 0.
- An error from either is a refusal with its text.
- Any other argument, or none: refuse with
  `usage: det task start NAME | det task accept NAME`.

**`spent`** – the argument is `TOKENS USD` optionally followed by a note: a whole
number, a decimal number, and the rest of the words as the note (empty when there are
none). It calls `det::cost::spent` with the record's phase, then writes
`det::cost::line(&det::cost::totals(root))`. Code 0. An argument that does not start
with those two numbers is refused with `usage: det spent TOKENS USD [NOTE]`.

**`cost`** – writes `det::cost::line(&det::cost::totals(root))`. Code 0.

## Tests

Integration tests go in `tests/`, in new files. For `task`, each test makes its own git
repository in a `tempfile::tempdir()` (`git init`, an identity set with `git config`,
one commit) with a tiny det project in it. Cover: `task start` printing the checkout
that now exists; `task accept` after a commit in that checkout; an error from each as a
refusal; the usage refusal; `spent` with and without a note, its log entry and its
line; the usage refusal of `spent`; `cost` on a log with sessions and orchestrator
entries; and, through the built program (`env!("CARGO_BIN_EXE_det")`), that several
words reach the command as one argument for `task`, `spent` and `dispute`.
