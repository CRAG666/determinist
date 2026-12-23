use std::fs;
use std::path::Path;

use det::config::{Config, parse};
use det::files::hash;
use det::gates::initial;
use det::objections;
use det::run::{Setup, VERSION, run};
use det::state::Phase;
use det::store::update;
use serde_json::Value;

const NO_TESTS: &str = "[det] red: there are no tests yet: write the tests first, then the code";
const RECORDING: &str = "printf '%s\\n' \"$1\" >> efforts.log\n";

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn project(root: &Path, checks: &str, limits: &str, efforts: &str) -> Config {
    project_testing(root, "true", checks, limits, efforts)
}

fn project_testing(root: &Path, test: &str, checks: &str, limits: &str, efforts: &str) -> Config {
    write(root, "spec/a.tla", "MODULE a\n");
    write(root, "TASK.md", "task\n");
    let text = format!(
        "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
         [check]\nnames = false\nparse = false\nspec = 'true'\ntest = '{test}'\ntypes = false\n{checks}\
         [limits]\n{limits}\n\
         [agent]\ncommand = \"sh agent.sh {{effort}}\"\nefforts = [{efforts}]\nsandbox = false\ntask = \"TASK.md\"\n"
    );
    write(root, "det.toml", &text);
    parse(&text).unwrap()
}

fn drive_with(root: &Path, config: &Config, det: &Path) -> (i32, String) {
    let setup = Setup {
        root,
        config,
        task: None,
        det,
        orchestrated: false,
    };
    let mut output = Vec::new();
    let code = run(&setup, &mut output);
    (code, String::from_utf8(output).unwrap())
}

fn drive(root: &Path, config: &Config) -> (i32, String) {
    drive_with(root, config, Path::new("det"))
}

fn log_entries(root: &Path) -> Vec<Value> {
    fs::read_to_string(root.join(".det").join("log.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn efforts_used(root: &Path) -> String {
    fs::read_to_string(root.join("efforts.log")).unwrap()
}

fn start_in_phase(root: &Path, config: &Config, phase: Phase) {
    let mut record = initial(root, config);
    record.state.phase = phase;
    update(root, || record.clone(), |_| ()).unwrap();
}

#[test]
fn effort_climbs_when_a_session_leaves_the_failure_as_it_was() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", "", "\"low\", \"high\"");
    write(root, "agent.sh", RECORDING);
    let (code, output) = drive(root, &config);
    assert_eq!(code, 1);
    assert_eq!(efforts_used(root), "low\nhigh\n");
    assert!(output.ends_with(&format!(
        "{NO_TESTS}, even at effort high. A person has to look\n"
    )));
}

#[test]
fn effort_stays_while_each_session_changes_what_the_gate_reports() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let checks =
        "first = 'test -e first.ok'\nsecond = 'test -e second.ok'\nthird = 'test -e third.ok'\n";
    let config = project(root, checks, "", "\"low\", \"high\"");
    write(root, "tests/a.rs", "test\n");
    start_in_phase(root, &config, Phase::Green);
    write(
        root,
        "agent.sh",
        "printf '%s\\n' \"$1\" >> efforts.log\nfor name in first second; do\nif [ ! -e $name.ok ]; then touch $name.ok; break; fi\ndone\n",
    );
    let (code, output) = drive(root, &config);
    assert_eq!(code, 1);
    assert_eq!(efforts_used(root), "low\nlow\nlow\nhigh\n");
    assert!(
        output
            .ends_with("[det] green: the checks fail, even at effort high. A person has to look\n")
    );
}

#[test]
fn session_limit_stops_a_phase_before_the_ladder_runs_out() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(
        root,
        "",
        "sessions = 2",
        "\"one\", \"two\", \"three\", \"four\"",
    );
    write(root, "agent.sh", RECORDING);
    let (code, output) = drive(root, &config);
    assert_eq!(code, 1);
    assert_eq!(efforts_used(root), "one\ntwo\n");
    assert!(output.ends_with(&format!(
        "{NO_TESTS}, after 2 sessions in this phase. A person has to look\n"
    )));
}

#[test]
fn each_session_is_announced_with_its_phase_reason_and_effort() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", "", "\"low\", \"high\"");
    write(root, "agent.sh", RECORDING);
    let (_, output) = drive(root, &config);
    let announced: Vec<&str> = output
        .lines()
        .filter(|line| line.contains("starting a session"))
        .collect();
    assert_eq!(
        announced,
        [
            format!("{NO_TESTS} – starting a session at effort low"),
            format!("{NO_TESTS} – starting a session at effort high"),
        ]
    );
}

