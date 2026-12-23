# Task 18: det run

`det run` drives a task to the end by itself: it asks each phase's gate, and when a
gate fails it starts one agent session for that phase, raising the effort only when
the gate fails again. This task builds that loop. It uses `det::gates`, `det::store`,
`det::session`, `det::exec`, `det::relay`, `det::files`, `det::verify`, `det::state`
and `det::config`.

## Contract

A library module `det::run` in `src/run.rs`, declared in `src/lib.rs`. `serde_json` is
available, and `tempfile` for tests; no crate may be added.

```rust
pub struct Setup<'a> {
    pub root: &'a Path,
    pub config: &'a Config,
    pub task: Option<&'a str>,
    pub det: &'a Path,
    pub orchestrated: bool,
}

pub fn run(setup: &Setup, out: &mut dyn std::io::Write) -> i32
```

`det` is the path of the `det` program itself. Every line goes to `out`, ending with a
line break; the result is the exit code. A refusal is the line `[det] REASON` and code 1.

### Before the loop

1. `orchestrated` is true: refuse with ``​`det run` is already driving this session``.
2. The config has no `[agent]`: refuse with `det.toml has no [agent] table`.
3. The task file is `task`, or the agent's `task`. If `root` joined with it is not a
   file: refuse with `there is no task file at TASK`.
4. When the agent's `sandbox` is true and no `bwrap` program is found on `PATH`: refuse
   with ``the sandbox needs bubblewrap (bwrap): install it, or set `sandbox = false` under [agent]``.
   Otherwise, with `sandbox` true, start `det::relay::serve` on `root/.det/socket`. Its
   handler runs the `det` program with the request's arguments, the request's `stdin`
   as input, the environment variable `DET_ORCHESTRATED=1`, and as working directory
   the request's `cwd` when it lies under `root`, else `root`. The reply is the
   program's exit code and what it wrote to each stream.
5. Seal every guarded file: `det::files::seal` with `None`.

### The loop

It keeps `level`, starting at 0, and the totals of sessions, output tokens and cost.
Each round reads the record (`det::store::read`, or `det::gates::initial`) and runs
`det::gates::judge`, writing its lines to `out`.

- `Refuse(message)`: refuse with it.
- `Advance(event)`: apply it with `det::gates::apply`. If the phase changed, write
  `[det] phase: PHASE – only KINDS can be edited` for the new phase, where `KINDS` is
  `spec`, `tests`, `src` or `src or tests`. Set `level` to 0. If the round began in red,
  remember whether the event was `NewTestsPassed`. If the round began in refactor and
  the last red round ended with `NewTestsPassed`, the run is complete. Go to the next
  round.
- `Fail(reason)`:
  1. If the reason is `nothing fails: write a failing test first` and `level` is above
     0, the run is complete.
  2. The efforts are the agent's `phase_efforts` for this phase's name, or else its
     `efforts`. If `level` equals their count, refuse with
     `PHASE: REASON, even at effort LAST. A person has to look`.
  3. Give the phase its whole budget back: with `det::store::update`, set
     `state.budget` to `config.limits.attempts`.
  4. Build the prompt with `det::session::prompt`: the task file's name, the `det`
     path, `config.limits.attempts`, the phase, the three glob lists, `lines` as
     `step_lines` minus `det::verify::green_lines(root, config, None)` (not below 0),
     `covered_by_spec` true when the config has a `conformance` check, and as report
     the gate's lines followed by the reason.
  5. The command is the agent's `command` with `{prompt}` replaced by
     `det::session::quote` of the prompt and `{effort}` by the effort at `level`. With
     the sandbox, it is wrapped with `det::session::sandboxed`. The read-only paths
     are, keeping only those that exist: `root/.det`, `root/det.toml`,
     `root/.opencode/plugins`, the `det` program, the directories `hooks`, `pi` and
     `opencode` next to it, and every file of the kinds the phase may not edit (spec
     files outside spec, tests outside red and refactor, code outside green and
     refactor).
  6. Run it with `det::exec::run` in `root`, time limit
     `config.limits.session_seconds`, and the environment `DET_ORCHESTRATED=1`,
     `DET_PHASE` (the phase's name), `DET_EFFORT`, and with the sandbox `DET_SOCKET`
     (the socket's path).
  7. Undo shell writes: `det::files::restore`. If it restored anything, write
     `[det] restored after shell writes: PATHS`, joined by `, `.
  8. If the command failed without running out of time, refuse with
     `the agent command failed:` followed by a line break and the last
     `config.limits.output_lines` lines of its output.
  9. Read `det::session::usage` from the output. Log, with `det::store::log`,
     `{"session": PHASE, "effort": EFFORT, "seconds": S, "timed_out": …}` plus each
     usage field that has a value, under its field name. Write
     `[det] PHASE: session at effort EFFORT – S s` followed, for each usage field that
     has a value, by `, VALUE NAME`. `S` is whole seconds.
  10. Add the output tokens and cost to the totals and one to the sessions. If the
      record's phase is still the round's phase, add one to `level`; otherwise set it
      to 0.

### Completion

`[det] complete: N sessions, T output tokens, $C`, with `C` to four decimals. Code 0.

## Tests

Integration tests go in `tests/`, in a new file, each in its own `tempfile::tempdir()`.
Use tiny projects whose checks are shell commands, `types = false`, `sandbox = false`,
and agents that are shell commands: one that does nothing, one that prints a usage
line, one that fails. Cover each refusal before the loop, a project where every gate
already passes, an agent that never satisfies the gate with the efforts tried in order
and the final refusal, the session line and log entry with usage, the totals, a failing
agent command, and a file the agent wrote through the shell being restored.
