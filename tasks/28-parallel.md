# Task 28: the gates seed bugs in copies

Task 22 built seeding in private copies of the project, several bugs at once, with
every survivor reported. This task makes the refactor gate and `det mutate` use it, so
that the working tree is never changed and one session can close every survivor.

It changes `det::config`, `det::verify`, `det::gates`, `det::commands` and `det::run`,
and uses `det::copies`, `det::store`. Existing tests stay as they are; new tests go in
new files. No crate may be added.

## Contract

### `det::config`

```rust
pub fn jobs(text: &str) -> Result<u64, String>
```

Reads `jobs` under `[limits]` in the text of a `det.toml`: how many bugs are tried at
once. Missing table or key: `Ok(4)`. A whole number of 1 or more: that number. Anything
else: `Err("det.toml: jobs has the wrong type")`. Text that is not TOML: `Err` with
`det.toml is not valid TOML: ` and the parser's message.

### `det::verify`

```rust
pub struct Report {
    pub survivors: Vec<String>,
    pub count: usize,
    pub timeouts: usize,
    pub scope: &'static str,
}

pub fn seed_code_in_copies(
    root: &Path,
    config: &Config,
    phase: Phase,
    everything: bool,
    seconds: f64,
    jobs: u64,
) -> Result<Report, String>

pub fn survivors_file(root: &Path) -> PathBuf
```

`Report` derives `Clone, Debug, PartialEq, Eq`.

`seed_code_in_copies` decides the same things as `seed_code` – the scope, which lines,
when a bug is detected, the retry after a time limit, the focused command and the
remembered verdicts – with these differences:

- The bugs are tried with `det::copies::seed` and `jobs` workers. Every check of the
  judge runs in the worker's copy: the copy's root takes the place of `root` for the
  commands, for the state graph and for finding which source holds the bug. Remembered
  verdicts are still read from and written to `root`.
- Before seeding, the focused command of each source is tried on the unchanged project
  in `root`, as in `seed_code`.
- Each bug is logged before it is tried, with `det::store::log` in `root`:
  `{"seeding": LABEL}`.
- `survivors` holds every survivor, in order. `timeouts` counts the bugs that ran out
  of time twice.
- `survivors_file(root)` is `root/.det/survivors.txt`. After seeding it holds one
  survivor per line; with no survivors the file is removed.
- An error from `det::copies::seed` is returned as `Err` with its text.

### `det::gates`

In the refactor phase `judge` reads `root/det.toml` and calls `seed_code_in_copies`
with `det::config::jobs` of that text, in place of `seed_code`. An error reading or
parsing is `Refuse` with its message. What it reports stays the same, with the first
survivor in the place of the only one:

- no survivor: `[det] mutation: ok, N bugs seeded in SCOPE, all detected`, with
  ` (T by timeout)` when there were any;
- survivors: the line it reports today for one survivor, with the first of them, and
  `Fail("a seeded bug survives")`.

The log entry of the mutation check gains one key, `"survivors"`, with the whole list.

### `det::commands`

`mutate` uses `seed_code_in_copies` the same way, with `everything` true.

### `det::run`

When `survivors_file(root)` exists, the report given to the session's prompt ends with
the line `Seeded bugs that survive:` followed by each survivor on its own line.

## Tests

Integration tests go in `tests/`, in new files, each in its own `tempfile::tempdir()`.
Use tiny projects whose checks are shell commands and `types = false`. Cover: `jobs`
in each case; a project with several survivors, with every one in `survivors`, in the
file, and in the log; no survivors and the file removed; the project's own files never
changed while bugs are tried; the `{"seeding": …}` lines; the gate's line with the
first survivor; `det mutate`; and the session prompt listing the survivors.
