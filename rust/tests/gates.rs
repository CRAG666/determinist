use std::fs;
use std::path::Path;

use det::config::{Config, parse};
use det::files::digest;
use det::gates::{Gate, Verdict, apply, initial, judge, limits};
use det::state::{Event, Limits, Phase, State};
use det::store::{Record, read, update};
use serde_json::Value;

const DOT_INIT_ONLY: &str = r#"digraph G {
0 [label="/\\ x = 0",style = filled]
}"#;

fn config(spec: &str, test: &str, types: &str, extra: &str) -> Config {
    parse(&format!(
        "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
         [check]\nspec = '{spec}'\ntest = '{test}'\ntypes = {types}\n{extra}\n\
         [limits]\nmutant_timeout_floor = 1\n"
    ))
    .unwrap()
}

fn plain(test: &str) -> Config {
    config("true", test, "false", "")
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

fn store(root: &Path, record: &Record) {
    update(root, || record.clone(), |_| ()).unwrap();
}

fn lines(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn judged(root: &Path, config: &Config, record: &Record) -> Gate {
    judge(root, config, record).unwrap()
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

// limits and initial

#[test]
fn limits_come_from_the_config() {
    let mut c = plain("true");
    c.limits.attempts = 4;
    c.limits.disputes = 1;
    assert_eq!(
        limits(&c),
        Limits {
            attempts: 4,
            disputes: 1
        }
    );
}

#[test]
fn initial_record_of_a_new_project() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = plain("true");
    write(root, "tests/t.rs", "t\n");
    let r = initial(root, &c);
    assert_eq!(
        r.state,
        State {
            phase: Phase::Spec,
            budget: 3,
            allowance: 2,
            disputed: false
        }
    );
    assert_eq!(r.tests_digest, digest(root, &c.tests));
    assert_eq!(r.spec_digest, None);
    assert_eq!(r.dispute, None);
    assert_eq!(r.disputed_digest, None);
    assert!(r.approved.is_empty());
}

// judge: pin and spec phase

#[test]
fn refused_pin_stops_before_any_check() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut c = plain("false");
    c.versions.push(("echo x".to_string(), "y".to_string()));
    write(root, "tests/t.rs", "t\n");
    let g = judged(root, &c, &record(root, &c, Phase::Red));
    assert_eq!(
        g.verdict,
        Verdict::Refuse("`echo x` prints `x` and det.toml pins `y`".to_string())
    );
    assert!(log_entries(root).is_empty());
}

#[test]
fn spec_phase_advances_and_skips_the_mutation_without_a_graph() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = plain("false");
    let g = judged(root, &c, &record(root, &c, Phase::Spec));
    assert_eq!(g.verdict, Verdict::Advance(Event::SpecVerified));
    assert_eq!(
        g.lines,
        lines(&[
            "[det] spec: ok",
            "[det] spec mutation: skipped, there is no .det/spec.dot",
        ])
    );
}

#[test]
fn spec_phase_failure_shows_the_output() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = config("echo broken; false", "true", "false", "");
    let g = judged(root, &c, &record(root, &c, Phase::Spec));
    assert_eq!(g.verdict, Verdict::Fail("the spec check fails".to_string()));
    assert_eq!(g.lines, lines(&["[det] spec: failed", "broken"]));
}

// judge: red

const DOT_WIDE: &str = r#"digraph G {
0 [label="/\\ x = 0",style = filled]
1 [label="/\\ x = 1"]
0 -> 1 [label="Inc"]
1 -> 0 [label="Dec"]
}"#;

#[test]
fn spec_phase_logs_a_surviving_spec_bug() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = config("sh mc.sh", "true", "false", "");
    write(root, "spec/Det.cfg", "x = 0\n");
    write(root, "spec/Det.tla", "Init == x = 0\n");
    write(root, ".det/spec.dot", DOT_INIT_ONLY);
    write(root, "wide.dot", DOT_WIDE);
    write(root, "mc.sh", "mkdir -p .det\ncp wide.dot .det/spec.dot\n");
    let g = judged(root, &c, &record(root, &c, Phase::Spec));
    assert_eq!(
        g.verdict,
        Verdict::Fail("a seeded spec bug survives".to_string())
    );
    let entry = log_entries(root)
        .into_iter()
        .find(|e| e["check"] == "spec mutation")
        .unwrap();
    assert_eq!(entry["phase"], "spec");
    assert_eq!(entry["passed"], Value::Bool(false));
    assert_eq!(entry["mutants"], 1);
    assert_eq!(entry["survivor"], "spec/Det.tla:1 `=` → `#`");
}

