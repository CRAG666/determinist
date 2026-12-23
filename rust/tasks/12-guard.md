# Task 12: deciding whether an edit may happen

Before an agent's edit tool writes a file, `det` decides whether the edit belongs to the
current phase. This task builds that decision as pure functions: values in, a refusal
message or nothing out. It uses `det::state` and `det::files::Kind`.

## Contract

A library module `det::guard` in `src/guard.rs`, declared in `src/lib.rs`. No crate may
be added.

```rust
pub struct Edit<'a> {
    pub kind: Option<Kind>,   // det::files::Kind of the file, None when no glob matches
    pub name: &'a str,        // the file's name, for messages
    pub state: State,
    pub lines_after: u64,     // changed lines of code in this phase if the edit happens
    pub step_lines: u64,      // the limit
}

pub fn denial(edit: &Edit) -> Option<String>

pub fn proposed(
    current: &str,
    content: Option<&str>,
    old: Option<&str>,
    new: Option<&str>,
    replace_all: bool,
) -> String
```

`Edit` derives `Clone, Debug`.

### `denial`

`None` when the edit may happen. Otherwise the reason, from the first rule that applies:

1. `kind` is `None`:
   `NAME matches no glob in det.toml and cannot be edited: a person lists it under spec, tests, src or free`
2. `kind` is `Free`: allowed.
3. `kind` is `Rules`: `det rules cannot be edited`
4. The kind is not editable in the phase – spec files only in spec, tests in red and
   refactor, code in green and refactor:
   `PHASE phase: only KINDS can be edited, and NAME is KIND`
   where `PHASE` is the phase's name, `KINDS` is `spec`, `tests`, `src` or
   `src or tests`, and `KIND` is `spec`, `tests` or `src`. When the phase is green and
   the file is a test, the message continues with
   ``. If the test is wrong, run `det dispute "<test>: <why>"` ``
   (no trailing space).
5. `state.budget` is 0:
   ``attempt budget spent: stop trying changes. Record the cause with `det hypothesis "..."` or stop and report``
6. The phase is green and `lines_after` is greater than `step_lines`:
   `this edit would bring the phase to LINES changed lines of code and the limit is LIMIT: make the checks pass with a smaller change`
7. Otherwise allowed.

### `proposed`

The file's text if the edit happened. With `content`, that text. Otherwise `current`
with `old` replaced by `new`: the first occurrence, or every occurrence when
`replace_all` is true. A missing `old` or `new` counts as the empty string.

## Tests

Integration tests go in `tests/`, in a new file. Cover each numbered rule with its exact
message, the order of the rules where two apply, and each case of `proposed`.
