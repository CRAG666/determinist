use std::time::{Duration, Instant};

use det::exec::{Outcome, run};

fn here() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn pid_of(output: &str) -> i32 {
    output.lines().next().unwrap().trim().parse().unwrap()
}

fn alive(pid: i32) -> bool {
    match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        Err(_) => false,
        Ok(stat) => {
            let state = stat
                .rsplit(')')
                .next()
                .unwrap()
                .split_whitespace()
                .next()
                .unwrap();
            state != "Z" && state != "X"
        }
    }
}

fn wait_gone(pid: i32) -> bool {
    let end = Instant::now() + Duration::from_secs(1);
    while Instant::now() < end {
        if !alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    !alive(pid)
}

#[test]
fn outcome_derives_clone_and_eq() {
    let outcome = Outcome {
        passed: true,
        output: "x".into(),
        timed_out: false,
    };
    assert_eq!(outcome.clone(), outcome);
    assert_ne!(
        outcome,
        Outcome {
            passed: false,
            ..outcome.clone()
        }
    );
}

#[test]
fn both_streams_in_order() {
    let dir = here();
    let out = run("echo one; echo two >&2; echo three", dir.path(), None, &[]);
    assert_eq!(out.output, "one\ntwo\nthree\n");
    assert!(out.passed);
    assert!(!out.timed_out);
}

#[test]
fn exit_zero_passes_with_no_output() {
    let dir = here();
    let out = run("true", dir.path(), None, &[]);
    assert!(out.passed);
    assert_eq!(out.output, "");
}

#[test]
fn nonzero_exit_fails_and_keeps_output() {
    let dir = here();
    let out = run("echo before; exit 3", dir.path(), None, &[]);
    assert!(!out.passed);
    assert!(!out.timed_out);
    assert_eq!(out.output, "before\n");
}

#[test]
fn standard_input_is_empty() {
    let dir = here();
    let out = run("cat; echo done", dir.path(), None, &[]);
    assert!(out.passed);
    assert_eq!(out.output, "done\n");
}

#[test]
fn non_utf8_bytes_are_replaced() {
    let dir = here();
    let out = run("printf 'a\\377b'", dir.path(), None, &[]);
    assert_eq!(out.output, "a\u{FFFD}b");
}

#[test]
fn runs_in_cwd_with_pwd_set() {
    let dir = here();
    let cwd = dir.path().to_str().unwrap();
    let out = run("pwd; printenv PWD", dir.path(), None, &[]);
    assert_eq!(out.output, format!("{cwd}\n{cwd}\n"));
}

#[test]
fn pwd_keeps_the_given_path_through_a_link() {
    let dir = here();
    let real = dir.path().join("real");
    let link = dir.path().join("link");
    std::fs::create_dir(&real).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let out = run("printenv PWD", &link, None, &[]);
    assert_eq!(out.output, format!("{}\n", link.display()));
}

#[test]
fn fixed_variables_are_set() {
    // The caller's values must differ from the fixed ones, or a missing fixed value
    // would pass by inheritance.
    unsafe {
        std::env::set_var("PYTHONHASHSEED", "7");
        std::env::set_var("TZ", "Asia/Tokyo");
        std::env::set_var("LC_ALL", "POSIX");
    }
    let dir = here();
    let out = run(
        "printenv PYTHONHASHSEED; printenv TZ; printenv LC_ALL",
        dir.path(),
        None,
        &[],
    );
    assert_eq!(out.output, "0\nUTC\nC.UTF-8\n");
}

#[test]
fn caller_environment_is_inherited() {
    let dir = here();
    let path = std::env::var("PATH").unwrap();
    let out = run("printenv PATH", dir.path(), None, &[]);
    assert_eq!(out.output, format!("{path}\n"));
}

#[test]
fn env_pairs_are_added() {
    let dir = here();
    let out = run("printenv EXTRA", dir.path(), None, &[("EXTRA", "yes")]);
    assert_eq!(out.output, "yes\n");
}

#[test]
fn env_pair_replaces_fixed_variable() {
    let dir = here();
    let out = run("printenv TZ", dir.path(), None, &[("TZ", "Asia/Tokyo")]);
    assert_eq!(out.output, "Asia/Tokyo\n");
}

#[test]
fn later_env_pair_wins() {
    let dir = here();
    let out = run(
        "printenv NAME",
        dir.path(),
        None,
        &[("NAME", "first"), ("NAME", "second")],
    );
    assert_eq!(out.output, "second\n");
}

#[test]
fn timeout_returns_early_with_partial_output() {
    let dir = here();
    let start = Instant::now();
    let out = run(
        "echo partial; sleep 1.5; echo late",
        dir.path(),
        Some(Duration::from_millis(300)),
        &[],
    );
    let elapsed = start.elapsed();
    assert!(elapsed < Duration::from_secs(1), "took {elapsed:?}");
    assert!(out.timed_out);
    assert!(!out.passed);
    assert_eq!(out.output, "partial\n");
}

#[test]
fn timeout_kills_child_processes() {
    let dir = here();
    let out = run(
        "sleep 30 & echo $!; sleep 30",
        dir.path(),
        Some(Duration::from_millis(300)),
        &[],
    );
    assert!(out.timed_out);
    let pid = pid_of(&out.output);
    assert!(wait_gone(pid), "child {pid} still running");
}

#[test]
fn background_process_does_not_hold_the_call() {
    let dir = here();
    let start = Instant::now();
    let out = run(
        "sleep 30 & echo $!; echo started",
        dir.path(),
        Some(Duration::from_secs(1)),
        &[],
    );
    let elapsed = start.elapsed();
    assert!(elapsed < Duration::from_secs(1), "took {elapsed:?}");
    assert!(out.passed);
    assert!(!out.timed_out);
    let pid = pid_of(&out.output);
    assert_eq!(out.output, format!("{pid}\nstarted\n"));
    assert!(wait_gone(pid), "background {pid} outlived the call");
}

#[test]
fn command_killed_by_signal_fails() {
    let dir = here();
    let out = run("echo before; kill -TERM $$", dir.path(), None, &[]);
    assert!(!out.passed);
    assert!(!out.timed_out);
    assert_eq!(out.output, "before\n");
}

#[test]
fn shell_that_cannot_start_fails_with_error_output() {
    let dir = here();
    let missing = dir.path().join("missing");
    let out = run("echo hi", &missing, None, &[]);
    assert!(!out.passed);
    assert!(!out.timed_out);
    assert!(!out.output.is_empty());
}
