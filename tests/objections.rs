use std::fs;
use std::path::Path;

use det::commands::command;
use det::config::{Config, parse};
use det::files::digest;
use det::gates::{Verdict, judge};
use det::objections::{add, clear, key, loose, read, waived};
use det::state::{Phase, State};
use det::store::{Record, update};
use tempfile::tempdir;

const LABEL: &str = "src/a.py:1 `>=` → `>`";
const SOURCE: &str = "if a >= b:\nif a == b:\nif a < b:\nx = a + b\n";

fn config_with(limits: &str) -> Config {
    parse(&format!(
        "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
         [check]\nnames = false\nparse = false\nspec = \"true\"\ntest = 'true'\nstatic = 'true'\ntypes = false\n\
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

fn seed_source(root: &Path) {
    write(root, "src/a.py", SOURCE);
}

fn label_key(root: &Path) -> String {
    key(root, LABEL).unwrap()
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
fn loose_drops_the_line_number_of_a_label() {
    assert_eq!(loose(LABEL), "src/a.py `>=` → `>`");
}

#[test]
fn loose_is_the_same_after_a_line_moves() {
    assert_eq!(
        loose("src/a.py:12 `>=` → `>`"),
        loose("src/a.py:340 `>=` → `>`")
    );
}

#[test]
fn loose_keeps_a_label_without_a_line_number() {
    assert_eq!(loose("no number here"), "no number here");
}

#[test]
fn key_names_the_bug_by_the_text_of_its_line() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    seed_source(root);
    assert_eq!(
        key(root, LABEL).unwrap(),
        "src/a.py `>=` → `>` in `if a >= b:`"
    );
}

#[test]
fn key_trims_the_text_of_the_line() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    write(root, "src/a.py", "    if a >= b:   \n");
    assert_eq!(
        key(root, LABEL).unwrap(),
        "src/a.py `>=` → `>` in `if a >= b:`"
    );
}

#[test]
fn key_is_the_same_when_the_line_sits_at_another_number() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    write(root, "src/a.py", "if a >= b:\n");
    let before = key(root, "src/a.py:1 `>=` → `>`").unwrap();
    write(root, "src/a.py", "x = 1\ny = 2\nif a >= b:\n");
    let after = key(root, "src/a.py:3 `>=` → `>`").unwrap();
    assert_eq!(before, after);
}

#[test]
fn key_differs_for_the_same_change_on_lines_with_different_text() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    write(root, "src/a.py", "if a >= b:\nif c >= d:\n");
    let first = key(root, "src/a.py:1 `>=` → `>`").unwrap();
    let second = key(root, "src/a.py:2 `>=` → `>`").unwrap();
    assert_ne!(first, second);
}

#[test]
fn key_is_none_for_a_missing_file() {
    let directory = tempdir().unwrap();
    assert_eq!(key(directory.path(), LABEL), None);
}

#[test]
fn key_is_none_for_a_line_past_the_end() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    seed_source(root);
    assert_eq!(key(root, "src/a.py:5 `>=` → `>`"), None);
    assert_eq!(key(root, "src/a.py:0 `>=` → `>`"), None);
}

#[test]
fn key_is_none_for_a_line_without_the_original_text() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    seed_source(root);
    assert_eq!(key(root, "src/a.py:2 `>=` → `>`"), None);
}

#[test]
fn key_is_none_for_a_text_that_is_not_a_label() {
    let directory = tempdir().unwrap();
    assert_eq!(key(directory.path(), "no number here"), None);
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
    seed_source(root);
    let bug_key = label_key(root);
    add(root, &bug_key, "no test can tell").unwrap();
    let stored = read(root);
    assert_eq!(stored.len(), 1);
    assert_eq!(stored.get(&bug_key).unwrap(), "no test can tell");
    assert!(root.join(".det/objections.json").is_file());
}

#[test]
fn add_twice_for_the_same_key_keeps_one_entry_with_the_last_reason() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    add(root, "same key", "first").unwrap();
    add(root, "same key", "second").unwrap();
    let stored = read(root);
    assert_eq!(stored.len(), 1);
    assert_eq!(stored.values().next().unwrap(), "second");
}

