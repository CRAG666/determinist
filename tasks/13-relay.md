# Task 13: the relay between a sandboxed session and det run

`det run` starts each agent session in a sandbox where `.det/` is read-only. A `det`
command inside the session therefore does not act itself: it sends its arguments over a
Unix socket to `det run`, which acts outside the sandbox and sends the result back.
This task builds both ends.

## Contract

A library module `det::relay` in `src/relay.rs`, declared in `src/lib.rs`. The crates
`serde` and `serde_json` are available, and `tempfile` for tests; no crate may be added.
Unix sockets are in the standard library.

```rust
pub struct Request {
    pub argv: Vec<String>,
    pub cwd: String,
    pub stdin: String,
}

pub struct Reply {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

pub fn serve(
    socket: &Path,
    handler: impl Fn(Request) -> Reply + Send + Sync + 'static,
) -> std::io::Result<()>

pub fn ask(socket: &Path, request: &Request) -> std::io::Result<Reply>
```

`Request` and `Reply` derive `Clone, Debug, PartialEq, Eq`.

### The exchange

One connection carries one request and one reply. The client writes the request as one
line of JSON, `{"argv": […], "cwd": "…", "stdin": "…"}`, ending in a line break. The
server answers with one JSON object, `{"code": 0, "stdout": "…", "stderr": "…"}`, and
closes the connection.

### `serve`

Removes a file left at `socket`, if any, binds a listener there and returns at once.
From then on a background thread accepts connections, and each connection is handled on
its own thread, so one slow request does not hold the others. The threads do not keep
the process alive.

A connection whose line is not a valid request gets no reply and is closed; the server
keeps accepting others.

### `ask`

Connects, sends the request, reads the reply and returns it. A reply that is not the
JSON above gives an error of kind `InvalidData`. Failing to connect gives that error.

## Tests

Integration tests go in `tests/`, in a new file, each with its socket in its own
`tempfile::tempdir()`. Cover: a round trip of every field; text with line breaks and
quotes in `stdin` and `stdout`; a stale file at the socket path; two requests at once
where the slow one does not delay the fast one; an invalid line followed by a valid
request on a new connection; and `ask` on a path with no server.
