# Task 06: the project's files

`det` decides what may be edited by matching paths against the globs of `det.toml`, and
it undoes changes that did not go through the edit tools by keeping a sealed copy of
each guarded file. This task builds both on the file system.

## Contract

A library module `det::files` in `src/files.rs`, declared in `src/lib.rs`. The crates
`globset` and `sha2` are available, and `tempfile` for tests; no other crate may be added.

```rust
pub enum Kind { Rules, Spec, Tests, Src, Free }

pub struct Globs {
    pub spec: Vec<String>,
    pub tests: Vec<String>,
    pub src: Vec<String>,
    pub free: Vec<String>,
}

pub fn kind_of(root: &Path, globs: &Globs, path: &Path) -> Option<Kind>
pub fn files(root: &Path, patterns: &[String]) -> Vec<PathBuf>
pub fn digest(root: &Path, patterns: &[String]) -> String
pub fn guarded(root: &Path, globs: &Globs) -> Vec<PathBuf>
pub fn seal(root: &Path, globs: &Globs, only: Option<&Path>) -> std::io::Result<()>
pub fn unsealed(root: &Path, globs: &Globs) -> Vec<PathBuf>
pub fn restore(root: &Path, globs: &Globs) -> std::io::Result<Vec<String>>
```

`Kind` derives `Clone, Copy, Debug, PartialEq, Eq`; `Globs` derives
`Clone, Debug, Default, PartialEq, Eq`. `root` and `path` are absolute.

### Matching

A pattern matches a path relative to `root`, as a whole. `*` and `?` do not cross `/`;
`**` matches any number of directories, including none, so `tests/**/*.py` matches
`tests/a.py` and `tests/x/y/a.py`.

### `kind_of`

- `None` when `path` is not under `root`.
- `Rules` when the path's first component is `det.toml` or `.det`.
- Otherwise the first of `Spec`, `Tests`, `Src`, `Free`, in that order, that has a
  matching pattern; `None` when none has.

The file need not exist.

### `files`

The regular files under `root` whose relative path matches any of the patterns, as
absolute paths, sorted, each once.

### `digest`

The SHA-256, as lowercase hex, of this byte stream: for each path of `files`, in order,
its relative path written with `/` and then the file's bytes. With no files it is the
SHA-256 of nothing.

### Sealing

The guarded files are `root/det.toml`, when it exists, followed by the `files` of
`spec`, then `tests`, then `src`. `guarded` returns them in that order.

The sealed copy of a file lives at `root/.det/sealed/` plus its relative path.

- `seal(root, globs, None)` removes `root/.det/sealed` and copies every guarded file
  into it.
- `seal(root, globs, Some(path))` copies that one file to its sealed place, creating
  directories; if the file does not exist, it removes the sealed copy if there is one.
- `unsealed` returns, sorted and each once, every path that is a guarded file or has a
  sealed copy, and for which this is not all true: the file exists, it has a sealed
  copy, and both have the same bytes.
- `restore` puts every unsealed path back and returns their relative paths, in the
  order of `unsealed`:
  - if the file exists, it is first copied to `root/.det/rejected/` plus its relative
    path plus the suffix `.rejected`;
  - if there is a sealed copy, the file is written with its content, creating
    directories; otherwise the file is removed.

Before `restore` overwrites a file that exists, it waits until the clock's whole second
is later than the file's modification time, so that build tools that compare times in
seconds see the change.

## Tests

Integration tests go in `tests/`, in a new file, each in its own `tempfile::tempdir()`.
Cover matching with `*` and `**`, each rule of `kind_of`, the order and content of
`files`, `digest` and `guarded`, and for sealing: a changed file, a deleted file, a new
file, the rejected copy, and `seal` of one file.
