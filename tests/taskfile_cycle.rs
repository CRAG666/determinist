use std::fs;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use det::commands::command;
use det::config::{Config, parse};
use det::files::{digest, seal};
use det::hooks::{Answer, hook};
use det::run::{Setup, run};
use det::state::{Phase, State};
use det::store::Record;
use det::taskfile::remember;
use det::verify::{globs, green_lines, record_green_start};
use serde_json::{Value, json};

static SERIAL: Mutex<()> = Mutex::new(());

const LIMIT_OVER: &str = "this edit would bring the phase to 3 changed lines of code and the limit is 2: make the checks pass with a smaller change";

fn serial() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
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

fn project(root: &Path, checks: &str, limits: &str, agent: &str) -> Config {
    write(root, "spec/a.tla", "MODULE a\n");
    let text = format!(
        "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
         [check]\nnames = false\nparse = false\n{checks}\
         [limits]\n{limits}\n[agent]\n{agent}\n"
    );
    write(root, "det.toml", &text);
    parse(&text).unwrap()
}

fn plain_checks(test: &str) -> String {
    format!("spec = 'true'\ntest = '{test}'\ntypes = false\n")
}

fn agent(efforts: &str, command: &str) -> String {
    format!("command = \"{command}\"\nefforts = [{efforts}]\nsandbox = false\ntask = \"TASK.md\"")
}

fn drive(root: &Path, config: &Config) -> (i32, String) {
    let setup = Setup {
        root,
        config,
        task: None,
        det: Path::new("det"),
        orchestrated: false,
    };
    let mut output = Vec::new();
    let code = run(&setup, &mut output);
    (code, String::from_utf8(output).unwrap())
}

fn write_state(root: &Path, config: &Config, phase: Phase) {
    let record = Record {
        state: State {
            phase,
            budget: 3,
            allowance: 2,
            disputed: false,
        },
        tests_digest: digest(root, &config.tests),
        spec_digest: None,
        dispute: None,
        disputed_digest: None,
        approved: Vec::new(),
    };
    write(
        root,
        ".det/state.json",
        &serde_json::to_string(&record).unwrap(),
    );
}

// run

#[test]
fn run_remembers_the_task_file_path() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(
        root,
        &plain_checks("true"),
        "",
        &agent("\"low\"", "sh agent.sh {effort}"),
    );
    write(root, "TASK.md", "# Task\n");
    write(root, "tests/a.rs", "test\n");
    drive(root, &config);
    assert_eq!(
        fs::read_to_string(root.join(".det/task")).unwrap(),
        "TASK.md\n"
    );
}

#[test]
fn run_refuses_contradictory_examples_before_any_session() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(
        root,
        &plain_checks("true"),
        "",
        &agent("\"low\"", "sh agent.sh {effort}"),
    );
    task(
        root,
        "# Task\n\n```example\n$ echo hi\nhi\n[exit 0]\n```\n\n```example\n$ echo hi\nbye\n[exit 0]\n```\n",
    );
    write(root, "tests/a.rs", "test\n");
    write(root, "agent.sh", "printf '%s\\n' \"$1\" >> efforts.log\n");
    let (code, output) = drive(root, &config);
    assert_eq!(code, 1);
    assert!(output.starts_with(
        "[det] the examples at lines 4 and 10 give different results for `echo hi`\n"
    ));
    assert!(!root.join("efforts.log").exists());
}

#[test]
fn run_completes_without_a_session_when_behaviours_are_listed_and_nothing_fails() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(
        root,
        &plain_checks("true"),
        "",
        &agent("\"low\"", "sh agent.sh {effort}"),
    );
    task(root, "# Task\n\n- B01: adds\n");
    det::behaviours::open(root, &config.tests, "TASK.md", "# Task\n\n- B01: adds\n").unwrap();
    write(root, "tests/a.rs", "fn b01_adds() {}\n");
    write(root, "agent.sh", "printf '%s\\n' \"$1\" >> efforts.log\n");
    let (code, output) = drive(root, &config);
    assert_eq!(code, 0);
    assert!(output.ends_with("[det] complete: 0 sessions, 0 output tokens, $0.0000\n"));
    assert!(!root.join("efforts.log").exists());
}

