# Task 15: the gates

A phase ends when its gate passes. This task builds the gate of each phase – which
checks run, in what order, and what the outcome means – and the bookkeeping of moving
to the next phase. It uses `det::state`, `det::store`, `det::checks`, `det::verify`,
`det::files` and `det::config`.

## Contract

A library module `det::gates` in `src/gates.rs`, declared in `src/lib.rs`. `tempfile`
is available for tests; no crate may be added.

```rust
pub enum Verdict {
    Advance(Event),
    Fail(String),
    Refuse(String),
}

pub struct Gate {
    pub verdict: Verdict,
    pub lines: Vec<String>,
}

pub fn limits(config: &Config) -> Limits
pub fn initial(root: &Path, config: &Config) -> Record
pub fn judge(root: &Path, config: &Config, record: &Record) -> std::io::Result<Gate>
pub fn apply(root: &Path, config: &Config, event: Event, dispute: Option<&str>) -> std::io::Result<Option<Record>>
```

`Verdict` derives `Clone, Debug, PartialEq, Eq`; `Gate` derives `Clone, Debug`.
`Limits`, `Event` are from `det::state`; `Record` from `det::store`.

- `limits` takes `attempts` and `disputes` from `config.limits`.
- `initial` is the record of a project with no state yet: `State::initial(limits)`, the
  digest of the test files (`det::files::digest` of `config.tests`), everything else
  empty.

### `judge`

Runs the gate of `record.state.phase` and changes no state. `lines` holds, in order,
every line it reports; `verdict` is what the gate decided. It logs each check with
`det::store::log`.

First, `det::checks::pinned`. An error is `Refuse` with that message, and nothing else runs.

**The checks**, used by red, green and refactor. They run in this order and stop at the
first failure:

1. `test`. With no test files (`det::files::files` of `config.tests` is empty) it does
   not run: the line is `[det] test: no test files yet` and it counts as passed.
2. conformance, if the config has that check. If the digest of `config.spec` differs
   from `record.spec_digest` the difference is
   ``the spec files changed since the spec phase: restore them, or reopen the spec with `det spec` ``
   (no trailing space) and the command does not run. Otherwise
   `det::checks::conformance` with the time limit `config.limits.check_seconds`;
   `TimedOut` counts as the difference `the conformance command timed out`.
3. `types`, if present – in green and refactor only, not in red.
4. each extra check, in order.

A plain check reports `[det] NAME: ok` or `[det] NAME: failed`; when it failed and
`shown` is not empty, `shown` follows as one more entry of `lines`. It is logged as
`{"check": NAME, "passed": …, "raw_chars": …, "shown_chars": …}`, where `shown_chars`
is the number of characters of `shown`.

Conformance reports `[det] conformance: ok, R of S spec states reached` or
`[det] conformance: failed – DIFFERENCE`, and is logged as
`{"check": "conformance", "passed": …, "difference": DIFFERENCE or null}`.

**By phase:**

- spec: the `spec` check, as a plain check. Failed: `Fail("the spec check fails")`.
  Then `det::verify::seed_spec` with the seconds that check took. `None` reports
  `[det] spec mutation: skipped, there is no .det/spec.dot`. A survivor reports
  ``[det] spec mutation: failed. With the change SURVIVOR the model checker still verifies every invariant, and the spec allows the same behaviour or more. Add the invariant that forbids the new behaviour, or remove the text if it changes nothing``
  and gives `Fail("a seeded spec bug survives")`. No survivor reports
  `[det] spec mutation: ok, N bugs seeded in the spec, all detected`. Either result is
  logged as `{"check": "spec mutation", "passed": …, "mutants": N, "survivor": … or null}`.
  Then `Advance(SpecVerified)`.
- red:
  1. `config.tests` is not empty and there are no test files:
     `Fail("there are no tests yet: write the tests first, then the code")`.
  2. `record.dispute` is set: if the digest of the tests equals
     `record.disputed_digest`, `Fail("a test is disputed – TEXT. Correct it if it is wrong")`;
     otherwise `Advance(TestsCorrected)`. No check runs in either case.
  3. The checks. If one fails: `Advance(CheckFailed)`.
  4. The digest of the tests equals `record.tests_digest`:
     `Fail("nothing fails: write a failing test first")`.
  5. Otherwise report `[det] the new tests already pass: nothing to implement` and
     `Advance(NewTestsPassed)`.
- green: the digest of the tests differs from `record.tests_digest`:
  `Fail("the tests changed since the red phase: restore them")`, and no check runs.
  Otherwise the checks: all pass gives `Advance(ChecksPassed)`, a failure
  `Fail("the checks fail")`.
- refactor: the checks; a failure is `Fail("the checks fail")`. Then
  `det::verify::fix`. Then the `static` check as a plain check, if present; failed is
  `Fail("the static checks fail")`. Then `det::verify::seed_code` with `everything`
  false and the largest number of seconds any check of this gate took. A survivor reports
  ``[det] mutation: failed. With the change SURVIVOR every check still passes. That code is unverified: remove it if nothing requires it, or add the test that tells the difference``
  and gives `Fail("a seeded bug survives")`. No survivor reports
  `[det] mutation: ok, N bugs seeded in SCOPE, all detected`, followed by
  ` (T by timeout)` when `timeouts` is not 0. Either result is logged as
  `{"check": "mutation", "scope": SCOPE, "passed": …, "mutants": N, "timeouts": T, "survivor": … or null}`.
  Then `Advance(CycleVerified)`.

An error from `seed_spec` or `seed_code` is `Refuse` with its message.

### `apply`

Applies one event, under `det::store::update` with `initial` for a project that has no
state. If `det::state::step` does not allow the event in the current state, nothing
changes and the result is `Ok(None)`. Otherwise the state becomes the step's result and:

- `SpecVerified`: `spec_digest` becomes the digest of `config.spec`.
- `CheckFailed`: `det::verify::record_green_start`.
- `CycleVerified`: `det::verify::record_verified`.
- `TestDisputed`: `dispute` becomes the given text and `disputed_digest` the digest of
  the tests.
- `TestsCorrected`: `dispute` and `disputed_digest` become empty.
- whenever the phase changed: `tests_digest` becomes the digest of the tests, and
  `approved` is emptied.

The result is the written record.

## Tests

Integration tests go in `tests/`, in a new file, each in its own `tempfile::tempdir()`.
Use tiny projects whose checks are shell commands (`true`, `false`, `test -f …`), with
`types = false` unless the test is about `types`, and without a `conformance` check
except in the tests about it. Cover each numbered rule and each phase's outcomes, the
exact report lines, the order of the checks, `types` skipped in red, a refused pin, and
each rule of `apply`, including an event the state does not allow.
