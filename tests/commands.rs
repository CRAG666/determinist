use std::fs;
use std::path::Path;

use det::commands::{Output, command};
use det::config::{Config, parse};
use det::files::digest;
use det::state::{Phase, State};
use det::store::{Record, read, update};
use det::verify::green_lines;
use serde_json::{Value, json};
use tempfile::tempdir;

fn config(test: &str) -> Config {
    parse(&format!(
        "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
         [check]\nnames = false\nparse = false\nspec = \"true\"\ntest = \"{test}\"\ntypes = false\n\
         [limits]\nattempts = 3\ndisputes = 1\nstep_lines = 40\nmutant_timeout_floor = 1\n"
    ))
    .unwrap()
}

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn record(root: &Path, config: &Config, phase: Phase) -> Record {
    Record {
        state: State {
            phase,
            budget: 3,
            allowance: 1,
            disputed: false,
        },
        tests_digest: digest(root, &config.tests),
        spec_digest: None,
        dispute: None,
        disputed_digest: None,
        approved: Vec::new(),
    }
}

fn store(root: &Path, record: &Record) {
    update(root, || record.clone(), |_| ()).unwrap();
}

fn state_of(root: &Path) -> Record {
    read(root).unwrap().unwrap()
}

fn log_entries(root: &Path) -> Vec<Value> {
    match fs::read_to_string(root.join(".det").join("log.jsonl")) {
        Ok(text) => text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect(),
        Err(_) => Vec::new(),
    }
}

fn refusal(message: &str) -> Output {
    Output {
        code: 1,
        stderr: format!("[det] {message}\n"),
        ..Default::default()
    }
}

// status

#[test]
fn status_without_a_record_starts_in_spec() {
    let dir = tempdir().unwrap();
    let project_config = config("false");
    let out = command(dir.path(), &project_config, "status", None, false);
    assert_eq!(
        out,
        Output {
            code: 0,
            stdout: "[det] phase: spec – only spec can be edited – attempts 0/3 – changed lines in green 0/40\n".to_string(),
            stderr: String::new(),
        }
    );
}

#[test]
fn status_in_red_shows_tests_and_zero_green_lines() {
    let dir = tempdir().unwrap();
    let project_config = config("false");
    store(dir.path(), &record(dir.path(), &project_config, Phase::Red));
    let out = command(dir.path(), &project_config, "status", None, false);
    assert_eq!(
        out,
        Output {
            code: 0,
            stdout: "[det] phase: red – only tests can be edited – attempts 0/3 – changed lines in green 0/40\n".to_string(),
            stderr: String::new(),
        }
    );
}

#[test]
fn status_in_refactor_allows_src_or_tests() {
    let dir = tempdir().unwrap();
    let project_config = config("false");
    store(
        dir.path(),
        &record(dir.path(), &project_config, Phase::Refactor),
    );
    let out = command(dir.path(), &project_config, "status", None, false);
    assert_eq!(
        out.stdout,
        "[det] phase: refactor – only src or tests can be edited – attempts 0/3 – changed lines in green 0/40\n"
    );
    assert_eq!(out.code, 0);
}

#[test]
fn status_in_green_reports_changed_green_lines() {
    let dir = tempdir().unwrap();
    let project_config = config("false");
    write(dir.path(), "src/lib.rs", "pub fn one() -> u8 {\n    1\n}\n");
    store(
        dir.path(),
        &record(dir.path(), &project_config, Phase::Green),
    );
    let lines = green_lines(dir.path(), &project_config, None);
    let out = command(dir.path(), &project_config, "status", None, false);
    assert_eq!(
        out,
        Output {
            code: 0,
            stdout: format!(
                "[det] phase: green – only src can be edited – attempts 0/3 – changed lines in green {lines}/40\n"
            ),
            stderr: String::new(),
        }
    );
}

#[test]
fn status_counts_attempts_used() {
    let dir = tempdir().unwrap();
    let project_config = config("false");
    let mut stored_record = record(dir.path(), &project_config, Phase::Green);
    stored_record.state.budget = 1;
    store(dir.path(), &stored_record);
    let out = command(dir.path(), &project_config, "status", None, false);
    assert!(out.stdout.contains("– attempts 2/3 –"), "{}", out.stdout);
}

// test

#[test]
fn test_in_green_with_passing_checks_is_complete() {
    let dir = tempdir().unwrap();
    let project_config = config("true");
    let stored_record = record(dir.path(), &project_config, Phase::Green);
    store(dir.path(), &stored_record);
    let out = command(dir.path(), &project_config, "test", None, false);
    assert_eq!(out.code, 0);
    assert!(
        out.stdout.ends_with("[det] green is complete\n"),
        "{}",
        out.stdout
    );
    assert_eq!(state_of(dir.path()), stored_record);
}

