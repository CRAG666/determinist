# Task 05: reading det.toml

`det` is configured by a `det.toml` at the project root. This task builds the function
that turns its text into a checked value. Pure: text in, value or error out.

## Contract

A library module `det::config` in `src/config.rs`, declared in `src/lib.rs`. The crates
`toml` (with `preserve_order`) and `serde` are available; no other crate may be added.

```rust
pub struct Config {
    pub spec: Vec<String>,
    pub tests: Vec<String>,
    pub src: Vec<String>,
    pub free: Vec<String>,
    pub fix: Option<String>,
    pub syntax_mutation: bool,
    pub offline: bool,
    pub checks: Vec<(String, String)>,
    pub versions: Vec<(String, String)>,
    pub limits: Limits,
    pub agent: Option<Agent>,
}

pub struct Limits {
    pub attempts: u64,
    pub step_lines: u64,
    pub output_lines: u64,
    pub mutant_timeout_floor: u64,
    pub mutant_timeout_factor: u64,
    pub check_seconds: u64,
    pub session_seconds: u64,
    pub disputes: u64,
}

pub struct Agent {
    pub command: String,
    pub efforts: Vec<String>,
    pub phase_efforts: BTreeMap<String, Vec<String>>,
    pub sandbox: bool,
    pub task: String,
}

pub fn parse(text: &str) -> Result<Config, String>
```

All three structs derive `Clone, Debug, PartialEq`. `Config` also has:

- `pub fn check(&self, name: &str) -> Option<&str>`: the command of that check.
- `pub fn extra_checks(&self) -> Vec<&str>`: the names in `checks` other than `spec`,
  `test`, `conformance`, `static` and `types`, in the order of the file.

### The file

```toml
spec = ["spec/*"]              # optional lists of globs; a missing one is empty
tests = ["tests/**/*.py"]
src = ["library.py"]
free = ["docs/**"]
fix = "ruff format -q ."       # optional
mutation = "text"              # optional: "text" (the default) or "syntax"
offline = false                # optional, default false

[check]                        # required
spec = "..."                   # required
test = "..."                   # required
types = "basedpyright"         # required: a command, or false
conformance = "..."            # optional
static = "..."                 # optional
vectors = "..."                # any other name is an extra check

[versions]                     # optional: command = exact output
"ruff --version" = "ruff 0.17.8"

[limits]                       # optional; each key is optional
attempts = 3
step_lines = 80
output_lines = 30
mutant_timeout_floor = 10
mutant_timeout_factor = 10
check_seconds = 600
session_seconds = 900
disputes = 2

[agent]                        # optional
command = "claude -p {prompt}" # required when [agent] is present
efforts = ["low", "medium"]    # required when [agent] is present
sandbox = true                 # optional, default true
task = "TASK.md"               # optional, default "TASK.md"

[agent.phase_efforts]          # optional
red = ["medium", "high"]
```

The numbers shown under `[limits]` are the defaults.

### Rules

- `checks` holds every `[check]` entry whose value is a string, in the order of the
  file. `types = false` is accepted and leaves `types` out of `checks`.
- `versions` keeps the order of the file.
- `syntax_mutation` is true only for `mutation = "syntax"`.
- Keys that this contract does not name are ignored.

Errors, as `Err` with exactly these messages:

| Case | Message |
|---|---|
| the text is not TOML | `det.toml is not valid TOML: ` followed by the parser's message |
| no `[check]` table | `det.toml needs a [check] table` |
| no `spec` under `[check]` | ``det.toml needs a `spec` command under [check]: the model checker`` |
| no `test` under `[check]` | ``det.toml needs a `test` command under [check]`` |
| `types` missing, or `true` | ``det.toml needs `types` under [check]: a strict type check command, or `false` to turn it off`` |
| `mutation` is neither value | ``det.toml: `mutation` is "text" or "syntax"`` |
| `[agent]` without `command` or `efforts` | ``det.toml: [agent] needs `command` and `efforts` `` (no trailing space) |
| a value of the wrong type | `det.toml: KEY has the wrong type`, where `KEY` is the key's name |

They are checked in the order of the table.

## Tests

Integration tests go in `tests/`, in a new file. Cover the defaults, the order of
`checks` and `versions`, `extra_checks`, `types` as a command and as `false`, and each
row of the error table.