#[test]
fn red_without_test_files_fails() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = plain("true");
    let g = judged(root, &c, &record(root, &c, Phase::Red));
    assert_eq!(
        g.verdict,
        Verdict::Fail("there are no tests yet: write the tests first, then the code".to_string())
    );
    assert!(g.lines.is_empty());
}

#[test]
fn red_with_unchanged_disputed_tests_fails_without_checks() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = plain("false");
    write(root, "tests/t.rs", "t\n");
    let r = Record {
        dispute: Some("the expected value is wrong".to_string()),
        disputed_digest: Some(digest(root, &c.tests)),
        ..record(root, &c, Phase::Red)
    };
    let g = judged(root, &c, &r);
    assert_eq!(
        g.verdict,
        Verdict::Fail(
            "a test is disputed – the expected value is wrong. Correct it if it is wrong"
                .to_string()
        )
    );
    assert!(g.lines.is_empty());
}

#[test]
fn red_with_corrected_tests_advances_without_checks() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = plain("false");
    write(root, "tests/t.rs", "t\n");
    let r = Record {
        dispute: Some("the expected value is wrong".to_string()),
        disputed_digest: Some("older".to_string()),
        ..record(root, &c, Phase::Red)
    };
    let g = judged(root, &c, &r);
    assert_eq!(g.verdict, Verdict::Advance(Event::TestsCorrected));
    assert!(g.lines.is_empty());
}

#[test]
fn red_check_failure_advances_to_green() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = plain("false");
    write(root, "tests/t.rs", "t\n");
    let g = judged(root, &c, &record(root, &c, Phase::Red));
    assert_eq!(g.verdict, Verdict::Advance(Event::CheckFailed));
    assert_eq!(g.lines, lines(&["[det] test: failed"]));
}

#[test]
fn red_unchanged_passing_tests_fail_with_nothing_fails() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = plain("true");
    write(root, "tests/t.rs", "t\n");
    let g = judged(root, &c, &record(root, &c, Phase::Red));
    assert_eq!(
        g.verdict,
        Verdict::Fail("nothing fails: write a failing test first".to_string())
    );
    assert_eq!(g.lines, lines(&["[det] test: ok"]));
}

#[test]
fn red_new_passing_tests_advance_to_refactor() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = plain("true");
    write(root, "tests/t.rs", "t\n");
    let r = Record {
        tests_digest: "stale".to_string(),
        ..record(root, &c, Phase::Red)
    };
    let g = judged(root, &c, &r);
    assert_eq!(g.verdict, Verdict::Advance(Event::NewTestsPassed));
    assert_eq!(
        g.lines,
        lines(&[
            "[det] test: ok",
            "[det] the new tests already pass: nothing to implement",
        ])
    );
}

#[test]
fn red_skips_types() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = config("true", "true", "'false'", "");
    write(root, "tests/t.rs", "t\n");
    let r = Record {
        tests_digest: "stale".to_string(),
        ..record(root, &c, Phase::Red)
    };
    let g = judged(root, &c, &r);
    assert_eq!(g.verdict, Verdict::Advance(Event::NewTestsPassed));
    assert_eq!(
        g.lines,
        lines(&[
            "[det] test: ok",
            "[det] the new tests already pass: nothing to implement",
        ])
    );
}

#[test]
fn red_with_no_test_files_and_no_configured_tests_fails_with_nothing_fails() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut c = plain("true");
    c.tests.clear();
    let g = judged(root, &c, &record(root, &c, Phase::Red));
    assert_eq!(
        g.verdict,
        Verdict::Fail("nothing fails: write a failing test first".to_string())
    );
    assert_eq!(g.lines, lines(&["[det] test: no test files yet"]));
}

#[test]
fn red_spec_change_fails_conformance_without_running_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = config("true", "true", "false", "conformance = 'false'");
    write(root, "tests/t.rs", "t\n");
    let r = Record {
        spec_digest: Some("older".to_string()),
        ..record(root, &c, Phase::Red)
    };
    let g = judged(root, &c, &r);
    assert_eq!(g.verdict, Verdict::Advance(Event::CheckFailed));
    assert_eq!(
        g.lines,
        lines(&[
            "[det] test: ok",
            "[det] conformance: failed – the spec files changed since the spec phase: restore them, or reopen the spec with `det spec`",
        ])
    );
    let entry = log_entries(root)
        .into_iter()
        .find(|e| e["check"] == "conformance")
        .unwrap();
    assert_eq!(entry["passed"], Value::Bool(false));
    assert_eq!(
        entry["difference"],
        "the spec files changed since the spec phase: restore them, or reopen the spec with `det spec`"
    );
}

