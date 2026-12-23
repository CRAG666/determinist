use std::fs;
use std::path::Path;

use det::commands::command;
use det::config::{Config, parse};
use det::files::digest;
use det::gates::{Depth, Gate, Verdict, initial, judge_with};
use det::hooks::{Answer, hook};
use det::state::{Event, Phase};
use det::store::{Record, update};
use serde_json::{Value, json};

const DOT_INIT_ONLY: &str = r#"digraph G {
0 [label="/\\ x = 0",style = filled]
}"#;
const DOT_WIDE: &str = r#"digraph G {
0 [label="/\\ x = 0",style = filled]
1 [label="/\\ x = 1"]
0 -> 1 [label="Inc"]
1 -> 0 [label="Dec"]
}"#;
const SURVIVOR: &str = "src/a.py:1 `>=` → `>`";
const SURVIVES: &str = "a seeded bug survives";

fn config_text(checks: &str) -> String {
    let names = if checks.contains("names =") {
        ""
    } else {
        "names = false\n"
    };
    let parse = if checks.contains("parse =") {
        ""
    } else {
        "parse = false\n"
    };
    format!(
        "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
         [check]\n{names}{parse}spec = 'true'\ntest = 'true'\ntypes = false\n{checks}\
         [limits]\nmutant_timeout_floor = 1\n"
    )
}

fn config(checks: &str) -> Config {
    parse(&config_text(checks)).unwrap()
}

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn record(root: &Path, config: &Config, phase: Phase) -> Record {
    let mut record = initial(root, config);
    record.state.phase = phase;
    record.spec_digest = Some(digest(root, &config.spec));
    record
}

fn store(root: &Path, record: &Record) {
    update(root, || record.clone(), |_| ()).unwrap();
}

fn refactor_project(checks: &str) -> (tempfile::TempDir, Config) {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(root, "tests/t.rs", "t\n");
    write(root, "src/a.py", "if a >= 1:\n");
    write(root, "det.toml", &config_text(checks));
    (directory, config(checks))
}

fn judged(root: &Path, config: &Config, record: &Record, depth: Depth) -> Gate {
    judge_with(root, config, record, depth, &mut |_| {}).unwrap()
}

fn judged_in_refactor(root: &Path, config: &Config, depth: Depth) -> Gate {
    judged(root, config, &record(root, config, Phase::Refactor), depth)
}

