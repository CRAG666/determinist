use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use det::config::parse;
use det::files::digest;
use det::relay::{Reply, serve};
use det::state::{Phase, State};
use det::store::{Record, update};
use serde_json::json;
use tempfile::{TempDir, tempdir};

const DET: &str = env!("CARGO_BIN_EXE_det");

const CONFIG: &str = "spec = [\"spec/*\"]\ntests = [\"tests/*.rs\"]\nsrc = [\"src/*.rs\"]\n\
[check]\nnames = false\nparse = false\nspec = \"true\"\ntest = \"true\"\ntypes = false\n";

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn project(config: &str) -> TempDir {
    let dir = tempdir().unwrap();
    write(dir.path(), "det.toml", config);
    write(dir.path(), "spec/s.md", "spec\n");
    write(dir.path(), "tests/t.rs", "fn t() {}\n");
    write(dir.path(), "src/lib.rs", "fn lib() {}\n");
    dir
}

fn run(dir: &Path, args: &[&str], stdin: &str, env: &[(&str, &str)]) -> Output {
    let mut child = Command::new(DET)
        .args(args)
        .current_dir(dir)
        .env_remove("DET_SOCKET")
        .env_remove("DET_ORCHESTRATED")
        .env("HOME", dir.join("home"))
        .envs(env.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
    child.wait_with_output().unwrap()
}

fn det(dir: &Path, args: &[&str]) -> Output {
    run(dir, args, "", &[])
}

fn code(out: &Output) -> Option<i32> {
    out.status.code()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).trim_end().to_string()
}

fn log(root: &Path) -> String {
    fs::read_to_string(root.join(".det").join("log.jsonl")).unwrap_or_default()
}

fn store(root: &Path, phase: Phase, budget: u32, allowance: u32) {
    let config = parse(CONFIG).unwrap();
    let record = Record {
        state: State {
            phase,
            budget,
            allowance,
            disputed: false,
        },
        tests_digest: digest(root, &config.tests),
        spec_digest: None,
        dispute: None,
        disputed_digest: None,
        approved: Vec::new(),
    };
    update(root, || record.clone(), |_| ()).unwrap();
}

fn echo(request: det::relay::Request) -> Reply {
    Reply {
        code: 7,
        stdout: format!(
            "argv={:?} cwd={} stdin={:?}",
            request.argv, request.cwd, request.stdin
        ),
        stderr: "relayed".to_string(),
    }
}

fn guard_event(root: &Path, file: &str) -> String {
    json!({
        "cwd": root.display().to_string(),
        "tool_input": {
            "file_path": root.join(file).display().to_string(),
            "content": "changed\n",
        },
    })
    .to_string()
}

// usage

#[test]
fn no_argument_prints_usage_and_exits_2_even_outside_a_project() {
    let dir = tempdir().unwrap();
    let out = det(dir.path(), &[]);
    assert_eq!(code(&out), Some(2));
    assert_eq!(stderr(&out), "usage: det COMMAND [ARGUMENT]");
    assert!(stdout(&out).is_empty());
}

#[test]
fn unknown_command_prints_usage_and_exits_2() {
    let dir = project(CONFIG);
    let out = det(dir.path(), &["frobnicate"]);
    assert_eq!(code(&out), Some(2));
    assert_eq!(stderr(&out), "usage: det COMMAND [ARGUMENT]");
}

#[test]
fn usage_error_ignores_the_sandbox_and_orchestration_variables() {
    let dir = project(CONFIG);
    let out = run(
        dir.path(),
        &["frobnicate"],
        "",
        &[
            ("DET_SOCKET", "/nonexistent/relay.sock"),
            ("DET_ORCHESTRATED", "1"),
        ],
    );
    assert_eq!(code(&out), Some(2));
    assert_eq!(stderr(&out), "usage: det COMMAND [ARGUMENT]");
}

// project

#[test]
fn command_outside_a_project_exits_1() {
    let dir = tempdir().unwrap();
    let out = det(dir.path(), &["status"]);
    assert_eq!(code(&out), Some(1));
    assert_eq!(
        stderr(&out),
        "[det] no det.toml in this directory or its parents"
    );
}

#[test]
fn command_from_a_subdirectory_uses_the_project_root() {
    let dir = project(CONFIG);
    let sub = dir.path().join("src").join("deep");
    fs::create_dir_all(&sub).unwrap();
    let out = det(&sub, &["status"]);
    assert_eq!(code(&out), Some(0));
    assert!(stdout(&out).starts_with("[det] phase: spec"));
}