#[test]
fn red_that_advances_because_the_checks_fail_says_so() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project_testing(root, "false", "", "", "\"low\"");
    write(root, "tests/a.rs", "test\n");
    write(root, "agent.sh", "true\n");
    let (_, output) = drive(root, &config);
    assert!(
        output
            .lines()
            .any(|line| line.starts_with("[det] red: the checks fail, as they should"))
    );
    assert!(output.contains("[det] phase: green – only src can be edited\n"));
}

#[test]
fn the_log_opens_with_the_task_the_version_and_the_build() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", "", "\"low\"");
    write(root, "agent.sh", "true\n");
    let binary = root.join("fake-det");
    fs::write(&binary, "binary bytes").unwrap();
    drive_with(root, &config, &binary);
    let first = &log_entries(root)[0];
    assert_eq!(first["run"], "TASK.md");
    assert_eq!(first["det"], VERSION);
    assert_eq!(first["build"], hash(b"binary bytes"));
}

#[test]
fn refactor_task_goes_from_red_to_refactor_without_a_failing_test() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", "", "\"low\"");
    write(root, "TASK.md", "---\nkind: refactor\n---\nrestructure\n");
    write(root, "tests/a.rs", "test\n");
    write(root, "agent.sh", RECORDING);
    let (code, output) = drive(root, &config);
    assert_eq!(code, 0);
    assert!(output.contains("[det] the task only restructures code: no failing test is needed\n"));
    assert!(output.contains("[det] complete: 0 sessions, "));
    assert!(!root.join("efforts.log").exists());
}

#[test]
fn sample_that_does_not_hold_is_refused_before_any_session() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", "", "\"low\"");
    write(root, "TASK.md", "task\n```sample\n$ echo hello\nbye\n```\n");
    write(root, "agent.sh", RECORDING);
    let (code, output) = drive(root, &config);
    assert_eq!(code, 1);
    assert!(output.starts_with("[det] a sample in the contract does not hold – "));
    assert!(!root.join("efforts.log").exists());
}

#[test]
fn behaviour_number_an_existing_test_carries_is_refused() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", "", "\"low\"");
    write(root, "TASK.md", "task\n- B1: does a thing\n");
    write(root, "tests/a.rs", "fn test_B1() {}\n");
    write(root, "agent.sh", RECORDING);
    let (code, output) = drive(root, &config);
    assert_eq!(code, 1);
    let taken = ["B1 (tests/a.rs)".to_string()];
    assert_eq!(
        output,
        format!("[det] {}\n", det::behaviours::collision_message(&taken))
    );
    assert!(!root.join("efforts.log").exists());
}

#[test]
fn recorded_objections_are_printed_before_the_complete_line() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", "", "\"low\"");
    write(root, "tests/a.rs", "test\n");
    write(root, "agent.sh", "true\n");
    let mut record = initial(root, &config);
    record.state.phase = Phase::Red;
    record.tests_digest = "stale".to_string();
    update(root, || record.clone(), |_| ()).unwrap();
    objections::add(
        root,
        "src/a.py `>=` → `>` in `if a >= b:`",
        "no test can tell",
    )
    .unwrap();
    let (code, output) = drive(root, &config);
    assert_eq!(code, 0);
    let objection = "[det] objection for a person to settle: src/a.py `>=` → `>` in `if a >= b:` – no test can tell\n";
    let objection_at = output.find(objection).unwrap();
    assert!(objection_at < output.find("[det] complete:").unwrap());
}

#[test]
fn session_cut_off_by_the_time_limit_says_so_and_is_logged() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", "session_seconds = 1", "\"low\"");
    write(root, "agent.sh", "sleep 5\n");
    let (code, output) = drive(root, &config);
    assert_eq!(code, 1);
    let session = output
        .lines()
        .find(|line| line.starts_with("[det] red: session at effort low"))
        .unwrap();
    assert!(session.ends_with(", cut off at the time limit"));
    let logged = log_entries(root)
        .into_iter()
        .find(|entry| entry["session"] == "red")
        .unwrap();
    assert_eq!(logged["timed_out"], true);
}
