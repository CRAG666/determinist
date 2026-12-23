# Task 26: a memory limit on everything det runs

A seeded bug, or code an agent wrote, can turn a loop into one that allocates without
end. That once filled 33 GB of memory and 33 GB of swap, and the system killed the
whole session. `det` bounded time and not memory. This task bounds memory in the one
place where every command starts.

It changes `det::exec`, `det::config` and `src/main.rs`. Existing tests stay as they
are; new tests go in new files. No crate may be added.

## Contract

### `det::exec`

```rust
pub fn bound(command: &str, memory_gb: Option<u64>, systemd: bool) -> String
pub fn limit_memory(memory_gb: Option<u64>)
```

`bound` is pure. It returns the command line that runs `command` under the limit:

- no limit (`None`): `command` unchanged;
- with `systemd` true:
  `systemd-run --user --scope --quiet -p MemoryMax=NG -p MemorySwapMax=0 sh -c COMMAND`,
  where `N` is the number of gigabytes and `COMMAND` is `command` quoted as one word
  with `det::session::quote`;
- with `systemd` false: `ulimit -v KIB; COMMAND`, where `KIB` is the limit in
  kibibytes (`N` times 1 048 576) and `COMMAND` is `command` as it is. This limits the
  address space, which is the nearest thing a plain shell offers.

`limit_memory` sets the limit for the rest of the process. From then on `run` executes
`bound(command, limit, systemd)` in place of the command it is given, where `systemd`
is whether a program named `systemd-run` is found in a directory of `PATH`. Before any
call to `limit_memory` there is no limit and `run` behaves as before.

### `det::config`

```rust
pub fn memory_gb(text: &str) -> Result<Option<u64>, String>
```

Reads `memory_gb` under `[limits]` in the text of a `det.toml`. Missing table or key:
`Ok(Some(6))`. `0`: `Ok(None)`, no limit. A positive whole number: `Ok(Some(N))`.
Anything else: `Err("det.toml: memory_gb has the wrong type")`. Text that is not TOML:
`Err` with `det.toml is not valid TOML: ` and the parser's message.

### `src/main.rs`

Wherever the program has read a project's `det.toml` – for a command, for `run`, and
for a hook once the project is known – it calls `det::exec::limit_memory` with
`det::config::memory_gb` of that text before anything else runs. An error from
`memory_gb` is reported like any other config error: `[det] ERROR` on standard error,
exit code 1.

## Tests

Integration tests go in `tests/`, in new files. Cover each case of `bound` with the
exact text, including a command with quotes and spaces; each case of `memory_gb`; and,
through the built program (`env!("CARGO_BIN_EXE_det")`) in a tiny project whose `test`
check tries to hold far more memory than `memory_gb = 1` allows, that the check fails
quickly – for instance `python3 -c "x = bytearray(3 * 1024**3)"` – while the same check
passes with `memory_gb = 0`. Call `limit_memory` only in tests that run in their own
process, since it changes the whole process.
