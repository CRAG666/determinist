use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use det::relay::{Reply, Request, serve};
use tempfile::{TempDir, tempdir};

const DET: &str = env!("CARGO_BIN_EXE_det");

const CONFIG: &str = "spec = [\"spec/*\"]\ntests = [\"tests/*.rs\"]\nsrc = [\"src/*.rs\"]\n\
[check]\nnames = false\nparse = false\nspec = \"true\"\ntest = \"true\"\ntypes = false\n";

fn project() -> TempDir {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("det.toml"), CONFIG).unwrap();
    dir
}

fn run(dir: &Path, args: &[&str], socket: &Path) -> Output {
    let mut child = Command::new(DET)
        .args(args)
        .current_dir(dir)
        .env_remove("DET_ORCHESTRATED")
        .env("DET_SOCKET", socket)
        .env("HOME", dir.join("home"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"").unwrap();
    child.wait_with_output().unwrap()
}

fn echo(request: Request) -> Reply {
    Reply {
        code: 0,
        stdout: request.argv.join("|"),
        stderr: String::new(),
    }
}

#[test]
fn command_argument_reaches_the_relay_unchanged() {
    let dir = project();
    let socket = dir.path().join("relay.sock");
    serve(&socket, echo).unwrap();
    let out = run(dir.path(), &["dispute", "tests/t.rs: wrong"], &socket);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "dispute|tests/t.rs: wrong"
    );
}

#[test]
fn argument_that_is_empty_still_reaches_the_relay() {
    let dir = project();
    let socket = dir.path().join("relay.sock");
    serve(&socket, echo).unwrap();
    let out = run(dir.path(), &["hypothesis", ""], &socket);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "hypothesis|");
}
