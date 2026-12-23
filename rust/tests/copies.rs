use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use det::copies::{Outcome, seed};
use det::mutate::{Mutant, Rules, mutants};
use tempfile::tempdir;

const PROJECT: &str = "if a >= 1:\n    b = a + 2\n    c = b < 4\n    d = c + 5\n    e = d == 6\n";
const SHORT: &str = "if a >= 1:\n    b = a < 2\n";

fn put(root: &Path, rel: &str, text: &str) -> PathBuf {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, text).unwrap();
    path
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

fn no_wanted(_: &Path) -> Option<BTreeSet<usize>> {
    None
}

fn secs(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).unwrap().as_secs()
}

fn label(rel: &str, mutant: &Mutant) -> String {
    let changed = if mutant.changed.is_empty() {
        "nothing"
    } else {
        mutant.changed.as_str()
    };
    format!(
        "{rel}:{} `{}` → `{}`",
        mutant.line, mutant.original, changed
    )
}

fn all_labels(text: &str) -> Vec<String> {
    mutants(".py", text, Rules::Code, None)
        .iter()
        .map(|mutant| label("app.py", mutant))
        .collect()
}

fn run(
    root: &Path,
    sources: &[PathBuf],
    jobs: usize,
    wanted: &(dyn Fn(&Path) -> Option<BTreeSet<usize>> + Sync),
    detected: &(dyn Fn(&Path) -> bool + Sync),
) -> (io::Result<Outcome>, Vec<String>) {
    let announced = Mutex::new(Vec::new());
    let announce = |text: &str| announced.lock().unwrap().push(text.to_string());
    let result = seed(
        root,
        sources,
        Rules::Code,
        wanted,
        jobs,
        &announce,
        detected,
    );
    (result, announced.into_inner().unwrap())
}

#[test]
fn judge_sees_one_bug_in_its_own_copy_and_project_stays_intact() {
    let root = tempdir().unwrap();
    let root_path = root.path();
    put(root_path, "app.py", PROJECT);
    let sources = vec![root_path.join("app.py")];
    let seen = Mutex::new(Vec::new());
    let judge = |copy: &Path| {
        let copied = read(&copy.join("app.py"));
        let differing = PROJECT
            .lines()
            .zip(copied.lines())
            .filter(|(original, changed)| original != changed)
            .count();
        let intact = read(&root_path.join("app.py")) == PROJECT;
        seen.lock()
            .unwrap()
            .push((copy == root_path.join(".det/copies/0"), differing, intact));
        true
    };
    let (result, _) = run(root_path, &sources, 1, &no_wanted, &judge);
    result.unwrap();
    let seen = seen.into_inner().unwrap();
    assert_eq!(seen.len(), 10);
    assert!(
        seen.iter()
            .all(|(own_copy, differing, intact)| *own_copy && *differing == 1 && *intact)
    );
}

#[test]
fn every_label_is_announced_once_and_count_is_the_number_of_bugs() {
    for jobs in [1, 3] {
        let root = tempdir().unwrap();
        let root_path = root.path();
        put(root_path, "app.py", PROJECT);
        let sources = vec![root_path.join("app.py")];
        let judge = |_: &Path| true;
        let (result, announced) = run(root_path, &sources, jobs, &no_wanted, &judge);
        result.unwrap();
        let mut announced = announced;
        announced.sort();
        let mut expected = all_labels(PROJECT);
        expected.sort();
        assert_eq!(announced, expected, "jobs {jobs}");
        assert_eq!(expected.len(), 10, "jobs {jobs}");
    }
}

#[test]
fn survivors_are_reported_in_bug_order_for_any_job_count() {
    let expected_survivors: Vec<String> = mutants(".py", PROJECT, Rules::Code, None)
        .iter()
        .filter(|mutant| mutant.changed == "-")
        .map(|mutant| label("app.py", mutant))
        .collect();
    assert_eq!(expected_survivors.len(), 2);
    for jobs in [1, 3] {
        let root = tempdir().unwrap();
        let root_path = root.path();
        put(root_path, "app.py", PROJECT);
        let sources = vec![root_path.join("app.py")];
        let judge = |copy: &Path| !read(&copy.join("app.py")).contains(" - ");
        let (result, _) = run(root_path, &sources, jobs, &no_wanted, &judge);
        assert_eq!(
            result.unwrap(),
            Outcome {
                survivors: expected_survivors.clone(),
                count: 10,
            },
            "jobs {jobs}"
        );
    }
}

#[test]
fn wanted_limits_the_bugs_to_the_lines_it_returns() {
    let root = tempdir().unwrap();
    let root_path = root.path();
    put(root_path, "app.py", PROJECT);
    let sources = vec![root_path.join("app.py")];
    let asked = Mutex::new(Vec::new());
    let wanted = |source: &Path| {
        asked.lock().unwrap().push(source.to_path_buf());
        Some(BTreeSet::from([4]))
    };
    let judge = |copy: &Path| !read(&copy.join("app.py")).contains(" - ");
    let (result, announced) = run(root_path, &sources, 2, &wanted, &judge);
    let outcome = result.unwrap();
    let line_four: Vec<String> = all_labels(PROJECT)
        .into_iter()
        .filter(|label| label.starts_with("app.py:4 "))
        .collect();
    assert_eq!(line_four.len(), 2);
    assert_eq!(outcome.count, 2);
    assert_eq!(outcome.survivors, vec!["app.py:4 `+` → `-`".to_string()]);
    let mut announced = announced;
    announced.sort();
    assert_eq!(announced, line_four);
    assert_eq!(asked.into_inner().unwrap(), vec![root_path.join("app.py")]);
}

