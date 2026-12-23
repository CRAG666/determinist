use std::fs;
use std::path::Path;

use det::commands::command;
use det::config::{Config, parse};
use det::files::digest;
use det::gates::{Verdict, judge};
use det::objections::{add, clear, key, read, waived};
use det::state::{Phase, State};
use det::store::{Record, update};
use tempfile::tempdir;

const LABEL: &str = "src/a.py:1 `>=` → `>`";

fn config_with(limits: &str) -> Config {
    parse(&format!(
        "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
         [check]\nnames = false\nspec = \"true\"\ntest = 'true'\nstatic = 'true'\ntypes = false\n\
         [limits]\nmutant_timeout_floor = 1\n{limits}"
    ))
    .unwrap()
}

fn config() -> Config {
    config_with("")
}

fn write(root: &Path, relative: &str, body: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

fn record(root: &Path, project_config: &Config, phase: Phase) -> Record {
    Record {
        state: State {
            phase,
            budget: 3,
            allowance: 2,
            disputed: false,
        },
        tests_digest: digest(root, &project_config.tests),
        spec_digest: Some(digest(root, &project_config.spec)),
        dispute: None,
        disputed_digest: None,
        approved: Vec::new(),
    }
}

fn put_phase(root: &Path, phase: Phase) {
    let stored = record(root, &config(), phase);
    update(root, || stored, |_| ()).unwrap();
}

fn know_survivors(root: &Path, lines: &[&str]) {
    write(
        root,
        ".det/survivors.txt",
        &format!("{}\n", lines.join("\n")),
    );
}

fn object(root: &Path, argument: &str) -> det::commands::Output {
    command(root, &config(), "object", Some(argument), false)
}

fn log_text(root: &Path) -> String {
    fs::read_to_string(root.join(".det/log.jsonl")).unwrap_or_default()
}

#[test]
fn key_drops_the_line_number_of_a_label() {
    assert_eq!(key(LABEL), "src/a.py `>=` → `>`");
}

#[test]
fn key_is_the_same_after_a_line_moves() {
    assert_eq!(
        key("src/a.py:12 `>=` → `>`"),
        key("src/a.py:340 `>=` → `>`")
    );
}

#[test]
fn key_keeps_a_label_without_a_line_number() {
    assert_eq!(key("no number here"), "no number here");
}

#[test]
fn read_without_a_file_is_empty() {
    let directory = tempdir().unwrap();
    assert!(read(directory.path()).is_empty());
}

#[test]
fn add_stores_the_reason_under_the_key() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    add(root, LABEL, "no test can tell").unwrap();
    let stored = read(root);
    assert_eq!(stored.len(), 1);
    assert_eq!(stored.get(&key(LABEL)).unwrap(), "no test can tell");
    assert!(root.join(".det/objections.json").is_file());
}

#[test]
fn add_twice_for_the_same_place_keeps_one_entry_with_the_last_reason() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    add(root, "src/a.py:1 `>=` → `>`", "first").unwrap();
    add(root, "src/a.py:9 `>=` → `>`", "second").unwrap();
    let stored = read(root);
    assert_eq!(stored.len(), 1);
    assert_eq!(stored.values().next().unwrap(), "second");
}

#[test]
fn clear_removes_every_objection() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    add(root, LABEL, "why").unwrap();
    clear(root).unwrap();
    assert!(read(root).is_empty());
    assert!(!root.join(".det/objections.json").exists());
}

#[test]
fn clear_without_a_file_succeeds() {
    let directory = tempdir().unwrap();
    assert!(clear(directory.path()).is_ok());
}

#[test]
fn waived_splits_survivors_by_objection_and_ignores_the_line_number() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    add(root, "src/a.py:1 `>=` → `>`", "why").unwrap();
    let survivors = vec![
        "src/a.py:7 `>=` → `>`".to_string(),
        "src/a.py:8 `==` → `!=`".to_string(),
    ];
    let (waived_ones, standing) = waived(root, &survivors);
    assert_eq!(waived_ones, vec!["src/a.py:7 `>=` → `>`".to_string()]);
    assert_eq!(standing, vec!["src/a.py:8 `==` → `!=`".to_string()]);
}

