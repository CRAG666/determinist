use std::fs;
use std::path::Path;

use det::config::{Config, parse};
use det::files::{digest, seal};
use det::hooks::{Answer, hook};
use det::state::{Phase, State};
use det::store::{Record, read};
use det::verify::{globs, record_green_start};
use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};

struct Fixture {
    dir: TempDir,
    home: TempDir,
}

impl Fixture {
    fn new(test: &str) -> Fixture {
        let fixture = Fixture {
            dir: tempdir().unwrap(),
            home: tempdir().unwrap(),
        };
        let root = fixture.root();
        write(root, "det.toml", &config_text(test));
        write(root, "spec/s.md", "spec\n");
        write(root, "tests/t.rs", "fn old() {}\n");
        write(root, "src/lib.rs", "fn lib() {}\n");
        seal(root, &globs(&config(root)), None).unwrap();
        fixture
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn home(&self) -> &Path {
        self.home.path()
    }
}

fn config_text(test: &str) -> String {
    format!(
        "spec = [\"spec/*\"]\ntests = [\"tests/*.rs\"]\nsrc = [\"src/*.rs\"]\n\
         [check]\nnames = false\nparse = false\nspec = \"true\"\ntest = \"{test}\"\ntypes = false\n\
         [limits]\nstep_lines = 3\n"
    )
}

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn config(root: &Path) -> Config {
    parse(&fs::read_to_string(root.join("det.toml")).unwrap()).unwrap()
}

fn set_state(root: &Path, phase: Phase, budget: u32) {
    let record = Record {
        state: State {
            phase,
            budget,
            allowance: 2,
            disputed: false,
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

fn budget(root: &Path) -> u32 {
    read(root).unwrap().unwrap().state.budget
}

fn entries(root: &Path) -> Vec<Value> {
    match fs::read_to_string(root.join(".det/log.jsonl")) {
        Ok(text) => text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect(),
        Err(_) => Vec::new(),
    }
}

fn stop_event(cwd: &Path, active: bool) -> Value {
    json!({"cwd": cwd.display().to_string(), "stop_hook_active": active})
}

fn stop(fixture: &Fixture, event: Value, orchestrated: bool) -> Answer {
    hook("stop", &event, fixture.home(), orchestrated)
}

fn refused(reason: &str) -> Answer {
    Answer {
        code: 2,
        message: format!("[det] {reason}"),
    }
}

fn go_on() -> Answer {
    Answer::default()
}

#[test]
fn stop_orchestrated_failed_gate_in_refactor_spends_an_attempt_and_refuses() {
    let fixture = Fixture::new("false");
    let root = fixture.root();
    set_state(root, Phase::Refactor, 3);
    assert_eq!(
        stop(&fixture, stop_event(root, false), true),
        refused("the checks fail: the refactor phase is not complete, keep working on it")
    );
    assert_eq!(budget(root), 2);
}

#[test]
fn stop_orchestrated_last_attempt_in_refactor_is_spent_on_a_failed_gate() {
    let fixture = Fixture::new("false");
    let root = fixture.root();
    set_state(root, Phase::Refactor, 1);
    assert_eq!(
        stop(&fixture, stop_event(root, false), true),
        refused("the checks fail: the refactor phase is not complete, keep working on it")
    );
    assert_eq!(budget(root), 0);
}

#[test]
fn stop_orchestrated_in_refactor_with_no_budget_goes_on_without_judging() {
    let fixture = Fixture::new("false");
    let root = fixture.root();
    set_state(root, Phase::Refactor, 0);
    assert_eq!(stop(&fixture, stop_event(root, false), true), go_on());
    assert_eq!(budget(root), 0);
    assert!(entries(root).is_empty());
}

#[test]
fn stop_alone_in_refactor_with_no_budget_goes_on() {
    let fixture = Fixture::new("true");
    let root = fixture.root();
    record_green_start(root, &config(root)).unwrap();
    set_state(root, Phase::Refactor, 0);
    assert_eq!(stop(&fixture, stop_event(root, false), false), go_on());
}

#[test]
fn stop_alone_in_refactor_with_stop_hook_active_goes_on() {
    let fixture = Fixture::new("true");
    let root = fixture.root();
    set_state(root, Phase::Refactor, 2);
    assert_eq!(stop(&fixture, stop_event(root, true), false), go_on());
}
