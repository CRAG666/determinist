use std::fs;
use std::path::{Path, PathBuf};

use det::config::{Config, parse};
use det::state::Phase;
use det::verify::{Report, focus_command, remember, remembered, seed_code_in_copies, verdict_key};
use sha2::{Digest, Sha256};
use tempfile::tempdir;

const SOURCE: &str = "if a >= 1:\n";
const GREP_A: &str = "grep -q \"if a >= 1\" src/a.py";

fn put(root: &Path, rel: &str, text: &str) -> PathBuf {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, text).unwrap();
    path
}

fn text(focus: Option<&str>, test: &str) -> String {
    let focus = focus
        .map(|command| format!("focus = {command:?}\n"))
        .unwrap_or_default();
    format!(
        "mutation = \"text\"\nspec = [\"spec/*\"]\ntests = [\"tests/**/*.py\"]\nsrc = [\"src/**/*.py\"]\n\n[check]\nnames = false\nparse = false\nspec = \"true\"\ntest = {test:?}\ntypes = false\n{focus}\n[limits]\nmutant_timeout_floor = 1\n"
    )
}

fn config(focus: Option<&str>, test: &str) -> Config {
    parse(&text(focus, test)).unwrap()
}

fn key(root: &Path, config: &Config, seeded: &str) -> Option<String> {
    verdict_key(root, config, Path::new("src/a.py"), seeded)
}

fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn seed(root: &Path, focus: Option<&str>, test: &str) -> Report {
    seed_code_in_copies(root, &config(focus, test), Phase::Refactor, true, 0.2, 1).unwrap()
}

fn found(survivors: &[&str], count: usize) -> Report {
    Report {
        survivors: survivors.iter().map(|label| label.to_string()).collect(),
        count,
        timeouts: 0,
        scope: "all the code",
    }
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

fn focus_calls(root: &Path) -> usize {
    calls(root).iter().filter(|call| *call == "focus").count()
}

fn full_calls(root: &Path) -> usize {
    calls(root).iter().filter(|call| *call == "full").count()
}

fn verdicts(root: &Path) -> Vec<String> {
    let text = fs::read_to_string(root.join(".det/verdicts.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn focus_is_read_as_a_check_but_is_not_an_extra_check() {
    let config = parse(
        "[check]\nnames = false\nparse = false\nspec = \"s\"\ntest = \"t\"\ntypes = false\nfocus = \"cargo test -q --test {stem}\"\nvectors = \"v\"\n",
    )
    .unwrap();
    assert_eq!(config.check("focus"), Some("cargo test -q --test {stem}"));
    assert_eq!(config.extra_checks(), vec!["vectors"]);
}

#[test]
fn focus_command_puts_the_source_stem_in_place_of_every_placeholder() {
    let config = config(Some("cargo test -q --test {stem} # {stem}.x"), "true");
    assert_eq!(
        focus_command(&config, Path::new("src/deep/config.rs")),
        Some("cargo test -q --test config # config.x".to_string())
    );
}

#[test]
fn focus_command_is_none_without_focus() {
    let config = config(None, "true");
    assert_eq!(focus_command(&config, Path::new("src/a.py")), None);
}

#[test]
fn verdict_key_is_none_without_focus() {
    let dir = tempdir().unwrap();
    assert_eq!(key(dir.path(), &config(None, "true"), SOURCE), None);
}

#[test]
fn verdict_key_is_64_lowercase_hex_digits() {
    let dir = tempdir().unwrap();
    let key = key(dir.path(), &config(Some("run {stem}"), "true"), SOURCE).unwrap();
    assert_eq!(key.len(), 64);
    assert!(
        key.chars()
            .all(|character| character.is_ascii_digit() || ('a'..='f').contains(&character))
    );
}

#[test]
fn verdict_key_is_the_sha256_of_its_parts_each_ending_in_a_zero_byte() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    put(root, "tests/a.py", "t\n");
    let expected = hex(b"run a\0if a >= 1:\n\0tests/a.py\0t\n\0");
    assert_eq!(
        key(root, &config(Some("run {stem}"), "true"), SOURCE),
        Some(expected)
    );
}

#[test]
fn verdict_key_is_the_same_when_nothing_changed() {
    let dir = tempdir().unwrap();
    let config = config(Some("run {stem}"), "true");
    assert_eq!(
        key(dir.path(), &config, SOURCE),
        key(dir.path(), &config, SOURCE)
    );
}

#[test]
fn verdict_key_changes_with_the_focused_command() {
    let dir = tempdir().unwrap();
    let run = key(dir.path(), &config(Some("run {stem}"), "true"), SOURCE);
    let walk = key(dir.path(), &config(Some("walk {stem}"), "true"), SOURCE);
    assert_ne!(run, walk);
}

#[test]
fn verdict_key_changes_with_the_source_stem_in_the_command() {
    let dir = tempdir().unwrap();
    let config = config(Some("run {stem}"), "true");
    let key_a = verdict_key(dir.path(), &config, Path::new("src/a.py"), SOURCE);
    let key_b = verdict_key(dir.path(), &config, Path::new("src/b.py"), SOURCE);
    assert_ne!(key_a, key_b);
}

#[test]
fn verdict_key_changes_with_the_seeded_text() {
    let dir = tempdir().unwrap();
    let config = config(Some("run {stem}"), "true");
    assert_ne!(
        key(dir.path(), &config, SOURCE),
        key(dir.path(), &config, "if a > 1:\n")
    );
}

#[test]
fn verdict_key_changes_with_bytes_of_a_test_file_that_belongs_to_the_source() {
    for rel in ["tests/a.py", "tests/a_b.py", "tests/unit/a.py"] {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let config = config(Some("run {stem}"), "true");
        let path = put(root, rel, "one\n");
        let before = key(root, &config, SOURCE);
        fs::write(&path, "two\n").unwrap();
        assert_ne!(before, key(root, &config, SOURCE), "{rel} should belong");
    }
}

#[test]
fn verdict_key_ignores_test_files_that_do_not_belong_to_the_source() {
    for rel in ["tests/ab.py", "tests/b.py", "tests/a-b.py", "tests/a.txt"] {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let config = config(Some("run {stem}"), "true");
        let path = put(root, rel, "one\n");
        let before = key(root, &config, SOURCE);
        fs::write(&path, "two\n").unwrap();
        assert_eq!(
            before,
            key(root, &config, SOURCE),
            "{rel} should not belong"
        );
    }
}

#[test]
fn verdict_key_uses_the_test_file_path_relative_to_the_root() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = config(Some("run {stem}"), "true");
    let path = put(root, "tests/one/a.py", "t\n");
    let before = key(root, &config, SOURCE);
    fs::remove_file(path).unwrap();
    put(root, "tests/two/a.py", "t\n");
    assert_ne!(before, key(root, &config, SOURCE));
}

#[test]
fn verdict_key_does_not_depend_on_the_order_files_were_made() {
    let first = tempdir().unwrap();
    put(first.path(), "tests/a_b.py", "1\n");
    put(first.path(), "tests/a_c.py", "2\n");
    let second = tempdir().unwrap();
    put(second.path(), "tests/a_c.py", "2\n");
    put(second.path(), "tests/a_b.py", "1\n");
    let config = config(Some("run {stem}"), "true");
    assert_eq!(
        key(first.path(), &config, SOURCE),
        key(second.path(), &config, SOURCE)
    );
}

#[test]
fn remembered_is_false_when_the_file_is_missing() {
    let dir = tempdir().unwrap();
    assert!(!remembered(dir.path(), "k"));
}

#[test]
fn remembered_is_false_when_the_file_cannot_be_read() {
    let dir = tempdir().unwrap();
    fs::create_dir_all(dir.path().join(".det/verdicts.json")).unwrap();
    assert!(!remembered(dir.path(), "k"));
}

#[test]
fn remember_creates_the_file_and_then_the_key_is_remembered() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    remember(root, "k").unwrap();
    assert!(remembered(root, "k"));
    assert!(!remembered(root, "other"));
    assert_eq!(verdicts(root), vec!["k"]);
}