#[test]
fn test_in_red_with_new_failing_tests_is_complete() {
    let dir = tempdir().unwrap();
    let project_config = config("false");
    write(dir.path(), "tests/a.rs", "old\n");
    store(dir.path(), &record(dir.path(), &project_config, Phase::Red));
    write(dir.path(), "tests/a.rs", "new\n");
    let out = command(dir.path(), &project_config, "test", None, false);
    assert_eq!(out.code, 0);
    assert!(
        out.stdout.ends_with("[det] red is complete\n"),
        "{}",
        out.stdout
    );
    assert_eq!(state_of(dir.path()).state.phase, Phase::Red);
}

#[test]
fn test_in_red_with_nothing_failing_is_refused_without_an_attempt() {
    let dir = tempdir().unwrap();
    let project_config = config("true");
    write(dir.path(), "tests/a.rs", "old\n");
    store(dir.path(), &record(dir.path(), &project_config, Phase::Red));
    let out = command(dir.path(), &project_config, "test", None, false);
    assert_eq!(out.code, 1);
    assert_eq!(
        out.stderr,
        "[det] nothing fails: write a failing test first\n"
    );
    assert_eq!(state_of(dir.path()).state.budget, 3);
}

#[test]
fn test_failure_outside_red_counts_an_attempt() {
    let dir = tempdir().unwrap();
    let project_config = config("false");
    write(dir.path(), "tests/a.rs", "t\n");
    store(
        dir.path(),
        &record(dir.path(), &project_config, Phase::Green),
    );
    let out = command(dir.path(), &project_config, "test", None, false);
    assert_eq!(out.code, 1);
    assert!(out.stdout.contains("[det] attempt 1/3\n"), "{}", out.stdout);
    assert_eq!(out.stderr, "[det] the checks fail\n");
    assert_eq!(state_of(dir.path()).state.budget, 2);
}

#[test]
fn test_each_failure_adds_one_attempt() {
    let dir = tempdir().unwrap();
    let project_config = config("false");
    write(dir.path(), "tests/a.rs", "t\n");
    store(
        dir.path(),
        &record(dir.path(), &project_config, Phase::Green),
    );
    command(dir.path(), &project_config, "test", None, false);
    let out = command(dir.path(), &project_config, "test", None, false);
    assert!(out.stdout.contains("[det] attempt 2/3\n"), "{}", out.stdout);
    assert_eq!(state_of(dir.path()).state.budget, 1);
}

#[test]
fn test_changed_tests_in_green_are_refused_and_counted() {
    let dir = tempdir().unwrap();
    let project_config = config("true");
    write(dir.path(), "tests/a.rs", "old\n");
    store(
        dir.path(),
        &record(dir.path(), &project_config, Phase::Green),
    );
    write(dir.path(), "tests/a.rs", "new\n");
    let out = command(dir.path(), &project_config, "test", None, false);
    assert_eq!(out.code, 1);
    assert!(out.stdout.contains("[det] attempt 1/3\n"), "{}", out.stdout);
    assert_eq!(
        out.stderr,
        "[det] the tests changed since the red phase: restore them\n"
    );
}

// next

#[test]
fn next_when_orchestrated_is_refused_and_judges_nothing() {
    let dir = tempdir().unwrap();
    let project_config = config("true");
    let out = command(dir.path(), &project_config, "next", None, true);
    assert_eq!(
        out,
        refusal("`det run` advances the phases: stop when `det test` says the phase is complete")
    );
    assert!(!dir.path().join(".det/state.json").exists());
}

#[test]
fn next_from_red_moves_to_green_and_names_the_phase() {
    let dir = tempdir().unwrap();
    let project_config = config("false");
    write(dir.path(), "tests/a.rs", "old\n");
    store(dir.path(), &record(dir.path(), &project_config, Phase::Red));
    write(dir.path(), "tests/a.rs", "new\n");
    let out = command(dir.path(), &project_config, "next", None, false);
    assert_eq!(out.code, 0);
    assert!(
        out.stdout
            .ends_with("[det] phase: green – only src can be edited\n"),
        "{}",
        out.stdout
    );
    assert_eq!(state_of(dir.path()).state.phase, Phase::Green);
}

#[test]
fn next_from_green_with_passing_checks_moves_to_refactor() {
    let dir = tempdir().unwrap();
    let project_config = config("true");
    store(
        dir.path(),
        &record(dir.path(), &project_config, Phase::Green),
    );
    let out = command(dir.path(), &project_config, "next", None, false);
    assert_eq!(out.code, 0);
    assert!(
        out.stdout
            .ends_with("[det] phase: refactor – only src or tests can be edited\n"),
        "{}",
        out.stdout
    );
    assert_eq!(state_of(dir.path()).state.phase, Phase::Refactor);
}

