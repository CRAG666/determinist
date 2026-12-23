use std::fs;
use std::path::Path;

use det::behaviours::{
    Baseline, baseline, collision_message, collisions, covered, missing, open, scratch,
};
use tempfile::{TempDir, tempdir};

const TASK: &str = "- B01: first\n";

fn write(root: &Path, relative: &str, body: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

fn texts(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| item.to_string()).collect()
}

fn tests() -> Vec<String> {
    texts(&["tests/*.rs"])
}

fn project(files: &[(&str, &str)]) -> TempDir {
    let directory = tempdir().unwrap();
    for (relative, body) in files {
        write(directory.path(), relative, body);
    }
    directory
}

fn is_covered(root: &Path, identifier: &str) -> bool {
    covered(root, &tests(), &texts(&[identifier])).contains(identifier)
}

fn covered_by_text(body: &str, identifier: &str) -> bool {
    let directory = project(&[("tests/t.rs", body)]);
    is_covered(directory.path(), identifier)
}

fn opened(root: &Path, task_path: &str, text: &str) -> Result<(), String> {
    open(root, &tests(), task_path, text)
}

#[test]
fn open_writes_the_baseline_with_task_numbers_and_test_digests() {
    let directory = project(&[("tests/a.rs", "fn other() {}\n")]);
    let root = directory.path();
    opened(root, "task.md", "- B01: first\n- B02: second\n").unwrap();
    assert!(root.join(".det/baseline.json").is_file());
    let stored: Baseline = baseline(root).unwrap();
    assert_eq!(stored.task, "task.md");
    assert_eq!(stored.behaviours, texts(&["B01", "B02"]));
    assert_eq!(
        stored.tests.keys().cloned().collect::<Vec<String>>(),
        texts(&["tests/a.rs"])
    );
    assert!(stored.tests.values().all(|digest| !digest.is_empty()));
}

#[test]
fn open_records_no_digest_for_a_test_file_that_does_not_exist_yet() {
    let directory = project(&[("tests/a.rs", "fn other() {}\n")]);
    let root = directory.path();
    opened(root, "task.md", TASK).unwrap();
    write(root, "tests/b.rs", "fn b01_x() {}\n");
    assert!(!baseline(root).unwrap().tests.contains_key("tests/b.rs"));
}

#[test]
fn an_old_test_file_does_not_cover_a_behaviour_after_open() {
    let directory = project(&[("tests/a.rs", "fn b01_x() {}\n")]);
    let root = directory.path();
    opened(root, "task.md", "- B02: second\n").unwrap();
    write(root, "tests/a.rs", "fn b01_x() {}\n");
    assert!(!is_covered(root, "B01"));
}

#[test]
fn a_new_test_file_covers_a_behaviour_after_open() {
    let directory = project(&[("tests/a.rs", "fn other() {}\n")]);
    let root = directory.path();
    opened(root, "task.md", TASK).unwrap();
    write(root, "tests/b.rs", "fn b01_x() {}\n");
    assert!(is_covered(root, "B01"));
}

#[test]
fn an_old_test_file_that_was_edited_covers_a_behaviour() {
    let directory = project(&[("tests/a.rs", "fn other() {}\n")]);
    let root = directory.path();
    opened(root, "task.md", TASK).unwrap();
    write(root, "tests/a.rs", "fn other() {}\nfn b01_x() {}\n");
    assert!(is_covered(root, "B01"));
}

#[test]
fn without_a_baseline_every_test_file_counts() {
    let directory = project(&[("tests/a.rs", "fn b01_x() {}\n")]);
    assert!(is_covered(directory.path(), "B01"));
}

#[test]
fn missing_counts_only_the_files_of_the_task() {
    let directory = project(&[("tests/a.rs", "fn other() {}\n")]);
    let root = directory.path();
    opened(root, "task.md", "- B01: first\n- B02: second\n").unwrap();
    write(root, "tests/b.rs", "fn b02_x() {}\n");
    assert_eq!(
        missing(root, &tests(), "- B01: first\n- B02: second\n"),
        texts(&["B01"])
    );
}

#[test]
fn open_refuses_a_number_that_an_old_test_carries() {
    let directory = project(&[("tests/a.rs", "fn b01_x() {}\n")]);
    let root = directory.path();
    let result = opened(root, "task.md", TASK);
    assert_eq!(
        result,
        Err(collision_message(&texts(&["B01 (tests/a.rs)"])))
    );
    assert!(result.unwrap_err().contains("B01 (tests/a.rs)"));
    assert!(baseline(root).is_none());
}

#[test]
fn collisions_lists_the_same_numbers_without_writing() {
    let directory = project(&[("tests/a.rs", "fn b01_x() {}\n")]);
    let root = directory.path();
    assert_eq!(
        collisions(root, &tests(), "task.md", TASK),
        texts(&["B01 (tests/a.rs)"])
    );
    assert!(!root.join(".det").exists());
}

#[test]
fn collisions_is_empty_when_no_old_test_carries_a_number() {
    let directory = project(&[("tests/a.rs", "fn other() {}\n")]);
    assert!(collisions(directory.path(), &tests(), "task.md", TASK).is_empty());
}

#[test]
fn open_on_the_same_task_keeps_the_first_baseline() {
    let directory = project(&[("tests/a.rs", "fn other() {}\n")]);
    let root = directory.path();
    opened(root, "task.md", TASK).unwrap();
    write(root, "tests/b.rs", "fn b01_x() {}\n");
    opened(root, "task.md", TASK).unwrap();
    assert!(!baseline(root).unwrap().tests.contains_key("tests/b.rs"));
    assert!(is_covered(root, "B01"));
}

