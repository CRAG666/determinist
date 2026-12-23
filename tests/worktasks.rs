use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use det::config::{Config, parse};
use det::files::digest;
use det::state::{Phase, State};
use det::store::{Record, read, update};
use det::worktasks::{accept, start};
use tempfile::{TempDir, tempdir};

const CONFIG: &str = "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
     [check]\nnames = false\nparse = false\nspec = \"true\"\ntest = \"true\"\ntypes = false\n";

const NAME_RULE: &str = "a task name is made of lowercase letters, digits and -";

fn write(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn commit(dir: &Path, message: &str) {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", message]);
}

// The repository is `dir/app`. The det project is at `inside` within it.
fn repo(inside: &str) -> (TempDir, PathBuf, PathBuf) {
    let dir = tempdir().unwrap();
    let top = dir.path().join("app");
    fs::create_dir_all(&top).unwrap();
    git(&top, &["init", "-q"]);
    git(&top, &["config", "user.email", "det@example.test"]);
    git(&top, &["config", "user.name", "det"]);
    write(&top, ".gitignore", ".det/\n");
    let root = if inside.is_empty() {
        top.clone()
    } else {
        top.join(inside)
    };
    write(&root, "det.toml", CONFIG);
    write(&root, "spec/a.tla", "spec\n");
    write(&root, "tests/t.rs", "test\n");
    write(&root, "src/lib.rs", "src\n");
    commit(&top, "init");
    (dir, top, root)
}

fn checkout(top: &Path, name: &str) -> PathBuf {
    top.with_file_name(format!("app.det-{name}"))
}

fn canon(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap()
}

fn config() -> Config {
    parse(CONFIG).unwrap()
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
fn names_outside_the_rule_are_refused() {
    let (_dir, _top, root) = repo("");
    for name in ["", "Task", "a_b", "a b", "a.b", "a/b"] {
        assert_eq!(start(&root, name).unwrap_err(), NAME_RULE, "{name:?}");
    }
}

#[test]
fn letters_digits_and_hyphens_are_allowed() {
    let (_dir, _top, root) = repo("");
    for name in ["a", "0", "x-9"] {
        assert!(start(&root, name).is_ok(), "{name:?}");
    }
}

#[test]
fn checkout_sits_beside_the_repository() {
    let (_dir, top, root) = repo("");
    let made = start(&root, "t1").unwrap();
    assert_eq!(canon(&made), canon(&checkout(&top, "t1")));
}

#[test]
fn project_in_a_subdirectory_keeps_its_place_in_the_checkout() {
    let (_dir, top, root) = repo("rust");
    let made = start(&root, "t1").unwrap();
    assert_eq!(canon(&made), canon(&checkout(&top, "t1").join("rust")));
}

#[test]
fn start_creates_a_branch_for_the_task() {
    let (_dir, top, root) = repo("");
    start(&root, "t1").unwrap();
    assert!(git(&top, &["branch", "--list", "det/t1"]).contains("det/t1"));
}

#[test]
fn start_copies_the_state_and_leaves_out_four_entries() {
    let (_dir, _top, root) = repo("");
    put_state(&root);
    write(&root, ".det/log.jsonl", "{}\n");
    write(&root, ".det/verified/tests/t.rs", "test\n");
    write(&root, ".det/copies/x", "x");
    write(&root, ".det/socket", "s");
    write(&root, ".det/lock", "");
    write(&root, ".det/mutating.json", "{}");
    let made = start(&root, "t1").unwrap();
    let det = made.join(".det");
    assert_eq!(read(&made).unwrap(), read(&root).unwrap());
    assert_eq!(fs::read_to_string(det.join("log.jsonl")).unwrap(), "{}\n");
    assert_eq!(
        fs::read_to_string(det.join("verified/tests/t.rs")).unwrap(),
        "test\n"
    );
    for left_out in ["copies", "socket", "lock", "mutating.json"] {
        assert!(!det.join(left_out).exists(), "{left_out} was copied");
    }
}

#[test]
fn a_name_already_in_use_is_refused() {
    let (_dir, _top, root) = repo("");
    start(&root, "t1").unwrap();
    let err = start(&root, "t1").unwrap_err();
    assert!(!err.is_empty());
}

#[test]
fn accept_without_state_is_refused_before_anything_else() {
    let (_dir, top, root) = repo("");
    let made = start(&root, "t1").unwrap();
    write(&made, "tests/new.rs", "new\n");
    assert_eq!(
        accept(&root, &config(), "t1").unwrap_err(),
        "the project has no det state yet"
    );
    assert!(made.exists());
    assert!(git(&top, &["branch", "--list", "det/t1"]).contains("det/t1"));
}

#[test]
fn accept_refuses_uncommitted_changes_in_the_checkout() {
    let (_dir, _top, root) = repo("");
    put_state(&root);
    let made = start(&root, "t1").unwrap();
    write(&made, "tests/new.rs", "new\n");
    assert_eq!(
        accept(&root, &config(), "t1").unwrap_err(),
        "the task's checkout has changes that are not committed"
    );
    assert!(made.exists());
}

#[test]
fn clean_merge_takes_the_files_as_verified_and_removes_the_checkout() {
    let (_dir, top, root) = repo("");
    put_state(&root);
    let made = start(&root, "t1").unwrap();
    write(&made, "tests/new.rs", "new\n");
    commit(&made, "add a test");
    accept(&root, &config(), "t1").unwrap();
    assert_eq!(
        fs::read_to_string(root.join("tests/new.rs")).unwrap(),
        "new\n"
    );
    assert_eq!(
        fs::read_to_string(root.join(".det/verified/tests/new.rs")).unwrap(),
        "new\n"
    );
    let record = read(&root).unwrap().unwrap();
    assert_eq!(record.tests_digest, digest(&root, &config().tests));
    assert!(!made.exists());
    assert!(git(&top, &["branch", "--list", "det/t1"]).trim().is_empty());
}

#[test]
fn a_conflict_is_aborted_and_reported() {
    let (_dir, top, root) = repo("");
    put_state(&root);
    let made = start(&root, "t1").unwrap();
    write(&made, "src/lib.rs", "task\n");
    commit(&made, "task edit");
    write(&root, "src/lib.rs", "main\n");
    commit(&top, "main edit");
    let err = accept(&root, &config(), "t1").unwrap_err();
    assert!(
        err.starts_with("the task does not merge cleanly: "),
        "{err}"
    );
    assert_eq!(
        fs::read_to_string(root.join("src/lib.rs")).unwrap(),
        "main\n"
    );
    assert!(git(&top, &["status", "--porcelain"]).trim().is_empty());
}