#[test]
fn red_conformance_reports_the_reached_states() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = config("true", "true", "false", "conformance = 'cat conf.txt'");
    write(root, "tests/t.rs", "t\n");
    write(root, ".det/spec.dot", DOT_INIT_ONLY);
    write(root, "conf.txt", "{\"init\": {\"x\":0}}\n");
    let g = judged(root, &c, &record(root, &c, Phase::Red));
    assert_eq!(
        g.verdict,
        Verdict::Fail("nothing fails: write a failing test first".to_string())
    );
    assert_eq!(
        g.lines,
        lines(&[
            "[det] test: ok",
            "[det] conformance: ok, 1 of 1 spec states reached",
        ])
    );
    let entry = log_entries(root)
        .into_iter()
        .find(|e| e["check"] == "conformance")
        .unwrap();
    assert_eq!(entry["passed"], Value::Bool(true));
    assert_eq!(entry["difference"], Value::Null);
}

#[test]
fn red_conformance_timeout_is_a_difference() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut c = config("true", "true", "false", "conformance = 'sleep 5'");
    c.limits.check_seconds = 1;
    write(root, "tests/t.rs", "t\n");
    write(root, ".det/spec.dot", DOT_INIT_ONLY);
    let g = judged(root, &c, &record(root, &c, Phase::Red));
    assert_eq!(g.verdict, Verdict::Advance(Event::CheckFailed));
    assert_eq!(
        g.lines,
        lines(&[
            "[det] test: ok",
            "[det] conformance: failed – the conformance command timed out",
        ])
    );
}

#[test]
fn judge_logs_each_check_and_changes_no_state() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = plain("echo oops; false");
    write(root, "tests/t.rs", "t\n");
    judged(root, &c, &record(root, &c, Phase::Red));
    assert_eq!(read(root).unwrap(), None);
    let entry = log_entries(root).into_iter().next().unwrap();
    assert_eq!(entry["phase"], "red");
    assert_eq!(entry["check"], "test");
    assert_eq!(entry["passed"], Value::Bool(false));
    assert_eq!(entry["raw_chars"], 5);
    assert_eq!(entry["shown_chars"], 4);
}

// judge: green

#[test]
fn green_changed_tests_fail_without_checks() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = plain("false");
    write(root, "tests/t.rs", "t\n");
    let r = Record {
        tests_digest: "stale".to_string(),
        ..record(root, &c, Phase::Green)
    };
    let g = judged(root, &c, &r);
    assert_eq!(
        g.verdict,
        Verdict::Fail("the tests changed since the red phase: restore them".to_string())
    );
    assert!(g.lines.is_empty());
}

#[test]
fn green_passing_checks_advance_to_refactor() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = plain("true");
    write(root, "tests/t.rs", "t\n");
    let g = judged(root, &c, &record(root, &c, Phase::Green));
    assert_eq!(g.verdict, Verdict::Advance(Event::ChecksPassed));
    assert_eq!(g.lines, lines(&["[det] test: ok"]));
}

#[test]
fn green_failing_checks_fail() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = plain("false");
    write(root, "tests/t.rs", "t\n");
    let g = judged(root, &c, &record(root, &c, Phase::Green));
    assert_eq!(g.verdict, Verdict::Fail("the checks fail".to_string()));
    assert_eq!(g.lines, lines(&["[det] test: failed"]));
}

#[test]
fn green_types_run_and_stop_the_checks_at_the_first_failure() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = config("true", "true", "'false'", "lint = 'false'");
    write(root, "tests/t.rs", "t\n");
    let g = judged(root, &c, &record(root, &c, Phase::Green));
    assert_eq!(g.verdict, Verdict::Fail("the checks fail".to_string()));
    assert_eq!(g.lines, lines(&["[det] test: ok", "[det] types: failed"]));
}

#[test]
fn green_extra_checks_run_in_order_after_types() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = config("true", "true", "'true'", "lint = 'false'");
    write(root, "tests/t.rs", "t\n");
    let g = judged(root, &c, &record(root, &c, Phase::Green));
    assert_eq!(g.verdict, Verdict::Fail("the checks fail".to_string()));
    assert_eq!(
        g.lines,
        lines(&["[det] test: ok", "[det] types: ok", "[det] lint: failed"])
    );
}

