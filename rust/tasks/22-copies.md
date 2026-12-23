# Task 22: seeding bugs in copies of the project, several at once

Seeding changes the files the person and the agent are looking at, one bug at a time.
This task builds a second way: each bug is tried in a private copy of the project, by
several workers at once, and every survivor is reported. The working tree is never
touched. It adds a module and changes none; wiring it into the gates is a later task.

It uses `det::mutate` and `std` only. No crate may be added; `tempfile` is available
for tests.

## Contract

A library module `det::copies` in `src/copies.rs`, declared in `src/lib.rs`.

```rust
pub struct Outcome {
    pub survivors: Vec<String>,
    pub count: usize,
}

pub fn seed(
    root: &Path,
    sources: &[PathBuf],
    rules: Rules,
    wanted: &(dyn Fn(&Path) -> Option<BTreeSet<usize>> + Sync),
    jobs: usize,
    announce: &(dyn Fn(&str) + Sync),
    detected: &(dyn Fn(&Path) -> bool + Sync),
) -> std::io::Result<Outcome>
```

`Outcome` derives `Clone, Debug, PartialEq, Eq`. `root` and every source are absolute;
the sources are files under `root`.

### The bugs

The seeded bugs are, for each source in order, the mutants of
`det::mutate::mutants(suffix, text, rules, wanted(source).as_ref())` in order, where
`suffix` is the source's extension with its dot and `text` its content. Each has a
label: ``REL:LINE `ORIGINAL` → `CHANGED` ``, where `REL` is the source's path relative
to `root` and `CHANGED` reads `nothing` when the mutant's `changed` is empty.

With no bugs, nothing is copied and the outcome is empty.

### The copies

There are as many workers as `jobs`, or one when `jobs` is 0, but never more than
there are bugs. Worker `N` (from 0) owns the copy at `root/.det/copies/N`.

A copy is made by running, for each entry directly inside `root` except `.det` and
`.git`, the command `cp -a --reflink=auto ENTRY COPY/`. Then, if `root/.det/spec.dot`
exists, it is copied to `COPY/.det/spec.dot`. `root/.det/copies` is removed before the
copies are made and again before `seed` returns, also when it returns an error.

### The work

The workers take the bugs in order from one shared queue, each on its own thread, until
the queue is empty. For each bug a worker:

1. calls `announce` with the bug's label;
2. writes the bug's text over the source's file in its own copy;
3. calls `detected` with its copy's root;
4. writes the source's original text back in its copy.

Both writes follow the stamp rule, so that build tools that compare times in whole
seconds see each change: wait until the clock's whole second is later than the file's
modification time, write, then read the modification time; while its whole second is
not later than the second the file had before, wait five milliseconds and write again.

### The outcome

`count` is the number of bugs. `survivors` holds the label of every bug for which
`detected` returned false, in the order of the bugs, whatever order the workers
finished in. No file under `root` outside `root/.det/copies` is changed at any moment.

## Tests

Integration tests go in `tests/`, in a new file, each in its own `tempfile::tempdir()`.
Use `Rules::Code` on small `.py` files. Cover: the judge sees exactly one bug, in its
own copy, and the project's files intact while it runs; every label announced once;
`count`; all survivors and their order with `jobs` 1 and with `jobs` 3; `wanted`;
`.det`, `.git` and `copies` not copied; `spec.dot` copied; the copies gone afterwards;
no bugs; and two versions of a file in a copy never sharing a modification second.
