use std::fs;
use std::path::{Path, PathBuf};

use det::config::{Config, parse};
use det::files::{digest, seal};
use det::hooks::{Answer, find_root, hook};
use det::state::{Phase, State};
use det::store::{Record, read};
use det::verify::{globs, record_green_start};
use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};

const BUDGET: &str = "attempt budget spent: stop trying changes. Record the cause with `det hypothesis \"...\"` or stop and report";
const DISPUTE: &str = "green phase: only src can be edited, and t.rs is tests. If the test is wrong, run `det dispute \"<test>: <why>\"`";
const LIMIT_OVER: &str = "this edit would bring the phase to 4 changed lines of code and the limit is 3: make the checks pass with a smaller change";
const LIMIT_UNDONE: &str = "the edit brought the phase past 3 changed lines of code and was undone: make the checks pass with a smaller change";

struct Fixture {
    dir: TempDir,
    home: TempDir,
}

impl Fixture {
    fn new(test: &str, extra: &str) -> Fixture {
        let fixture = Fixture {
            dir: tempdir().unwrap(),
            home: tempdir().unwrap(),
        };
        let root = fixture.root();
        write(root, "det.toml", &config_text(test, extra));
        write(root, "spec/s.md", "spec\n");
        write(root, "tests/t.rs", "fn old() {}\n");
        write(root, "src/lib.rs", "fn lib() {}\n");
        write(root, "notes/n.txt", "note\n");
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

fn config_text(test: &str, extra: &str) -> String {
    format!(
        "spec = [\"spec/*\"]\ntests = [\"tests/*.rs\"]\nsrc = [\"src/*.rs\"]\nfree = [\"notes/*\"]\n\
         [check]\nnames = false\nspec = \"true\"\ntest = \"{test}\"\ntypes = false\n\
         [limits]\nstep_lines = 3\n{extra}"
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

fn set_state(root: &Path, phase: Phase, budget: u32, approved: &[PathBuf]) {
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
        approved: approved.iter().map(|path| shown(path)).collect(),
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
    match fs::read_to_string(root.join(".det/log.jsonl")) {
        Ok(text) => text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect(),
        Err(_) => Vec::new(),
    }
}

fn sealed(root: &Path, rel: &str) -> String {
    fs::read_to_string(root.join(".det/sealed").join(rel)).unwrap()
}

fn shown(path: &Path) -> String {
    path.display().to_string()
}

fn edit_event(cwd: &Path, file: &Path, content: &str) -> Value {
    json!({
        "cwd": shown(cwd),
        "tool_input": {"file_path": shown(file), "content": content}
    })
}

fn shell_event(cwd: &Path) -> Value {
    json!({"cwd": shown(cwd)})
}

fn stop_event(cwd: &Path, active: bool) -> Value {
    json!({"cwd": shown(cwd), "stop_hook_active": active})
}

fn ask(fixture: &Fixture, name: &str, event: Value, orchestrated: bool) -> Answer {
    hook(name, &event, fixture.home(), orchestrated)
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

fn restored(paths: &str) -> String {
    format!(
        "{paths} changed outside the edit tools and was restored: change spec, tests and code only with the edit tools, following the phases"
    )
}

// find_root

#[test]
fn find_root_is_the_start_when_it_holds_det_toml() {
    let fixture = Fixture::new("true", "");
    assert_eq!(
        find_root(fixture.root()),
        Some(fixture.root().to_path_buf())
    );
}

#[test]
fn find_root_climbs_to_the_nearest_ancestor() {
    let fixture = Fixture::new("true", "");
    let deep = fixture.root().join("src/nested/deeper");
    fs::create_dir_all(&deep).unwrap();
    assert_eq!(find_root(&deep), Some(fixture.root().to_path_buf()));
}

#[test]
fn find_root_prefers_the_nearest_project() {
    let fixture = Fixture::new("true", "");
    write(fixture.root(), "inner/det.toml", "");
    let inside = fixture.root().join("inner/src");
    fs::create_dir_all(&inside).unwrap();
    assert_eq!(find_root(&inside), Some(fixture.root().join("inner")));
}

#[test]
fn find_root_is_none_without_det_toml() {
    let dir = tempdir().unwrap();
    assert_eq!(find_root(dir.path()), None);
}

// guard: project membership

#[test]
fn guard_refuses_a_file_outside_the_project_and_logs_it() {
    let fixture = Fixture::new("true", "");
    let outside = tempdir().unwrap();
    let file = outside.path().join("x.rs");
    let reason = format!(
        "{} is outside the project: work inside it, following the phases",
        shown(&file)
    );
    let event = edit_event(fixture.root(), &file, "x");
    assert_eq!(ask(&fixture, "guard", event, false), refused(&reason));
    assert_eq!(
        entries(fixture.root()),
        vec![json!({"phase": "spec", "denied": reason})]
    );
}

#[test]
fn guard_lets_a_file_under_home_claude_through_outside_the_project() {
    let fixture = Fixture::new("true", "");
    let file = fixture.home().join(".claude/settings.json");
    let event = edit_event(fixture.root(), &file, "{}");
    assert_eq!(ask(&fixture, "guard", event, false), go_on());
}

#[test]
fn guard_lets_a_file_through_when_neither_side_is_a_project() {
    let fixture = Fixture::new("true", "");
    let outside = tempdir().unwrap();
    let file = outside.path().join("x.rs");
    let event = edit_event(outside.path(), &file, "x");
    assert_eq!(ask(&fixture, "guard", event, false), go_on());
}

// guard: undoing shell writes first

#[test]
fn guard_restores_a_test_changed_behind_the_hooks_and_refuses() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    write(root, "tests/t.rs", "fn changed() {}\n");
    set_state(root, Phase::Red, 3, &[]);
    let event = edit_event(root, &root.join("src/lib.rs"), "x");
    assert_eq!(
        ask(&fixture, "guard", event, false),
        refused(&restored("tests/t.rs"))
    );
    assert_eq!(sealed(root, "tests/t.rs"), "fn old() {}\n");
    assert_eq!(
        fs::read_to_string(root.join("tests/t.rs")).unwrap(),
        "fn old() {}\n"
    );
    assert_eq!(
        fs::read_to_string(root.join(".det/rejected/tests/t.rs.rejected")).unwrap(),
        "fn changed() {}\n"
    );
    assert_eq!(
        entries(root),
        vec![json!({"phase": "red", "restored": ["tests/t.rs"]})]
    );
}

#[test]
fn restore_names_every_changed_path_in_order() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    write(root, "tests/t.rs", "fn changed() {}\n");
    write(root, "src/lib.rs", "fn changed() {}\n");
    set_state(root, Phase::Red, 3, &[]);
    let event = edit_event(root, &root.join("spec/s.md"), "x");
    assert_eq!(
        ask(&fixture, "guard", event, false),
        refused(&restored("src/lib.rs, tests/t.rs"))
    );
}

#[test]
fn restore_removes_a_new_guarded_file() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    write(root, "tests/new.rs", "fn new() {}\n");
    set_state(root, Phase::Red, 3, &[]);
    let event = edit_event(root, &root.join("src/lib.rs"), "x");
    assert_eq!(
        ask(&fixture, "guard", event, false),
        refused(&restored("tests/new.rs"))
    );
    assert!(!root.join("tests/new.rs").exists());
}

// guard: phase rules

#[test]
fn guard_refuses_src_in_the_spec_phase_and_approves_nothing() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    set_state(root, Phase::Spec, 3, &[]);
    let event = edit_event(root, &root.join("src/lib.rs"), "x");
    let reason = "spec phase: only spec can be edited, and lib.rs is src";
    assert_eq!(ask(&fixture, "guard", event, false), refused(reason));
    assert!(saved(root).approved.is_empty());
    assert_eq!(
        entries(root),
        vec![json!({"phase": "spec", "denied": reason})]
    );
}

#[test]
fn guard_refuses_src_in_the_red_phase() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    set_state(root, Phase::Red, 3, &[]);
    let event = edit_event(root, &root.join("src/lib.rs"), "x");
    assert_eq!(
        ask(&fixture, "guard", event, false),
        refused("red phase: only tests can be edited, and lib.rs is src")
    );
}

