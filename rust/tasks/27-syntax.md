# Task 27: seeding bugs on the syntax tree

The text rules of task 04 look for operators with a space on each side. In Rust they
find little: iterator chains have few such operators, and a lifetime like `'a` reads
as the start of a string and hides the rest of the line. One module of 54 lines got
three seeded bugs. This task finds the bugs on the syntax tree, for Rust and Python.
It adds a module and changes none; choosing it in the gates is a later task.

The crates `tree-sitter`, `tree-sitter-rust` and `tree-sitter-python` are available;
no other crate may be added. It uses `det::mutate::Mutant`.

## Contract

A library module `det::syntax` in `src/syntax.rs`, declared in `src/lib.rs`.

```rust
pub enum Language { Rust, Python }

pub fn language(suffix: &str) -> Option<Language>
pub fn mutants(language: Language, text: &str, wanted: Option<&BTreeSet<usize>>) -> Vec<Mutant>
```

`Language` derives `Clone, Copy, Debug, PartialEq, Eq`. `language` gives `Rust` for
`".rs"`, `Python` for `".py"`, and `None` otherwise.

`mutants` parses `text` and returns one `Mutant` for each place a rule below applies,
in the order of their position in the text. `line` is the 1-based line of the place,
`original` the text that was replaced, `changed` what replaced it (empty when it was
removed), and `text` the whole file with that one change. With `wanted`, only places on
those lines. Nothing inside a comment is ever changed. Text that does not parse cleanly
is still walked; the rules apply wherever the tree has the nodes they name.

### Rules for both languages

1. **Operators.** A token that is the operator of a binary, comparison or boolean
   expression: `>=`→`>`, `<=`→`<`, `>`→`>=`, `<`→`<=`, `==`→`!=`, `!=`→`==`, `+`→`-`,
   `-`→`+`. The spacing around it does not matter: `a>=b` is changed like `a >= b`.
   The `<` and `>` of generic types are not operators and are left alone.
2. **Whole numbers.** An integer literal written in decimal becomes that number plus
   one, keeping a type suffix: `5` → `6`, `5u64` → `6u64`. Literals in another base
   (`0x1F`, `0b10`) and floating-point literals are left alone.
3. **Strings.** The content of a string literal that has no whitespace and is not
   empty gets `_` appended: `"lock"` → `"lock_"`. `original` and `changed` are the
   content without the quotes. Strings with whitespace are left alone.
4. **Booleans.** `true` → `false` and `false` → `true` (in Python, `True` and `False`).

### Rules for Rust

5. `&&` → `||` and `||` → `&&`.
6. A `!` that negates an expression is removed: `!ready` → `ready`. The `!` of a macro
   call such as `format!` is not a negation.
7. A call of `Some` with its arguments becomes `None`: `Some(count)` → `None`.
8. A method call named `min` becomes `max` and one named `max` becomes `min`; only the
   name changes.

### Rules for Python

9. `and` → `or` and `or` → `and`.
10. A `not` that negates an expression is removed, with the space after it:
    `not ready` → `ready`. The `not` of `not in` is left alone.

Examples, each a whole file:

| Language | Text | Mutants (`original` → `changed`), in order |
|---|---|---|
| Rust | `fn f(a: u8) -> bool { a>=2 && !done() }` | `>=` → `>`; `2` → `3`; `&&` → `\|\|`; `!` → nothing |
| Rust | `fn g<'a>(x: &'a str) -> Option<usize> { Some(x.len().min(3)) }` | `Some(x.len().min(3))` → `None`; `min` → `max`; `3` → `4` |
| Python | `ok = not a or b < 1  # x == 2` | `not` → nothing; `or` → `and`; `<` → `<=`; `1` → `2` |

## Tests

Integration tests go in `tests/`, in a new file. Cover each numbered rule with a case
that changes and one that must not, the three examples exactly, `wanted`, the order,
`line`, `text` holding exactly one change, comments, and both suffixes of `language`.
