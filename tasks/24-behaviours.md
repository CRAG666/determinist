# Task 24: numbered behaviours

Today the red phase ends when a model decides that nothing is missing, and it keeps
finding one more thing. This task makes that a count: a task file numbers the
behaviours it requires, and a behaviour is covered when a test carries its number.
It adds a module and changes none; wiring it into the gates is a later task.

It uses `det::files`. No crate may be added; `regex` is available, and `tempfile` for
tests.

## Contract

A library module `det::behaviours` in `src/behaviours.rs`, declared in `src/lib.rs`.

```rust
pub fn listed(task: &str) -> Vec<String>
pub fn covered(root: &Path, tests: &[String], identifiers: &[String]) -> BTreeSet<String>
pub fn missing(root: &Path, tests: &[String], task: &str) -> Vec<String>
```

### In the task file

A behaviour is a list item whose text starts with an identifier and a colon: optional
spaces, `-` or `*`, one space, `B` followed by one or more digits, `:`.

```
- B01: an unknown book is rejected with `unknown_book`
- B02: a member holds at most two books
```

`listed` returns the identifiers in the order of the file, each once: `["B01", "B02"]`.
Lines inside fenced code blocks (between lines that start with three backticks) are
not read.

### Covered

`tests` are the project's test globs. An identifier is covered when some file that
`det::files::files(root, tests)` returns contains it as the start of a name: the
identifier in lowercase, followed by `_`, and not preceded by a letter, a digit or `_`.
So `fn b01_rejects_an_unknown_book()` covers `B01`, and so does
`test "b01_rejects" do`; `fn ab01_x()` and `b011_x` do not cover `B01`, and `B01_x` in
capitals does not either.

`covered` returns the covered ones among `identifiers`. `missing` returns the
identifiers of `listed(task)` that are not covered, in the order of the file.

## Tests

Integration tests go in `tests/`, in a new file, each in its own `tempfile::tempdir()`.
Cover: both list markers and indentation, a repeated identifier, lines that are not
behaviours, fenced blocks, each rule of coverage with its counter-examples, several
test files, files outside the globs, and `missing` with none, some and all missing.