#[test]
fn unparsable_config_exits_1_with_an_error() {
    let missing_types = "[check]\nnames = false\nparse = false\nspec = \"true\"\ntest = \"true\"\n";
    for config in ["spec = [", "spec = \"x\"\n", missing_types] {
        let dir = project(config);
        let out = det(dir.path(), &["status"]);
        assert_eq!(code(&out), Some(1), "config: {config:?}");
        assert!(
            stderr(&out).starts_with("[det] det.toml"),
            "config: {config:?}"
        );
    }
}

// commands

#[test]
fn status_in_a_fresh_project_starts_in_spec() {
    let dir = project(CONFIG);
    let out = det(dir.path(), &["status"]);
    assert_eq!(code(&out), Some(0));
    assert!(stdout(&out).starts_with("[det] phase: spec – only spec can be edited"));
}

#[test]
fn next_advances_the_phase_when_the_spec_check_passes() {
    let dir = project(CONFIG);
    let out = det(dir.path(), &["next"]);
    assert_eq!(code(&out), Some(0));
    assert!(stdout(&out).contains("[det] phase: red – only tests can be edited"));
    let status = det(dir.path(), &["status"]);
    assert!(stdout(&status).starts_with("[det] phase: red"));
}

#[test]
fn next_stays_in_spec_when_the_spec_check_fails() {
    let dir = project(&CONFIG.replace("spec = \"true\"", "spec = \"false\""));
    det(dir.path(), &["next"]);
    let status = det(dir.path(), &["status"]);
    assert!(stdout(&status).starts_with("[det] phase: spec"));
}

#[test]
fn orchestrated_next_refuses_to_advance() {
    let dir = project(CONFIG);
    let out = run(dir.path(), &["next"], "", &[("DET_ORCHESTRATED", "1")]);
    assert_eq!(code(&out), Some(1));
    assert!(stderr(&out).contains("`det run` advances the phases"));
    let status = det(dir.path(), &["status"]);
    assert!(stdout(&status).starts_with("[det] phase: spec"));
}

#[test]
fn empty_orchestrated_and_socket_variables_count_as_unset() {
    let dir = project(CONFIG);
    let out = run(
        dir.path(),
        &["next"],
        "",
        &[("DET_ORCHESTRATED", ""), ("DET_SOCKET", "")],
    );
    assert_eq!(code(&out), Some(0));
    assert!(stdout(&out).contains("[det] phase: red"));
}

#[test]
fn hypothesis_is_refused_while_the_budget_lasts() {
    let dir = project(CONFIG);
    let out = det(dir.path(), &["hypothesis", "the parser drops a line"]);
    assert_eq!(code(&out), Some(1));
    assert_eq!(
        stderr(&out),
        "[det] a hypothesis is only needed once the attempt budget is spent"
    );
}

#[test]
fn hypothesis_records_its_text_once_the_budget_is_spent() {
    let dir = project(CONFIG);
    store(dir.path(), Phase::Red, 0, 1);
    let cause = "the parser drops the last line";
    let out = det(dir.path(), &["hypothesis", cause]);
    assert_eq!(code(&out), Some(0));
    assert_eq!(
        stdout(&out),
        "[det] hypothesis recorded, attempt budget reset\n"
    );
    assert!(log(dir.path()).contains(cause));
}

#[test]
fn dispute_is_refused_outside_the_green_phase() {
    let dir = project(CONFIG);
    store(dir.path(), Phase::Red, 3, 1);
    let out = det(dir.path(), &["dispute", "t.rs: wrong"]);
    assert_eq!(code(&out), Some(1));
    assert_eq!(
        stderr(&out),
        "[det] a test can only be disputed from the green phase"
    );
}

#[test]
fn dispute_records_its_reason_in_green() {
    let dir = project(CONFIG);
    store(dir.path(), Phase::Green, 3, 1);
    let reason = "tests/t.rs: expects 4 but the spec says 5";
    let out = det(dir.path(), &["dispute", reason]);
    assert_eq!(code(&out), Some(0));
    assert!(log(dir.path()).contains(reason));
}

#[test]
fn dispute_is_refused_once_the_cycle_has_no_disputes_left() {
    let dir = project(CONFIG);
    store(dir.path(), Phase::Green, 3, 0);
    let out = det(dir.path(), &["dispute", "tests/t.rs: wrong"]);
    assert_eq!(code(&out), Some(1));
    assert_eq!(
        stderr(&out),
        "[det] this cycle has used its disputes: stop and report what is wrong"
    );
}

// hooks

#[test]
fn guard_allows_an_edit_the_phase_permits() {
    let dir = project(CONFIG);
    let input = guard_event(dir.path(), "spec/s.md");
    let out = run(dir.path(), &["guard"], &input, &[]);
    assert_eq!(code(&out), Some(0));
    assert!(stderr(&out).is_empty());
}

