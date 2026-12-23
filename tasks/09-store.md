# Task 09: det's state on disk

`det` keeps a project's phase and bookkeeping in `.det/state.json` and a history in
`.det/log.jsonl`. Hooks and commands run as separate processes, sometimes at the same
moment, so every change to the state goes through one function that holds a file lock.
This task builds that. It uses `det::state` from task 01.

## Contract

A library module `det::store` in `src/store.rs`, declared in `src/lib.rs`. The crates
`serde`, `serde_json` and, for tests, `tempfile` are available; no other crate may be
added. File locking is in the standard library (`std::fs::File::lock`).

```rust
pub struct Record {
    pub state: State,
    pub tests_digest: String,
    pub spec_digest: Option<String>,
    pub dispute: Option<String>,
    pub disputed_digest: Option<String>,
    pub approved: Vec<String>,
}

pub fn read(root: &Path) -> std::io::Result<Option<Record>>
pub fn update<T>(
    root: &Path,
    initial: impl FnOnce() -> Record,
    change: impl FnOnce(&mut Record) -> T,
) -> std::io::Result<(Record, T)>
pub fn log(root: &Path, phase: Phase, event: serde_json::Value) -> std::io::Result<()>
```

`Record` derives `Clone, Debug, PartialEq, Eq`.

### The state file

`root/.det/state.json` holds one JSON object:

```json
{"phase": "red", "budget": 3, "allowance": 2, "disputed": false,
 "tests_digest": "…", "spec_digest": null, "dispute": null,
 "disputed_digest": null, "approved": []}
```

`phase` is the phase's name (`spec`, `red`, `green`, `refactor`); `budget`, `allowance`
and `disputed` are the other fields of `State`.

- `read` returns `Ok(None)` when the file does not exist, and the record when it does.
  A file that is not this JSON gives an error of kind `InvalidData`.
- `update` creates `root/.det` if needed, takes an exclusive lock on `root/.det/lock`,
  loads the record – or calls `initial` when there is no state file – applies `change`,
  writes the record, releases the lock, and returns the written record with what
  `change` returned. Two processes or threads that call `update` at once never lose a
  change: each sees the other's write.

### The log

`log` creates `root/.det` if needed and appends one line to `root/.det/log.jsonl`: the
JSON object `event` with a `"phase"` key added, holding the phase's name. `phase` comes
first in the line. When `event` is not a JSON object the error kind is `InvalidInput`
and nothing is written.

## Tests

Integration tests go in `tests/`, in a new file, each in its own `tempfile::tempdir()`.
Cover: `read` with no file, a round trip of every field through `update` and `read`,
`initial` used only when there is no file, the exact keys of the state file, an invalid
file, many threads each adding one entry to `approved` through `update` with none lost,
the log line's content and order of appended lines, and a non-object event.
