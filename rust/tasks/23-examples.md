# Task 23: executable examples in a task file

A task file is the contract an agent works from, and nothing checks it. This task makes
part of it executable: examples written as shell commands with the output they must
give. `det` can then run them like any other check, and refuse a task file whose
examples contradict each other. It adds a module and changes none; wiring it into the
gates is a later task.

It uses `det::exec`. No crate may be added; `tempfile` is available for tests.

## Contract

A library module `det::examples` in `src/examples.rs`, declared in `src/lib.rs`.

```rust
pub struct Example {
    pub line: usize,
    pub command: String,
    pub output: String,
    pub code: i32,
}

pub fn parse(task: &str) -> Vec<Example>
pub fn contradictions(examples: &[Example]) -> Vec<String>
pub fn failures(root: &Path, examples: &[Example], limit: Duration) -> Vec<String>
```

`Example` derives `Clone, Debug, PartialEq, Eq`.

### In the task file

Examples live in fenced blocks whose opening fence is three backticks followed by the
word `example`. Inside a block:

- a line that starts with `$ ` begins an example; the rest of the line is its command;
- the lines after it, up to the next `$ ` line, a `[exit N]` line or the closing fence,
  are the output it must print, joined by line breaks, with a final line break when
  there is at least one line;
- a line that is exactly `[exit N]`, with `N` a whole number, sets the exit code of the
  example before it. Without one the code is 0.

````
```example
$ printf 'a\nb\n'
a
b
$ sh -c 'echo no; exit 3'
no
[exit 3]
```
````

gives two examples: `printf 'a\nb\n'` with output `a\nb\n` and code 0, and
`sh -c 'echo no; exit 3'` with output `no\n` and code 3. `line` is the 1-based line of
the `$ ` line in the task file. Text outside such blocks, and blocks with another word
after the fence, are ignored. Lines before the first `$ ` line of a block are ignored.

### `contradictions`

One message for each pair of examples that have the same command and a different
output or code, in the order of the later example:
``the examples at lines A and B give different results for `COMMAND` ``
(no trailing space), with `A` the earlier line.

### `failures`

Runs each example with `det::exec::run` in `root`, with the time limit and no extra
environment, and returns one message for each that does not hold, in order:

- ran out of time: ``line N: `COMMAND` did not finish``;
- wrong exit code: ``line N: `COMMAND` exited with CODE, the contract says EXPECTED``;
- wrong output, with the right code: ``line N: `COMMAND` printed `ACTUAL`, the contract says `EXPECTED` ``
  (no trailing space), where both texts have their line breaks written as `\n` and are
  cut to 200 characters.

The exit code is the command's own; a command killed by a signal counts as code -1.

## Tests

Integration tests go in `tests/`, in a new file. Cover each rule of the format, several
blocks, ignored text, `line`, each kind of contradiction and none, and for `failures`
an example that holds, each of the three messages, the cut at 200 characters, and that
the command runs in `root`.
