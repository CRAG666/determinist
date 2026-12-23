# Task 11: the seeding loop

Task 04 finds the small changes that could be made to a file. This task applies them to
the project one at a time, asks a caller-supplied judge whether each was noticed, and
always puts the files back, even after a crash. It uses `det::mutate` and `det::graph`.

## Contract

A library module `det::seeding` in `src/seeding.rs`, declared in `src/lib.rs`. The
crates `serde_json` and `libc` are available, and `tempfile` for tests; no crate may be
added.

```rust
pub struct Seeded {
    pub survivor: Option<String>,
    pub count: usize,
}

pub fn first_survivor(
    root: &Path,
    paths: &[PathBuf],
    rules: Rules,
    wanted: &dyn Fn(&Path) -> Option<BTreeSet<usize>>,
    wait_for_clock: bool,
    detected: &mut dyn FnMut() -> bool,
) -> Result<Seeded, String>

pub fn recover(root: &Path) -> std::io::Result<bool>

pub fn only_restricts(changed: &Graph, verified: &Graph) -> bool
```

`Seeded` derives `Clone, Debug, PartialEq, Eq`. `Rules` is `det::mutate::Rules` and
`Graph` is `det::graph::Graph`. `root` and every path are absolute; the paths are files
under `root`.

### `first_survivor`

1. If `root/.det/mutating.json` exists and the process it names is alive, return
   `Err("another det process is seeding bugs in this project: wait for it")` and change
   nothing. If it exists and that process is gone, call `recover` first.
2. Read every path and write `root/.det/mutating.json`, creating `root/.det` if needed:
   `{"pid": PID, "sources": {"/abs/path": "text", …}}`, with this process's id.
3. For each path in order, for each mutant of
   `det::mutate::mutants(suffix, text, rules, wanted(path).as_ref())` in order, where
   `suffix` is the path's extension with its dot and `text` its original content:
   - make the tree hold exactly that one change: the mutant's text in its file and the
     original text in every other path. A file whose content is already right is not
     written;
   - count it and call `detected`;
   - if `detected` returns false, the survivor is
     ``REL:LINE `ORIGINAL` → `CHANGED` ``, where `REL` is the path relative to `root`,
     and `CHANGED` reads `nothing` when the mutant's `changed` is empty. Stop.
4. Put every path back to its original text and remove `mutating.json`. This also
   happens when `detected` panics; the panic then continues.
5. Return the survivor, or `None`, and how many mutants were tried.

When `wait_for_clock` is true, before overwriting a file `first_survivor` waits until
the clock's whole second is later than that file's modification time, so that build
tools that compare times in seconds see each change.

### `recover`

Puts back what an interrupted seeding left. With no `mutating.json`, or one whose
process is still alive, it changes nothing and returns `false`. Otherwise it writes
each source whose file differs, removes `mutating.json` and returns `true`.

### `only_restricts`

Whether `changed` allows strictly less than `verified`: the two graphs differ, every
initial state of `changed` is initial in `verified`, and every step of `changed` is a
step of `verified` whose targets include all of the changed step's targets.

## Tests

Integration tests go in `tests/`, in a new file, each in its own `tempfile::tempdir()`.
Use `Rules::Code` on small `.py` files and judges that read the files. Cover: the
judge sees one change at a time and the other files intact; the count; the survivor's
label, including `nothing`; `wanted`; files restored after a survivor, after a full
pass and after a panicking judge; the content of `mutating.json` while the judge runs;
the error when a live process holds it; `recover` in its three cases; and each
condition of `only_restricts`. Leave `wait_for_clock` false except in one test.
