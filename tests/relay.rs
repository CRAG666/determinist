use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::{Duration, Instant};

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
        code: req.argv.len() as i32,
        stdout: format!("cwd={} stdin={}", req.cwd, req.stdin),
        stderr: req.argv.join(" "),
    }
}

#[test]
fn round_trip_carries_every_field() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("relay.sock");
    serve(&socket, |req| {
        assert_eq!(req.argv, vec!["det", "check", "--all"]);
        assert_eq!(req.cwd, "/work/project");
        assert_eq!(req.stdin, "input");
        Reply {
            code: 3,
            stdout: "out".to_string(),
            stderr: "err".to_string(),
        }
    })
    .unwrap();

    let reply = ask(&socket, &request(&["det", "check", "--all"], "input")).unwrap();
    assert_eq!(
        reply,
        Reply {
            code: 3,
            stdout: "out".to_string(),
            stderr: "err".to_string(),
        }
    );
}

#[test]
fn text_with_line_breaks_and_quotes_survives() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("relay.sock");
    serve(&socket, echo).unwrap();

    let stdin = "first \"quoted\"\nsecond \\ line\n\ttabbed\n";
    let reply = ask(&socket, &request(&["det", "say"], stdin)).unwrap();
    assert_eq!(reply.code, 2);
    assert_eq!(reply.stdout, format!("cwd=/work/project stdin={stdin}"));
    assert_eq!(reply.stderr, "det say");
}

#[test]
fn stale_file_at_socket_path_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("relay.sock");
    std::fs::write(&socket, "left over").unwrap();

    serve(&socket, echo).unwrap();

    let reply = ask(&socket, &request(&["det"], "")).unwrap();
    assert_eq!(reply.code, 1);
}

#[test]
fn slow_request_does_not_delay_fast_one() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("relay.sock");
    serve(&socket, |req| {
        if req.argv[0] == "slow" {
            std::thread::sleep(Duration::from_millis(1500));
        }
        Reply {
            code: 0,
            stdout: req.argv[0].clone(),
            stderr: String::new(),
        }
    })
    .unwrap();

    let slow_socket = socket.clone();
    let slow = std::thread::spawn(move || ask(&slow_socket, &request(&["slow"], "")).unwrap());
    std::thread::sleep(Duration::from_millis(100));

    let started = Instant::now();
    let fast = ask(&socket, &request(&["fast"], "")).unwrap();
    let elapsed = started.elapsed();

    assert_eq!(fast.stdout, "fast");
    assert!(
        elapsed < Duration::from_millis(1000),
        "fast request took {elapsed:?} while a slow one was running"
    );

    let slow = slow.join().unwrap();
    assert_eq!(slow.stdout, "slow");
}

#[test]
fn invalid_line_gets_no_reply_and_server_keeps_serving() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("relay.sock");
    serve(&socket, echo).unwrap();

    let mut bad = UnixStream::connect(&socket).unwrap();
    bad.write_all(b"this is not json\n").unwrap();
    bad.shutdown(std::net::Shutdown::Write).unwrap();
    let mut got = Vec::new();
    bad.read_to_end(&mut got).unwrap();
    assert!(got.is_empty(), "invalid request got a reply: {got:?}");

    let reply = ask(&socket, &request(&["det", "ok"], "")).unwrap();
    assert_eq!(reply.code, 2);
    assert_eq!(reply.stderr, "det ok");
}

#[test]
fn ask_without_server_fails() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("missing.sock");

    assert!(ask(&socket, &request(&["det"], "")).is_err());
}

#[test]
fn ask_rejects_reply_that_is_not_json() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    std::thread::spawn(move || {
        let (mut conn, _) = listener.accept().unwrap();
        let mut line = String::new();
        BufReader::new(conn.try_clone().unwrap())
            .read_line(&mut line)
            .unwrap();
        conn.write_all(b"not a reply").unwrap();
    });

    let err = ask(&socket, &request(&["det"], "")).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
}
