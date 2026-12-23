# Task 04: seeding bugs in text

`det` checks a project's tests by breaking the code one small change at a time and
requiring some check to notice. This task builds the part that finds those changes, as
pure functions over text. Running the checks comes later.

## Contract

A library module `det::mutate` in `src/mutate.rs`, declared in `src/lib.rs`. The crates
`regex` and `similar` are available; no other crate may be added. The `regex` crate has
no look-behind or look-ahead, so the "not preceded by" and "not followed by" rules below
must be checked by hand.

```rust
pub enum Rules { Code, Spec }

pub struct Mutant {
    pub line: usize,      // 1-based line number
    pub original: String, // the text that was matched, trimmed
    pub changed: String,  // what replaced it, trimmed; empty when it was removed
    pub text: String,     // the whole file with that one change
}

pub fn mutants(suffix: &str, text: &str, rules: Rules, wanted: Option<&BTreeSet<usize>>) -> Vec<Mutant>
pub fn new_lines(original: Option<&str>, text: &str) -> BTreeSet<usize>
```

`Rules` derives `Clone, Copy, Debug, PartialEq, Eq`; `Mutant` derives
`Clone, Debug, PartialEq, Eq`.

### Which lines are skipped

`suffix` is the file's extension with its dot, such as `".py"`. `wanted`, when given,
holds the only line numbers that may be changed. A line is skipped when:

- it contains a triple quote (three `"` in a row, or three `'` in a row), or it lies
  between two such lines. Count the triple quotes on a line; an odd count opens a block
  or closes the open one;
- its first non-blank text starts with one of `#`, `//`, `--`, `*`, `/*`, `\*`, `(*`,
  `@doc`, `@moduledoc`;
- `wanted` is given and does not hold its number.

### Which characters are code

On a line that is not skipped, each character is code, string or comment:

- a `"` or `'` opens a string that runs to the next same quote not preceded by a
  backslash. The opening quote and everything up to and including the closing quote are
  string;
- outside a string, a comment marker at the start of the line or right after whitespace
  makes the rest of the line comment;
- everything else is code.

The comment markers depend on the suffix:

| Marker | Suffixes |
|---|---|
| `#` | `.py .ex .exs .rb .sh .pl .r .jl .php .yml .toml` |
| `//` | `.js .jsx .ts .tsx .go .rs .c .h .cc .cpp .hpp .java .cs .dart .kt .swift .scala .php .zig` |
| `--` | `.sql .lua .hs .elm` |
| `\*` | `.tla` |

A suffix in no row uses all four markers.

### The changes

A change applies where its match **starts** on a code character. Each match gives one
`Mutant`. The order is: lines top to bottom; on a line, the rules in the order below;
for one rule, matches left to right.

`Rules::Code`:

1. Each of these, matched with the spaces shown, replaced by the right-hand side:
   ` >= `→` > `, ` <= `→` < `, ` > `→` >= `, ` < `→` <= `, ` == `→` != `, ` != `→` == `,
   ` + `→` - `, ` - `→` + `, ` and `→` or `, ` or `→` and `, ` && `→` || `, ` || `→` && `,
   ` not `→` ` (one space). They are tried in this order.
2. A run of digits becomes that number plus one. It must not be preceded by a letter,
   digit, `_`, `.`, `&` or `/`, nor followed by a letter, digit, `_` or `.`.
3. An atom, `:` then a lowercase letter or `_` then any letters, digits or `_`, gets
   `_` appended. It must not be preceded by a letter, digit, `_`, `:` or `&`.
4. A quoted string with no whitespace, quote or backslash inside, opened and closed by
   the same quote, gets `_` appended inside: `"no_copies"` becomes `"no_copies_"`. This
   rule applies where the opening quote opens a string, as defined above; it is the one
   rule that does not start on a code character.

`Rules::Spec`:

1. ` >= `→` > `, ` <= `→` < `, ` > `→` >= `, ` < `→` <= `, ` = `→` # `, ` # `→` = `,
   ` + `→` - `, ` - `→` + `, ` \in `→` \notin `, ` \notin `→` \in `, in this order.
2. ` /\ ` right after a non-blank character becomes ` \/ `, and ` \/ ` right after a
   non-blank character becomes ` /\ `. A junction that starts a line is left alone.
3. The digit rule of `Rules::Code`.

Examples, for suffix `".py"` and `Rules::Code`:

| Line | Mutants (`original` → `changed`) |
|---|---|
| `if copies >= 2:` | `>=` → `>`, then `2` → `3` |
| `x = "a b" + 'ok'  # n == 1` | `+` → `-`, then `'ok'` → `'ok_'` |
| `return v1.2 + a[0]` | `+` → `-`, then `0` → `1` |

### `new_lines`

The 1-based numbers of the lines of `text` that are not in `original`, by a line diff
(`similar::TextDiff::from_lines`): every inserted line, including the new side of a
replaced one. With `original` as `None`, every line of `text`.

## Tests

Integration tests go in `tests/`, in a new file. Cover each skipping rule, each comment
marker row, each numbered rule of both rule sets with its "not preceded by" cases, the
order of the mutants, `wanted`, and `new_lines`.
