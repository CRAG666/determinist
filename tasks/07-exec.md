# Task 07: running commands

Every check in `det` is a shell command with an exit code. This task builds the one
function that runs them: with a time limit, in a fixed environment, and without leaving
processes behind.

## Contract

A library module `det::exec` in `src/exec.rs`, declared in `src/lib.rs`. The crate
`libc` is available; no other crate may be added.

```rust
pub struct Outcome {
    pub passed: bool,
    pub output: String,
    pub timed_out: bool,
}

pub fn run(command: &str, cwd: &Path, timeout: Option<Duration>, env: &[(&str, &str)]) -> Outcome
```

`Outcome` derives `Clone, Debug, PartialEq, Eq`.

- The command runs as `sh -c COMMAND` with `cwd` as its working directory.
- `output` holds what the command wrote to standard output and standard error, both in
  one stream, in the order written. Bytes that are not UTF-8 are replaced.
- `passed` is true only when the command exits with code 0.
- The environment is the caller's, then `PYTHONHASHSEED=0`, `TZ=UTC`, `LC_ALL=C.UTF-8`
  and `PWD` set to `cwd`, then the pairs of `env`. A later one replaces an earlier one
  with the same name.
- The command gets its own process group. When `timeout` passes, every process of the
  group is killed with SIGKILL; `timed_out` is true, `passed` is false, and `output`
  holds what was written until then.
- `run` returns as soon as the command exits or is killed. It does not wait for a
  background process that the command left running, and it kills the group before it
  returns, so no process of the command outlives the call.
- If the shell cannot be started, `passed` is false and `output` holds the error.

Standard input is empty.

## Tests

Integration tests go in `tests/`, in a new file. Use short commands such as `echo`,
`exit 3`, `sleep` and `printenv`. Cover: both streams in order, the exit code, each
fixed variable and `PWD`, an `env` pair replacing a fixed variable, a timeout that
returns in well under the command's own duration and reports partial output, that a
child of the command is gone after a timeout, and a command that leaves a background
process holding the output open. Keep every timeout under two seconds.
