use std::fs;
use std::path::Path;

use det::config::{Config, parse};
use det::files::digest;
use det::gates::{Verdict, judge};
use det::state::{Event, Phase, State};
use det::store::Record;
use serde_json::Value;

fn config(test: &str, checks: &str) -> Config {
    parse(&format!(
        "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
         [check]\nnames = false\nparse = false\nspec = 'true'\ntest = '{test}'\n{checks}\n\
         [limits]\nmutant_timeout_floor = 1\nmutant_timeout_factor = 1\n"
    ))
    .unwrap()
}

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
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

fn lines(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| item.to_string()).collect()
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

#[test]
fn refactor_failing_types_stop_before_the_static_check_and_the_mutation() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = config("true", "types = 'false'\nstatic = 'true'");
    write(root, "tests/t.rs", "t\n");
    write(root, "src/a.py", "if a >= 1:\n");
    let gate = judge(root, &config, &record(root, &config, Phase::Refactor)).unwrap();
    assert_eq!(gate.verdict, Verdict::Fail("the checks fail".to_string()));
    assert_eq!(
        gate.lines,
        lines(&["[det] test: ok", "[det] types: failed"])
    );
    assert!(
        log_entries(root)
            .iter()
            .all(|entry| entry["check"] != "mutation" && entry["check"] != "static")
    );
}

#[test]
fn refactor_runs_types_before_the_static_check() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = config("true", "types = 'true'\nstatic = 'false'");
    write(root, "tests/t.rs", "t\n");
    write(root, "src/a.py", "if a >= 1:\n");
    let gate = judge(root, &config, &record(root, &config, Phase::Refactor)).unwrap();
    assert_eq!(
        gate.verdict,
        Verdict::Fail("the static checks fail".to_string())
    );
    assert_eq!(
        gate.lines,
        lines(&["[det] test: ok", "[det] types: ok", "[det] static: failed",])
    );
}

#[test]
fn refactor_changed_spec_fails_conformance_without_running_it() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = config("true", "types = false\nconformance = 'true'");
    write(root, "tests/t.rs", "t\n");
    write(root, "src/a.py", "if a >= 1:\n");
    let mut stale = record(root, &config, Phase::Refactor);
    stale.spec_digest = Some("stale".to_string());
    let gate = judge(root, &config, &stale).unwrap();
    assert_eq!(gate.verdict, Verdict::Fail("the checks fail".to_string()));
    assert_eq!(
        gate.lines,
        lines(&[
            "[det] test: ok",
            "[det] conformance: failed – the spec files changed since the spec phase: restore them, or reopen the spec with `det spec`",
        ])
    );
}

#[test]
fn refactor_mutants_that_time_out_count_as_detected_and_are_reported() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = config(
        "grep -q \"if a >= 1\" src/a.py || sleep 3",
        "types = false\nstatic = 'true'",
    );
    write(root, "tests/t.rs", "t\n");
    write(root, "src/a.py", "if a >= 1:\n");
    let gate = judge(root, &config, &record(root, &config, Phase::Refactor)).unwrap();
    assert_eq!(gate.verdict, Verdict::Advance(Event::CycleVerified));
    assert_eq!(
        gate.lines.last().unwrap(),
        "[det] mutation: ok, 2 bugs seeded in all the code, all detected (2 by timeout)"
    );
    let entry = log_entries(root)
        .into_iter()
        .find(|entry| entry["check"] == "mutation")
        .unwrap();
    assert_eq!(entry["passed"], Value::Bool(true));
    assert_eq!(entry["mutants"], 2);
    assert_eq!(entry["timeouts"], 2);
    assert_eq!(entry["survivor"], Value::Null);
}