#[test]
fn next_after_tests_corrected_judges_again_and_skips_the_red_line() {
    let dir = tempdir().unwrap();
    let project_config = config("false");
    write(dir.path(), "tests/a.rs", "fixed\n");
    let mut stored_record = record(dir.path(), &project_config, Phase::Red);
    stored_record.state.disputed = true;
    stored_record.dispute = Some("the test is wrong".to_string());
    stored_record.disputed_digest = Some("stale".to_string());
    store(dir.path(), &stored_record);
    let out = command(dir.path(), &project_config, "next", None, false);
    assert_eq!(out.code, 0);
    assert!(
        out.stdout
            .ends_with("[det] phase: green – only src can be edited\n"),
        "{}",
        out.stdout
    );
    assert!(!out.stdout.contains("phase: red"), "{}", out.stdout);
    assert_eq!(state_of(dir.path()).state.phase, Phase::Green);
}

#[test]
fn unknown_command_is_refused() {
    let dir = tempdir().unwrap();
    let project_config = config("true");
    let out = command(dir.path(), &project_config, "frobnicate", None, false);
    assert_eq!(out, refusal("unknown command: frobnicate"));
}

// spec

#[test]
fn spec_reopens_from_red() {
    let dir = tempdir().unwrap();
    let project_config = config("true");
    store(dir.path(), &record(dir.path(), &project_config, Phase::Red));
    let out = command(dir.path(), &project_config, "spec", None, false);
    assert_eq!(
        out,
        Output {
            code: 0,
            stdout: "[det] phase: spec – only spec can be edited\n".to_string(),
            stderr: String::new(),
        }
    );
    assert_eq!(state_of(dir.path()).state.phase, Phase::Spec);
}

#[test]
fn spec_is_refused_outside_red() {
    let dir = tempdir().unwrap();
    let project_config = config("true");
    store(
        dir.path(),
        &record(dir.path(), &project_config, Phase::Green),
    );
    let out = command(dir.path(), &project_config, "spec", None, false);
    assert_eq!(
        out,
        refusal("the spec can only be reopened from the red phase")
    );
}

#[test]
fn spec_is_refused_while_a_test_is_disputed() {
    let dir = tempdir().unwrap();
    let project_config = config("true");
    let mut stored_record = record(dir.path(), &project_config, Phase::Red);
    stored_record.state.disputed = true;
    store(dir.path(), &stored_record);
    let out = command(dir.path(), &project_config, "spec", None, false);
    assert_eq!(
        out,
        refusal("a disputed test must be corrected before the spec is reopened")
    );
}

// dispute

#[test]
fn dispute_is_refused_outside_green() {
    let dir = tempdir().unwrap();
    let project_config = config("true");
    store(dir.path(), &record(dir.path(), &project_config, Phase::Red));
    let out = command(dir.path(), &project_config, "dispute", Some("wrong"), false);
    assert_eq!(
        out,
        refusal("a test can only be disputed from the green phase")
    );
}

#[test]
fn dispute_is_refused_when_the_allowance_is_spent() {
    let dir = tempdir().unwrap();
    let project_config = config("true");
    let mut stored_record = record(dir.path(), &project_config, Phase::Green);
    stored_record.state.allowance = 0;
    store(dir.path(), &stored_record);
    let out = command(dir.path(), &project_config, "dispute", Some("wrong"), false);
    assert_eq!(
        out,
        refusal("this cycle has used its disputes: stop and report what is wrong")
    );
}

#[test]
fn dispute_moves_to_red_and_logs_the_reason() {
    let dir = tempdir().unwrap();
    let project_config = config("true");
    store(
        dir.path(),
        &record(dir.path(), &project_config, Phase::Green),
    );
    let out = command(
        dir.path(),
        &project_config,
        "dispute",
        Some("the test is wrong"),
        false,
    );
    assert_eq!(
        out,
        Output {
            code: 0,
            stdout: "[det] phase: red – only tests can be edited\n".to_string(),
            stderr: String::new(),
        }
    );
    let after = state_of(dir.path());
    assert_eq!(after.state.phase, Phase::Red);
    assert!(after.state.disputed);
    assert_eq!(after.state.allowance, 0);
    assert_eq!(after.dispute.as_deref(), Some("the test is wrong"));
    assert_eq!(
        log_entries(dir.path()).last(),
        Some(&json!({"phase": "green", "dispute": "the test is wrong"}))
    );
}

// hypothesis