#[test]
fn object_is_refused_outside_the_refactor_phase() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    put_phase(root, Phase::Green);
    know_survivors(root, &[LABEL]);
    let output = object(root, "src/a.py:1 no test can tell");
    assert_eq!(output.code, 1);
    assert_eq!(
        output.stderr,
        "[det] an objection is about a seeded bug that survives, in the refactor phase\n"
    );
    assert!(read(root).is_empty());
}

#[test]
fn object_without_a_reason_is_refused_with_the_usage() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    put_phase(root, Phase::Refactor);
    know_survivors(root, &[LABEL]);
    for argument in ["src/a.py:1", "src/a.py:1   "] {
        let output = object(root, argument);
        assert_eq!(output.code, 1, "{argument:?}");
        assert_eq!(output.stderr, "[det] usage: det object FILE:LINE WHY\n");
    }
    assert!(read(root).is_empty());
}

#[test]
fn object_without_a_known_survivor_at_the_place_is_refused() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    put_phase(root, Phase::Refactor);
    know_survivors(root, &[LABEL]);
    let output = object(root, "src/a.py:2 no test can tell");
    assert_eq!(output.code, 1);
    assert_eq!(
        output.stderr,
        "[det] no seeded bug survives at src/a.py:2\n"
    );
    assert!(read(root).is_empty());
}

#[test]
fn object_with_no_survivors_file_is_refused() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    put_phase(root, Phase::Refactor);
    let output = object(root, "src/a.py:1 no test can tell");
    assert_eq!(output.code, 1);
    assert!(output.stderr.contains("no seeded bug survives"));
}

#[test]
fn object_records_the_survivor_logs_it_and_prints_it() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    put_phase(root, Phase::Refactor);
    know_survivors(root, &[LABEL]);
    let output = object(root, "src/a.py:1 no test can tell");
    assert_eq!(output.code, 0);
    assert_eq!(output.stderr, "");
    assert_eq!(
        output.stdout,
        format!(
            "[det] objection recorded: {LABEL} no longer blocks the phase, and a person settles it\n"
        )
    );
    assert_eq!(read(root).get(&key(LABEL)).unwrap(), "no test can tell");
    let entry = log_text(root)
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .find(|entry| entry.get("objection").is_some())
        .unwrap();
    assert_eq!(entry["objection"], LABEL);
    assert_eq!(entry["reason"], "no test can tell");
    assert_eq!(entry["phase"], "refactor");
}

#[test]
fn object_covers_every_survivor_at_the_same_place() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    put_phase(root, Phase::Refactor);
    know_survivors(root, &["src/a.py:1 `>=` → `>`", "src/a.py:1 `>=` → `<`"]);
    let output = object(root, "src/a.py:1 no test can tell");
    assert_eq!(output.code, 0);
    assert_eq!(read(root).len(), 2);
}

#[test]
fn object_does_not_match_a_longer_line_number() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    put_phase(root, Phase::Refactor);
    know_survivors(root, &["src/a.py:12 `>=` → `>`"]);
    let output = object(root, "src/a.py:1 no test can tell");
    assert_eq!(output.code, 1);
}

#[test]
fn object_that_would_pass_the_limit_is_refused() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    put_phase(root, Phase::Refactor);
    know_survivors(
        root,
        &[
            "src/a.py:1 `>=` → `>`",
            "src/a.py:2 `==` → `!=`",
            "src/a.py:3 `<` → `>`",
            "src/a.py:4 `+` → `-`",
        ],
    );
    for line in 1..=3 {
        let output = object(root, &format!("src/a.py:{line} why"));
        assert_eq!(output.code, 0, "{line}");
    }
    let output = object(root, "src/a.py:4 why");
    assert_eq!(output.code, 1);
    assert_eq!(
        output.stderr,
        "[det] a task may leave 3 seeded bugs to a person and this would pass that: add the test, or remove the code\n"
    );
    assert_eq!(read(root).len(), 3);
}