#[test]
fn det_and_git_are_not_copied_and_old_copies_are_not_copied_again() {
    let root = tempdir().unwrap();
    let root_path = root.path();
    put(root_path, "app.py", PROJECT);
    put(root_path, ".det/state.json", "{}");
    put(root_path, ".det/copies/stale/old.txt", "old");
    put(root_path, ".git/HEAD", "ref: refs/heads/main\n");
    let sources = vec![root_path.join("app.py")];
    let judge = |copy: &Path| {
        !copy.join(".det").exists() && !copy.join(".git").exists() && copy.join("app.py").exists()
    };
    let (result, _) = run(root_path, &sources, 1, &no_wanted, &judge);
    let outcome = result.unwrap();
    assert_eq!(outcome.count, 10);
    assert!(outcome.survivors.is_empty());
}

#[test]
fn spec_dot_is_copied_into_each_copy_and_nothing_else_from_det() {
    let root = tempdir().unwrap();
    let root_path = root.path();
    put(root_path, "app.py", PROJECT);
    put(root_path, ".det/spec.dot", "digraph {}\n");
    put(root_path, ".det/state.json", "{}");
    let sources = vec![root_path.join("app.py")];
    let judge = |copy: &Path| {
        read(&copy.join(".det/spec.dot")) == "digraph {}\n"
            && !copy.join(".det/state.json").exists()
    };
    let (result, _) = run(root_path, &sources, 3, &no_wanted, &judge);
    let outcome = result.unwrap();
    assert_eq!(outcome.count, 10);
    assert!(outcome.survivors.is_empty());
}

#[test]
fn copies_are_gone_after_success_and_after_an_error() {
    let root = tempdir().unwrap();
    let root_path = root.path();
    put(root_path, "app.py", PROJECT);
    put(root_path, ".det/copies/0/junk", "left over");
    let sources = vec![root_path.join("app.py")];
    let judge = |copy: &Path| !copy.join("junk").exists();
    let (result, _) = run(root_path, &sources, 1, &no_wanted, &judge);
    assert!(result.is_ok());
    assert!(!root_path.join(".det/copies").exists());

    let missing = vec![root_path.join("missing.py")];
    let (result, _) = run(root_path, &missing, 1, &no_wanted, &judge);
    assert!(result.is_err());
    assert!(!root_path.join(".det/copies").exists());
}

#[test]
fn no_bugs_means_no_copies_no_judging_and_an_empty_outcome() {
    let root = tempdir().unwrap();
    let root_path = root.path();
    put(root_path, "app.py", "x = y\n");
    let sources = vec![root_path.join("app.py")];
    let calls = AtomicUsize::new(0);
    let judge = |_: &Path| {
        calls.fetch_add(1, Ordering::SeqCst);
        true
    };
    let (result, announced) = run(root_path, &sources, 4, &no_wanted, &judge);
    assert_eq!(
        result.unwrap(),
        Outcome {
            survivors: Vec::new(),
            count: 0,
        }
    );
    assert!(announced.is_empty());
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(!root_path.join(".det/copies").exists());
}

#[test]
fn two_versions_in_a_copy_never_share_a_modification_second() {
    let root = tempdir().unwrap();
    let root_path = root.path();
    let original = put(root_path, "app.py", SHORT);
    let original_second = secs(fs::metadata(&original).unwrap().modified().unwrap());
    let stamps = Mutex::new(Vec::new());
    let judge = |copy: &Path| {
        let stamp = secs(
            fs::metadata(copy.join("app.py"))
                .unwrap()
                .modified()
                .unwrap(),
        );
        stamps.lock().unwrap().push(stamp);
        true
    };
    let sources = vec![original];
    let (result, _) = run(root_path, &sources, 1, &no_wanted, &judge);
    let bugs = all_labels(SHORT).len();
    assert_eq!(result.unwrap().count, bugs);
    let stamps = stamps.into_inner().unwrap();
    assert_eq!(stamps.len(), bugs);
    assert!(stamps[0] > original_second);
    assert!(stamps.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn the_suffix_picks_the_comment_rules_for_the_source() {
    let text = "x = a < 2 // b >= 1\n";
    let mut expected = all_labels(text);
    assert!(!expected.is_empty());
    let root = tempdir().unwrap();
    let root_path = root.path();
    put(root_path, "app.py", text);
    let sources = vec![root_path.join("app.py")];
    let judge = |_: &Path| true;
    let (result, announced) = run(root_path, &sources, 1, &no_wanted, &judge);
    assert_eq!(result.unwrap().count, expected.len());
    let mut announced = announced;
    announced.sort();
    expected.sort();
    assert_eq!(announced, expected);
}

#[test]
fn a_mutant_that_removes_text_is_labelled_nothing() {
    let root = tempdir().unwrap();
    let root_path = root.path();
    let text = "if not a:\n    b = 1\n";
    let expected = all_labels(text);
    assert!(expected.contains(&"app.py:1 `not` → `nothing`".to_string()));
    put(root_path, "app.py", text);
    let sources = vec![root_path.join("app.py")];
    let judge = |_: &Path| true;
    let (result, mut announced) = run(root_path, &sources, 1, &no_wanted, &judge);
    assert_eq!(result.unwrap().count, expected.len());
    announced.sort();
    let mut expected = expected;
    expected.sort();
    assert_eq!(announced, expected);
}
