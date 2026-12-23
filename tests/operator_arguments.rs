use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use det::state::{Phase, State};
use det::store::{Record, update};
use serde_json::Value;
use tempfile::{TempDir, tempdir};

const DET: &str = env!("CARGO_BIN_EXE_det");

const CONFIG: &str = "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
     [check]\nnames = false\nparse = false\nspec = \"true\"\ntest = \"true\"\ntypes = false\n";

fn git(directory: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}");
}

// A project at the top of a git repository `app`. Checkouts go beside it.
fn repository() -> (TempDir, PathBuf) {
    let directory = tempdir().unwrap();
    let top = directory.path().join("app");
    fs::create_dir_all(&top).unwrap();
    git(&top, &["init", "-q"]);
    git(&top, &["config", "user.email", "det@example.test"]);
    git(&top, &["config", "user.name", "det"]);
    fs::write(top.join(".gitignore"), ".det/\n").unwrap();
    fs::write(top.join("det.toml"), CONFIG).unwrap();
    git(&top, &["add", "-A"]);
    git(&top, &["commit", "-q", "-m", "init"]);
    (directory, top)
}

fn plain() -> TempDir {
    let directory = tempdir().unwrap();
    fs::write(directory.path().join("det.toml"), CONFIG).unwrap();
    directory
}

fn det(directory: &Path, args: &[&str]) -> Output {
    Command::new(DET)
        .args(args)
        .current_dir(directory)
        .env_remove("DET_ORCHESTRATED")
        .env_remove("DET_SOCKET")
        .env("HOME", directory.join("home"))
        .output()
        .unwrap()
}

fn log_entries(directory: &Path) -> Vec<Value> {
    let text = fs::read_to_string(directory.join(".det").join("log.jsonl")).unwrap();
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn put_green_record(directory: &Path) {
    let record = Record {
        state: State {
            phase: Phase::Green,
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
    update(directory, || record, |_| ()).unwrap();
}

#[test]
fn task_start_takes_every_word_after_the_command() {
    let (_directory, top) = repository();
    let out = det(&top, &["task", "start", "parser"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    let printed = stdout
        .strip_prefix("[det] task parser: work in ")
        .and_then(|rest| rest.strip_suffix('\n'))
        .unwrap();
    assert!(Path::new(printed).is_dir());
    assert_eq!(
        fs::canonicalize(printed).unwrap(),
        fs::canonicalize(top.with_file_name("app.det-parser")).unwrap()
    );
}

#[test]
fn spent_takes_the_note_as_several_words() {
    let directory = plain();
    let out = det(
        directory.path(),
        &["spent", "120", "0.5", "plan", "the", "parser"],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let last = log_entries(directory.path()).pop().unwrap();
    assert_eq!(last["orchestrator"], "plan the parser");
    assert_eq!(last["output_tokens"], 120);
    assert_eq!(last["cost_usd"], 0.5);
}

#[test]
fn cost_is_a_known_command_and_prints_the_totals() {
    let directory = plain();
    let out = det(directory.path(), &["cost"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "[det] cost: 0 sessions, 0 worker tokens, $0.0000; orchestrator 0 tokens, $0.0000; total $0.0000\n"
    );
}

#[test]
fn run_without_words_uses_the_task_from_det_toml() {
    let directory = tempdir().unwrap();
    fs::write(
        directory.path().join("det.toml"),
        format!("{CONFIG}[agent]\ncommand = \"true\"\nefforts = [\"low\"]\n"),
    )
    .unwrap();
    let out = det(directory.path(), &["run"]);
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        said.contains("there is no task file at TASK.md"),
        "{said:?}"
    );
}

#[test]
fn dispute_takes_several_words_as_one_reason() {
    let directory = plain();
    put_green_record(directory.path());
    det(directory.path(), &["dispute", "wrong", "test"]);
    let reasons: Vec<Value> = log_entries(directory.path())
        .iter()
        .filter_map(|entry| entry.get("dispute").cloned())
        .collect();
    assert_eq!(reasons, vec![Value::from("wrong test")]);
}