#[test]
fn object_respects_a_configured_limit() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    put_phase(root, Phase::Refactor);
    know_survivors(root, &["src/a.py:1 `>=` → `>`", "src/a.py:2 `==` → `!=`"]);
    let limited = config_with("objections = 1\n");
    let first = command(root, &limited, "object", Some("src/a.py:1 why"), false);
    assert_eq!(first.code, 0);
    let second = command(root, &limited, "object", Some("src/a.py:2 why"), false);
    assert_eq!(second.code, 1);
    assert!(second.stderr.contains("may leave 1 seeded bugs"));
}

#[test]
fn settle_is_refused_when_orchestrated() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    add(root, LABEL, "why").unwrap();
    let output = command(root, &config(), "settle", None, true);
    assert_eq!(output.code, 1);
    assert_eq!(output.stderr, "[det] only a person settles an objection\n");
    assert_eq!(read(root).len(), 1);
}

#[test]
fn settle_clears_the_objections_and_reports_the_count() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    add(root, "src/a.py:1 `>=` → `>`", "why").unwrap();
    add(root, "src/a.py:2 `==` → `!=`", "why").unwrap();
    let output = command(root, &config(), "settle", None, false);
    assert_eq!(output.code, 0);
    assert_eq!(output.stdout, "[det] 2 objections settled\n");
    assert!(read(root).is_empty());
}

#[test]
fn status_ends_with_the_objections_to_settle() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    put_phase(root, Phase::Refactor);
    add(root, "src/a.py:1 `>=` → `>`", "why").unwrap();
    add(root, "src/a.py:2 `==` → `!=`", "why").unwrap();
    let output = command(root, &config(), "status", None, false);
    assert_eq!(output.code, 0);
    assert!(
        output
            .stdout
            .trim_end()
            .ends_with(" – 2 objections for a person to settle"),
        "{:?}",
        output.stdout
    );
}

#[test]
fn status_without_objections_does_not_mention_them() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    put_phase(root, Phase::Refactor);
    let output = command(root, &config(), "status", None, false);
    assert!(!output.stdout.contains("objections"), "{:?}", output.stdout);
}

fn refactor_project() -> (tempfile::TempDir, Config) {
    let directory = tempdir().unwrap();
    let root = directory.path();
    let project_config = config();
    write(root, "tests/t.rs", "t\n");
    write(root, "src/a.py", "if a >= b:\n");
    (directory, project_config)
}

#[test]
fn the_refactor_gate_fails_on_a_surviving_bug_without_an_objection() {
    let (directory, project_config) = refactor_project();
    let root = directory.path();
    let gate = judge(
        root,
        &project_config,
        &record(root, &project_config, Phase::Refactor),
    )
    .unwrap();
    assert_eq!(
        gate.verdict,
        Verdict::Fail("a seeded bug survives".to_string())
    );
}

#[test]
fn the_refactor_gate_advances_once_the_surviving_bug_is_objected_to() {
    let (directory, project_config) = refactor_project();
    let root = directory.path();
    add(root, LABEL, "no test can tell").unwrap();
    let gate = judge(
        root,
        &project_config,
        &record(root, &project_config, Phase::Refactor),
    )
    .unwrap();
    assert!(
        matches!(gate.verdict, Verdict::Advance(_)),
        "{:?}",
        gate.lines
    );
    let last = gate.lines.last().unwrap();
    assert!(
        last.contains("1 left to a person by objection, the rest detected"),
        "{last}"
    );
}

#[test]
fn the_refactor_gate_logs_the_waived_bug() {
    let (directory, project_config) = refactor_project();
    let root = directory.path();
    add(root, LABEL, "no test can tell").unwrap();
    judge(
        root,
        &project_config,
        &record(root, &project_config, Phase::Refactor),
    )
    .unwrap();
    let entry = log_text(root)
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .find(|entry| entry["check"] == "mutation")
        .unwrap();
    assert_eq!(entry["passed"], serde_json::Value::Bool(true));
    assert_eq!(entry["waived"][0], LABEL);
}
