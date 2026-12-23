# Task 25: a checkout per task, and the orchestrator's cost

Tasks run at the same time only when each has its own checkout, and preparing one by
hand takes several steps that are easy to get wrong. The orchestrator's own spending is
not recorded anywhere. This task builds both as library functions; turning them into
commands is a later task. It adds two modules and changes none.

It uses `det::store`, `det::verify`, `det::files`, `det::config` and `det::exec`. No
crate may be added; `serde_json` is available, and `tempfile` for tests.

## Contract

### `det::worktasks` in `src/worktasks.rs`

```rust
pub fn start(root: &Path, name: &str) -> Result<PathBuf, String>
pub fn accept(root: &Path, config: &Config, name: &str) -> Result<(), String>
```

`root` is a det project inside a git repository. `TOP` is the repository's top
directory (`git rev-parse --show-toplevel`, run in `root`), and `INSIDE` is `root`'s
path relative to `TOP`, which may be empty. Git is run with `det::exec::run`.

`start`:

1. `name` must be one or more of `a`–`z`, `0`–`9` and `-`. Otherwise:
   `Err("a task name is made of lowercase letters, digits and -")`.
2. Run `git worktree add -q CHECKOUT -b det/NAME` in `TOP`, where `CHECKOUT` is `TOP`'s
   path with `.det-NAME` appended to its last component (`/work/app` gives
   `/work/app.det-NAME`). If git fails: `Err` with its output, trimmed.
3. Copy `root/.det` to `CHECKOUT/INSIDE/.det`, leaving out the entries named `copies`,
   `socket`, `lock` and `mutating.json`, so that the new checkout starts in the same
   phase with the same verified files.
4. Return `CHECKOUT/INSIDE`.

`accept`:

1. If `git status --porcelain` in `CHECKOUT` prints anything:
   `Err("the task's checkout has changes that are not committed")`.
2. Run `git merge -q --no-edit det/NAME` in `TOP`. If it fails, run `git merge --abort`
   and return `Err("the task does not merge cleanly: OUTPUT")` with git's output, trimmed.
3. Take the merged files as verified: `det::verify::record_verified(root, config)`,
   and with `det::store::update` (the initial record being the one already on disk)
   set `tests_digest` to `det::files::digest(root, &config.tests)`.
4. Run `git worktree remove --force CHECKOUT` and `git branch -D det/NAME` in `TOP`.

A project with no state file gives `Err("the project has no det state yet")` from
`accept`, before anything else.

### `det::cost` in `src/cost.rs`

```rust
pub struct Totals {
    pub sessions: u64,
    pub worker_tokens: u64,
    pub worker_usd: f64,
    pub orchestrator_tokens: u64,
    pub orchestrator_usd: f64,
}

pub fn spent(root: &Path, phase: Phase, tokens: u64, usd: f64, note: &str) -> std::io::Result<()>
pub fn totals(root: &Path) -> Totals
pub fn line(totals: &Totals) -> String
```

`Totals` derives `Clone, Debug, Default, PartialEq`.

- `spent` records what the orchestrator used, with `det::store::log`:
  `{"orchestrator": NOTE, "output_tokens": TOKENS, "cost_usd": USD}`.
- `totals` reads `root/.det/log.jsonl`. A line with a `session` key is one worker
  session and adds its `output_tokens` and `cost_usd` to the worker totals. A line with
  an `orchestrator` key adds its `output_tokens` and `cost_usd` to the orchestrator
  totals. A missing key adds nothing. A missing file, or a line that is not a JSON
  object, is skipped.
- `line` is
  `[det] cost: N sessions, W worker tokens, $A; orchestrator O tokens, $B; total $C`
  with the three amounts to four decimals.

## Tests

Integration tests go in `tests/`, in new files, each in its own `tempfile::tempdir()`
holding a git repository made by the test (`git init`, an identity set with
`git config`, one commit). Cover for `start`: the name rule, the checkout's place with
the project at the top and in a subdirectory, the branch, the copied state and the four
entries left out, and a name already in use. For `accept`: uncommitted changes, a clean
merge with the verified copy and digest updated and the checkout and branch gone, a
conflict left aborted, and no state. For `cost`: `spent`'s log line, totals over mixed
lines, a missing file, and the exact `line`.
