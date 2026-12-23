# Task 10: running a project's checks

A project's `det.toml` names its checks. This task builds the functions that run one of
them and say what happened: a plain check, the model checker, the tool version pins and
the spec conformance check. It uses `det::config`, `det::exec`, `det::files`,
`det::graph` and `det::session` from earlier tasks.

## Contract

A library module `det::checks` in `src/checks.rs`, declared in `src/lib.rs`. `tempfile`
is available for tests; no crate may be added.

```rust
pub struct Report {
    pub passed: bool,
    pub seconds: f64,
    pub raw_chars: usize,
    pub shown: String,
}

pub enum Conformance {
    Conforms { reached: usize, states: usize },
    Differs(String),
    TimedOut,
}

pub fn command(config: &Config, name: &str) -> Option<String>
pub fn check(root: &Path, config: &Config, name: &str) -> Option<Report>
pub fn model_check(root: &Path, config: &Config, timeout: Duration) -> Outcome
pub fn pinned(root: &Path, config: &Config) -> Result<(), String>
pub fn conformance(root: &Path, config: &Config, timeout: Duration) -> Conformance
```

`Report` derives `Clone, Debug, PartialEq`; `Conformance` derives
`Clone, Debug, PartialEq, Eq`. `Outcome` is `det::exec::Outcome`. Every command runs
with `det::exec::run` in `root`, with no extra environment.

### `command`

The command of that check in `config`, or `None` when there is none. When
`config.offline` is true the command is wrapped with `det::session::offline`.

### `check`

`None` when the project has no such check. Otherwise it runs `command` with a time
limit of `config.limits.check_seconds` and reports:

- `passed`: the command's result;
- `seconds`: how long it took;
- `raw_chars`: the number of characters of its output;
- `shown`: empty when it passed; when it failed, the last
  `config.limits.output_lines` lines of the output, joined by line breaks.

For the check named `spec`, it runs through `model_check` with the same time limit.

### `model_check`

Runs the `spec` command with the given time limit and returns its outcome. A model
checker leaves trace files next to the spec when it finds an error. Any file that
matches `config.spec` after the run and did not before it is deleted before returning.

### `pinned`

For each pair of `config.versions`, in order, runs the command (time limit
`config.limits.check_seconds`) and compares its output, trimmed, with the pinned text.
The first difference gives
``Err("`COMMAND` prints `OUTPUT` and det.toml pins `PINNED`")``, with the trimmed
output. With no differences, `Ok(())`.

### `conformance`

Compares the code with the state graph at `root/.det/spec.dot`.

1. No such file: `Differs` with
   `the spec check left no state graph at .det/spec.dot (TLC: -dump dot,actionlabels .det/spec.dot)`.
2. The graph is read with `det::graph::read`; an error from it is returned as `Differs`.
3. The `conformance` command runs with the given time limit. If it ran out of time, the
   result is `TimedOut`.
4. Its output lines go to `det::graph::conformance`. A difference is returned as
   `Differs` with that message.
5. Otherwise, if the command failed, `Differs` with
   `the conformance command failed:` then a line break and the last
   `config.limits.output_lines` lines of its output that do not start with `{`.
6. Otherwise `Conforms`, with the number of states reached and `Graph::states`.

A project without a `conformance` check is the caller's concern: this function is only
called when there is one.

## Tests

Integration tests go in `tests/`, in a new file, each in its own `tempfile::tempdir()`.
Build `Config` values with `det::config::parse` and use shell commands such as `echo`,
`exit 1`, `printf` and `touch` as checks. Write small `spec.dot` files by hand. Cover:
`command` with and without `offline`; `check` passing, failing with more lines than
`output_lines`, and missing; `model_check` deleting a new trace file and keeping the
old ones; `pinned` matching and differing; and each numbered case of `conformance`.
