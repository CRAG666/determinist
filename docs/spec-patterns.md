# Spec patterns that survive seeded bugs

In the spec phase `det` changes the `.tla` files one small edit at a time and runs the
model checker on each change. A change survives when the checker still passes and the
changed spec allows the same behaviour or more. Two patterns came out of making `det`'s
own spec, [`spec/Det.tla`](../spec/Det.tla), pass that gate.

## Count down from a constant

No invariant can tell one starting number from another. With

```tla
Init == attempts = 0
```

the change `0` → `1` leaves every invariant true: the model simply starts one step
later. `det` therefore does not change numbers inside `Init`, and that makes a number
written there unverified.

Put the number in the `.cfg` and count down from it:

```tla
CONSTANTS MaxAttempts, MaxDisputes

Init ==
    /\ phase = "spec"
    /\ budget = MaxAttempts
    /\ allowance = MaxDisputes
    /\ disputed = FALSE

GateFailed ==
    /\ phase # "red"
    /\ budget > 0
    /\ budget' = budget - 1
    /\ UNCHANGED <<phase, allowance, disputed>>
```

Now the bound is a named constant of the model, `budget > 0` and `budget - 1` are
operators that seeded bugs do reach, and the invariant `budget <= MaxAttempts` means
something.

## Phase changes are action properties

An invariant looks at one state. A wrong step can leave every state valid: a seeded bug
that moved `green` to `red` without a dispute produced only states that `TypeOK`
accepts. What was wrong was the step, so the rule has to be about steps:

```tla
Edges ==
    {
        <<"spec", "red">>,
        <<"red", "spec">>,
        <<"red", "green">>,
        <<"red", "refactor">>,
        <<"green", "refactor">>,
        <<"green", "red">>,
        <<"refactor", "red">>
    }

Moves == [][phase' # phase => <<phase, phase'>> \in Edges]_vars
```

and the same for every variable that may only change in certain ways:

```tla
BudgetSteps ==
    [][
        \/ budget' = budget
        \/ AttemptCounted
        \/ MovedOn
        \/ Recovered
    ]_vars
```

List them under `PROPERTIES` in the `.cfg`. The spec check in this repository's
`det.toml` refuses a `.cfg` without `INVARIANTS`; do the same for `PROPERTIES` once
the spec has them.

## The conformance command

When `det.toml` has `conformance`, `det` compares every transition of the code with the
state graph the model checker dumped (`-dump dot,actionlabels .det/spec.dot`). The
command is a small adapter kept next to the spec. It explores the code breadth first
from the initial state and prints one JSON line per step:

```json
{"init":{"phase":"spec","budget":2,"allowance":2,"disputed":false}}
{"from":{"phase":"spec","budget":2,"allowance":2,"disputed":false},"action":"GateFailed","to":{"phase":"spec","budget":1,"allowance":2,"disputed":false}}
```

States use the checker's shapes: objects for records, arrays for tuples,
`{"#set": [...]}` for sets and `{"#map": [[key, value], ...]}` for functions. Action
names match the spec's. `spec/conformance.rs` and
`examples/library_py/spec/conformance.py` are complete adapters.

With conformance in place, tests do not have to repeat the spec's transitions: the
gate says how many of the spec's states the code reached, and a difference names the
state and the action.
