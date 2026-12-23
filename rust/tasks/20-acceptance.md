# Task 20: four faults the acceptance scenario found

Each module passed its own tests, and the program still failed on a real project. This
task fixes the four causes. Each fix starts from a test that fails today.

## 1. The state directory exists before any check runs

`det::gates::judge` creates `root/.det` if it is missing, before it runs anything.
A check's command may write there: the model checker is told to dump its state graph to
`.det/spec.dot`, and on a fresh project nothing has created the directory yet.

Test: in a project with no `.det`, a `spec` check that is `touch .det/spec.dot` passes.

## 2. A node line of the state graph may go on after the label

`det::graph::read` must read real TLC output. Only the first state's line ends right
after the label. Every other state's line carries more attributes:

```
-3351482475997630441 [label="/\\ available = (b1 :> 2)\n/\\ loans = {}",style = filled]
1534854783016212599 [label="/\\ available = (b1 :> 1)\n/\\ loans = {<<m1, b1>>}",tooltip="/\\ available = (b1 :> 1)\n/\\ loans = {<<m1, b1>>}"];
-3351482475997630441 -> 1534854783016212599 [label="Loan(m1,b1)",color="black",fontcolor="black"];
```

A node line is: an integer, a space, `[label="`, the label, `"`, and then anything. It
marks an initial state when `,style = filled` follows the label's closing quote
directly. The label is read as before. Those three lines give a graph with one initial
state, two states and one step.

Test: exactly those three lines.

## 3. A write that must be seen really lands in a later second

Two faults, one cause. Build tools decide whether a file changed by its modification
time in whole seconds: Python keeps a module's bytecode when the source has the same
second and the same size. A seeded bug that keeps the file's size, such as `204` to
`205`, must therefore never share a second with the version before or after it.

- `det::seeding::first_survivor` with `wait_for_clock` true, and `det::seeding::recover`
  always, apply the waiting rule to **every** write: the ones that seed a bug and the
  ones that put a file back.
- Waiting for the clock to pass the second is not enough. The file system stamps a file
  with a coarser clock than the one the program reads, so a write made just after the
  second turns can still be stamped in the old second (seen here: a write at `…917.999`
  after waiting for `…918`). After each such write, read the file's modification time;
  while its whole second is not later than the second the file had before, wait five
  milliseconds and write again.
- `det::files::restore` has the same rule and gets the same check.

Tests: for `first_survivor` with `wait_for_clock` true, record each file's modification
second every time the judge runs and after the call returns; no two consecutive
versions of a file share a second. The same for a file that `recover` puts back, and
for `det::files::restore` overwriting a file that was just written.

## 4. det run undoes every shell write, in every phase

After a session, `det::run::run` calls `det::files::restore` with **all** of the
project's globs, whatever the phase. Today it leaves out the kinds the phase may edit,
so a file the agent wrote with a shell command stays whenever the phase allowed that
kind: code written with `cat >` in green is accepted without ever passing the guard.

An agent's change stays only when it went through the hooks: `det guard` approved it
and `det edited` sealed it. A test that needs an agent's edit to stay must have its
agent call the built program for both, with the event on standard input:

```sh
event='{"cwd": "'$PWD'", "tool_input": {"file_path": "'$PWD'/tests/new.rs", "content": "fn new() {}\n"}}'
echo "$event" | "$DET" guard && printf 'fn new() {}\n' > tests/new.rs && echo "$event" | "$DET" edited
```

where `DET` is `env!("CARGO_BIN_EXE_det")`, passed to the agent through its command.

Tests: an agent that writes a test file with the shell in red, and one that writes code
with the shell in green, each find the file gone after the session and the line
`[det] restored after shell writes: PATH` in the output; an agent that writes the same
test file through the two hooks keeps it, and the run goes on to the next phase.
