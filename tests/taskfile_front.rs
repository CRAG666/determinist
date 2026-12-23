use std::fs;

use det::taskfile::{Front, current_front, front, remember};
use tempfile::tempdir;

#[test]
fn step_lines_is_read_from_the_front_matter() {
    let parsed = front("---\nstep_lines: 40\n---\nbody\n");
    assert_eq!(parsed.step_lines, Some(40));
    assert!(!parsed.refactor_only);
    assert!(parsed.writes.is_empty());
}

#[test]
fn kind_refactor_makes_the_task_refactor_only() {
    assert!(front("---\nkind: refactor\n---\nbody\n").refactor_only);
}

#[test]
fn another_kind_is_not_refactor_only() {
    assert!(!front("---\nkind: feature\n---\nbody\n").refactor_only);
}

#[test]
fn writes_are_split_on_commas_and_trimmed() {
    let parsed = front("---\nwrites: src/a.py ,  tests/*.rs,docs/**\n---\nbody\n");
    assert_eq!(parsed.writes, vec!["src/a.py", "tests/*.rs", "docs/**"]);
}

#[test]
fn all_keys_together_are_read() {
    let parsed = front("---\nstep_lines: 7\nkind: refactor\nwrites: a, b\n---\nbody\n");
    assert_eq!(
        parsed,
        Front {
            step_lines: Some(7),
            refactor_only: true,
            writes: vec!["a".to_string(), "b".to_string()],
        }
    );
}

#[test]
fn a_text_without_front_matter_gives_the_default() {
    assert_eq!(front("step_lines: 40\nbody\n"), Front::default());
}

#[test]
fn an_unclosed_front_matter_gives_the_default() {
    assert_eq!(
        front("---\nstep_lines: 40\nkind: refactor\n"),
        Front::default()
    );
}

#[test]
fn an_empty_text_gives_the_default() {
    assert_eq!(front(""), Front::default());
}

#[test]
fn current_front_reads_the_file_that_remember_stored() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    fs::write(
        root.join("task.md"),
        "---\nstep_lines: 12\nkind: refactor\nwrites: src/a.py\n---\nbody\n",
    )
    .unwrap();
    remember(root, "task.md").unwrap();
    assert_eq!(
        current_front(root),
        Front {
            step_lines: Some(12),
            refactor_only: true,
            writes: vec!["src/a.py".to_string()],
        }
    );
}

#[test]
fn current_front_without_a_remembered_task_is_the_default() {
    let directory = tempdir().unwrap();
    assert_eq!(current_front(directory.path()), Front::default());
}
