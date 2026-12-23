use std::env;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub passed: bool,
    pub output: String,
    pub timed_out: bool,
}

static LIMIT: Mutex<Option<u64>> = Mutex::new(None);

pub fn limit_memory(memory_gb: Option<u64>) {
    *LIMIT.lock().unwrap() = memory_gb;
}

fn limited(command: &str) -> String {
    let memory = *LIMIT.lock().unwrap();
    let systemd = env::var_os("PATH").is_some_and(|path| {
        env::split_paths(&path).any(|directory| directory.join("systemd-run").is_file())
    });
    bound(command, memory, systemd)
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
    let command = limited(command);
    let (reader, writer) = match std::io::pipe() {
        Ok(pipe) => pipe,
        Err(error) => return (failed(error.to_string()), None),
    };
    let mut process = Command::new("sh");
    process
        .arg("-c")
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
        Err(error) => return (failed(error.to_string()), None),
    };
    process.stdout(writer).stderr(errors);
    let mut child = match process.spawn() {
        Ok(child) => child,
        Err(error) => return (failed(error.to_string()), None),
    };
    drop(process);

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

pub fn bound(command: &str, memory_gb: Option<u64>, systemd: bool) -> String {
    match memory_gb {
        None => command.to_string(),
        Some(gigabytes) if systemd => format!(
            "systemd-run --user --scope --quiet -p MemoryMax={gigabytes}G -p MemorySwapMax=0 sh -c {}",
            crate::session::quote(command)
        ),
        Some(gigabytes) => format!("ulimit -v {}; {command}", gigabytes * 1_048_576),
    }
}