#[test]
fn guard_approves_a_test_edit_in_the_red_phase() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    set_state(root, Phase::Red, 3, &[]);
    let file = root.join("tests/t.rs");
    let event = edit_event(root, &file, "fn new() {}\n");
    assert_eq!(ask(&fixture, "guard", event, false), go_on());
    assert_eq!(saved(root).approved, vec![shown(&file)]);
}

#[test]
fn guard_refuses_a_test_edit_in_green_with_the_dispute_hint() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    set_state(root, Phase::Green, 3, &[]);
    let event = edit_event(root, &root.join("tests/t.rs"), "fn new() {}\n");
    assert_eq!(ask(&fixture, "guard", event, false), refused(DISPUTE));
}

#[test]
fn guard_refactor_allows_src_and_tests_but_not_spec() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    record_green_start(root, &config(root)).unwrap();
    set_state(root, Phase::Refactor, 3, &[]);
    let tests = edit_event(root, &root.join("tests/t.rs"), "fn new() {}\n");
    assert_eq!(ask(&fixture, "guard", tests, false), go_on());
    let spec = edit_event(root, &root.join("spec/s.md"), "spec\n");
    assert_eq!(
        ask(&fixture, "guard", spec, false),
        refused("refactor phase: only src or tests can be edited, and s.md is spec")
    );
}

