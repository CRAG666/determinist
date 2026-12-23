# Task 02: reading TLC states

TLC prints each state of a model as text. `det` turns that text into JSON and into one
canonical string per state, so that a state from the spec and a state from the code can be
compared as strings. This task builds that, as pure functions.

## Contract

A library module `det::tla` in `src/tla.rs`, declared in `src/lib.rs`. It uses
`serde_json::Value`; `serde_json` and `regex` are already dependencies, and no other
crate may be added.

### `pub fn parse_state(text: &str) -> Result<serde_json::Value, String>`

The text is a list of `name = value` items joined by `/\`; the first `/\` is optional.
The result is a JSON object with one key per name. Example:

```
/\ available = (b1 :> 2 @@ b2 :> 0)
/\ loans = {<<m1, b1>>}
/\ phase = "spec"
/\ disputed = FALSE
```

gives

```json
{"available": {"#map": [["b1", 2], ["b2", 0]]},
 "loans": {"#set": [["m1", "b1"]]},
 "phase": "spec",
 "disputed": false}
```

Values:

| TLC text | JSON |
|---|---|
| `{a, b}` | `{"#set": [a, b]}`; `{}` is `{"#set": []}` |
| `<<a, b>>` | `[a, b]`; `<<>>` is `[]` |
| `[f |-> a, g |-> b]` | `{"f": a, "g": b}` |
| `(k :> a @@ l :> b)` | `{"#map": [[k, a], [l, b]]}` |
| `"text"` | `"text"`, with `\"` and `\\` unescaped |
| `TRUE`, `FALSE` | `true`, `false` |
| `12`, `-3` | the number |
| `1..3` | `{"#set": [1, 2, 3]}` |
| a bare name such as `b1` | `"b1"` |

Values nest. Text that does not follow these rules gives `Err` with a message that
names what was expected and what was found.

### `pub fn canonical(value: &serde_json::Value) -> String`

Compact JSON (no spaces) of the value after these changes, applied at every depth:

- object keys are in sorted order;
- the items of a `#set` are sorted by their own canonical text;
- the pairs of a `#map` are sorted by their own canonical text;
- `{"#tup": [a, b]}` becomes `[a, b]`;
- `{"#bigint": "123"}` becomes the number `123`.

So `{"#set": [2, 1]}` and `{"#set": [1, 2]}` have the same canonical text,
`{"#set":[1,2]}`, while the arrays `[2, 1]` and `[1, 2]` do not.

## Tests

Integration tests go in `tests/`, in a new file. Cover each row of the table, nesting,
the error case, and each rule of `canonical`.
