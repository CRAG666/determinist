# Task 14: verifying a cycle

At the end of a cycle `det` repairs formatting with the project's own tool, then seeds
bugs in the code and in the spec and requires the checks to notice each one. This task
builds those steps on top of `det::checks`, `det::seeding`, `det::files`, `det::mutate`,
`det::graph` and `det::config`.

## Contract

A library module `det::verify` in `src/verify.rs`, declared in `src/lib.rs`. `tempfile`
is available for tests; no crate may be added.

```rust
pub struct Seeding {
    pub survivor: Option<String>,
    pub count: usize,
    pub timeouts: usize,
    pub scope: &'static str,
}

pub fn globs(config: &Config) -> Globs
pub fn record_verified(root: &Path, config: &Config) -> std::io::Result<()>
pub fn record_green_start(root: &Path, config: &Config) -> std::io::Result<()>
pub fn green_lines(root: &Path, config: &Config, edited: Option<(&Path, &str)>) -> usize
pub fn tests_changed(root: &Path, config: &Config) -> bool
pub fn fix(root: &Path, config: &Config) -> std::io::Result<()>
pub fn mutant_timeout(config: &Config, seconds: f64) -> Duration
pub fn seed_code(root: &Path, config: &Config, everything: bool, seconds: f64) -> Result<Seeding, String>
pub fn seed_spec(root: &Path, config: &Config, seconds: f64) -> Result<Option<Seeding>, String>
```

`Seeding` derives `Clone, Debug, PartialEq, Eq`. `Globs` is `det::files::Globs`.

### Copies

- `globs` builds a `Globs` from the config's four lists.
- `record_verified` replaces `root/.det/verified` with a copy of every `src` and
  `tests` file, each at its relative path.
- `record_green_start` replaces `root/.det/green_start` with a copy of every `src` file.
- `green_lines` is how many lines of code the green phase has changed: the sum, over
  the `src` files, of the size of
  `det::mutate::new_lines(copy in green_start if any, the file's text)`. With `edited`,
  that path counts with the given text instead of what is on disk, also when it is a
  new file.
- `tests_changed` is true when `root/.det/verified` does not exist, or when some file
  in it that is a test (`det::files::kind_of`) is missing from the project or differs.

### `fix`

With no `fix` in the config it does nothing. Otherwise it notes which guarded files are
not unsealed (`det::files::guarded` minus `det::files::unsealed`), runs the command with
`det::exec::run` in `root` (time limit `config.limits.check_seconds`), and seals each
noted file again with `det::files::seal`. A file that was already unsealed stays so.

### `mutant_timeout`

`config.limits.mutant_timeout_factor` times `seconds`, but at least
`config.limits.mutant_timeout_floor` seconds.

### `seed_code`

Seeds bugs in the `src` files with `det::seeding::first_survivor`, `Rules::Code` and
`wait_for_clock` true.

- Scope: when `everything` is true or `tests_changed` is true, every line, and `scope`
  is `all the code`. Otherwise only the lines that
  `det::mutate::new_lines(copy in verified if any, the file's text)` gives for each
  file, and `scope` is `the changed lines`.
- A bug is detected when a check fails. The judge runs, in order and stopping at the
  first failure: the `test` check, unless the project has no test files, which counts
  as passing; `det::checks::conformance`, if the config has that check; then `types`
  and each extra check, if present. Each run has the time limit
  `mutant_timeout(config, seconds)`.
- A run that ends by time limit, or `Conformance::TimedOut`, is not trusted: the judge
  runs the whole sequence once more with the limit multiplied by
  `mutant_timeout_factor`. If that also ends by time limit the bug counts as detected
  and adds one to `timeouts`.

The result carries the survivor, the count and the timeouts.

### `seed_spec`

`Ok(None)` when `root/.det/spec.dot` does not exist. Otherwise it reads that graph,
keeps the file's bytes, and seeds bugs with `Rules::Spec`, every line, `wait_for_clock`
false, in the files of `config.spec` whose name ends in `.tla`. For each bug: remove
`spec.dot`, run `det::checks::model_check` with `mutant_timeout(config, seconds)`. The
bug is detected when the model checker fails, or leaves no `spec.dot`, or the new graph
is one for which `det::seeding::only_restricts(new, verified)` holds. Afterwards the
kept bytes are written back to `spec.dot`. `scope` is `the spec` and `timeouts` is 0.

## Tests

Integration tests go in `tests/`, in a new file, each in its own `tempfile::tempdir()`.
Use tiny projects: a `det.toml` text parsed with `det::config::parse`, one or two `.py`
files, and shell commands as checks (`grep`, `test`, `sh -c`), so that no interpreter
is needed. Cover each function, both scopes of `seed_code`, a survivor and a full
detection, the retry after a time limit, and `seed_spec` with no graph, a surviving bug
and a detected one using a fake model checker script that writes a `spec.dot`.