#[test]
fn guard_refuses_det_rules_in_every_phase() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    set_state(root, Phase::Spec, 3, &[]);
    let event = edit_event(root, &root.join("det.toml"), "x");
    assert_eq!(
        ask(&fixture, "guard", event, false),
        refused("det rules cannot be edited")
    );
}

#[test]
fn guard_refuses_a_file_that_matches_no_glob() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    set_state(root, Phase::Red, 3, &[]);
    let event = edit_event(root, &root.join("readme.md"), "x");
    assert_eq!(
        ask(&fixture, "guard", event, false),
        refused(
            "readme.md matches no glob in det.toml and cannot be edited: a person lists it under spec, tests, src or free"
        )
    );
}

#[test]
fn guard_allows_a_free_file_with_no_budget_and_approves_it() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    set_state(root, Phase::Green, 0, &[]);
    let file = root.join("notes/n.txt");
    let event = edit_event(root, &file, "changed\n");
    assert_eq!(ask(&fixture, "guard", event, false), go_on());
    assert_eq!(saved(root).approved, vec![shown(&file)]);
}

// guard: budget and line limit

#[test]
fn guard_refuses_an_edit_with_no_budget_left() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    record_green_start(root, &config(root)).unwrap();
    set_state(root, Phase::Green, 0, &[]);
    let event = edit_event(root, &root.join("src/lib.rs"), "fn lib() {}\n");
    assert_eq!(ask(&fixture, "guard", event, false), refused(BUDGET));
}

#[test]
fn guard_allows_an_edit_with_one_attempt_left() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    record_green_start(root, &config(root)).unwrap();
    set_state(root, Phase::Green, 1, &[]);
    let file = root.join("src/lib.rs");
    let event = edit_event(root, &file, "fn lib() {}\nx\ny\nz\n");
    assert_eq!(ask(&fixture, "guard", event, false), go_on());
    assert_eq!(saved(root).approved, vec![shown(&file)]);
}

#[test]
fn guard_allows_green_edit_at_the_line_limit() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    record_green_start(root, &config(root)).unwrap();
    set_state(root, Phase::Green, 3, &[]);
    let event = edit_event(root, &root.join("src/lib.rs"), "fn lib() {}\nx\ny\nz\n");
    assert_eq!(ask(&fixture, "guard", event, false), go_on());
}

#[test]
fn guard_refuses_green_edit_one_line_over_the_limit() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    record_green_start(root, &config(root)).unwrap();
    set_state(root, Phase::Green, 3, &[]);
    let event = edit_event(root, &root.join("src/lib.rs"), "fn lib() {}\nx\ny\nz\nw\n");
    assert_eq!(ask(&fixture, "guard", event, false), refused(LIMIT_OVER));
    assert!(saved(root).approved.is_empty());
}

#[test]
fn guard_counts_the_proposed_text_of_an_old_string_edit() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    record_green_start(root, &config(root)).unwrap();
    set_state(root, Phase::Green, 3, &[]);
    let event = json!({
        "cwd": shown(root),
        "tool_input": {
            "file_path": shown(&root.join("src/lib.rs")),
            "old_string": "fn lib() {}",
            "new_string": "fn lib() {}\nx\ny\nz\nw",
            "replace_all": false
        }
    });
    assert_eq!(ask(&fixture, "guard", event, false), refused(LIMIT_OVER));
}

#[test]
fn guard_changes_nothing_when_the_old_string_is_absent() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    record_green_start(root, &config(root)).unwrap();
    set_state(root, Phase::Green, 3, &[]);
    let event = json!({
        "cwd": shown(root),
        "tool_input": {
            "file_path": shown(&root.join("src/lib.rs")),
            "old_string": "not in the file",
            "new_string": "fn lib() {}\nx\ny\nz\nw",
            "replace_all": false
        }
    });
    assert_eq!(ask(&fixture, "guard", event, false), go_on());
    assert_eq!(saved(root).approved, vec![shown(&root.join("src/lib.rs"))]);
}

