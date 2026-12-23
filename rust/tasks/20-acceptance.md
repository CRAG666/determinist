# Task 20: three faults the acceptance scenario found

Each module passed its own tests, and the program still failed on a real project. This
task fixes the three causes. Each fix starts from a test that fails today.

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

## 3. Putting a file back waits for the clock

`det::seeding::first_survivor` with `wait_for_clock` true, and `det::seeding::recover`
always, wait before each write that restores a file, the same way as before a write
that seeds a bug: until the clock's whole second is later than the file's modification
time. Without it, a seeded bug that keeps the file's size, restored within the same
second, leaves build caches holding the bug: Python keeps the stale bytecode, and the
tests then fail on correct source.

Tests: after `first_survivor` with `wait_for_clock` true returns, each file's
modification time is in a later whole second than the moment its last seeded bug was
written; the same for a file `recover` puts back.
