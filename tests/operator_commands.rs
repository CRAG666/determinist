use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use det::commands::{Output, command};
use det::config::{Config, parse};
use det::state::{Phase, State};
use det::store::{Record, update};
use tempfile::{TempDir, tempdir};

const CONFIG: &str = "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
     [check]\nnames = false\nparse = false\nspec = \"true\"\ntest = \"true\"\ntypes = false\n";

const USAGE_TASK: &str = "[det] usage: det task start NAME [TASKFILE] | det task accept NAME | det task check TASKFILE\n";
const USAGE_SPENT: &str = "[det] usage: det spent TOKENS USD [NOTE]\n";

fn config() -> Config {
    parse(CONFIG).unwrap()
}

fn write(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

fn git(directory: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn commit(directory: &Path, message: &str) {
    git(directory, &["add", "-A"]);
    git(directory, &["commit", "-q", "-m", message]);
}

// A plain project: a det.toml and nothing else.
fn plain() -> (TempDir, PathBuf) {
    let directory = tempdir().unwrap();
    let root = directory.path().to_path_buf();
    write(&root, "det.toml", CONFIG);
    (directory, root)
}

// A git repository `app` with a det project at its top.
fn repository() -> (TempDir, PathBuf, PathBuf) {
    let directory = tempdir().unwrap();
    let top = directory.path().join("app");
    fs::create_dir_all(&top).unwrap();
    git(&top, &["init", "-q"]);
    git(&top, &["config", "user.email", "det@example.test"]);
    git(&top, &["config", "user.name", "det"]);
    write(&top, ".gitignore", ".det/\n");
    write(&top, "det.toml", CONFIG);
    write(&top, "spec/a.tla", "spec\n");
    write(&top, "tests/t.rs", "test\n");
    write(&top, "src/lib.rs", "src\n");
    commit(&top, "init");
    (directory, top.clone(), top)
}

fn checkout(top: &Path, name: &str) -> PathBuf {
    top.with_file_name(format!("app.det-{name}"))
}

fn put_phase(root: &Path, phase: Phase) {
    let record = Record {
        state: State {
            phase,
            budget: 3,
            allowance: 2,
            disputed: false,
        },
        tests_digest: "tests-0".to_string(),
        spec_digest: None,
        dispute: None,
        disputed_digest: None,
        approved: Vec::new(),
    };
    update(root, || record, |_| ()).unwrap();
}

fn refusal(message: &str) -> Output {
    Output {
        code: 1,
        stdout: String::new(),
        stderr: format!("[det] {message}\n"),
    }
}

fn log_entries(root: &Path) -> Vec<serde_json::Value> {
    let text = fs::read_to_string(root.join(".det").join("log.jsonl")).unwrap();
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

// task

#[test]
fn task_start_prints_the_checkout_it_made() {
    let (_directory, top, root) = repository();
    let out = command(&root, &config(), "task", Some("start t1"), false);
    assert_eq!(out.code, 0);
    assert_eq!(out.stderr, "");
    let printed = out
        .stdout
        .strip_prefix("[det] task t1: work in ")
        .and_then(|rest| rest.strip_suffix('\n'))
        .unwrap();
    assert!(checkout(&top, "t1").is_dir());
    assert_eq!(
        fs::canonicalize(printed).unwrap(),
        fs::canonicalize(checkout(&top, "t1")).unwrap()
    );
}

#[test]
fn task_start_of_an_existing_task_is_a_refusal() {
    let (_directory, _top, root) = repository();
    command(&root, &config(), "task", Some("start t1"), false);
    let out = command(&root, &config(), "task", Some("start t1"), false);
    assert_eq!(out.code, 1);
    assert_eq!(out.stdout, "");
    assert!(out.stderr.starts_with("[det] "), "{:?}", out.stderr);
    assert_eq!(out.stderr.lines().count(), 1, "{:?}", out.stderr);
}

#[test]
fn task_start_with_a_bad_name_is_refused_with_the_rule() {
    let (_directory, _top, root) = repository();
    let out = command(&root, &config(), "task", Some("start Task"), false);
    assert_eq!(
        out,
        refusal("a task name is made of lowercase letters, digits and -")
    );
}

#[test]
fn task_accept_merges_a_committed_checkout() {
    let (_directory, top, root) = repository();
    put_phase(&root, Phase::Red);
    command(&root, &config(), "task", Some("start t1"), false);
    let made = checkout(&top, "t1");
    write(&made, "tests/new.rs", "new\n");
    commit(&made, "add a test");
    let out = command(&root, &config(), "task", Some("accept t1"), false);
    assert_eq!(
        out,
        Output {
            code: 0,
            stdout: "[det] task t1: accepted\n".to_string(),
            stderr: String::new(),
        }
    );
    assert_eq!(
        fs::read_to_string(root.join("tests/new.rs")).unwrap(),
        "new\n"
    );
}

#[test]
fn task_accept_with_uncommitted_changes_is_a_refusal() {
    let (_directory, top, root) = repository();
    put_phase(&root, Phase::Red);
    command(&root, &config(), "task", Some("start t1"), false);
    write(&checkout(&top, "t1"), "tests/new.rs", "new\n");
    let out = command(&root, &config(), "task", Some("accept t1"), false);
    assert_eq!(
        out,
        refusal("the task's checkout has changes that are not committed")
    );
}

#[test]
fn task_accept_without_det_state_is_a_refusal() {
    let (_directory, _top, root) = repository();
    command(&root, &config(), "task", Some("start t1"), false);
    let out = command(&root, &config(), "task", Some("accept t1"), false);
    assert_eq!(out, refusal("the project has no det state yet"));
}

#[test]
fn task_without_start_or_accept_shows_usage() {
    let (_directory, _top, root) = repository();
    for argument in [
        None,
        Some(""),
        Some("start"),
        Some("accept"),
        Some("stop t1"),
    ] {
        let out = command(&root, &config(), "task", argument, false);
        assert_eq!(
            out,
            Output {
                code: 1,
                stdout: String::new(),
                stderr: USAGE_TASK.to_string(),
            },
            "{argument:?}"
        );
    }
}

// spent

#[test]
fn spent_without_a_note_logs_the_tokens_and_cost_of_the_phase() {
    let (_directory, root) = plain();
    put_phase(&root, Phase::Red);
    let out = command(&root, &config(), "spent", Some("120 0.5"), false);
    assert_eq!(
        out,
        Output {
            code: 0,
            stdout: "[det] cost: 0 sessions, 0 worker tokens, $0.0000; orchestrator 120 tokens, $0.5000; total $0.5000\n".to_string(),
            stderr: String::new(),
        }
    );
    let entries = log_entries(&root);
    let last = entries.last().unwrap();
    assert_eq!(last["phase"], "red");
    assert_eq!(last["orchestrator"], "");
    assert_eq!(last["output_tokens"], 120);
    assert_eq!(last["cost_usd"], 0.5);
}

#[test]
fn spent_keeps_every_word_after_the_numbers_as_the_note() {
    let (_directory, root) = plain();
    put_phase(&root, Phase::Red);
    let out = command(
        &root,
        &config(),
        "spent",
        Some("7 0.25 plan the parser"),
        false,
    );
    assert_eq!(out.code, 0);
    assert_eq!(
        out.stdout,
        "[det] cost: 0 sessions, 0 worker tokens, $0.0000; orchestrator 7 tokens, $0.2500; total $0.2500\n"
    );
    let last = log_entries(&root).pop().unwrap();
    assert_eq!(last["orchestrator"], "plan the parser");
    assert_eq!(last["output_tokens"], 7);
    assert_eq!(last["cost_usd"], 0.25);
}

#[test]
fn spent_accepts_zero_tokens_and_zero_cost() {
    let (_directory, root) = plain();
    let out = command(&root, &config(), "spent", Some("0 0"), false);
    assert_eq!(out.code, 0);
    assert_eq!(out.stderr, "");
    assert!(out.stdout.contains("orchestrator 0 tokens, $0.0000"));
}

#[test]
fn spent_with_a_bad_number_is_a_usage_refusal_and_logs_nothing() {
    let (_directory, root) = plain();
    for argument in [
        None,
        Some(""),
        Some("120"),
        Some("x 0.5"),
        Some("1.5 0.5"),
        Some("-1 0.5"),
        Some("120 cheap"),
    ] {
        let out = command(&root, &config(), "spent", argument, false);
        assert_eq!(
            out,
            Output {
                code: 1,
                stdout: String::new(),
                stderr: USAGE_SPENT.to_string(),
            },
            "{argument:?}"
        );
    }
    assert!(!root.join(".det").join("log.jsonl").exists());
}

// cost

#[test]
fn cost_sums_worker_sessions_and_orchestrator_entries() {
    let (_directory, root) = plain();
    write(
        &root,
        ".det/log.jsonl",
        concat!(
            "{\"phase\":\"green\",\"session\":\"s1\",\"output_tokens\":100,\"cost_usd\":0.25}\n",
            "{\"phase\":\"green\",\"session\":\"s2\",\"output_tokens\":50,\"cost_usd\":0.125}\n",
            "{\"phase\":\"red\",\"orchestrator\":\"plan\",\"output_tokens\":7,\"cost_usd\":0.5}\n",
            "{\"phase\":\"red\",\"orchestrator\":\"check\",\"output_tokens\":3,\"cost_usd\":0.25}\n",
            "{\"phase\":\"red\",\"output_tokens\":999,\"cost_usd\":9.0}\n",
        ),
    );
    let out = command(&root, &config(), "cost", None, false);
    assert_eq!(
        out,
        Output {
            code: 0,
            stdout: "[det] cost: 2 sessions, 150 worker tokens, $0.3750; orchestrator 10 tokens, $0.7500; total $1.1250\n".to_string(),
            stderr: String::new(),
        }
    );
}

#[test]
fn cost_without_a_log_is_all_zeros() {
    let (_directory, root) = plain();
    let out = command(&root, &config(), "cost", None, false);
    assert_eq!(
        out,
        Output {
            code: 0,
            stdout: "[det] cost: 0 sessions, 0 worker tokens, $0.0000; orchestrator 0 tokens, $0.0000; total $0.0000\n".to_string(),
            stderr: String::new(),
        }
    );
}