#[test]
fn guard_replaces_every_occurrence_only_with_replace_all() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    write(root, "src/lib.rs", "a\na\na\na\n");
    seal(root, &globs(&config(root)), None).unwrap();
    record_green_start(root, &config(root)).unwrap();
    set_state(root, Phase::Green, 3, &[]);
    let event = json!({
        "cwd": shown(root),
        "tool_input": {
            "file_path": shown(&root.join("src/lib.rs")),
            "old_string": "a",
            "new_string": "b",
            "replace_all": true
        }
    });
    assert_eq!(ask(&fixture, "guard", event, false), refused(LIMIT_OVER));
    assert!(saved(root).approved.is_empty());
}

// edited

#[test]
fn edited_ignores_a_file_outside_any_project() {
    let fixture = Fixture::new("true", "");
    let outside = tempdir().unwrap();
    let file = outside.path().join("x.rs");
    write(outside.path(), "x.rs", "x\n");
    let event = edit_event(fixture.root(), &file, "x\n");
    assert_eq!(ask(&fixture, "edited", event, false), go_on());
}

#[test]
fn edited_ignores_a_file_that_was_not_approved() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    set_state(root, Phase::Red, 3, &[]);
    write(root, "tests/t.rs", "fn new() {}\n");
    let event = edit_event(root, &root.join("tests/t.rs"), "fn new() {}\n");
    assert_eq!(ask(&fixture, "edited", event, false), go_on());
    assert_eq!(sealed(root, "tests/t.rs"), "fn old() {}\n");
}

#[test]
fn edited_seals_an_approved_test_and_consumes_the_approval() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    let file = root.join("tests/t.rs");
    set_state(root, Phase::Red, 3, std::slice::from_ref(&file));
    write(root, "tests/t.rs", "fn new() {}\n");
    let event = edit_event(root, &file, "fn new() {}\n");
    assert_eq!(ask(&fixture, "edited", event, false), go_on());
    assert_eq!(sealed(root, "tests/t.rs"), "fn new() {}\n");
    assert!(saved(root).approved.is_empty());
}

#[test]
fn edited_removes_only_one_occurrence_of_the_approval() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    let file = root.join("tests/t.rs");
    set_state(root, Phase::Red, 3, &[file.clone(), file.clone()]);
    write(root, "tests/t.rs", "fn new() {}\n");
    let event = edit_event(root, &file, "fn new() {}\n");
    assert_eq!(ask(&fixture, "edited", event, false), go_on());
    assert_eq!(saved(root).approved, vec![shown(&file)]);
}

#[test]
fn edited_does_not_seal_a_free_file() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    let file = root.join("notes/n.txt");
    set_state(root, Phase::Red, 3, std::slice::from_ref(&file));
    write(root, "notes/n.txt", "changed\n");
    let event = edit_event(root, &file, "changed\n");
    assert_eq!(ask(&fixture, "edited", event, false), go_on());
    assert!(!root.join(".det/sealed/notes/n.txt").exists());
}

#[test]
fn edited_does_not_seal_again_once_the_approval_is_consumed() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    let file = root.join("tests/t.rs");
    set_state(root, Phase::Red, 3, std::slice::from_ref(&file));
    write(root, "tests/t.rs", "fn first() {}\n");
    assert_eq!(
        ask(&fixture, "edited", edit_event(root, &file, ""), false),
        go_on()
    );
    write(root, "tests/t.rs", "fn second() {}\n");
    assert_eq!(
        ask(&fixture, "edited", edit_event(root, &file, ""), false),
        go_on()
    );
    assert_eq!(sealed(root, "tests/t.rs"), "fn first() {}\n");
}

#[test]
fn edited_keeps_a_green_edit_at_the_line_limit() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    let file = root.join("src/lib.rs");
    record_green_start(root, &config(root)).unwrap();
    set_state(root, Phase::Green, 3, std::slice::from_ref(&file));
    write(root, "src/lib.rs", "fn lib() {}\nx\ny\nz\n");
    let event = edit_event(root, &file, "");
    assert_eq!(ask(&fixture, "edited", event, false), go_on());
    assert_eq!(sealed(root, "src/lib.rs"), "fn lib() {}\nx\ny\nz\n");
}

