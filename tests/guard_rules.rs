use std::fs;
use std::path::Path;

use det::config::{Config, parse};
use det::files::{digest, seal};
use det::gates;
use det::hooks::{Answer, hook};
use det::state::{Event, Phase, State};
use det::store::{Record, read};
use det::verify::{globs, record_verified};
use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};

const SRC: &str = "src/lib.rs";
const OTHER: &str = "src/other.rs";
const LIMIT: &str = "this edit would bring the refactor to 4 changed lines of code and the limit is 3: refactor in smaller steps";

struct Fixture {
    dir: TempDir,
    home: TempDir,
}

impl Fixture {
    fn new() -> Fixture {
        let fixture = Fixture {
            dir: tempdir().unwrap(),
            home: tempdir().unwrap(),
        };
        let root = fixture.root();
        write(root, "det.toml", CONFIG);
        write(root, "spec/s.md", "spec\n");
        write(root, "tests/t.rs", "fn old() {}\n");
        write(root, SRC, "fn lib() {}\n");
        write(root, OTHER, "fn other() {}\n");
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

const CONFIG: &str = "spec = [\"spec/*\"]\ntests = [\"tests/*.rs\"]\nsrc = [\"src/*.rs\"]\nfree = [\"notes/*\"]\n\
    [check]\nnames = false\nparse = false\nspec = \"true\"\ntest = \"true\"\ntypes = false\n\
    [limits]\nstep_lines = 3\n";

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn config(root: &Path) -> Config {
    parse(&fs::read_to_string(root.join("det.toml")).unwrap()).unwrap()
}

fn shown(path: &Path) -> String {
    path.display().to_string()
}

fn approval(root: &Path, rel: &str, id: &str) -> String {
    format!("{}\t{id}", shown(&root.join(rel)))
}

fn set_state(root: &Path, phase: Phase, approved: Vec<String>) {
    let record = Record {
        state: State {
            phase,
            budget: 3,
            allowance: 2,
            disputed: false,
        },
        tests_digest: digest(root, &config(root).tests),
        spec_digest: None,
        dispute: None,
        disputed_digest: None,
        approved,
    };
    fs::create_dir_all(root.join(".det")).unwrap();
    fs::write(
        root.join(".det/state.json"),
        serde_json::to_string(&record).unwrap(),
    )
    .unwrap();
}

fn saved(root: &Path) -> Record {
    read(root).unwrap().unwrap()
}

fn entries(root: &Path) -> Vec<Value> {
    let text = fs::read_to_string(root.join(".det/log.jsonl")).unwrap_or_default();
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn guard_event(root: &Path, rel: &str, content: &str, id: Option<&str>) -> Value {
    let mut event = json!({
        "cwd": shown(root),
        "tool_input": {"file_path": shown(&root.join(rel)), "content": content}
    });
    if let Some(id) = id {
        event["tool_use_id"] = json!(id);
    }
    event
}

fn edited_event(root: &Path, rel: &str, id: Option<&str>) -> Value {
    let mut event = json!({
        "cwd": shown(root),
        "tool_input": {"file_path": shown(&root.join(rel))}
    });
    if let Some(id) = id {
        event["tool_use_id"] = json!(id);
    }
    event
}

fn guard(fixture: &Fixture, event: Value) -> Answer {
    hook("guard", &event, fixture.home(), false)
}

fn edited(fixture: &Fixture, event: Value) -> Answer {
    hook("edited", &event, fixture.home(), false)
}

fn sorted(mut items: Vec<String>) -> Vec<String> {
    items.sort();
    items
}

#[test]
fn b05_guard_stores_the_approval_with_the_tool_use_id() {
    let fixture = Fixture::new();
    let root = fixture.root();
    set_state(root, Phase::Green, Vec::new());
    let event = guard_event(root, SRC, "fn lib() {}\n", Some("toolu_1"));
    assert_eq!(guard(&fixture, event), Answer::default());
    assert_eq!(saved(root).approved, vec![approval(root, SRC, "toolu_1")]);
}

#[test]
fn b05_edited_consumes_only_the_approval_with_the_same_id() {
    let fixture = Fixture::new();
    let root = fixture.root();
    set_state(root, Phase::Green, vec![approval(root, SRC, "id-a")]);
    assert_eq!(
        edited(&fixture, edited_event(root, SRC, Some("id-b"))),
        Answer::default()
    );
    assert_eq!(saved(root).approved, vec![approval(root, SRC, "id-a")]);
    assert_eq!(
        edited(&fixture, edited_event(root, SRC, Some("id-a"))),
        Answer::default()
    );
    assert!(saved(root).approved.is_empty());
}

#[test]
fn b05_approval_without_an_id_is_the_path_alone() {
    let fixture = Fixture::new();
    let root = fixture.root();
    set_state(root, Phase::Green, Vec::new());
    assert_eq!(
        guard(&fixture, guard_event(root, SRC, "fn lib() {}\n", None)),
        Answer::default()
    );
    assert_eq!(saved(root).approved, vec![shown(&root.join(SRC))]);
    assert_eq!(
        edited(&fixture, edited_event(root, SRC, None)),
        Answer::default()
    );
    assert!(saved(root).approved.is_empty());
}

#[test]
fn b05_an_id_less_edit_does_not_consume_an_approval_with_an_id() {
    let fixture = Fixture::new();
    let root = fixture.root();
    set_state(root, Phase::Green, vec![approval(root, SRC, "id-a")]);
    assert_eq!(
        edited(&fixture, edited_event(root, SRC, None)),
        Answer::default()
    );
    assert_eq!(saved(root).approved, vec![approval(root, SRC, "id-a")]);
}

#[test]
fn b06_guard_drops_earlier_approvals_for_the_same_path() {
    let fixture = Fixture::new();
    let root = fixture.root();
    let stale = vec![
        approval(root, SRC, "id-1"),
        shown(&root.join(SRC)),
        approval(root, OTHER, "id-9"),
    ];
    set_state(root, Phase::Green, stale);
    assert_eq!(
        guard(
            &fixture,
            guard_event(root, SRC, "fn lib() {}\n", Some("id-3"))
        ),
        Answer::default()
    );
    assert_eq!(
        sorted(saved(root).approved),
        sorted(vec![
            approval(root, OTHER, "id-9"),
            approval(root, SRC, "id-3"),
        ])
    );
}

#[test]
fn b06_a_failed_edit_leaves_nothing_behind() {
    let fixture = Fixture::new();
    let root = fixture.root();
    set_state(root, Phase::Green, Vec::new());
    guard(
        &fixture,
        guard_event(root, SRC, "fn lib() {}\n", Some("id-1")),
    );
    guard(
        &fixture,
        guard_event(root, SRC, "fn lib() {}\n", Some("id-2")),
    );
    assert_eq!(saved(root).approved, vec![approval(root, SRC, "id-2")]);
}

#[test]
fn b06_a_phase_change_through_gates_apply_empties_approvals() {
    let fixture = Fixture::new();
    let root = fixture.root();
    set_state(root, Phase::Green, vec![approval(root, SRC, "id-1")]);
    let config = config(root);
    let moved = gates::apply(root, &config, Event::ChecksPassed, None)
        .unwrap()
        .unwrap();
    assert_eq!(moved.state.phase, Phase::Refactor);
    assert!(saved(root).approved.is_empty());
    guard(
        &fixture,
        guard_event(root, SRC, "fn lib() {}\n", Some("id-2")),
    );
    assert_eq!(saved(root).approved, vec![approval(root, SRC, "id-2")]);
}

fn refactor_with_verified_copy(fixture: &Fixture) {
    let root = fixture.root();
    record_verified(root, &config(root)).unwrap();
    set_state(root, Phase::Refactor, Vec::new());
}

#[test]
fn b07_guard_allows_an_edit_at_the_step_limit() {
    let fixture = Fixture::new();
    refactor_with_verified_copy(&fixture);
    let root = fixture.root();
    let content = "fn lib() {}\nfn a() {}\nfn b() {}\nfn c() {}\n";
    assert_eq!(
        guard(&fixture, guard_event(root, SRC, content, Some("id-1"))),
        Answer::default()
    );
}

#[test]
fn b07_guard_refuses_an_edit_over_the_step_limit() {
    let fixture = Fixture::new();
    refactor_with_verified_copy(&fixture);
    let root = fixture.root();
    let content = "fn lib() {}\nfn a() {}\nfn b() {}\nfn c() {}\nfn d() {}\n";
    assert_eq!(
        guard(&fixture, guard_event(root, SRC, content, Some("id-1"))),
        Answer {
            code: 2,
            message: format!("[det] {LIMIT}"),
        }
    );
    assert_eq!(
        entries(root).last().unwrap(),
        &json!({"phase": "refactor", "denied": LIMIT, "lines": 4})
    );
    assert!(saved(root).approved.is_empty());
}

#[test]
fn b07_counts_every_changed_line_since_the_verified_copy() {
    let fixture = Fixture::new();
    refactor_with_verified_copy(&fixture);
    let root = fixture.root();
    write(root, SRC, "fn lib() {}\nfn a() {}\nfn b() {}\n");
    seal(root, &globs(&config(root)), Some(&root.join(SRC))).unwrap();
    let three = "fn lib() {}\nfn a() {}\nfn b() {}\nfn c() {}\n";
    assert_eq!(
        guard(&fixture, guard_event(root, SRC, three, Some("id-1"))),
        Answer::default()
    );
    let four = "fn lib() {}\nfn a() {}\nfn b() {}\nfn c() {}\nfn d() {}\n";
    assert_eq!(
        guard(&fixture, guard_event(root, SRC, four, Some("id-2"))),
        Answer {
            code: 2,
            message: format!("[det] {LIMIT}"),
        }
    );
}

#[test]
fn b07_without_a_verified_copy_there_is_no_limit() {
    let fixture = Fixture::new();
    let root = fixture.root();
    set_state(root, Phase::Refactor, Vec::new());
    let content = "fn lib() {}\nfn a() {}\nfn b() {}\nfn c() {}\nfn d() {}\nfn e() {}\nfn f() {}\nfn g() {}\nfn h() {}\nfn i() {}\n";
    assert_eq!(
        guard(&fixture, guard_event(root, SRC, content, Some("id-1"))),
        Answer::default()
    );
}
