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

fn config(test: &str) -> Config {
    parse(&format!(
        "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
         [check]\nnames = false\nparse = false\nspec = 'true'\ntest = '{test}'\ntypes = false\n\
         [limits]\nmutant_timeout_floor = 1\n"
    ))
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

fn judged(root: &Path, config: &Config, record: &Record) -> Gate {
    judge(root, config, record).unwrap()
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

fn lines(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| item.to_string()).collect()
}

// the contract check

#[test]
fn contract_passing_in_red_is_reported_before_nothing_fails() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let project_config = config("true");
    write(root, "tests/a.rs", "test\n");
    task(root, ECHO_HI);
    let gate = judged(
        root,
        &project_config,
        &record(root, &project_config, Phase::Red),
    );
    assert_eq!(
        gate.verdict,
        Verdict::Fail("nothing fails: write a failing test first".to_string())
    );
    assert_eq!(gate.lines, lines(&["[det] test: ok", "[det] contract: ok"]));
}

#[test]
fn contract_failing_in_red_fails_the_check_and_logs_the_messages() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let project_config = config("true");
    write(root, "tests/a.rs", "test\n");
    task(
        root,
        "# Task\n\n```example\n$ echo hi\nbye\n[exit 0]\n```\n",
    );
    let gate = judged(
        root,
        &project_config,
        &record(root, &project_config, Phase::Red),
    );
    assert_eq!(gate.verdict, Verdict::Advance(Event::CheckFailed));
    assert_eq!(gate.lines[1], "[det] contract: failed");
    let message = &gate.lines[2];
    assert!(message.starts_with("line 4: `echo hi` printed `hi"));
    assert!(message.ends_with("the contract says `bye\\n`"));
    let entry = log_entries(root)
        .into_iter()
        .find(|entry| entry["check"] == "contract")
        .unwrap();
    assert_eq!(entry["passed"], Value::Bool(false));
    let length = message.chars().count() as u64;
    assert_eq!(entry["raw_chars"], length);
    assert_eq!(entry["shown_chars"], length);
}

#[test]
fn contract_failing_in_green_fails_the_gate() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let project_config = config("true");
    write(root, "tests/a.rs", "test\n");
    task(
        root,
        "# Task\n\n```example\n$ echo hi\nbye\n[exit 0]\n```\n",
    );
    let gate = judged(
        root,
        &project_config,
        &record(root, &project_config, Phase::Green),
    );
    assert_eq!(gate.verdict, Verdict::Fail("the checks fail".to_string()));
    assert!(gate.lines.contains(&"[det] contract: failed".to_string()));
}

#[test]
fn contract_failing_in_refactor_fails_the_gate() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let project_config = config("true");
    write(root, "tests/a.rs", "test\n");
    task(
        root,
        "# Task\n\n```example\n$ echo hi\nbye\n[exit 0]\n```\n",
    );
    let gate = judged(
        root,
        &project_config,
        &record(root, &project_config, Phase::Refactor),
    );
    assert_eq!(gate.verdict, Verdict::Fail("the checks fail".to_string()));
    assert!(gate.lines.contains(&"[det] contract: failed".to_string()));
}

#[test]
fn contract_is_not_run_when_the_task_has_no_examples() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let project_config = config("true");
    write(root, "tests/a.rs", "test\n");
    task(root, "# Task\n");
    let gate = judged(
        root,
        &project_config,
        &record(root, &project_config, Phase::Green),
    );
    assert_eq!(gate.verdict, Verdict::Advance(Event::ChecksPassed));
    assert!(!gate.lines.iter().any(|line| line.contains("contract")));
    assert!(
        log_entries(root)
            .iter()
            .all(|entry| entry["check"] != "contract")
    );
}

#[test]
fn contradictory_examples_are_refused_before_any_check_runs() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let project_config = config("false");
    write(root, "tests/a.rs", "test\n");
    task(
        root,
        "# Task\n\n```example\n$ echo hi\nhi\n[exit 0]\n```\n\n```example\n$ echo hi\nbye\n[exit 0]\n```\n",
    );
    let gate = judged(
        root,
        &project_config,
        &record(root, &project_config, Phase::Red),
    );
    assert_eq!(
        gate.verdict,
        Verdict::Refuse(
            "the examples at lines 4 and 10 give different results for `echo hi`".to_string()
        )
    );
    assert!(gate.lines.is_empty());
    assert!(log_entries(root).is_empty());
}