#[test]
fn resuming_with_a_new_number_keeps_the_first_baseline() {
    let directory = project(&[("tests/a.rs", "fn other() {}\n")]);
    let root = directory.path();
    opened(root, "task.md", TASK).unwrap();
    write(root, "tests/b.rs", "fn b01_x() {}\n");
    opened(root, "task.md", "- B01: first\n- B02: second\n").unwrap();
    let stored = baseline(root).unwrap();
    assert!(!stored.tests.contains_key("tests/b.rs"));
    assert_eq!(stored.behaviours, texts(&["B01", "B02"]));
    assert!(is_covered(root, "B01"));
}

#[test]
fn resuming_with_a_new_number_that_an_old_test_carries_is_refused() {
    let directory = project(&[("tests/a.rs", "fn b02_x() {}\n")]);
    let root = directory.path();
    opened(root, "task.md", "- B01: first\n- B03: third\n").unwrap();
    let result = opened(root, "task.md", "- B01: first\n- B02: second\n");
    assert_eq!(
        result,
        Err(collision_message(&texts(&["B02 (tests/a.rs)"])))
    );
}

#[test]
fn open_with_another_task_path_starts_a_new_baseline() {
    let directory = project(&[("tests/a.rs", "fn other() {}\n")]);
    let root = directory.path();
    opened(root, "one.md", TASK).unwrap();
    write(root, "tests/b.rs", "fn other_too() {}\n");
    opened(root, "two.md", TASK).unwrap();
    let stored = baseline(root).unwrap();
    assert_eq!(stored.task, "two.md");
    assert!(stored.tests.contains_key("tests/b.rs"));
}

#[test]
fn open_with_a_text_that_shares_no_number_starts_a_new_baseline() {
    let directory = project(&[("tests/a.rs", "fn other() {}\n")]);
    let root = directory.path();
    opened(root, "task.md", TASK).unwrap();
    write(root, "tests/b.rs", "fn other_too() {}\n");
    opened(root, "task.md", "- B07: seventh\n").unwrap();
    let stored = baseline(root).unwrap();
    assert_eq!(stored.behaviours, texts(&["B07"]));
    assert!(stored.tests.contains_key("tests/b.rs"));
}

#[test]
fn scratch_lists_new_test_files_that_carry_no_number_of_the_task() {
    let directory = project(&[("tests/a.rs", "fn other() {}\n")]);
    let root = directory.path();
    opened(root, "task.md", TASK).unwrap();
    write(root, "tests/b.rs", "fn b01_x() {}\n");
    write(root, "tests/c.rs", "fn unrelated() {}\n");
    assert_eq!(scratch(root, &tests(), TASK), texts(&["tests/c.rs"]));
}

#[test]
fn scratch_is_empty_when_the_task_lists_no_behaviours() {
    let directory = project(&[("tests/a.rs", "fn other() {}\n")]);
    let root = directory.path();
    opened(root, "task.md", "no list here\n").unwrap();
    write(root, "tests/c.rs", "fn unrelated() {}\n");
    assert!(scratch(root, &tests(), "no list here\n").is_empty());
}

#[test]
fn scratch_is_empty_without_a_baseline() {
    let directory = project(&[("tests/c.rs", "fn unrelated() {}\n")]);
    assert!(scratch(directory.path(), &tests(), TASK).is_empty());
}

#[test]
fn the_number_in_a_function_name_counts() {
    assert!(covered_by_text("fn b01_x() {}\n", "B01"));
}

#[test]
fn each_definition_keyword_counts() {
    for line in [
        "fn b01_x() {}",
        "def b01_x():",
        "func b01_x() {",
        "function b01_x() {",
        "test('b01 x', () => {",
        "it('b01 x', () => {",
        "describe('b01 x', () => {",
    ] {
        assert!(covered_by_text(line, "B01"), "{line}");
    }
}

#[test]
fn pub_and_async_before_the_keyword_are_allowed() {
    assert!(covered_by_text("pub async fn b01_x() {}\n", "B01"));
    assert!(covered_by_text("pub fn b01_x() {}\n", "B01"));
    assert!(covered_by_text("async function b01_x() {}\n", "B01"));
}

#[test]
fn the_number_matches_without_regard_to_case() {
    assert!(covered_by_text("fn B01_x() {}\n", "B01"));
    assert!(covered_by_text("fn b01_x() {}\n", "B01"));
}

#[test]
fn the_number_may_follow_test_or_test_underscore() {
    assert!(covered_by_text("fn testb01_x() {}\n", "B01"));
    assert!(covered_by_text("fn test_b01_x() {}\n", "B01"));
}

#[test]
fn the_number_may_end_the_line() {
    assert!(covered_by_text("fn test_b01\n", "B01"));
}

#[test]
fn a_number_inside_a_string_on_a_line_that_is_not_a_definition_does_not_count() {
    assert!(!covered_by_text("let name = \"fn b01_x\";\n", "B01"));
    assert!(!covered_by_text("assert_eq!(\"b01 x\", other);\n", "B01"));
}

#[test]
fn a_longer_number_does_not_cover_a_shorter_one() {
    assert!(!covered_by_text("fn b011_x() {}\n", "B01"));
}

#[test]
fn a_number_that_follows_letters_does_not_count() {
    assert!(!covered_by_text("fn ab01_x() {}\n", "B01"));
}
