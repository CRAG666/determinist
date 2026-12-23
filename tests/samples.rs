use std::fs;
use std::path::Path;

use det::commands::{command, contract_fault};
use det::config::{Config, parse};
use det::examples::{parse as parse_examples, samples};
use tempfile::{TempDir, tempdir};

const CONFIG: &str = "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
     [check]\nnames = false\nparse = false\nspec = \"true\"\ntest = \"true\"\ntypes = false\n";

fn config() -> Config {
    parse(CONFIG).unwrap()
}

fn project() -> TempDir {
    tempdir().unwrap()
}

fn write(root: &Path, relative: &str, body: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

#[test]
fn a_sample_block_is_parsed_like_an_example_block() {
    let task = "text\n```sample\n$ echo hi\nhi\n$ exit 3\n[exit 3]\n```\n";
    let found = samples(task);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].command, "echo hi");
    assert_eq!(found[0].output, "hi\n");
    assert_eq!(found[0].code, 0);
    assert_eq!(found[0].line, 3);
    assert_eq!(found[1].command, "exit 3");
    assert_eq!(found[1].output, "");
    assert_eq!(found[1].code, 3);
}

#[test]
fn the_same_block_gives_the_same_examples_under_either_opening() {
    let body = "$ echo hi\nhi\n[exit 0]\n$ false\n[exit 1]\n```\n";
    let as_example = parse_examples(&format!("```example\n{body}"));
    let as_sample = samples(&format!("```sample\n{body}"));
    assert_eq!(as_example, as_sample);
    assert_eq!(as_sample.len(), 2);
}

#[test]
fn parse_does_not_return_sample_blocks() {
    assert!(parse_examples("```sample\n$ echo hi\nhi\n```\n").is_empty());
}

#[test]
fn samples_does_not_return_example_blocks() {
    assert!(samples("```example\n$ echo hi\nhi\n```\n").is_empty());
}

#[test]
fn a_fence_that_is_not_exactly_sample_opens_nothing() {
    assert!(samples("```samples\n$ echo hi\nhi\n```\n").is_empty());
    assert!(samples(" ```sample\n$ echo hi\nhi\n```\n").is_empty());
}

#[test]
fn both_kinds_in_one_text_are_kept_apart() {
    let task = "```example\n$ echo a\na\n```\n```sample\n$ echo b\nb\n```\n";
    assert_eq!(parse_examples(task).len(), 1);
    assert_eq!(parse_examples(task)[0].command, "echo a");
    assert_eq!(samples(task).len(), 1);
    assert_eq!(samples(task)[0].command, "echo b");
}

#[test]
fn a_clean_contract_has_no_fault() {
    let directory = project();
    let task = "- B01: first\n```example\n$ echo a\na\n```\n```sample\n$ echo b\nb\n```\n";
    assert_eq!(
        contract_fault(directory.path(), &config(), "task.md", task),
        None
    );
}

#[test]
fn two_examples_that_disagree_are_a_fault() {
    let directory = project();
    let task = "```example\n$ echo a\na\n```\n```example\n$ echo a\nb\n```\n";
    let fault = contract_fault(directory.path(), &config(), "task.md", task).unwrap();
    assert_eq!(
        fault,
        "the examples at lines 2 and 6 give different results for `echo a`"
    );
}

#[test]
fn a_sample_that_prints_something_else_is_a_fault() {
    let directory = project();
    let task = "```sample\n$ echo real\nclaimed\n```\n";
    let fault = contract_fault(directory.path(), &config(), "task.md", task).unwrap();
    assert!(
        fault.starts_with("a sample in the contract does not hold – "),
        "{fault}"
    );
    assert!(fault.contains("real"), "{fault}");
    assert!(fault.contains("claimed"), "{fault}");
}

#[test]
fn a_sample_that_exits_differently_is_a_fault() {
    let directory = project();
    let task = "```sample\n$ false\n[exit 0]\n```\n";
    let fault = contract_fault(directory.path(), &config(), "task.md", task).unwrap();
    assert!(
        fault.starts_with("a sample in the contract does not hold – "),
        "{fault}"
    );
    assert!(fault.contains("exited with 1"), "{fault}");
}

#[test]
fn an_example_that_does_not_hold_is_not_a_fault_before_the_work() {
    let directory = project();
    let task = "```example\n$ echo real\nclaimed\n```\n";
    assert_eq!(
        contract_fault(directory.path(), &config(), "task.md", task),
        None
    );
}

#[test]
fn a_number_carried_by_an_old_test_is_a_fault_with_the_collision_message() {
    let directory = project();
    let root = directory.path();
    write(root, "tests/a.rs", "fn b01_x() {}\n");
    let fault = contract_fault(root, &config(), "task.md", "- B01: first\n").unwrap();
    assert!(
        fault
            .starts_with("these behaviour numbers are already carried by a test: B01 (tests/a.rs)"),
        "{fault}"
    );
}

#[test]
fn task_check_reports_the_counts() {
    let directory = project();
    let root = directory.path();
    write(
        root,
        "task.md",
        "- B01: first\n- B02: second\n```example\n$ echo a\na\n```\n```sample\n$ echo b\nb\n```\n```sample\n$ echo c\nc\n```\n",
    );
    let output = command(root, &config(), "task", Some("check task.md"), false);
    assert_eq!(output.code, 0);
    assert_eq!(output.stderr, "");
    assert_eq!(
        output.stdout,
        "[det] task task.md: 2 numbered behaviours, 1 examples, 2 samples that hold\n"
    );
}

#[test]
fn task_check_refuses_a_sample_that_does_not_hold() {
    let directory = project();
    let root = directory.path();
    write(root, "task.md", "```sample\n$ echo real\nclaimed\n```\n");
    let output = command(root, &config(), "task", Some("check task.md"), false);
    assert_eq!(output.code, 1);
    assert_eq!(output.stdout, "");
    assert!(
        output
            .stderr
            .starts_with("[det] a sample in the contract does not hold – "),
        "{:?}",
        output.stderr
    );
}

#[test]
fn task_check_of_a_missing_file_is_refused() {
    let directory = project();
    let output = command(
        directory.path(),
        &config(),
        "task",
        Some("check nowhere.md"),
        false,
    );
    assert_eq!(output.code, 1);
    assert_eq!(output.stderr, "[det] there is no task file at nowhere.md\n");
}
