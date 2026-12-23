use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};

use det::relay::{Reply, Request, ask, serve};

fn request(argv: &[&str], stdin: &str) -> Request {
    Request {
        argv: argv.iter().map(|argument| argument.to_string()).collect(),
        cwd: "/work/project".to_string(),
        stdin: stdin.to_string(),
    }
}

fn echo(req: Request) -> Reply {
    Reply {
        code: 0,
        stdout: req.argv.join(" "),
        stderr: String::new(),
    }
}

#[test]
fn request_line_missing_a_field_gets_no_reply() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("relay.sock");
    serve(&socket, echo).unwrap();

    let mut partial = UnixStream::connect(&socket).unwrap();
    partial
        .write_all(b"{\"argv\": [\"det\"], \"cwd\": \"/work/project\"}\n")
        .unwrap();
    partial.shutdown(std::net::Shutdown::Write).unwrap();
    let mut got = Vec::new();
    partial.read_to_end(&mut got).unwrap();
    assert!(got.is_empty(), "partial request got a reply: {got:?}");

    let reply = ask(&socket, &request(&["det", "ok"], "")).unwrap();
    assert_eq!(reply.stdout, "det ok");
}

#[test]
fn reply_missing_a_field_is_invalid_data() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("partial.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    std::thread::spawn(move || {
        let (mut conn, _) = listener.accept().unwrap();
        let mut line = String::new();
        std::io::BufRead::read_line(
            &mut std::io::BufReader::new(conn.try_clone().unwrap()),
            &mut line,
        )
        .unwrap();
        conn.write_all(b"{\"code\": 0, \"stdout\": \"x\"}").unwrap();
    });

    let err = ask(&socket, &request(&["det"], "")).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
}