#[test]
fn green_with_no_test_files_runs_the_test_check_as_passed() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = plain("false");
    let g = judged(root, &c, &record(root, &c, Phase::Green));
    assert_eq!(g.verdict, Verdict::Advance(Event::ChecksPassed));
    assert_eq!(g.lines, lines(&["[det] test: no test files yet"]));
}

#[test]
fn green_spec_change_fails_conformance() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = config("true", "true", "false", "conformance = 'true'");
    write(root, "tests/t.rs", "t\n");
    let r = Record {
        spec_digest: None,
        ..record(root, &c, Phase::Green)
    };
    let g = judged(root, &c, &r);
    assert_eq!(g.verdict, Verdict::Fail("the checks fail".to_string()));
    assert_eq!(
        g.lines,
        lines(&[
            "[det] test: ok",
            "[det] conformance: failed – the spec files changed since the spec phase: restore them, or reopen the spec with `det spec`",
        ])
    );
}

// judge: refactor

#[test]
fn refactor_failing_static_check_fails() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = config("true", "true", "false", "static = 'false'");
    write(root, "tests/t.rs", "t\n");
    write(root, "src/a.py", "if a >= 1:\n");
    let g = judged(root, &c, &record(root, &c, Phase::Refactor));
    assert_eq!(
        g.verdict,
        Verdict::Fail("the static checks fail".to_string())
    );
    assert_eq!(g.lines, lines(&["[det] test: ok", "[det] static: failed"]));
}

#[test]
fn refactor_surviving_bug_fails_with_the_report() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = config("true", "true", "false", "static = 'true'");
    write(root, "tests/t.rs", "t\n");
    write(root, "src/a.py", "if a >= 1:\n");
    let g = judged(root, &c, &record(root, &c, Phase::Refactor));
    assert_eq!(
        g.verdict,
        Verdict::Fail("a seeded bug survives".to_string())
    );
    assert_eq!(
        g.lines,
        lines(&[
            "[det] test: ok",
            "[det] static: ok",
            "[det] mutation: failed. With the change src/a.py:1 `>=` → `>` every check still passes. That code is unverified: remove it if nothing requires it, or add the test that tells the difference",
        ])
    );
    let entry = log_entries(root)
        .into_iter()
        .find(|e| e["check"] == "mutation")
        .unwrap();
    assert_eq!(entry["phase"], "refactor");
    assert_eq!(entry["scope"], "all the code");
    assert_eq!(entry["passed"], Value::Bool(false));
    assert_eq!(entry["mutants"], 2);
    assert_eq!(entry["timeouts"], 0);
    assert_eq!(entry["survivor"], "src/a.py:1 `>=` → `>`");
}

#[test]
fn refactor_detected_bugs_advance_the_cycle() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = config(
        "true",
        "grep -q \"if a >= 1\" src/a.py",
        "false",
        "static = 'true'",
    );
    write(root, "tests/t.rs", "t\n");
    write(root, "src/a.py", "if a >= 1:\n");
    let g = judged(root, &c, &record(root, &c, Phase::Refactor));
    assert_eq!(g.verdict, Verdict::Advance(Event::CycleVerified));
    assert_eq!(
        g.lines.last().unwrap(),
        "[det] mutation: ok, 2 bugs seeded in all the code, all detected"
    );
}

// apply

#[test]
fn apply_spec_verified_creates_the_record_and_enters_red() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = plain("true");
    write(root, "spec/Det.tla", "x\n");
    write(root, "tests/t.rs", "t\n");
    let written = apply(root, &c, Event::SpecVerified, None).unwrap().unwrap();
    assert_eq!(
        written.state,
        State {
            phase: Phase::Red,
            budget: 3,
            allowance: 2,
            disputed: false
        }
    );
    assert_eq!(written.spec_digest, Some(digest(root, &c.spec)));
    assert_eq!(written.tests_digest, digest(root, &c.tests));
    assert!(written.approved.is_empty());
    assert_eq!(read(root).unwrap(), Some(written));
}

#[test]
fn apply_refuses_an_event_the_state_does_not_allow() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = plain("true");
    let stored = record(root, &c, Phase::Spec);
    store(root, &stored);
    assert_eq!(apply(root, &c, Event::CheckFailed, None).unwrap(), None);
    assert_eq!(read(root).unwrap(), Some(stored));
}