#[test]
fn guard_refuses_an_edit_the_phase_forbids_with_its_message() {
    let dir = project(CONFIG);
    let input = guard_event(dir.path(), "src/lib.rs");
    let out = run(dir.path(), &["guard"], &input, &[]);
    assert_eq!(code(&out), Some(2));
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "[det] spec phase: only spec can be edited, and lib.rs is src\n"
    );
}

#[test]
fn guard_takes_the_claude_directory_from_home() {
    let dir = project(CONFIG);
    let home = tempdir().unwrap();
    let settings = home.path().join(".claude").join("settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    let input = json!({
        "cwd": dir.path().display().to_string(),
        "tool_input": {
            "file_path": settings.display().to_string(),
            "content": "{}\n",
        },
    })
    .to_string();
    let home_text = home.path().to_str().unwrap();
    let out = run(dir.path(), &["guard"], &input, &[("HOME", home_text)]);
    assert_eq!(code(&out), Some(0));
    assert!(stderr(&out).is_empty());
}

#[test]
fn hook_rejects_input_that_is_not_json() {
    let dir = project(CONFIG);
    for input in ["", "{not json", "guard"] {
        let out = run(dir.path(), &["guard"], input, &[]);
        assert_eq!(code(&out), Some(1), "input: {input:?}");
        assert_eq!(
            stderr(&out),
            "[det] the hook's input is not JSON",
            "input: {input:?}"
        );
    }
}

// relay

#[test]
fn command_goes_through_the_relay_without_its_input() {
    let dir = project(CONFIG);
    let socket = dir.path().join("relay.sock");
    serve(&socket, echo).unwrap();
    let sock = socket.to_str().unwrap();

    let out = run(
        dir.path(),
        &["next"],
        "ignored input",
        &[("DET_SOCKET", sock)],
    );
    let cwd = dir.path().canonicalize().unwrap().display().to_string();
    assert_eq!(code(&out), Some(7));
    assert_eq!(
        stdout(&out),
        format!("argv={:?} cwd={cwd} stdin={:?}", ["next"], "")
    );
    assert_eq!(stderr(&out), "relayed");
    assert!(!dir.path().join(".det").exists());
}

#[test]
fn hook_goes_through_the_relay_with_its_input() {
    let dir = project(CONFIG);
    let socket = dir.path().join("relay.sock");
    serve(&socket, echo).unwrap();
    let sock = socket.to_str().unwrap();

    let input = guard_event(dir.path(), "src/lib.rs");
    let out = run(dir.path(), &["guard"], &input, &[("DET_SOCKET", sock)]);
    let cwd = dir.path().canonicalize().unwrap().display().to_string();
    assert_eq!(code(&out), Some(7));
    assert_eq!(
        stdout(&out),
        format!("argv={:?} cwd={cwd} stdin={input:?}", ["guard"])
    );
}

#[test]
fn unreachable_relay_exits_1() {
    let dir = project(CONFIG);
    let socket = dir.path().join("missing.sock");
    let sock = socket.to_str().unwrap();
    let out = run(dir.path(), &["status"], "", &[("DET_SOCKET", sock)]);
    assert_eq!(code(&out), Some(1));
    assert_eq!(
        stderr(&out),
        "[det] the relay does not answer: No such file or directory (os error 2)"
    );
}

#[test]
fn every_listed_command_and_hook_is_accepted() {
    let dir = project(CONFIG);
    let socket = dir.path().join("relay.sock");
    serve(&socket, echo).unwrap();
    let sock = socket.to_str().unwrap();
    let names = [
        "status",
        "test",
        "next",
        "spec",
        "mutate",
        "trust",
        "hypothesis",
        "dispute",
        "run",
        "guard",
        "edited",
        "shell",
        "prompt",
        "stop",
    ];
    for name in names {
        let out = run(dir.path(), &[name], "{}", &[("DET_SOCKET", sock)]);
        assert_eq!(code(&out), Some(7), "command: {name}");
    }
}

#[test]
fn test_runs_the_test_gate_of_the_current_phase() {
    let dir = project(CONFIG);
    store(dir.path(), Phase::Refactor, 3, 1);
    let out = det(dir.path(), &["test"]);
    assert_ne!(stderr(&out), "usage: det COMMAND [ARGUMENT]");
    assert_eq!(code(&out), Some(0));
    assert!(stdout(&out).contains("[det] refactor is complete"));
}

#[test]
fn run_is_driven_by_the_run_module_not_the_commands() {
    let dir = project(CONFIG);
    let out = det(dir.path(), &["run"]);
    assert_eq!(code(&out), Some(1));
    assert_eq!(stdout(&out), "[det] det.toml has no [agent] table\n");
}
