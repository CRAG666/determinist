use std::fs;
use std::path::Path;

use det::config::{Config, parse};
use det::files::digest;
use det::gates::{Gate, Verdict, judge};
use det::state::{Event, Phase, State};
use det::store::Record;
use det::taskfile::remember;
use serde_json::Value;

const ECHO_HI: &str = "# Task\n\n```example\n$ echo hi\nhi\n[exit 0]\n```\n";
const ECHO_BYE: &str = "# Task\n\n```example\n$ echo hi\nbye\n[exit 0]\n```\n";
const TWO_FAILURES: &str = "# Task\n\n```example\n$ echo hi\nbye\n[exit 0]\n```\n\n```example\n$ echo yo\nzzz\n[exit 0]\n```\n";

fn config() -> Config {
    parse(
        "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
         [check]\nnames = false\nparse = false\nspec = 'true'\ntest = 'true'\ntypes = false\n\
         [limits]\nmutant_timeout_floor = 1\n",
    )
    .unwrap()
}

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn task(root: &Path, text: &str) {
    write(root, "TASK.md", text);
    remember(root, "TASK.md").unwrap();
}

fn record(root: &Path, config: &Config, phase: Phase) -> Record {
    Record {
        state: State {
            phase,
            budget: 3,
            allowance: 2,
            disputed: false,
        },
        tests_digest: digest(root, &config.tests),
        spec_digest: Some(digest(root, &config.spec)),
        dispute: None,
        disputed_digest: None,
        approved: Vec::new(),
    }
}

fn judged(root: &Path, config: &Config, phase: Phase) -> Gate {
    judge(root, config, &record(root, config, phase)).unwrap()
}

fn log_entries(root: &Path) -> Vec<Value> {
    match fs::read_to_string(root.join(".det/log.jsonl")) {
        Ok(text) => text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect(),
        Err(_) => Vec::new(),
    }
}

fn contract_entries(root: &Path) -> Vec<Value> {
    log_entries(root)
        .into_iter()
        .filter(|entry| entry["check"] == "contract")
        .collect()
}

#[test]
fn contract_passing_in_green_advances_and_reports_ok() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = config();
    write(root, "tests/a.rs", "test\n");
    task(root, ECHO_HI);
    let gate = judged(root, &config, Phase::Green);
    assert_eq!(gate.verdict, Verdict::Advance(Event::ChecksPassed));
    assert_eq!(
        gate.lines,
        vec![
            "[det] test: ok".to_string(),
            "[det] contract: ok".to_string()
        ]
    );
}

#[test]
fn contract_passing_logs_an_entry_of_zero_length() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = config();
    write(root, "tests/a.rs", "test\n");
    task(root, ECHO_HI);
    judged(root, &config, Phase::Green);
    let entries = contract_entries(root);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["passed"], Value::Bool(true));
    assert_eq!(entries[0]["raw_chars"], 0);
    assert_eq!(entries[0]["shown_chars"], 0);
}

#[test]
fn contract_failing_in_green_logs_the_report_length() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = config();
    write(root, "tests/a.rs", "test\n");
    task(root, ECHO_BYE);
    let gate = judged(root, &config, Phase::Green);
    let message = gate.lines[2].clone();
    let entries = contract_entries(root);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["passed"], Value::Bool(false));
    let length = message.chars().count() as u64;
    assert_eq!(entries[0]["raw_chars"], length);
    assert_eq!(entries[0]["shown_chars"], length);
}

#[test]
fn contract_failures_share_one_report_entry_one_message_per_line() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = config();
    write(root, "tests/a.rs", "test\n");
    task(root, TWO_FAILURES);
    let gate = judged(root, &config, Phase::Green);
    assert_eq!(gate.lines.len(), 3);
    assert_eq!(gate.lines[1], "[det] contract: failed");
    let report = &gate.lines[2];
    let messages: Vec<&str> = report.split('\n').collect();
    assert_eq!(messages.len(), 2);
    assert!(messages[0].starts_with("line 4: `echo hi`"));
    assert!(messages[1].starts_with("line 10: `echo yo`"));
    let entries = contract_entries(root);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["raw_chars"], report.chars().count() as u64);
}

#[test]
fn contradictory_examples_are_refused_in_green_before_any_check() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = config();
    write(root, "tests/a.rs", "test\n");
    task(
        root,
        "# Task\n\n```example\n$ echo hi\nhi\n[exit 0]\n```\n\n```example\n$ echo hi\nbye\n[exit 0]\n```\n",
    );
    let gate = judged(root, &config, Phase::Green);
    assert_eq!(
        gate.verdict,
        Verdict::Refuse(
            "the examples at lines 4 and 10 give different results for `echo hi`".to_string()
        )
    );
    assert!(gate.lines.is_empty());
    assert!(log_entries(root).is_empty());
}
