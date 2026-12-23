use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub argv: Vec<String>,
    pub cwd: String,
    pub stdin: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

pub fn serve(
    socket: &Path,
    handler: impl Fn(Request) -> Reply + Send + Sync + 'static,
) -> std::io::Result<()> {
    match std::fs::remove_file(socket) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let listener = UnixListener::bind(socket)?;
    let handler = Arc::new(handler);
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(conn) = conn else { continue };
            let handler = Arc::clone(&handler);
            std::thread::spawn(move || {
                let _ = handle(conn, &*handler);
            });
        }
    });
    Ok(())
}

fn handle<F>(mut conn: UnixStream, handler: &F) -> std::io::Result<()>
where
    F: Fn(Request) -> Reply,
{
    let mut line = String::new();
    BufReader::new(conn.try_clone()?).read_line(&mut line)?;
    let Ok(request) = serde_json::from_str::<Request>(&line) else {
        return Ok(());
    };
    let reply = handler(request);
    conn.write_all(serde_json::to_string(&reply)?.as_bytes())
}

pub fn ask(socket: &Path, request: &Request) -> std::io::Result<Reply> {
    let mut conn = UnixStream::connect(socket)?;
    let mut line = serde_json::to_string(request)?;
    line.push('\n');
    conn.write_all(line.as_bytes())?;
    let mut body = String::new();
    conn.read_to_string(&mut body)?;
    serde_json::from_str(&body)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}
