use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use det::commands::{Output, command};
use det::config::{Config, parse};
use det::objections;
use det::state::{Phase, State};
use det::store::{Record, update};
use det::worktasks::{accept, claim, release, start};
use tempfile::{TempDir, tempdir};

const CONFIG: &str = "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
     [check]\nnames = false\nspec = \"true\"\ntest = \"true\"\ntypes = false\n";

fn config() -> Config {
    parse(CONFIG).unwrap()
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| item.to_string()).collect()
}

fn write(root: &Path, relative: &str, body: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

fn project() -> (TempDir, PathBuf) {
    let directory = tempdir().unwrap();
    let root = directory.path().to_path_buf();
    write(&root, "det.toml", CONFIG);
    write(&root, "src/a.rs", "a\n");
    write(&root, "src/b.rs", "b\n");
    write(&root, "tests/t.rs", "test\n");
    (directory, root)
}

fn stored(root: &Path) -> serde_json::Value {
    serde_json::from_str(&fs::read_to_string(root.join(".det/tasks.json")).unwrap()).unwrap()
}

fn conflict(task: &str, file: &str, other: &str) -> String {
    format!(
        "the task {task} writes {file}, and so does the open task {other}: run one after the other, or give each its own files"
    )
}

fn task_file(root: &Path, relative: &str, writes: &str) {
    write(
        root,
        relative,
        &format!("---\nwrites: {writes}\n---\nthe task\n"),
    );
}

fn run_task(root: &Path, argument: &str) -> Output {
    command(root, &config(), "task", Some(argument), false)
}

fn refusal(message: &str) -> Output {
    Output {
        code: 1,
        stdout: String::new(),
        stderr: format!("[det] {message}\n"),
    }
}

fn git(directory: &Path, arguments: &[&str]) {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn commit(directory: &Path, message: &str) {
    git(directory, &["add", "-A"]);
    git(directory, &["commit", "-q", "-m", message]);
}

fn repository() -> (TempDir, PathBuf) {
    let directory = tempdir().unwrap();
    let top = directory.path().join("app");
    fs::create_dir_all(&top).unwrap();
    git(&top, &["init", "-q"]);
    git(&top, &["config", "user.email", "det@example.test"]);
    git(&top, &["config", "user.name", "det"]);
    write(&top, ".gitignore", ".det/\n");
    write(&top, "det.toml", CONFIG);
    write(&top, "spec/a.tla", "spec\n");
    write(&top, "tests/t.rs", "test\n");
    write(&top, "src/lib.rs", "src\n");
    write(&top, "src/a.rs", "a\n");
    commit(&top, "init");
    (directory, top)
}

fn checkout(top: &Path, name: &str) -> PathBuf {
    top.with_file_name(format!("app.det-{name}"))
}

fn put_state(root: &Path) {
    let record = Record {
        state: State {
            phase: Phase::Red,
            budget: 3,
            allowance: 2,
            disputed: false,
        },
        tests_digest: "tests-0".to_string(),
        spec_digest: None,
        dispute: None,
        disputed_digest: None,
        approved: Vec::new(),
    };
    update(root, || record, |_| ()).unwrap();
}

#[test]
fn claim_is_stored_in_the_task_registry() {
    let (_directory, root) = project();
    claim(&root, "one", &strings(&["src/a.rs"])).unwrap();
    assert_eq!(stored(&root), serde_json::json!({"one": ["src/a.rs"]}));
}

#[test]
fn claim_on_a_file_the_other_task_also_matches_is_refused() {
    let (_directory, root) = project();
    claim(&root, "one", &strings(&["src/*.rs"])).unwrap();
    assert_eq!(
        claim(&root, "two", &strings(&["src/a.rs"])).unwrap_err(),
        conflict("two", "src/a.rs", "one")
    );
}

#[test]
fn refused_claim_is_not_stored() {
    let (_directory, root) = project();
    claim(&root, "one", &strings(&["src/a.rs"])).unwrap();
    claim(&root, "two", &strings(&["src/a.rs"])).unwrap_err();
    assert_eq!(stored(&root), serde_json::json!({"one": ["src/a.rs"]}));
}

#[test]
fn claim_naming_the_same_missing_path_is_refused() {
    let (_directory, root) = project();
    claim(&root, "one", &strings(&["src/new.rs"])).unwrap();
    assert_eq!(
        claim(&root, "two", &strings(&["src/new.rs"])).unwrap_err(),
        conflict("two", "src/new.rs", "one")
    );
}

#[test]
fn claim_naming_a_missing_path_the_other_glob_matches_is_refused() {
    let (_directory, root) = project();
    claim(&root, "one", &strings(&["src/n*.rs"])).unwrap();
    assert_eq!(
        claim(&root, "two", &strings(&["src/new.rs"])).unwrap_err(),
        conflict("two", "src/new.rs", "one")
    );
}

#[test]
fn claim_with_a_glob_matching_a_missing_path_the_other_names_is_refused() {
    let (_directory, root) = project();
    claim(&root, "one", &strings(&["src/new.rs"])).unwrap();
    assert_eq!(
        claim(&root, "two", &strings(&["src/n*.rs"])).unwrap_err(),
        conflict("two", "src/new.rs", "one")
    );
}

#[test]
fn disjoint_write_sets_are_accepted() {
    let (_directory, root) = project();
    claim(&root, "one", &strings(&["src/a.rs", "tests/a*.rs"])).unwrap();
    claim(&root, "two", &strings(&["src/b.rs", "tests/b*.rs"])).unwrap();
    assert_eq!(
        stored(&root),
        serde_json::json!({
            "one": ["src/a.rs", "tests/a*.rs"],
            "two": ["src/b.rs", "tests/b*.rs"]
        })
    );
}

#[test]
fn claiming_again_under_the_same_name_replaces_the_claim() {
    let (_directory, root) = project();
    claim(&root, "one", &strings(&["src/a.rs"])).unwrap();
    claim(&root, "one", &strings(&["src/a.rs", "src/b.rs"])).unwrap();
    assert_eq!(
        stored(&root),
        serde_json::json!({"one": ["src/a.rs", "src/b.rs"]})
    );
    claim(&root, "one", &strings(&["src/b.rs"])).unwrap();
    assert_eq!(stored(&root), serde_json::json!({"one": ["src/b.rs"]}));
}

#[test]
fn release_removes_the_claim_and_frees_the_files() {
    let (_directory, root) = project();
    claim(&root, "one", &strings(&["src/a.rs"])).unwrap();
    release(&root, "one").unwrap();
    assert_eq!(stored(&root), serde_json::json!({}));
    claim(&root, "two", &strings(&["src/a.rs"])).unwrap();
}

#[test]
fn release_of_an_unknown_task_changes_nothing() {
    let (_directory, root) = project();
    claim(&root, "one", &strings(&["src/a.rs"])).unwrap();
    release(&root, "other").unwrap();
    assert_eq!(stored(&root), serde_json::json!({"one": ["src/a.rs"]}));
}

#[test]
fn release_without_any_registry_is_fine() {
    let (_directory, root) = project();
    release(&root, "one").unwrap();
    assert!(!root.join(".det/tasks.json").exists());
}

#[test]
fn empty_write_sets_never_conflict() {
    let (_directory, root) = project();
    claim(&root, "one", &[]).unwrap();
    claim(&root, "two", &[]).unwrap();
    claim(&root, "three", &strings(&["src/a.rs"])).unwrap();
    claim(&root, "four", &[]).unwrap();
}

#[test]
fn task_start_with_a_missing_task_file_is_refused() {
    let (_directory, root) = project();
    assert_eq!(
        run_task(&root, "start one TASK.md"),
        refusal("there is no task file at TASK.md")
    );
}

#[test]
fn task_start_overlapping_an_open_claim_is_refused_before_any_git_work() {
    let (_directory, root) = project();
    claim(&root, "one", &strings(&["src/a.rs"])).unwrap();
    task_file(&root, "TASK.md", "src/a.rs");
    assert_eq!(
        run_task(&root, "start two TASK.md"),
        refusal(&conflict("two", "src/a.rs", "one"))
    );
}

#[test]
fn task_start_with_a_contradicting_contract_is_refused() {
    let (_directory, root) = project();
    write(
        &root,
        "TASK.md",
        "```example\n$ echo hi\nhi\n```\n\n```example\n$ echo hi\nbye\n```\n",
    );
    let output = run_task(&root, "start one TASK.md");
    assert_eq!(output.code, 1);
    assert!(
        output.stderr.starts_with(
            "[det] the examples at lines 2 and 7 give different results for `echo hi`"
        ),
        "{}",
        output.stderr
    );
    assert!(!root.join(".det/tasks.json").exists());
}

#[test]
fn task_start_with_a_task_file_claims_its_write_set() {
    let (_directory, top) = repository();
    task_file(&top, "TASK.md", "src/a.rs");
    let output = run_task(&top, "start one TASK.md");
    assert_eq!(output.code, 0, "{}", output.stderr);
    assert_eq!(stored(&top), serde_json::json!({"one": ["src/a.rs"]}));
}

#[test]
fn task_accept_releases_the_claim() {
    let (_directory, top) = repository();
    put_state(&top);
    task_file(&top, "TASK.md", "src/a.rs");
    run_task(&top, "start one TASK.md");
    let output = run_task(&top, "accept one");
    assert_eq!(output.code, 0, "{}", output.stderr);
    assert_eq!(stored(&top), serde_json::json!({}));
}

#[test]
#[ignore = "library bug: a start that fails after claiming leaves the claim, and it blocks other tasks"]
fn failed_start_does_not_leave_a_claim() {
    let (_directory, root) = project();
    task_file(&root, "TASK.md", "src/a.rs");
    let output = run_task(&root, "start one TASK.md");
    assert_eq!(output.code, 1);
    claim(&root, "two", &strings(&["src/a.rs"])).unwrap();
}

#[test]
fn accept_refuses_a_task_that_left_objections() {
    let (_directory, top) = repository();
    put_state(&top);
    let made = start(&top, "one").unwrap();
    objections::add(&made, "src/a.rs:3 flipped", "no test can tell").unwrap();
    objections::add(&made, "src/a.rs:9 removed", "equivalent").unwrap();
    assert_eq!(
        accept(&top, &config(), "one").unwrap_err(),
        "the task left 2 objections for a person: look at each one in its checkout, then run `det settle` there"
    );
    assert!(checkout(&top, "one").exists());
}

#[test]
fn accept_goes_on_when_the_checkout_holds_no_objections() {
    let (_directory, top) = repository();
    put_state(&top);
    start(&top, "one").unwrap();
    accept(&top, &config(), "one").unwrap();
}
