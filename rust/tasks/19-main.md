# Task 19: the det program

Everything `det` does is already in the library. This task writes the program that
reads the command line and calls it. It uses `det::commands`, `det::hooks`, `det::run`,
`det::relay` and `det::config`.

## Contract

The program is `src/main.rs`. It adds no module to the library and no crate.

```
det status | test | next | spec | mutate | trust
det hypothesis TEXT
det dispute TEXT
det run [TASK]
det guard | edited | shell | prompt | stop      (hooks: a JSON event on standard input)
```

`orchestrated` below is true when the environment variable `DET_ORCHESTRATED` is set
and not empty.

1. No first argument, or one that is not in the list above: write
   `usage: det COMMAND [ARGUMENT]` to standard error and exit with code 2. Nothing
   else happens, whatever the environment holds.
2. `DET_SOCKET` is set and not empty: the program is inside a sandbox and does not act.
   It sends, with `det::relay::ask` on that path, a request with every argument after
   the program's name, the current directory, and – for a hook – all of standard
   input, otherwise the empty string. It writes the reply's `stdout` and `stderr` to
   its own, and exits with the reply's code. If the relay cannot be reached, it writes
   `[det] the relay does not answer: ERROR` to standard error and exits with code 1.
3. A hook: parse standard input as JSON; if that fails, write
   `[det] the hook's input is not JSON` to standard error and exit with code 1.
   Call `det::hooks::hook` with the hook's name, the event, the directory in the
   `HOME` environment variable and `orchestrated`. Write the answer's message to
   standard error, followed by a line break, when it is not empty. Exit with the
   answer's code.
4. Any other command: the project is `det::hooks::find_root` of the current directory.
   With none, write `[det] no det.toml in this directory or its parents` to standard
   error and exit with code 1. Read and parse its `det.toml` with
   `det::config::parse`; on an error write `[det] ERROR` to standard error and exit
   with code 1.
   - `run`: call `det::run::run` with the project, the config, the optional task
     argument, the path of the running program (`std::env::current_exe`) and
     `orchestrated`, writing to standard output. Exit with its result.
   - otherwise: call `det::commands::command` with the command's name, the optional
     argument and `orchestrated`. Write its `stdout` and `stderr` to the program's own
     and exit with its code.

## Tests

Integration tests go in `tests/`, in a new file. Run the built program, whose path is
`env!("CARGO_BIN_EXE_det")`, with `std::process::Command`, each test in its own
`tempfile::tempdir()` as working directory and with `DET_SOCKET` and
`DET_ORCHESTRATED` removed from the environment unless the test is about them. Use
tiny projects whose checks are shell commands and `types = false`. Cover: the usage
error; no project; a `det.toml` that does not parse; `status` in a fresh project;
`next` advancing a phase; `hypothesis` and `dispute` receiving their text; a hook
allowing and refusing with code 2 and its message on standard error; invalid hook
input; and, with a `det::relay::serve` started by the test, a command and a hook going
through the relay with their arguments, directory and input.
