use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub passed: bool,
    pub output: String,
    pub timed_out: bool,
}

pub fn run(command: &str, cwd: &Path, timeout: Option<Duration>, env: &[(&str, &str)]) -> Outcome {
    run_coded(command, cwd, timeout, env).0
}

/// Like `run`, and also gives the exit code. The code is `None` when the command
/// was killed by a signal or did not finish.
pub fn run_coded(
    command: &str,
    cwd: &Path,
    timeout: Option<Duration>,
    env: &[(&str, &str)],
) -> (Outcome, Option<i32>) {
    let (reader, writer) = match std::io::pipe() {
        Ok(pipe) => pipe,
        Err(e) => return (failed(e.to_string()), None),
    };
    let mut cmd = Command::new("sh");
    cmd.arg("-c")
        .arg(command)
        .current_dir(cwd)
        .env("PYTHONHASHSEED", "0")
        .env("TZ", "UTC")
        .env("LC_ALL", "C.UTF-8")
        .env("PWD", cwd)
        .envs(env.iter().copied())
        .stdin(Stdio::null())
        .process_group(0);
    let errors = match writer.try_clone() {
        Ok(copy) => copy,
        Err(e) => return (failed(e.to_string()), None),
    };
    cmd.stdout(writer).stderr(errors);
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) => return (failed(e.to_string()), None),
    };
    drop(cmd);

    let group = child.id() as libc::pid_t;
    let (done, exited) = mpsc::channel::<std::io::Result<ExitStatus>>();
    thread::spawn(move || {
        let _ = done.send(child.wait());
    });
    let reading = thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = reader.take(u64::MAX).read_to_end(&mut bytes);
        bytes
    });

    let early = match timeout {
        Some(limit) => exited.recv_timeout(limit),
        None => exited.recv().map_err(|_| RecvTimeoutError::Disconnected),
    };
    let timed_out = matches!(early, Err(RecvTimeoutError::Timeout));
    unsafe { libc::killpg(group, libc::SIGKILL) };
    let code = early
        .ok()
        .or_else(|| exited.recv().ok())
        .and_then(Result::ok)
        .and_then(|status| status.code());
    let bytes = reading.join().unwrap_or_default();

    let outcome = Outcome {
        passed: !timed_out && code == Some(0),
        output: String::from_utf8_lossy(&bytes).into_owned(),
        timed_out,
    };
    (outcome, code)
}

fn failed(output: String) -> Outcome {
    Outcome {
        passed: false,
        output,
        timed_out: false,
    }
}