// behaviours in red

const TWO_BEHAVIOURS: &str = "# Task\n\n- B01: adds\n- B02: removes\n";

#[test]
fn red_names_the_behaviour_without_a_test_even_when_tests_are_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let project_config = config("true");
    write(root, "tests/a.rs", "fn b01_adds() {}\n");
    task(root, TWO_BEHAVIOURS);
    let gate = judged(
        root,
        &project_config,
        &record(root, &project_config, Phase::Red),
    );
    assert_eq!(
        gate.verdict,
        Verdict::Fail("these behaviours have no test yet: B02".to_string())
    );
}

#[test]
fn red_names_the_behaviour_without_a_test_even_when_tests_changed() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let project_config = config("true");
    write(root, "tests/a.rs", "fn b01_adds() {}\n");
    task(root, TWO_BEHAVIOURS);
    let mut stale = record(root, &project_config, Phase::Red);
    stale.tests_digest = "stale".to_string();
    let gate = judged(root, &project_config, &stale);
    assert_eq!(
        gate.verdict,
        Verdict::Fail("these behaviours have no test yet: B02".to_string())
    );
}

#[test]
fn red_joins_every_missing_behaviour_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let project_config = config("true");
    write(root, "tests/a.rs", "fn b01_adds() {}\n");
    task(
        root,
        "# Task\n\n- B01: adds\n- B02: removes\n- B03: moves\n",
    );
    let gate = judged(
        root,
        &project_config,
        &record(root, &project_config, Phase::Red),
    );
    assert_eq!(
        gate.verdict,
        Verdict::Fail("these behaviours have no test yet: B02, B03".to_string())
    );
}

#[test]
fn red_with_every_behaviour_tested_and_tests_unchanged_says_nothing_fails() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let project_config = config("true");
    write(
        root,
        "tests/a.rs",
        "fn b01_adds() {}\nfn b02_removes() {}\n",
    );
    task(root, TWO_BEHAVIOURS);
    let gate = judged(
        root,
        &project_config,
        &record(root, &project_config, Phase::Red),
    );
    assert_eq!(
        gate.verdict,
        Verdict::Fail("nothing fails: write a failing test first".to_string())
    );
}

#[test]
fn red_with_every_behaviour_tested_and_tests_changed_advances() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let project_config = config("true");
    write(
        root,
        "tests/a.rs",
        "fn b01_adds() {}\nfn b02_removes() {}\n",
    );
    task(root, TWO_BEHAVIOURS);
    let mut stale = record(root, &project_config, Phase::Red);
    stale.tests_digest = "stale".to_string();
    let gate = judged(root, &project_config, &stale);
    assert_eq!(gate.verdict, Verdict::Advance(Event::NewTestsPassed));
}

#[test]
fn red_with_a_failing_check_does_not_report_missing_behaviours() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let project_config = config("false");
    write(root, "tests/a.rs", "fn b01_adds() {}\n");
    task(root, TWO_BEHAVIOURS);
    let gate = judged(
        root,
        &project_config,
        &record(root, &project_config, Phase::Red),
    );
    assert_eq!(gate.verdict, Verdict::Advance(Event::CheckFailed));
}

#[test]
fn red_without_behaviours_keeps_the_nothing_fails_rule() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let project_config = config("true");
    write(root, "tests/a.rs", "fn one() {}\n");
    task(root, "# Task\n\nNo behaviours here.\n");
    let gate = judged(
        root,
        &project_config,
        &record(root, &project_config, Phase::Red),
    );
    assert_eq!(
        gate.verdict,
        Verdict::Fail("nothing fails: write a failing test first".to_string())
    );
}

#[test]
fn red_without_a_remembered_task_ignores_behaviours_and_examples() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let project_config = config("true");
    write(root, "tests/a.rs", "fn one() {}\n");
    write(root, "TASK.md", TWO_BEHAVIOURS);
    let gate = judged(
        root,
        &project_config,
        &record(root, &project_config, Phase::Red),
    );
    assert_eq!(
        gate.verdict,
        Verdict::Fail("nothing fails: write a failing test first".to_string())
    );
    assert_eq!(gate.lines, lines(&["[det] test: ok"]));
}