#[test]
fn remember_keeps_the_keys_sorted_without_repeats() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    remember(root, "b").unwrap();
    remember(root, "a").unwrap();
    remember(root, "b").unwrap();
    assert_eq!(verdicts(root), vec!["a", "b"]);
}

#[test]
fn a_focus_that_detects_the_bug_stops_the_full_test_check_for_it() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    put(root, "src/a.py", SOURCE);
    put(root, "tests/t.py", "t\n");
    let focus = record(root, "focus", GREP_A);
    let test = record(root, "full", "true");
    assert_eq!(seed(root, Some(&focus), &test), found(&[], 2));
    assert_eq!(focus_calls(root), 3);
    assert_eq!(full_calls(root), 0);
    assert_eq!(verdicts(root).len(), 2);
}

#[test]
fn a_remembered_bug_is_detected_again_with_nothing_run() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    put(root, "src/a.py", SOURCE);
    put(root, "tests/t.py", "t\n");
    let focus = record(root, "focus", GREP_A);
    let test = record(root, "full", "true");
    seed(root, Some(&focus), &test);
    fs::remove_file(root.join("calls.txt")).unwrap();
    assert_eq!(seed(root, Some(&focus), &test), found(&[], 2));
    assert_eq!(focus_calls(root), 1);
    assert_eq!(full_calls(root), 0);
}

#[test]
fn a_bug_the_focus_misses_is_detected_by_the_full_checks_and_not_remembered() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    put(root, "src/a.py", SOURCE);
    put(root, "tests/t.py", "t\n");
    let focus = record(root, "focus", "true");
    let test = record(root, "full", GREP_A);
    assert_eq!(seed(root, Some(&focus), &test), found(&[], 2));
    assert!(full_calls(root) > 0);
    assert!(!root.join(".det/verdicts.json").exists());
}

#[test]
fn a_survivor_of_both_the_focus_and_the_full_checks_is_not_remembered() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    put(root, "src/a.py", SOURCE);
    put(root, "tests/t.py", "t\n");
    let focus = record(root, "focus", "true");
    let test = record(root, "full", "true");
    assert_eq!(
        seed(root, Some(&focus), &test),
        found(&["src/a.py:1 `>=` → `>`", "src/a.py:1 `1` → `2`"], 2)
    );
    assert!(!root.join(".det/verdicts.json").exists());
}

#[test]
fn a_focus_that_fails_on_the_unchanged_project_is_not_used_for_its_file() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    put(root, "src/a.py", SOURCE);
    put(root, "tests/t.py", "t\n");
    let focus = record(root, "focus", "false");
    let test = record(root, "full", GREP_A);
    assert_eq!(seed(root, Some(&focus), &test), found(&[], 2));
    assert_eq!(focus_calls(root), 1);
    assert!(full_calls(root) > 0);
    assert!(!root.join(".det/verdicts.json").exists());
}