#[test]
fn clear_removes_every_objection() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    add(root, "some key", "why").unwrap();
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
    write(
        root,
        "src/a.py",
        "if a >= b:\nif a == b:\nx = 1\nif a >= b:\n",
    );
    let bug_key = key(root, "src/a.py:1 `>=` → `>`").unwrap();
    add(root, &bug_key, "why").unwrap();
    let survivors = vec![
        "src/a.py:4 `>=` → `>`".to_string(),
        "src/a.py:2 `==` → `!=`".to_string(),
    ];
    let (waived_ones, standing) = waived(root, &survivors);
    assert_eq!(waived_ones, vec!["src/a.py:4 `>=` → `>`".to_string()]);
    assert_eq!(standing, vec!["src/a.py:2 `==` → `!=`".to_string()]);
}

#[test]
fn an_objection_to_one_line_does_not_waive_the_same_change_on_another() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    write(root, "src/a.py", "if a >= b:\nif c >= d:\n");
    let first = "src/a.py:1 `>=` → `>`".to_string();
    let second = "src/a.py:2 `>=` → `>`".to_string();
    add(root, &key(root, &first).unwrap(), "why").unwrap();
    let (waived_ones, standing) = waived(root, &[first.clone(), second.clone()]);
    assert_eq!(waived_ones, vec![first]);
    assert_eq!(standing, vec![second]);
}

#[test]
fn waived_leaves_a_survivor_standing_when_its_key_is_none() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    seed_source(root);
    add(root, &label_key(root), "why").unwrap();
    let survivors = vec!["src/a.py:2 `>=` → `>`".to_string()];
    let (waived_ones, standing) = waived(root, &survivors);
    assert!(waived_ones.is_empty());
    assert_eq!(standing, survivors);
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
    seed_source(root);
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
    seed_source(root);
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
    seed_source(root);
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
    assert_eq!(
        read(root).get(&label_key(root)).unwrap(),
        "no test can tell"
    );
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
    seed_source(root);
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
    seed_source(root);
    know_survivors(root, &["src/a.py:12 `>=` → `>`"]);
    let output = object(root, "src/a.py:1 no test can tell");
    assert_eq!(output.code, 1);
}

#[test]
fn object_is_refused_when_the_code_moved_since_seeding() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    put_phase(root, Phase::Refactor);
    write(root, "src/a.py", "x = 1\nif a >= b:\n");
    know_survivors(root, &[LABEL]);
    let output = object(root, "src/a.py:1 no test can tell");
    assert_eq!(output.code, 1);
    assert_eq!(
        output.stderr,
        "[det] the code at src/a.py:1 moved since bugs were last seeded: run `det test` and object to the bug at its new line\n"
    );
    assert!(read(root).is_empty());
}

#[test]
fn object_is_refused_when_the_file_is_gone() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    put_phase(root, Phase::Refactor);
    know_survivors(root, &[LABEL]);
    let output = object(root, "src/a.py:1 no test can tell");
    assert_eq!(output.code, 1);
    assert!(output.stderr.contains("moved since bugs were last seeded"));
    assert!(read(root).is_empty());
}

#[test]
fn object_counts_distinct_keys_for_the_limit() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    put_phase(root, Phase::Refactor);
    seed_source(root);
    know_survivors(root, &["src/a.py:1 `>=` → `>`", "src/a.py:1 `>=` → `<`"]);
    let limited = config_with("objections = 2\n");
    let output = command(root, &limited, "object", Some("src/a.py:1 why"), false);
    assert_eq!(output.code, 0);
    assert_eq!(read(root).len(), 2);
    let again = command(root, &limited, "object", Some("src/a.py:1 why"), false);
    assert_eq!(again.code, 0);
    assert_eq!(read(root).len(), 2);
}

#[test]
fn object_that_would_pass_the_limit_is_refused() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    put_phase(root, Phase::Refactor);
    seed_source(root);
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
    seed_source(root);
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
    add(root, "some key", "why").unwrap();
    let output = command(root, &config(), "settle", None, true);
    assert_eq!(output.code, 1);
    assert_eq!(output.stderr, "[det] only a person settles an objection\n");
    assert_eq!(read(root).len(), 1);
}

#[test]
fn settle_clears_the_objections_and_reports_the_count() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    add(root, "first key", "why").unwrap();
    add(root, "second key", "why").unwrap();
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
    add(root, "first key", "why").unwrap();
    add(root, "second key", "why").unwrap();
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
    add(root, &label_key(root), "no test can tell").unwrap();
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
    add(root, &label_key(root), "no test can tell").unwrap();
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
