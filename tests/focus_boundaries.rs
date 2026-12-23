use std::fs;
use std::path::{Path, PathBuf};

use det::config::parse;
use det::state::Phase;
use det::verify::{Report, seed_code_in_copies};
use tempfile::tempdir;

const SOURCE: &str = "if a >= 1:\n";
const SURVIVOR: &str = "src/a.py:1 `>=` → `>`";

fn put(root: &Path, rel: &str, text: &str) -> PathBuf {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, text).unwrap();
    path
}

fn seed(root: &Path, focus: &str, test: &str) -> Report {
    let text = format!(
        "mutation = \"text\"\nspec = [\"spec/*\"]\ntests = [\"tests/**/*.py\"]\nsrc = [\"src/**/*.py\"]\n\n[check]\nnames = false\nparse = false\nspec = \"true\"\ntest = {test:?}\ntypes = false\nfocus = {focus:?}\n\n[limits]\nmutant_timeout_floor = 1\n"
    );
    seed_code_in_copies(root, &parse(&text).unwrap(), Phase::Refactor, true, 0.2, 1).unwrap()
}

fn record(root: &Path, label: &str, tail: &str) -> String {
    format!("echo {label} >> {}/calls.txt && {tail}", root.display())
}

fn calls(root: &Path) -> Vec<String> {
    fs::read_to_string(root.join("calls.txt"))
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect()
}

const SLOW_UNLESS_FIXED: &str = "if grep -q \"if a >= 1\" src/a.py; then true; else sleep 30; fi";

#[test]
fn a_focus_that_runs_out_of_time_on_the_seeded_code_does_not_detect_the_bug() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    put(root, "src/a.py", SOURCE);
    put(root, "tests/t.py", "t\n");
    let test = record(root, "full", "true");
    let seeding = seed(root, SLOW_UNLESS_FIXED, &test);
    assert_eq!(
        seeding.survivors.first().map(String::as_str),
        Some(SURVIVOR)
    );
    assert_eq!(seeding.timeouts, 0);
    assert!(calls(root).iter().any(|call| call == "full"));
    assert!(!root.join(".det/verdicts.json").exists());
}

#[test]
fn a_focus_that_runs_out_of_time_on_the_unchanged_project_is_not_used_for_its_file() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    put(root, "src/a.py", SOURCE);
    put(root, "tests/t.py", "t\n");
    let focus = record(root, "focus", "sleep 30");
    let test = record(root, "full", "true");
    let seeding = seed(root, &focus, &test);
    assert_eq!(
        seeding.survivors.first().map(String::as_str),
        Some(SURVIVOR)
    );
    assert_eq!(
        calls(root).iter().filter(|call| *call == "focus").count(),
        1
    );
    assert!(calls(root).iter().any(|call| call == "full"));
    assert!(!root.join(".det/verdicts.json").exists());
}