#[test]
fn hypothesis_is_refused_while_budget_is_left() {
    let dir = tempdir().unwrap();
    let project_config = config("true");
    let mut stored_record = record(dir.path(), &project_config, Phase::Red);
    stored_record.state.budget = 1;
    store(dir.path(), &stored_record);
    let out = command(
        dir.path(),
        &project_config,
        "hypothesis",
        Some("cause"),
        false,
    );
    assert_eq!(
        out,
        refusal("a hypothesis is only needed once the attempt budget is spent")
    );
}

#[test]
fn hypothesis_resets_the_budget_and_logs_the_cause() {
    let dir = tempdir().unwrap();
    let project_config = config("true");
    let mut stored_record = record(dir.path(), &project_config, Phase::Green);
    stored_record.state.budget = 0;
    store(dir.path(), &stored_record);
    let out = command(
        dir.path(),
        &project_config,
        "hypothesis",
        Some("off by one"),
        false,
    );
    assert_eq!(
        out,
        Output {
            code: 0,
            stdout: "[det] hypothesis recorded, attempt budget reset\n".to_string(),
            stderr: String::new(),
        }
    );
    assert_eq!(state_of(dir.path()).state.budget, 3);
    assert_eq!(
        log_entries(dir.path()).last(),
        Some(&json!({"phase": "green", "hypothesis": "off by one"}))
    );
}

// mutate

#[test]
fn mutate_stops_when_the_tests_fail() {
    let dir = tempdir().unwrap();
    let project_config = config("echo broken; exit 1");
    write(dir.path(), "tests/a.rs", "t\n");
    write(
        dir.path(),
        "src/lib.rs",
        "pub fn add(a: i32, b: i32) -> i32 { a + b }\n",
    );
    let out = command(dir.path(), &project_config, "mutate", None, false);
    assert_eq!(out.code, 1);
    assert!(
        out.stdout.contains("[det] test: failed\n"),
        "{}",
        out.stdout
    );
    assert!(out.stdout.contains("broken"), "{}", out.stdout);
}

#[test]
fn mutate_with_no_code_reports_none_surviving() {
    let dir = tempdir().unwrap();
    let project_config = config("true");
    let out = command(dir.path(), &project_config, "mutate", None, false);
    assert_eq!(out.code, 0);
    assert!(
        out.stdout.contains("[det] mutation: ok, 0 bugs seeded"),
        "{}",
        out.stdout
    );
}

#[test]
fn mutate_reports_bugs_detected_by_timeout() {
    let dir = tempdir().unwrap();
    let project_config = config("if grep -q 'a + b' src/lib.py; then true; else sleep 30; fi");
    write(dir.path(), "tests/a.py", "t\n");
    write(
        dir.path(),
        "src/lib.py",
        "def add(a, b):\n    return a + b\n",
    );
    let out = command(dir.path(), &project_config, "mutate", None, false);
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert!(
        out.stdout.contains("all detected (") && out.stdout.contains("by timeout)"),
        "{}",
        out.stdout
    );
}

#[test]
fn mutate_with_a_surviving_bug_returns_one() {
    let dir = tempdir().unwrap();
    let project_config = config("true");
    write(
        dir.path(),
        "src/lib.rs",
        "pub fn add(a: i32, b: i32) -> i32 { a + b }\n",
    );
    let out = command(dir.path(), &project_config, "mutate", None, false);
    assert_eq!(out.code, 1);
    assert!(
        out.stdout.contains("[det] mutation: failed"),
        "{}",
        out.stdout
    );
}

// trust

#[test]
fn trust_is_refused_when_orchestrated() {
    let dir = tempdir().unwrap();
    let project_config = config("true");
    write(dir.path(), "src/lib.rs", "x\n");
    let out = command(dir.path(), &project_config, "trust", None, true);
    assert_eq!(out, refusal("only a person takes code as verified"));
    assert!(!dir.path().join(".det/verified").exists());
}

#[test]
fn trust_records_the_current_code_and_tests() {
    let dir = tempdir().unwrap();
    let project_config = config("true");
    write(dir.path(), "src/lib.rs", "x\n");
    write(dir.path(), "tests/a.rs", "t\n");
    let out = command(dir.path(), &project_config, "trust", None, false);
    assert_eq!(
        out,
        Output {
            code: 0,
            stdout: "[det] the current code and tests are taken as verified: from now on bugs are seeded only in the lines that change\n".to_string(),
            stderr: String::new(),
        }
    );
    assert_eq!(
        fs::read_to_string(dir.path().join(".det/verified/src/lib.rs")).unwrap(),
        "x\n"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join(".det/verified/tests/a.rs")).unwrap(),
        "t\n"
    );
}
