# Task 08: what a session is given and what it reports

`det run` starts one agent session per phase. This task builds the pure parts around a
session: the prompt, the sandbox command line, and reading tokens and cost from the
agent's output. Text in, text out. It uses `det::state::Phase` from task 01.

## Contract

A library module `det::session` in `src/session.rs`, declared in `src/lib.rs`. The
crate `serde_json` is available; no other crate may be added.

```rust
pub fn quote(text: &str) -> String
pub fn sandboxed(command: &str, read_only: &[PathBuf]) -> String
pub fn offline(command: &str) -> String

pub struct Usage {
    pub turns: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cache_read_input_tokens: Option<u64>,
    pub cache_creation_input_tokens: Option<u64>,
    pub cost_usd: Option<f64>,
}
pub fn usage(output: &str) -> Usage

pub struct Brief<'a> {
    pub task: &'a str,
    pub det: &'a str,
    pub attempts: u64,
    pub phase: Phase,
    pub spec: &'a [String],
    pub tests: &'a [String],
    pub src: &'a [String],
    pub lines: u64,
    pub covered_by_spec: bool,
    pub report: &'a [String],
}
pub fn prompt(brief: &Brief) -> String
```

`Usage` derives `Clone, Debug, Default, PartialEq`.

### `quote`

Quotes one word for a POSIX shell. The empty string becomes `''`. A string made only of
letters, digits and `_@%+=:,./-` is returned unchanged. Any other string is wrapped in
single quotes, with each single quote inside written as `'"'"'`.

### `sandboxed` and `offline`

Both return one command line: each word below passed through `quote`, joined by one space.

- `sandboxed`: `bwrap --dev-bind / /`, then `--ro-bind P P` for each path in order, then
  `--die-with-parent sh -c COMMAND`.
- `offline`: `bwrap --dev-bind / / --unshare-net --die-with-parent sh -c COMMAND`.

### `usage`

Reads the agent's output line by line. A line that does not start with `{`, or is not a
JSON object, is ignored. Three kinds of line count, and their numbers are added up:

| Line | turns | output tokens | cache read | cache creation | cost |
|---|---|---|---|---|---|
| has a `num_turns` key | `num_turns` | `usage.output_tokens` | `usage.cache_read_input_tokens` | `usage.cache_creation_input_tokens` | `total_cost_usd` |
| `"type": "turn_end"` | 1 | `message.usage.output` | `message.usage.cacheRead` | `message.usage.cacheWrite` | `message.usage.cost.total` |
| `"type": "step_finish"` | 1 | `part.tokens.output` | `part.tokens.cache.read` | `part.tokens.cache.write` | `part.cost` |

A field stays `None` until some line gives it a number; a missing or `null` value adds
nothing. `cost_usd` is rounded to four decimals at the end.

### `prompt`

Three parts joined by a blank line (two line breaks).

First, with `{task}`, `{det}` and `{attempts}` replaced:

```
Work in this directory on the task described in {task}. A program runs the work in phases and verifies each one, so do only what this phase asks and then stop. `{det} test` tells you whether the phase is complete. The checks may fail {attempts} times before your edits are blocked, so read a failure before you change anything. Do not explain or summarise your work.
```

Second, by phase. `{spec}`, `{tests}` and `{src}` are the globs joined by `, `:

- spec: `Phase spec: make the specification pass its check. You may edit only: {spec}.`
- red: `Phase red: if the task requires behaviour that no test covers yet, add tests for it, with its boundary cases, in a new test file. You may edit only: {tests}. If every required behaviour is already tested, change nothing.` When `covered_by_spec` is true this is followed, on the same line, by ` The spec conformance check already verifies every transition of the specification, so do not test those again.`
- green: `Phase green: make the failing checks pass with the smallest change. You may edit only: {src}. Change at most {lines} lines of code in total, counting every edit: a larger change is rejected. If a test cannot be satisfied because it is wrong – it contradicts the task or the specification – do not work around it and do not break the code to please it: run `{det} dispute "<test name>: <why>"` and stop.`
- refactor: `Phase refactor: make the failing checks pass without changing behaviour. You may edit: {src} and {tests}.`

Third, the line `Output of the checks:` followed by each line of `report` on its own line.

## Tests

Integration tests go in `tests/`, in a new file. Cover each rule of `quote`, the exact
command lines, each row of the `usage` table and their sum, the rounding, ignored
lines, and the exact prompt of each phase.
