use std::fs;
use std::path::Path;

use det::config::{Config, parse};
use det::files::{digest, seal};
use det::hooks::{Answer, hook};
use det::state::{Phase, State};
use det::store::Record;
use det::taskfile::remember;
use det::verify::{globs, record_verified};
use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};

const CONFIG: &str = "spec = [\"spec/*\"]\ntests = [\"tests/*.rs\"]\nsrc = [\"src/*.rs\"]\n\
    free = [\"notes/*\"]\nconstants = [\"src/constants.rs\"]\n\
    [check]\nnames = false\nparse = false\nspec = \"true\"\ntest = \"true\"\ntypes = false\n\
    [limits]\nstep_lines = 20\n";

const ALL_PHASES: [Phase; 4] = [Phase::Spec, Phase::Red, Phase::Green, Phase::Refactor];

struct Fixture {
    directory: TempDir,
    home: TempDir,
}

impl Fixture {
    fn new() -> Fixture {
        let fixture = Fixture {
            directory: tempdir().unwrap(),
            home: tempdir().unwrap(),
        };
        let root = fixture.root();
        write(root, "det.toml", CONFIG);
        write(root, "spec/s.md", "spec\n");
        write(root, "tests/t.rs", "fn old() {}\n");
        write(root, "src/lib.rs", "fn lib() {}\n");
        write(root, "src/other.rs", "fn other() {}\n");
        write(root, "src/constants.rs", "const LIMIT: u32 = 1;\n");
        write(root, "notes/n.md", "notes\n");
        seal(root, &globs(&config(root)), None).unwrap();
        fixture
    }

    fn root(&self) -> &Path {
        self.directory.path()
    }

    fn home(&self) -> &Path {
        self.home.path()
    }

    fn guard(&self, relative: &str) -> Answer {
        let event = json!({
            "cwd": shown(self.root()),
            "tool_input": {
                "file_path": shown(&self.root().join(relative)),
                "content": "fn changed() {}\n"
            }
        });
        hook("guard", &event, self.home(), false)
    }
}

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn config(root: &Path) -> Config {
    parse(&fs::read_to_string(root.join("det.toml")).unwrap()).unwrap()
}

fn shown(path: &Path) -> String {
    path.display().to_string()
}

fn set_state(root: &Path, phase: Phase, disputed: bool) {
    let record = Record {
        state: State {
            phase,
            budget: 3,
            allowance: 2,
            disputed,
        },
        tests_digest: digest(root, &config(root).tests),
        spec_digest: None,
        dispute: None,
        disputed_digest: None,
        approved: Vec::new(),
    };
    fs::create_dir_all(root.join(".det")).unwrap();
    fs::write(
        root.join(".det/state.json"),
        serde_json::to_string(&record).unwrap(),
    )
    .unwrap();
}