fn log_entries(root: &Path) -> Vec<Value> {
    fs::read_to_string(root.join(".det").join("log.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn mutation_entry(root: &Path) -> Value {
    log_entries(root)
        .into_iter()
        .find(|entry| entry["check"] == "mutation")
        .unwrap()
}

fn spec_project() -> (tempfile::TempDir, Config) {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(root, "spec/Det.cfg", "x = 0\n");
    write(root, "spec/Det.tla", "Init == x = 0\n");
    write(root, ".det/spec.dot", DOT_INIT_ONLY);
    write(root, "wide.dot", DOT_WIDE);
    write(root, "mc.sh", "mkdir -p .det\ncp wide.dot .det/spec.dot\n");
    let mut project_config = config("");
    project_config.checks.retain(|(name, _)| name != "spec");
    project_config
        .checks
        .push(("spec".to_string(), "sh mc.sh".to_string()));
    (directory, project_config)
}

fn stop_event(root: &Path) -> Value {
    json!({"cwd": root.display().to_string(), "stop_hook_active": false})
}

#[test]
fn quick_spec_phase_advances_without_seeding_a_bug() {
    let (directory, project_config) = spec_project();
    let root = directory.path();
    let gate = judged(
        root,
        &project_config,
        &record(root, &project_config, Phase::Spec),
        Depth::Quick,
    );
    assert_eq!(gate.verdict, Verdict::Advance(Event::SpecVerified));
    assert!(!gate.lines.iter().any(|line| line.contains("spec mutation")));
}

#[test]
fn full_spec_phase_seeds_a_bug() {
    let (directory, project_config) = spec_project();
    let root = directory.path();
    let gate = judged(
        root,
        &project_config,
        &record(root, &project_config, Phase::Spec),
        Depth::Full,
    );
    assert_eq!(
        gate.verdict,
        Verdict::Fail("a seeded spec bug survives".to_string())
    );
    assert!(
        gate.lines
            .iter()
            .any(|line| line.starts_with("[det] spec mutation: failed"))
    );
}

#[test]
fn quick_refactor_without_a_survivors_file_seeds_nothing() {
    let (directory, project_config) = refactor_project("");
    let root = directory.path();
    let gate = judged_in_refactor(root, &project_config, Depth::Quick);
    assert_eq!(gate.verdict, Verdict::Advance(Event::CycleVerified));
    assert_eq!(mutation_entry(root)["mutants"], 0);
}

#[test]
fn quick_refactor_seeds_again_a_listed_bug_that_still_survives() {
    let (directory, project_config) = refactor_project("");
    let root = directory.path();
    write(root, ".det/survivors.txt", &format!("{SURVIVOR}\n"));
    let gate = judged_in_refactor(root, &project_config, Depth::Quick);
    assert_eq!(gate.verdict, Verdict::Fail(SURVIVES.to_string()));
    let entry = mutation_entry(root);
    assert_eq!(entry["mutants"], 1);
    assert_eq!(entry["survivor"], SURVIVOR);
}

#[test]
fn quick_refactor_recognises_a_listed_bug_whose_line_number_changed() {
    let (directory, project_config) = refactor_project("");
    let root = directory.path();
    write(root, ".det/survivors.txt", "src/a.py:9 `>=` → `>`\n");
    let gate = judged_in_refactor(root, &project_config, Depth::Quick);
    assert_eq!(gate.verdict, Verdict::Fail(SURVIVES.to_string()));
    assert_eq!(mutation_entry(root)["survivor"], SURVIVOR);
}

#[test]
fn full_refactor_seeds_everything_on_the_same_project() {
    let (directory, project_config) = refactor_project("");
    let root = directory.path();
    let gate = judged_in_refactor(root, &project_config, Depth::Full);
    assert_eq!(gate.verdict, Verdict::Fail(SURVIVES.to_string()));
    assert_eq!(mutation_entry(root)["mutants"], 2);
}

#[test]
fn failing_names_check_fails_refactor_after_static_and_before_seeding() {
    let (directory, project_config) =
        refactor_project("static = 'true'\nnames = 'touch names.ran; false'\n");
    let root = directory.path();
    let gate = judged_in_refactor(root, &project_config, Depth::Full);
    assert_eq!(
        gate.verdict,
        Verdict::Fail("the names check fails: write every name as full words".to_string())
    );
    assert_eq!(
        gate.lines,
        ["[det] test: ok", "[det] static: ok", "[det] names: failed"]
    );
    assert!(root.join("names.ran").exists());
    assert!(
        !log_entries(root)
            .iter()
            .any(|entry| entry["check"] == "mutation")
    );
}

#[test]
fn names_check_is_not_run_when_static_fails() {
    let (directory, project_config) =
        refactor_project("static = 'false'\nnames = 'touch names.ran'\n");
    let root = directory.path();
    let gate = judged_in_refactor(root, &project_config, Depth::Full);
    assert_eq!(
        gate.verdict,
        Verdict::Fail("the static checks fail".to_string())
    );
    assert!(!root.join("names.ran").exists());
}

#[test]
fn names_check_is_not_run_in_red() {
    let (directory, project_config) = refactor_project("names = 'touch names.ran; false'\n");
    let root = directory.path();
    let mut stale = record(root, &project_config, Phase::Red);
    stale.tests_digest = "stale".to_string();
    let gate = judged(root, &project_config, &stale, Depth::Full);
    assert_eq!(gate.verdict, Verdict::Advance(Event::NewTestsPassed));
    assert!(!root.join("names.ran").exists());
}

#[test]
fn names_check_is_not_run_in_green() {
    let (directory, project_config) = refactor_project("names = 'touch names.ran; false'\n");
    let root = directory.path();
    let gate = judged(
        root,
        &project_config,
        &record(root, &project_config, Phase::Green),
        Depth::Full,
    );
    assert_eq!(gate.verdict, Verdict::Advance(Event::ChecksPassed));
    assert!(!root.join("names.ran").exists());
}

#[test]
fn failing_parse_check_stops_red_before_the_other_checks() {
    let (directory, project_config) = refactor_project("parse = 'false'\n");
    let root = directory.path();
    let mut failing = project_config.clone();
    failing.checks.retain(|(name, _)| name != "test");
    failing
        .checks
        .push(("test".to_string(), "touch test.ran; false".to_string()));
    let gate = judged(
        root,
        &failing,
        &record(root, &failing, Phase::Red),
        Depth::Full,
    );
    assert_eq!(
        gate.verdict,
        Verdict::Fail("the tests do not parse: correct their syntax".to_string())
    );
    assert!(!root.join("test.ran").exists());
}

#[test]
fn passing_parse_check_lets_red_advance_when_the_test_fails() {
    let (directory, project_config) = refactor_project("parse = 'true'\n");
    let root = directory.path();
    let mut failing = project_config.clone();
    failing.checks.retain(|(name, _)| name != "test");
    failing
        .checks
        .push(("test".to_string(), "false".to_string()));
    let gate = judged(
        root,
        &failing,
        &record(root, &failing, Phase::Red),
        Depth::Full,
    );
    assert_eq!(gate.verdict, Verdict::Advance(Event::CheckFailed));
}

#[test]
fn progress_gets_running_lines_and_summaries_but_not_the_raw_output() {
    let (directory, project_config) = refactor_project("static = 'echo broken; false'\n");
    let root = directory.path();
    let mut progress = Vec::new();
    let gate = judge_with(
        root,
        &project_config,
        &record(root, &project_config, Phase::Refactor),
        Depth::Full,
        &mut |line| progress.push(line.to_string()),
    )
    .unwrap();
    assert_eq!(
        progress,
        [
            "[det] test: running",
            "[det] test: ok",
            "[det] static: running",
            "[det] static: failed",
        ]
    );
    assert_eq!(gate.lines.last().unwrap(), "broken");
    assert_eq!(
        fs::read_to_string(root.join(".det/checks/static.txt")).unwrap(),
        "broken"
    );
}

#[test]
fn check_that_is_not_configured_gets_no_running_line() {
    let (directory, project_config) = refactor_project("");
    let root = directory.path();
    let mut progress = Vec::new();
    judge_with(
        root,
        &project_config,
        &record(root, &project_config, Phase::Green),
        Depth::Full,
        &mut |line| progress.push(line.to_string()),
    )
    .unwrap();
    assert_eq!(progress, ["[det] test: running", "[det] test: ok"]);
}

fn stop_in_refactor(root: &Path, config: &Config) -> Answer {
    store(root, &record(root, config, Phase::Refactor));
    let home = tempfile::tempdir().unwrap();
    hook("stop", &stop_event(root), home.path(), true)
}

#[test]
fn orchestrated_stop_hook_does_not_seed_without_a_survivors_file() {
    let (directory, project_config) = refactor_project("");
    let root = directory.path();
    assert_eq!(stop_in_refactor(root, &project_config), Answer::default());
    assert_eq!(mutation_entry(root)["mutants"], 0);
}

#[test]
fn orchestrated_stop_hook_refuses_while_a_listed_bug_survives() {
    let (directory, project_config) = refactor_project("");
    let root = directory.path();
    write(root, ".det/survivors.txt", &format!("{SURVIVOR}\n"));
    let answer = stop_in_refactor(root, &project_config);
    assert_eq!(answer.code, 2);
    assert!(answer.message.starts_with(&format!(
        "[det] {SURVIVES}: the refactor phase is not complete"
    )));
}

#[test]
fn orchestrated_test_command_uses_the_quick_depth() {
    let (directory, project_config) = refactor_project("");
    let root = directory.path();
    store(root, &record(root, &project_config, Phase::Refactor));
    let output = command(root, &project_config, "test", None, true);
    assert_eq!(output.code, 0);
    assert!(output.stdout.ends_with("[det] refactor is complete\n"));
    assert_eq!(mutation_entry(root)["mutants"], 0);
}

#[test]
fn test_command_outside_orchestration_uses_the_full_depth() {
    let (directory, project_config) = refactor_project("");
    let root = directory.path();
    store(root, &record(root, &project_config, Phase::Refactor));
    let output = command(root, &project_config, "test", None, false);
    assert_ne!(output.code, 0);
    assert_eq!(mutation_entry(root)["mutants"], 2);
}
