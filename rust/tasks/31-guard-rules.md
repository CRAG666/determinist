---
step_lines: 320
---
# Task 31: four more rules for edits

The guard decides which edits may happen. The port showed four cases it lets through
or handles badly: constants that no test can pin, accepted tests rewritten in red,
approvals that pile up, and a refactor phase with no size limit.

It changes `det::config`, `det::hooks` and `det::verify`. Existing tests stay as they
are; new tests go in new files. No crate may be added.

## Behaviours

- B01: `det::config::constants(text)` reads the top-level list `constants` of a
  `det.toml` – globs of files that only a person edits. Missing: an empty list. Not a
  list of strings: `Err("det.toml: constants has the wrong type")`. Text that is not
  TOML: `Err` with `det.toml is not valid TOML: ` and the parser's message.
- B02: the `guard` hook refuses an edit to a file that matches a `constants` glob, in
  every phase and before any other rule, with
  `NAME holds constants and only a person edits it`. It is logged as `{"denied": REASON}`.
- B03: `det::verify::seed_code` seeds no bug in a source file that matches a
  `constants` glob, read from `root/det.toml`. Such a file may still be listed under
  `src`.
- B04: in red, the `guard` hook refuses an edit to a test file that has a copy under
  `root/.det/verified`, with
  `NAME is an accepted test: add new tests in a new file`. When the record has an open
  dispute (`dispute` is set), the edit is allowed, because correcting a disputed test
  is what red is for then.
- B05: an approval is tied to one tool call. When the hook event has a `tool_use_id`,
  `guard` stores the approval as `PATH` followed by one tab and the id, and `edited`
  consumes only the approval with the same path and id. An event without an id works
  as before, with the path alone.
- B06: when the phase changes through `det::gates::apply`, approvals are already
  emptied; `guard` also drops, before adding a new approval, every stored approval for
  the same path, so that an edit the agent's tool failed to apply leaves nothing behind.
- B07: in refactor, the `guard` hook refuses an edit that would bring the lines of code
  changed since the last verified copy above the step limit, with
  `this edit would bring the refactor to LINES changed lines of code and the limit is LIMIT: refactor in smaller steps`.
  The changed lines are counted like `det::verify::green_lines`, against
  `root/.det/verified` in place of `root/.det/green_start`; the limit is
  `det::taskfile::step_limit`. With no verified copy there is no limit.

## Notes

`det::verify` gets `pub fn refactor_lines(root: &Path, config: &Config, edited: Option<(&Path, &str)>) -> usize`
for B07. The order of the guard's rules becomes: outside the project; undo shell
writes; B02; `det::guard::denial`; B04; B07; then the approval.

## Tests

Integration tests go in `tests/`, in new files, each in its own `tempfile::tempdir()`.
Use tiny projects whose checks are shell commands and `types = false`. Name each test
after the behaviour it covers, starting with its identifier in lowercase, such as
`b02_guard_refuses_a_constants_file`.
