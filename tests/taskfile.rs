use std::fs;
use std::path::Path;

use det::config::{Config, parse};
use det::taskfile::{current, remember, step_limit, step_lines};

fn config() -> Config {
    parse(
        "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
         [check]\nnames = false\nparse = false\nspec = \"true\"\ntest = \"true\"\ntypes = false\n\
         [limits]\nattempts = 3\ndisputes = 1\nstep_lines = 40\nmutant_timeout_floor = 1\n",
    )
    .unwrap()
}

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn remember_writes_the_relative_path_under_dot_det() {
    let root = tempfile::tempdir().unwrap();
    remember(root.path(), "tasks/29-taskfile.md").unwrap();
    let stored = fs::read_to_string(root.path().join(".det/task")).unwrap();
    assert_eq!(stored.trim_end(), "tasks/29-taskfile.md");
}

#[test]
fn remember_replaces_an_earlier_path() {
    let root = tempfile::tempdir().unwrap();
    remember(root.path(), "tasks/01-state.md").unwrap();
    remember(root.path(), "tasks/29-taskfile.md").unwrap();
    assert_eq!(current_path(root.path()), "tasks/29-taskfile.md");
}

fn current_path(root: &Path) -> String {
    fs::read_to_string(root.join(".det/task"))
        .unwrap()
        .trim_end()
        .to_string()
}

#[test]
fn current_returns_the_text_of_the_remembered_file() {
    let root = tempfile::tempdir().unwrap();
    write(root.path(), "tasks/29-taskfile.md", "# Task 29\n");
    remember(root.path(), "tasks/29-taskfile.md").unwrap();
    assert_eq!(current(root.path()), Some("# Task 29\n".to_string()));
}

#[test]
fn current_is_none_without_a_remembered_task() {
    let root = tempfile::tempdir().unwrap();
    write(root.path(), "tasks/29-taskfile.md", "# Task 29\n");
    assert_eq!(current(root.path()), None);
}

#[test]
fn current_is_none_when_the_remembered_file_is_missing() {
    let root = tempfile::tempdir().unwrap();
    remember(root.path(), "tasks/gone.md").unwrap();
    assert_eq!(current(root.path()), None);
}

#[test]
fn step_lines_reads_the_block_at_the_top() {
    assert_eq!(
        step_lines("---\nstep_lines: 400\n---\n# Task 29\n"),
        Some(400)
    );
}

#[test]
fn step_lines_accepts_one_as_the_smallest_limit() {
    assert_eq!(step_lines("---\nstep_lines: 1\n---\n# Task\n"), Some(1));
}

#[test]
fn step_lines_refuses_zero() {
    assert_eq!(step_lines("---\nstep_lines: 0\n---\n# Task\n"), None);
}

#[test]
fn step_lines_refuses_a_negative_or_fractional_number() {
    assert_eq!(step_lines("---\nstep_lines: -5\n---\n# Task\n"), None);
    assert_eq!(step_lines("---\nstep_lines: 2.5\n---\n# Task\n"), None);
}

#[test]
fn step_lines_refuses_text_that_is_not_a_number() {
    assert_eq!(step_lines("---\nstep_lines: many\n---\n# Task\n"), None);
}

#[test]
fn step_lines_needs_the_block_on_the_first_line() {
    assert_eq!(step_lines("# Task\n---\nstep_lines: 400\n---\n"), None);
}

#[test]
fn step_lines_needs_the_closing_line() {
    assert_eq!(step_lines("---\nstep_lines: 400\n# Task\n"), None);
}

#[test]
fn step_lines_needs_the_exact_key_and_dashes() {
    assert_eq!(step_lines("---\nstep_lines 400\n---\n"), None);
    assert_eq!(step_lines("--\nstep_lines: 400\n--\n"), None);
    assert_eq!(step_lines("---\nsteps: 400\n---\n"), None);
}

#[test]
fn step_lines_is_none_without_a_block() {
    assert_eq!(step_lines("# Task 29\n\nstep_lines: 400\n"), None);
}

#[test]
fn step_limit_uses_the_task_file_when_it_sets_one() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "tasks/29-taskfile.md",
        "---\nstep_lines: 400\n---\n# Task 29\n",
    );
    remember(root.path(), "tasks/29-taskfile.md").unwrap();
    assert_eq!(step_limit(root.path(), &config()), 400);
}

#[test]
fn step_limit_falls_back_to_the_project_when_the_task_has_no_block() {
    let root = tempfile::tempdir().unwrap();
    write(root.path(), "tasks/29-taskfile.md", "# Task 29\n");
    remember(root.path(), "tasks/29-taskfile.md").unwrap();
    assert_eq!(step_limit(root.path(), &config()), 40);
}

#[test]
fn step_limit_falls_back_to_the_project_without_a_task() {
    let root = tempfile::tempdir().unwrap();
    assert_eq!(step_limit(root.path(), &config()), 40);
}