#[test]
fn edited_undoes_a_green_edit_over_the_line_limit() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    let file = root.join("src/lib.rs");
    record_green_start(root, &config(root)).unwrap();
    set_state(root, Phase::Green, 3, std::slice::from_ref(&file));
    write(root, "src/lib.rs", "fn lib() {}\nx\ny\nz\nw\n");
    let event = edit_event(root, &file, "");
    assert_eq!(ask(&fixture, "edited", event, false), refused(LIMIT_UNDONE));
    assert_eq!(fs::read_to_string(&file).unwrap(), "fn lib() {}\n");
}

#[test]
fn edited_with_an_invalid_config_is_code_1() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    let file = root.join("tests/t.rs");
    set_state(root, Phase::Red, 3, std::slice::from_ref(&file));
    write(root, "det.toml", "spec = [");
    let err = parse("spec = [").unwrap_err();
    let event = edit_event(root, &file, "");
    assert_eq!(
        ask(&fixture, "edited", event, false),
        Answer {
            code: 1,
            message: err
        }
    );
}

// shell

#[test]
fn shell_restores_a_changed_test_and_refuses() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    write(root, "tests/t.rs", "fn changed() {}\n");
    set_state(root, Phase::Red, 3, &[]);
    assert_eq!(
        ask(&fixture, "shell", shell_event(root), false),
        refused(&restored("tests/t.rs"))
    );
    assert_eq!(
        fs::read_to_string(root.join("tests/t.rs")).unwrap(),
        "fn old() {}\n"
    );
}

#[test]
fn shell_keeps_changes_while_the_mutating_marker_exists() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    write(root, "tests/t.rs", "fn changed() {}\n");
    write(root, ".det/mutating.json", "{}");
    assert_eq!(ask(&fixture, "shell", shell_event(root), false), go_on());
    assert_eq!(
        fs::read_to_string(root.join("tests/t.rs")).unwrap(),
        "fn changed() {}\n"
    );
}

#[test]
fn shell_in_a_clean_project_goes_on_and_logs_nothing() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    assert_eq!(ask(&fixture, "shell", shell_event(root), false), go_on());
    assert!(entries(root).is_empty());
}

#[test]
fn shell_outside_a_project_goes_on() {
    let fixture = Fixture::new("true", "");
    let outside = tempdir().unwrap();
    assert_eq!(
        ask(&fixture, "shell", shell_event(outside.path()), false),
        go_on()
    );
}

#[test]
fn shell_with_an_invalid_config_is_code_1() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    write(root, "det.toml", "spec = [");
    let err = parse("spec = [").unwrap_err();
    assert_eq!(
        ask(&fixture, "shell", shell_event(root), false),
        Answer {
            code: 1,
            message: err
        }
    );
}

// prompt

#[test]
fn prompt_seals_guarded_files_when_not_orchestrated() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    write(root, "tests/t.rs", "fn changed() {}\n");
    assert_eq!(ask(&fixture, "prompt", shell_event(root), false), go_on());
    assert_eq!(sealed(root, "tests/t.rs"), "fn changed() {}\n");
    assert_eq!(ask(&fixture, "shell", shell_event(root), false), go_on());
    assert_eq!(
        fs::read_to_string(root.join("tests/t.rs")).unwrap(),
        "fn changed() {}\n"
    );
}

#[test]
fn prompt_leaves_changes_unsealed_when_orchestrated() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    write(root, "tests/t.rs", "fn changed() {}\n");
    assert_eq!(ask(&fixture, "prompt", shell_event(root), true), go_on());
    assert_eq!(sealed(root, "tests/t.rs"), "fn old() {}\n");
    set_state(root, Phase::Red, 3, &[]);
    assert_eq!(
        ask(&fixture, "shell", shell_event(root), false),
        refused(&restored("tests/t.rs"))
    );
}

#[test]
fn prompt_outside_a_project_goes_on() {
    let fixture = Fixture::new("true", "");
    let outside = tempdir().unwrap();
    assert_eq!(
        ask(&fixture, "prompt", shell_event(outside.path()), false),
        go_on()
    );
}

// stop: orchestrated

#[test]
fn stop_undoes_shell_writes_before_anything_else() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    write(root, "tests/t.rs", "fn changed() {}\n");
    set_state(root, Phase::Red, 3, &[]);
    assert_eq!(
        ask(&fixture, "stop", stop_event(root, false), true),
        refused(&restored("tests/t.rs"))
    );
}