#[test]
fn apply_gate_failed_in_red_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = plain("true");
    store(root, &record(root, &c, Phase::Red));
    assert_eq!(apply(root, &c, Event::GateFailed, None).unwrap(), None);
}

#[test]
fn apply_gate_failed_in_green_spends_a_try_and_keeps_the_phase_data() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = plain("true");
    let stored = Record {
        tests_digest: "old".to_string(),
        approved: vec!["x".to_string()],
        ..record(root, &c, Phase::Green)
    };
    store(root, &stored);
    let written = apply(root, &c, Event::GateFailed, None).unwrap().unwrap();
    assert_eq!(written.state.budget, 2);
    assert_eq!(written.tests_digest, "old");
    assert_eq!(written.approved, vec!["x".to_string()]);
}

#[test]
fn apply_hypothesis_refills_an_empty_budget() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = plain("true");
    let stored = Record {
        state: State {
            phase: Phase::Green,
            budget: 0,
            allowance: 2,
            disputed: false,
        },
        ..record(root, &c, Phase::Green)
    };
    store(root, &stored);
    let written = apply(root, &c, Event::Hypothesis, None).unwrap().unwrap();
    assert_eq!(written.state.budget, 3);
    assert_eq!(written.state.phase, Phase::Green);
}

#[test]
fn apply_check_failed_records_the_green_start() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = plain("true");
    write(root, "src/a.py", "x\n");
    store(root, &record(root, &c, Phase::Red));
    let written = apply(root, &c, Event::CheckFailed, None).unwrap().unwrap();
    assert_eq!(written.state.phase, Phase::Green);
    assert_eq!(
        fs::read_to_string(root.join(".det/green_start/src/a.py")).unwrap(),
        "x\n"
    );
}

#[test]
fn apply_cycle_verified_resets_the_budget_and_allowance_and_records_the_cycle() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = plain("true");
    write(root, "src/a.py", "x\n");
    write(root, "tests/t.rs", "t\n");
    let stored = Record {
        state: State {
            phase: Phase::Refactor,
            budget: 1,
            allowance: 0,
            disputed: false,
        },
        ..record(root, &c, Phase::Refactor)
    };
    store(root, &stored);
    let written = apply(root, &c, Event::CycleVerified, None)
        .unwrap()
        .unwrap();
    assert_eq!(
        written.state,
        State {
            phase: Phase::Red,
            budget: 3,
            allowance: 2,
            disputed: false
        }
    );
    assert!(root.join(".det/verified/src/a.py").exists());
    assert!(root.join(".det/verified/tests/t.rs").exists());
}

#[test]
fn apply_test_disputed_stores_the_dispute_and_moves_to_red() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = plain("true");
    write(root, "tests/t.rs", "t\n");
    let stored = Record {
        tests_digest: "old".to_string(),
        approved: vec!["x".to_string()],
        ..record(root, &c, Phase::Green)
    };
    store(root, &stored);
    let written = apply(root, &c, Event::TestDisputed, Some("bad expectation"))
        .unwrap()
        .unwrap();
    assert_eq!(
        written.state,
        State {
            phase: Phase::Red,
            budget: 3,
            allowance: 1,
            disputed: true
        }
    );
    assert_eq!(written.dispute, Some("bad expectation".to_string()));
    assert_eq!(written.disputed_digest, Some(digest(root, &c.tests)));
    assert_eq!(written.tests_digest, digest(root, &c.tests));
    assert!(written.approved.is_empty());
}

#[test]
fn apply_tests_corrected_clears_the_dispute_and_keeps_the_phase_data() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = plain("true");
    let stored = Record {
        state: State {
            phase: Phase::Red,
            budget: 3,
            allowance: 1,
            disputed: true,
        },
        tests_digest: "old".to_string(),
        dispute: Some("bad expectation".to_string()),
        disputed_digest: Some("tests".to_string()),
        approved: vec!["x".to_string()],
        ..record(root, &c, Phase::Red)
    };
    store(root, &stored);
    let written = apply(root, &c, Event::TestsCorrected, None)
        .unwrap()
        .unwrap();
    assert!(!written.state.disputed);
    assert_eq!(written.dispute, None);
    assert_eq!(written.disputed_digest, None);
    assert_eq!(written.tests_digest, "old");
    assert_eq!(written.approved, vec!["x".to_string()]);
}