fn entries(root: &Path) -> Vec<Value> {
    let text = fs::read_to_string(root.join(".det/log.jsonl")).unwrap_or_default();
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn refusal(reason: &str) -> Answer {
    Answer {
        code: 2,
        message: format!("[det] {reason}"),
    }
}

fn accepted_tests(fixture: &Fixture) {
    let root = fixture.root();
    record_verified(root, &config(root)).unwrap();
}

fn task_writing(fixture: &Fixture, writes: Option<&str>) {
    let root = fixture.root();
    let front = writes.map_or(String::new(), |globs| {
        format!("---\nwrites: {globs}\n---\n")
    });
    write(root, "TASK.md", &format!("{front}the task\n"));
    remember(root, "TASK.md").unwrap();
}

fn outside_message(name: &str) -> String {
    format!(
        "{name} is outside this task's write set (src/a.rs, tests/a*.rs): a task changes only the files its contract lists"
    )
}

#[test]
fn constants_file_is_refused_in_every_phase() {
    let reason = "constants.rs holds constants and only a person edits it";
    for phase in ALL_PHASES {
        let fixture = Fixture::new();
        set_state(fixture.root(), phase, false);
        assert_eq!(
            fixture.guard("src/constants.rs"),
            refusal(reason),
            "{phase:?}"
        );
    }
}

#[test]
fn constants_refusal_is_logged_as_denied() {
    let fixture = Fixture::new();
    set_state(fixture.root(), Phase::Green, false);
    fixture.guard("src/constants.rs");
    assert_eq!(
        entries(fixture.root()).last().unwrap(),
        &json!({
            "phase": "green",
            "denied": "constants.rs holds constants and only a person edits it"
        })
    );
}

#[test]
fn other_code_files_are_not_constants() {
    let fixture = Fixture::new();
    set_state(fixture.root(), Phase::Green, false);
    assert_eq!(fixture.guard("src/lib.rs"), Answer::default());
}

#[test]
fn red_phase_refuses_editing_an_accepted_test() {
    let fixture = Fixture::new();
    accepted_tests(&fixture);
    set_state(fixture.root(), Phase::Red, false);
    assert_eq!(
        fixture.guard("tests/t.rs"),
        refusal("t.rs is an accepted test: add new tests in a new file")
    );
}

#[test]
fn accepted_test_refusal_is_logged_as_denied() {
    let fixture = Fixture::new();
    accepted_tests(&fixture);
    set_state(fixture.root(), Phase::Red, false);
    fixture.guard("tests/t.rs");
    assert_eq!(
        entries(fixture.root()).last().unwrap(),
        &json!({
            "phase": "red",
            "denied": "t.rs is an accepted test: add new tests in a new file"
        })
    );
}

#[test]
fn red_phase_allows_a_new_test_file() {
    let fixture = Fixture::new();
    accepted_tests(&fixture);
    set_state(fixture.root(), Phase::Red, false);
    assert_eq!(fixture.guard("tests/new.rs"), Answer::default());
}

#[test]
fn red_phase_allows_a_test_without_a_verified_copy() {
    let fixture = Fixture::new();
    set_state(fixture.root(), Phase::Red, false);
    assert_eq!(fixture.guard("tests/t.rs"), Answer::default());
}

#[test]
fn red_phase_allows_an_accepted_test_while_disputed() {
    let fixture = Fixture::new();
    accepted_tests(&fixture);
    set_state(fixture.root(), Phase::Red, true);
    assert_eq!(fixture.guard("tests/t.rs"), Answer::default());
}

#[test]
fn refactor_phase_allows_editing_an_accepted_test() {
    let fixture = Fixture::new();
    accepted_tests(&fixture);
    set_state(fixture.root(), Phase::Refactor, false);
    assert_eq!(fixture.guard("tests/t.rs"), Answer::default());
}

#[test]
fn write_set_refuses_a_spec_outside_the_globs() {
    let fixture = Fixture::new();
    task_writing(&fixture, Some("src/a.rs, tests/a*.rs"));
    set_state(fixture.root(), Phase::Spec, false);
    assert_eq!(
        fixture.guard("spec/s.md"),
        refusal(&outside_message("s.md"))
    );
}

#[test]
fn write_set_refuses_a_test_outside_the_globs() {
    let fixture = Fixture::new();
    task_writing(&fixture, Some("src/a.rs, tests/a*.rs"));
    set_state(fixture.root(), Phase::Red, false);
    assert_eq!(
        fixture.guard("tests/t.rs"),
        refusal(&outside_message("t.rs"))
    );
}

#[test]
fn write_set_refuses_code_outside_the_globs() {
    let fixture = Fixture::new();
    task_writing(&fixture, Some("src/a.rs, tests/a*.rs"));
    set_state(fixture.root(), Phase::Green, false);
    assert_eq!(
        fixture.guard("src/lib.rs"),
        refusal(&outside_message("lib.rs"))
    );
}

#[test]
fn write_set_refusal_is_logged_as_denied() {
    let fixture = Fixture::new();
    task_writing(&fixture, Some("src/a.rs, tests/a*.rs"));
    set_state(fixture.root(), Phase::Green, false);
    fixture.guard("src/lib.rs");
    assert_eq!(
        entries(fixture.root()).last().unwrap(),
        &json!({"phase": "green", "denied": outside_message("lib.rs")})
    );
}

#[test]
fn write_set_allows_files_inside_the_globs() {
    let cases = [(Phase::Red, "tests/a1.rs"), (Phase::Green, "src/a.rs")];
    for (phase, relative) in cases {
        let fixture = Fixture::new();
        task_writing(&fixture, Some("src/a.rs, tests/a*.rs"));
        set_state(fixture.root(), phase, false);
        assert_eq!(fixture.guard(relative), Answer::default(), "{relative}");
    }
}

#[test]
fn write_set_does_not_bind_free_files() {
    let fixture = Fixture::new();
    task_writing(&fixture, Some("src/a.rs, tests/a*.rs"));
    set_state(fixture.root(), Phase::Green, false);
    assert_eq!(fixture.guard("notes/n.md"), Answer::default());
}

#[test]
fn without_writes_nothing_is_bound() {
    let fixture = Fixture::new();
    task_writing(&fixture, None);
    set_state(fixture.root(), Phase::Green, false);
    assert_eq!(fixture.guard("src/lib.rs"), Answer::default());
}

#[test]
fn without_a_remembered_task_nothing_is_bound() {
    let fixture = Fixture::new();
    set_state(fixture.root(), Phase::Green, false);
    assert_eq!(fixture.guard("src/lib.rs"), Answer::default());
}

#[test]
fn green_refusal_for_the_step_limit_logs_the_lines_it_would_reach() {
    let fixture = Fixture::new();
    set_state(fixture.root(), Phase::Green, false);
    let content = "fn lib() {}\n".repeat(20);
    let event = json!({
        "cwd": shown(fixture.root()),
        "tool_input": {
            "file_path": shown(&fixture.root().join("src/lib.rs")),
            "content": content
        }
    });
    let answer = hook("guard", &event, fixture.home(), false);
    let lines = entries(fixture.root()).last().unwrap()["lines"].as_u64();
    assert_eq!(answer.code, 2);
    assert_eq!(lines, Some(22));
    assert_eq!(
        answer.message,
        "[det] this edit would bring the phase to 22 changed lines of code and the limit is 20: make the checks pass with a smaller change"
    );
}

#[test]
fn a_refusal_outside_green_logs_no_lines() {
    let fixture = Fixture::new();
    set_state(fixture.root(), Phase::Spec, false);
    fixture.guard("src/lib.rs");
    assert!(
        entries(fixture.root())
            .last()
            .unwrap()
            .get("lines")
            .is_none()
    );
}
