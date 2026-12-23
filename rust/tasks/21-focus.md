# Task 21: focused checks and remembered verdicts for seeded bugs

Seeding a bug runs every check, and in a compiled project every check recompiles
everything. Most bugs are noticed by the tests of the file they are in. This task lets
a project name a focused test command, tries it first, and remembers what it showed.
The verdict does not change: a bug still survives only if the full checks pass.

It changes `det::config` and `det::verify`. Existing tests stay as they are; new tests
go in new files.

## Contract

### `det::config`

`focus` is a new optional entry under `[check]`: a command with the placeholder
`{stem}`.

```toml
[check]
focus = "cargo test -q --test {stem}"
```

It is read like any other check, so `Config::check("focus")` returns it. It is not an
extra check: `Config::extra_checks` leaves it out, as it leaves out `spec`, `test`,
`conformance`, `static` and `types`.

### `det::verify`

```rust
pub fn focus_command(config: &Config, source: &Path) -> Option<String>
pub fn verdict_key(root: &Path, config: &Config, source: &Path, seeded: &str) -> Option<String>
pub fn remember(root: &Path, key: &str) -> std::io::Result<()>
pub fn remembered(root: &Path, key: &str) -> bool
```

- `focus_command`: the `focus` command with every `{stem}` replaced by the source
  file's name without its extension (`src/config.rs` gives `config`). `None` when the
  config has no `focus`.
- `verdict_key`: `None` when the config has no `focus`. Otherwise the SHA-256, as
  lowercase hex, of these parts in order, each followed by one zero byte: the focused
  command for that source; `seeded`, the source file's whole text with the bug in it;
  then, for each test file that belongs to the source, its path relative to `root`
  and its bytes. A test file belongs to the source when it matches `config.tests` and
  its name without extension equals the source's stem or starts with the stem followed
  by `_`. They are taken in sorted order.
- `remember` adds the key to `root/.det/verdicts.json`, a JSON array of strings kept
  sorted and without repeats, creating the file and `root/.det` if needed.
- `remembered` is whether the key is in that file. A missing or unreadable file is `false`.

### `seed_code` with a focus

With no `focus` in the config, `seed_code` behaves exactly as before.

With one, before seeding it runs the focused command of each source file once, on the
unchanged project, with the time limit `mutant_timeout(config, seconds)`. A source
whose focused command does not pass there has no focus for this run.

Then, for each seeded bug, in the file that holds it:

1. If the file has a focus and its `verdict_key` is remembered, the bug is detected.
   Nothing runs.
2. If the file has a focus, run its focused command with the same time limit. If it
   fails without running out of time, the bug is detected, and its key is remembered.
3. Otherwise judge the bug as before, with the full sequence of checks and its retry.
   Nothing is remembered from this step.

The seeded file and its text are found by comparing each source with what it held
before seeding began.

## Tests

Integration tests go in `tests/`, in new files, each in its own `tempfile::tempdir()`.
Use tiny projects whose checks are shell commands and `types = false`, with scripts as
focused commands that record their calls in a file. Cover: `extra_checks` without
`focus`; `focus_command`; each part of `verdict_key` changing the key, and the choice
of test files; `remember` and `remembered`, with repeats and a missing file; a bug the
focus detects, with the full `test` check never run for it; the same bug the second
time, with nothing run; a bug the focus does not detect and the full checks do; a
survivor of both; and a source whose focused command fails on the unchanged project,
which is then judged by the full checks only.