#[test]
fn stop_orchestrated_in_red_goes_on_without_judging() {
    let fixture = Fixture::new("false", "");
    let root = fixture.root();
    set_state(root, Phase::Red, 3, &[]);
    assert_eq!(
        ask(&fixture, "stop", stop_event(root, false), true),
        go_on()
    );
    assert_eq!(saved(root).state.budget, 3);
    assert!(entries(root).is_empty());
}

#[test]
fn stop_orchestrated_with_no_budget_goes_on_without_judging() {
    let fixture = Fixture::new("false", "");
    let root = fixture.root();
    set_state(root, Phase::Green, 0, &[]);
    assert_eq!(
        ask(&fixture, "stop", stop_event(root, false), true),
        go_on()
    );
    assert_eq!(saved(root).state.budget, 0);
}

#[test]
fn stop_orchestrated_failed_gate_spends_an_attempt_and_refuses() {
    let fixture = Fixture::new("false", "");
    let root = fixture.root();
    set_state(root, Phase::Green, 3, &[]);
    assert_eq!(
        ask(&fixture, "stop", stop_event(root, false), true),
        refused("the checks fail: the green phase is not complete, keep working on it")
    );
    assert_eq!(saved(root).state.budget, 2);
}

#[test]
fn stop_orchestrated_passing_gate_goes_on_and_spends_nothing() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    set_state(root, Phase::Green, 3, &[]);
    assert_eq!(
        ask(&fixture, "stop", stop_event(root, false), true),
        go_on()
    );
    assert_eq!(saved(root).state.budget, 3);
}

#[test]
fn stop_orchestrated_version_mismatch_is_code_1() {
    let fixture = Fixture::new("true", "[versions]\n\"echo 1\" = \"2\"\n");
    let root = fixture.root();
    set_state(root, Phase::Green, 3, &[]);
    assert_eq!(
        ask(&fixture, "stop", stop_event(root, false), true),
        Answer {
            code: 1,
            message: "`echo 1` prints `1` and det.toml pins `2`".to_string(),
        }
    );
    assert_eq!(saved(root).state.budget, 3);
}

// stop: not orchestrated

#[test]
fn stop_alone_in_green_refuses_an_open_cycle() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    set_state(root, Phase::Green, 3, &[]);
    assert_eq!(
        ask(&fixture, "stop", stop_event(root, false), false),
        refused("cycle left open in the green phase: close it with `det next`")
    );
}

#[test]
fn stop_alone_in_refactor_refuses_an_open_cycle() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    set_state(root, Phase::Refactor, 2, &[]);
    assert_eq!(
        ask(&fixture, "stop", stop_event(root, false), false),
        refused("cycle left open in the refactor phase: close it with `det next`")
    );
}

#[test]
fn stop_alone_refuses_an_open_cycle_with_one_attempt_left() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    set_state(root, Phase::Green, 1, &[]);
    assert_eq!(
        ask(&fixture, "stop", stop_event(root, false), false),
        refused("cycle left open in the green phase: close it with `det next`")
    );
}

#[test]
fn stop_alone_with_stop_hook_active_goes_on() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    set_state(root, Phase::Green, 3, &[]);
    assert_eq!(
        ask(&fixture, "stop", stop_event(root, true), false),
        go_on()
    );
}

#[test]
fn stop_alone_in_spec_or_red_or_with_no_budget_goes_on() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    for (phase, budget) in [(Phase::Spec, 3), (Phase::Red, 3), (Phase::Green, 0)] {
        set_state(root, phase, budget, &[]);
        assert_eq!(
            ask(&fixture, "stop", stop_event(root, false), false),
            go_on(),
            "{phase:?} with budget {budget}"
        );
    }
}

#[test]
fn stop_outside_a_project_goes_on() {
    let fixture = Fixture::new("true", "");
    let outside = tempdir().unwrap();
    assert_eq!(
        ask(&fixture, "stop", stop_event(outside.path(), false), false),
        go_on()
    );
}

#[test]
fn stop_with_an_invalid_config_is_code_1() {
    let fixture = Fixture::new("true", "");
    let root = fixture.root();
    write(root, "det.toml", "spec = [");
    let err = parse("spec = [").unwrap_err();
    assert_eq!(
        ask(&fixture, "stop", stop_event(root, false), false),
        Answer {
            code: 1,
            message: err
        }
    );
}

// unknown hooks

#[test]
fn unknown_hook_name_is_code_1() {
    let fixture = Fixture::new("true", "");
    assert_eq!(
        ask(&fixture, "nope", json!({}), false),
        Answer {
            code: 1,
            message: "[det] unknown hook: nope".to_string(),
        }
    );
}
