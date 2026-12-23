---
step_lines: 200
---
# Task 32: one place for a write that build tools must notice

Three modules each have their own code to write a file so that tools that compare
modification times in whole seconds see the change: `det::files`, `det::seeding` and
`det::copies`. Two of them also wait for the clock before writing, which the check
after the write makes redundant; seeded bugs in those waits can never be noticed. This
task gives the rule one home and removes the copies.

It adds `det::stamp`, changes `det::files`, `det::seeding` and `det::copies`, and uses
`det::constants::STAMP_RETRY`, which a person owns. Existing tests stay as they are;
new tests go in a new file. No crate may be added.

## Behaviours

- B3201: `det::stamp::write(path: &Path, text: &str) -> std::io::Result<()>` writes the
  text to the file. When the file did not exist before, that is all.
- B3202: when the file existed, `write` reads its modification time before writing, and
  after writing reads it again; while the new time's whole second is not later than
  the old one's, it sleeps for `det::constants::STAMP_RETRY` and writes again. It
  returns once the file's modification time is in a later whole second than before.
- B3203: `write` does not wait before the first write: called on a file that is already
  in an earlier second than the clock, it returns without sleeping a whole second.
- B3204: `det::files::restore`, `det::seeding::first_survivor` with `wait_for_clock`
  true, `det::seeding::recover` and `det::copies::seed` write through
  `det::stamp::write`, and none of the three modules keeps code of its own that reads
  a modification time or sleeps.
- B3205: no source file other than `src/constants.rs` holds the length of that pause.

## Tests

Integration tests go in `tests/`, in a new file, each in its own `tempfile::tempdir()`.
Name each test after the behaviour it covers, starting with its identifier in
lowercase. For B3204 and B3205, read the source files and look for what must not be there:
`.modified()`, `sleep(` and `from_millis`.
