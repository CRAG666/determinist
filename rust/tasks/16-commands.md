# Task 16: the commands

`det status`, `det test`, `det next` and the others are thin: each reads the state, asks
a gate or applies an event, and reports. This task builds them as one function that
returns what the command would print and its exit code. It uses `det::gates`,
`det::store`, `det::state`, `det::verify`, `det::checks` and `det::config`.

## Contract

A library module `det::commands` in `src/commands.rs`, declared in `src/lib.rs`.
`tempfile` is available for tests; no crate may be added.

```rust
pub struct Output {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

pub fn command(
    root: &Path,
    config: &Config,
    name: &str,
    argument: Option<&str>,
    orchestrated: bool,
) -> Output
```

`Output` derives `Clone, Debug, Default, PartialEq, Eq`. Every line written ends with a
line break. A refusal is one line on `stderr`, `[det] REASON`, with code 1 and nothing
on `stdout` unless said otherwise. The record is read with `det::store::read`, or is
`det::gates::initial` when there is none.

In the messages, `PHASE` is the phase's name; `KINDS` is `spec` in spec, `tests` in
red, `src` in green and `src or tests` in refactor; `USED` is
`det::state::attempts_used`, and `LIMIT` is `config.limits.attempts`.

### `status`

One line, code 0:
`[det] phase: PHASE – only KINDS can be edited – attempts USED/LIMIT – changed lines in green LINES/STEP`
where `LINES` is `det::verify::green_lines(root, config, None)` in green and 0 in any
other phase, and `STEP` is `config.limits.step_lines`.

### `test`

Runs `det::gates::judge` and writes its lines to `stdout`.

- `Advance`: one more line, `[det] PHASE is complete`. Code 0. No state changes.
- `Fail(reason)`: outside red, apply `Event::GateFailed` and write
  `[det] attempt USED/LIMIT` to `stdout`, with the new count. Then refuse with the reason.
- `Refuse(message)`: refuse with the message.

### `next`

When `orchestrated` is true, refuse with
``​`det run` advances the phases: stop when `det test` says the phase is complete`` and
judge nothing.

Otherwise as `test`, except on `Advance(event)`: apply the event with
`det::gates::apply`, and write `[det] phase: PHASE – only KINDS can be edited` for the
new phase. When the event was `TestsCorrected` the phase is still red: judge again and
continue the same way, without writing that line for it.

### `spec`

Reopens the spec with `Event::SpecReopened`. Outside red, refuse with
`the spec can only be reopened from the red phase`. If the state does not allow the
event, refuse with `a disputed test must be corrected before the spec is reopened`.
Otherwise write the phase line of `next`. Code 0.

### `dispute`

`argument` is the reason. Outside green, refuse with
`a test can only be disputed from the green phase`. With `allowance` 0, refuse with
`this cycle has used its disputes: stop and report what is wrong`. Otherwise log
`{"dispute": REASON}` with `det::store::log`, apply `Event::TestDisputed` with the
reason, and write the phase line of `next`. Code 0.

### `hypothesis`

`argument` is the cause. With `budget` above 0, refuse with
`a hypothesis is only needed once the attempt budget is spent`. Otherwise log
`{"hypothesis": CAUSE}`, apply `Event::Hypothesis`, and write
`[det] hypothesis recorded, attempt budget reset`. Code 0.

### `mutate`

Seeds bugs in all the code. First the `test` check with `det::checks::check`, if the
project has test files; if it fails, write `[det] test: failed` and its `shown` text
and return code 1. Then `det::verify::seed_code` with `everything` true and the
seconds that check took (0 without tests). Write the mutation line that
`det::gates::judge` writes in refactor, for a survivor or for none. Code 1 with a
survivor, 0 without. An error is a refusal with its message.

### `trust`

When `orchestrated` is true, refuse with `only a person takes code as verified`.
Otherwise `det::verify::record_verified` and one line:
`[det] the current code and tests are taken as verified: from now on bugs are seeded only in the lines that change`.
Code 0.

### Anything else

Refuse with `unknown command: NAME`.

## Tests

Integration tests go in `tests/`, in a new file, each in its own `tempfile::tempdir()`.
Use tiny projects whose checks are shell commands and `types = false`. Cover each
command's success and each refusal with its exact text, the attempt count after a
failed `test`, `next` under `orchestrated`, and `next` going through `TestsCorrected`.
