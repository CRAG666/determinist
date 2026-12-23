# Task 17: the hooks

An agent's harness calls `det` at five moments: before an edit, after an edit, after a
shell command, when a person sends a prompt, and when the agent wants to stop. Each
call gets a JSON event and answers with an exit code; code 2 means "refused, and here
is why". This task builds them as one function. It uses `det::guard`, `det::gates`,
`det::store`, `det::files`, `det::verify`, `det::state` and `det::config`.

## Contract

A library module `det::hooks` in `src/hooks.rs`, declared in `src/lib.rs`. `serde_json`
is available, and `tempfile` for tests; no crate may be added.

```rust
pub struct Answer {
    pub code: i32,
    pub message: String,
}

pub fn find_root(start: &Path) -> Option<PathBuf>
pub fn hook(name: &str, event: &serde_json::Value, home: &Path, orchestrated: bool) -> Answer
```

`Answer` derives `Clone, Debug, Default, PartialEq, Eq`. Code 0 with an empty message
means "go on". A refusal has code 2 and the message `[det] REASON`.

`find_root` returns the nearest directory, starting at `start` and going up, that holds
a file named `det.toml`.

The event has `cwd`, the session's directory, and for the edit hooks
`tool_input.file_path`, plus either `tool_input.content` or `tool_input.old_string`,
`tool_input.new_string` and `tool_input.replace_all`. The project's config is read from
its `det.toml` with `det::config::parse`; if that fails, the answer has code 1 and the
error as message. The record is read with `det::store::read`, or is
`det::gates::initial`.

**Undoing shell writes** is the first step of `guard`, `shell` and `stop`: unless
`root/.det/mutating.json` exists, call `det::files::restore`. If it restored anything,
log `{"restored": [PATHS]}` and refuse with
`PATHS changed outside the edit tools and was restored: change spec, tests and code only with the edit tools, following the phases`,
where `PATHS` is the relative paths joined by `, `.

### `guard`

The project is `find_root` of the file's directory.

- No project there: if `find_root(cwd)` gives a project and the file is not under
  `home/.claude`, log `{"denied": REASON}` in that project and refuse with
  `FILE is outside the project: work inside it, following the phases`, where `FILE` is
  the full path. Otherwise go on.
- Undo shell writes.
- Decide with `det::guard::denial`. The file's kind is `det::files::kind_of`; the name
  is its file name; `lines_after` is
  `det::verify::green_lines(root, config, Some((file, PROPOSED)))`, where `PROPOSED` is
  `det::guard::proposed` of the file's current text (empty if it does not exist) and
  the event's fields. A denial is logged as `{"denied": REASON}` and refused.
- Otherwise add the file's path to `approved` with `det::store::update` and go on.

### `edited`

The project is `find_root` of the file's directory; with none, go on. If the file's
path is not in `approved`, go on. Otherwise remove one occurrence of it, then:

- in green, if `det::verify::green_lines(root, config, None)` is above
  `config.limits.step_lines`: `det::files::restore`, and refuse with
  `the edit brought the phase past LIMIT changed lines of code and was undone: make the checks pass with a smaller change`;
- otherwise seal the file with `det::files::seal`, unless its kind is `Free`.

### `shell`

The project is `find_root(cwd)`; with none, go on. Undo shell writes.

### `prompt`

The project is `find_root(cwd)`. With a project and `orchestrated` false, seal every
guarded file (`det::files::seal` with `None`). Always go on.

### `stop`

The project is `find_root(cwd)`; with none, go on. Undo shell writes. Then:

- `orchestrated` true: in red, or with `budget` 0, go on. Otherwise run
  `det::gates::judge`. On `Fail(reason)`, apply `Event::GateFailed` and refuse with
  `REASON: the PHASE phase is not complete, keep working on it`. On `Refuse(message)`
  answer with code 1 and the message. On `Advance`, go on.
- `orchestrated` false: if the event's `stop_hook_active` is true, go on. In green or
  refactor with `budget` above 0, refuse with
  ``cycle left open in the PHASE phase: close it with `det next` ``
  (no trailing space). Otherwise go on.

### Anything else

Code 1 and the message `[det] unknown hook: NAME`.

## Tests

Integration tests go in `tests/`, in a new file, each in its own `tempfile::tempdir()`,
with a second temporary directory as `home`. Use tiny projects whose checks are shell
commands and `types = false`. Cover `find_root`, each bullet of each hook with its
exact message, the log entries, the approval being added and consumed, and a file
changed behind the hooks being restored.
