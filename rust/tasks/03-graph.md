# Task 03: the spec's state graph and the conformance check

TLC writes the state graph of a model as a DOT file. `det` reads it, then compares it
with what the code does, one reported step at a time. This task builds both, as pure
functions over text. It uses `det::tla` from task 02.

## Contract

A library module `det::graph` in `src/graph.rs`, declared in `src/lib.rs`. No new crate
may be added.

### `pub struct Graph`

```rust
pub struct Graph {
    pub initial: BTreeSet<String>,
    pub steps: BTreeMap<(String, String), BTreeSet<String>>,
}
```

Every state is its canonical text (`det::tla::canonical` of `det::tla::parse_state`).
`initial` holds the initial states. `steps` maps `(state, action)` to the states that
action may lead to. `Graph` derives `Debug, Clone, PartialEq, Eq`.

### `pub fn read(dot: &str) -> Result<Graph, String>`

Reads TLC's DOT dump line by line. Two kinds of line matter; every other line is ignored.

A node, where `,style = filled` marks an initial state:

```
3277284721798126479 [label="/\\ allowance = 2\n/\\ phase = \"spec\"",style = filled]
-897551365016941349 [label="/\\ allowance = 2\n/\\ phase = \"red\""]
```

An edge, whose label is the action:

```
3277284721798126479 -> -897551365016941349 [label="SpecVerified",color="black",fontcolor="black"];
```

Identifiers are integers and may be negative. Inside a label, `\n` is a line break and
any other backslash pair stands for its second character (`\\` is `\`, `\"` is `"`).
All whitespace is removed from an action. A node label that `parse_state` rejects makes
`read` return that error.

### `pub fn states(&self) -> usize`

The number of distinct states in the graph: initial states, step sources and step targets.

### `pub fn conformance(graph: &Graph, lines: &[&str]) -> Result<usize, String>`

`lines` is the output of a conformance command. Lines that do not start with `{` are
ignored. The others are JSON records, either `{"init": STATE}` or
`{"from": STATE, "action": "Name(args)", "to": STATE}`. Each `STATE` is made canonical
with `det::tla::canonical`; whitespace is removed from the action.

The result is `Ok(n)`, where `n` is the number of distinct states the records visited,
or `Err(message)` for the first difference found, checked in this order for each record:

| Case | Message |
|---|---|
| a line that is not valid JSON, or lacks a field | `invalid record from the conformance command: LINE`, with the line cut to 200 characters |
| `init` is not an initial state | `the code starts in STATE; the spec starts in FIRST`, where `FIRST` is the smallest initial state |
| `(from, action)` is not a step | `the code accepts ACTION in state STATE; the spec forbids it` |
| `to` is not among the step's targets | `after ACTION in state STATE the code reaches TO; the spec says FIRST`, where `FIRST` is the smallest allowed target |

After the last record:

| Case | Message |
|---|---|
| no state was visited | `the conformance command printed no states` |
| a visited state is the source of a step that no record took | `the spec allows ACTION in state STATE; the code rejects it`, for the first such step in the order of `steps` |

A state is visited when it appears as `init`, `from` or `to` in an accepted record. In
every message, a state longer than 300 characters is cut to 300 and followed by `…`.

## Tests

Integration tests go in `tests/`, in a new file. Build small graphs by hand. Cover each
kind of line in `read`, each row of both tables, and the cut at 300 characters.