#[test]
fn run_refuses_a_task_whose_numbers_an_older_test_already_carries() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(
        root,
        &plain_checks("true"),
        "",
        &agent("\"low\"", "sh agent.sh {effort}"),
    );
    task(root, "# Task\n\n- B01: adds\n");
    write(root, "tests/a.rs", "fn b01_adds() {}\n");
    write(root, "agent.sh", "printf '%s\\n' \"$1\" >> efforts.log\n");
    let (code, output) = drive(root, &config);
    assert_eq!(code, 1);
    assert_eq!(
        output,
        "[det] these behaviour numbers are already carried by a test: B01 (tests/a.rs). Give this task's behaviours numbers no test carries, for example with the task's number in front\n"
    );
    assert!(!root.join("efforts.log").exists());
}

#[test]
fn run_without_behaviours_still_starts_a_session_when_nothing_fails() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(
        root,
        &plain_checks("true"),
        "",
        &agent("\"low\"", "sh agent.sh {effort}"),
    );
    task(root, "# Task\n\nNo behaviours here.\n");
    write(root, "tests/a.rs", "fn one() {}\n");
    write(root, "agent.sh", "printf '%s\\n' \"$1\" >> efforts.log\n");
    drive(root, &config);
    assert!(root.join("efforts.log").exists());
}

#[test]
fn run_gives_the_prompt_the_task_file_step_limit() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(
        root,
        &plain_checks("false"),
        "step_lines = 40",
        &agent("\"low\"", "sh agent.sh {effort} {prompt}"),
    );
    task(root, "---\nstep_lines: 400\n---\n# Task\n");
    write(root, "tests/a.rs", "fn one() {}\n");
    write_state(root, &config, Phase::Green);
    write(root, "agent.sh", "printf '%s' \"$2\" > prompt.txt\n");
    drive(root, &config);
    let prompt = fs::read_to_string(root.join("prompt.txt")).unwrap();
    assert!(prompt.contains("Change at most 400 lines of code in total"));
    assert!(!prompt.contains("Change at most 40 lines"));
}

// status

#[test]
fn status_shows_the_task_file_step_limit_in_green() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let config = parse(
        "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
         [check]\nnames = false\nparse = false\nspec = 'true'\ntest = 'true'\ntypes = false\n\
         [limits]\nattempts = 3\ndisputes = 1\nstep_lines = 40\nmutant_timeout_floor = 1\n",
    )
    .unwrap();
    task(root, "---\nstep_lines: 400\n---\n# Task\n");
    write(root, "src/lib.rs", "pub fn one() -> u8 {\n    1\n}\n");
    write_state(root, &config, Phase::Green);
    let lines = green_lines(root, &config, None);
    let out = command(root, &config, "status", None, false);
    assert!(
        out.stdout
            .ends_with(&format!("changed lines in green {lines}/400\n"))
    );
}

// guard

fn hook_config(root: &Path) -> Config {
    write(root, "spec/s.md", "spec\n");
    write(root, "tests/t.rs", "fn old() {}\n");
    write(root, "src/lib.rs", "fn lib() {}\n");
    write(
        root,
        "det.toml",
        "spec = [\"spec/*\"]\ntests = [\"tests/*.rs\"]\nsrc = [\"src/*.rs\"]\n\
         [check]\nnames = false\nparse = false\nspec = \"true\"\ntest = \"true\"\ntypes = false\n\
         [limits]\nstep_lines = 3\n",
    );
    let config = parse(&fs::read_to_string(root.join("det.toml")).unwrap()).unwrap();
    seal(root, &globs(&config), None).unwrap();
    record_green_start(root, &config).unwrap();
    write_state(root, &config, Phase::Green);
    config
}

fn edit_event(root: &Path, content: &str) -> Value {
    json!({
        "cwd": root.display().to_string(),
        "tool_input": {
            "file_path": root.join("src/lib.rs").display().to_string(),
            "content": content
        }
    })
}

#[test]
fn guard_refuses_a_green_edit_the_task_limit_does_not_allow() {
    let dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let root = dir.path();
    hook_config(root);
    task(root, "---\nstep_lines: 2\n---\n# Task\n");
    let event = edit_event(root, "fn lib() {}\nx\ny\nz\n");
    assert_eq!(
        hook("guard", &event, home.path(), false),
        Answer {
            code: 2,
            message: format!("[det] {LIMIT_OVER}"),
        }
    );
}

#[test]
fn guard_allows_a_green_edit_at_the_task_limit() {
    let dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let root = dir.path();
    hook_config(root);
    task(root, "---\nstep_lines: 2\n---\n# Task\n");
    let event = edit_event(root, "fn lib() {}\nx\ny\n");
    assert_eq!(hook("guard", &event, home.path(), false), Answer::default());
}
