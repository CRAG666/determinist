use std::collections::BTreeSet;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use det::graph::Graph;
use det::mutate::Rules;
use det::seeding::{Seeded, first_survivor, only_restricts, recover};
use serde_json::Value;
use tempfile::tempdir;

const A: &str = "if a >= 1:\n";
const B: &str = "if b >= 1:\n";
const BUSY: &str = "another det process is seeding bugs in this project: wait for it";

fn put(root: &Path, rel: &str, text: &str) -> PathBuf {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, text).unwrap();
    path
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

fn s(text: &str) -> String {
    text.to_string()
}

fn no_wanted(_: &Path) -> Option<BTreeSet<usize>> {
    None
}

fn seed(
    root: &Path,
    paths: &[PathBuf],
    detected: &mut dyn FnMut() -> bool,
) -> Result<Seeded, String> {
    first_survivor(root, paths, Rules::Code, &no_wanted, false, detected)
}

fn dead_pid() -> u32 {
    let mut child = Command::new("true").spawn().unwrap();
    let pid = child.id();
    child.wait().unwrap();
    pid
}

fn secs(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).unwrap().as_secs()
}

fn lock(root: &Path) -> PathBuf {
    root.join(".det").join("mutating.json")
}

fn write_lock(root: &Path, pid: u32, sources: &[(&Path, &str)]) {
    let sources: serde_json::Map<String, Value> = sources
        .iter()
        .map(|(path, text)| (path.to_str().unwrap().to_string(), Value::from(*text)))
        .collect();
    let body = serde_json::json!({ "pid": pid, "sources": sources });
    fs::create_dir_all(root.join(".det")).unwrap();
    fs::write(lock(root), body.to_string()).unwrap();
}

#[test]
fn judge_sees_one_change_at_a_time() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let a = put(root, "a.py", A);
    let b = put(root, "b.py", B);
    let mut seen = Vec::new();
    seed(root, &[a.clone(), b.clone()], &mut || {
        seen.push((read(&a), read(&b)));
        true
    })
    .unwrap();
    assert_eq!(
        seen,
        [
            (s("if a > 1:\n"), s(B)),
            (s("if a >= 2:\n"), s(B)),
            (s(A), s("if b > 1:\n")),
            (s(A), s("if b >= 2:\n")),
        ]
    );
}

#[test]
fn count_is_every_mutant_when_none_survive() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let a = put(root, "a.py", A);
    let b = put(root, "b.py", B);
    let got = seed(root, &[a, b], &mut || true).unwrap();
    assert_eq!(
        got,
        Seeded {
            survivor: None,
            count: 4
        }
    );
}

#[test]
fn survivor_stops_the_run_and_counts_its_mutant() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let a = put(root, "a.py", A);
    let b = put(root, "b.py", B);
    let mut calls = 0;
    let got = seed(root, &[a, b], &mut || {
        calls += 1;
        calls != 3
    })
    .unwrap();
    assert_eq!(calls, 3);
    assert_eq!(
        got,
        Seeded {
            survivor: Some(s("b.py:1 `>=` → `>`")),
            count: 3,
        }
    );
}

#[test]
fn survivor_label_is_relative_to_root() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let gate = put(root, "pkg/gate.py", "if not ready:\n");
    let got = seed(root, &[gate], &mut || false).unwrap();
    assert_eq!(
        got,
        Seeded {
            survivor: Some(s("pkg/gate.py:1 `not` → `nothing`")),
            count: 1,
        }
    );
}

#[test]
fn wait_for_clock_waits_past_the_file_mtime() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let a = put(root, "a.py", A);
    let mtime = secs(fs::metadata(&a).unwrap().modified().unwrap());
    let mut seen = Vec::new();
    first_survivor(root, &[a], Rules::Code, &no_wanted, true, &mut || {
        seen.push(secs(SystemTime::now()));
        true
    })
    .unwrap();
    assert_eq!(seen[0], mtime + 1);
}

#[test]
fn wanted_limits_the_lines_of_a_file() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let c = put(root, "c.py", "if a >= 1:\nif b >= 1:\n");
    let mut seen = Vec::new();
    let got = first_survivor(
        root,
        std::slice::from_ref(&c),
        Rules::Code,
        &|_: &Path| Some(BTreeSet::from([2])),
        false,
        &mut || {
            seen.push(read(&c));
            true
        },
    )
    .unwrap();
    assert_eq!(
        got,
        Seeded {
            survivor: None,
            count: 2
        }
    );
    assert_eq!(
        seen,
        [s("if a >= 1:\nif b > 1:\n"), s("if a >= 1:\nif b >= 2:\n")]
    );
}

#[test]
fn comment_markers_follow_the_extension() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let a = put(root, "a.py", "x >= 1 // y >= 2\n");
    let got = seed(root, &[a], &mut || true).unwrap();
    assert_eq!(
        got,
        Seeded {
            survivor: None,
            count: 4
        }
    );
}

#[test]
fn wanted_none_checks_every_line() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let c = put(root, "c.py", "if a >= 1:\nif b >= 1:\n");
    let got = seed(root, &[c], &mut || true).unwrap();
    assert_eq!(
        got,
        Seeded {
            survivor: None,
            count: 4
        }
    );
}

#[test]
fn wanted_empty_set_checks_nothing() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let a = put(root, "a.py", A);
    let mut called = false;
    let got = first_survivor(
        root,
        std::slice::from_ref(&a),
        Rules::Code,
        &|_: &Path| Some(BTreeSet::new()),
        false,
        &mut || {
            called = true;
            true
        },
    )
    .unwrap();
    assert!(!called);
    assert_eq!(
        got,
        Seeded {
            survivor: None,
            count: 0
        }
    );
    assert_eq!(read(&a), A);
}

#[test]
fn wanted_is_asked_for_each_path() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let c = put(root, "c.py", "if a >= 1:\nif b >= 1:\n");
    let a = put(root, "a.py", A);
    let wanted = |p: &Path| {
        if p.ends_with("c.py") {
            Some(BTreeSet::from([2]))
        } else {
            None
        }
    };
    let got = first_survivor(root, &[c, a], Rules::Code, &wanted, false, &mut || true).unwrap();
    assert_eq!(
        got,
        Seeded {
            survivor: None,
            count: 4
        }
    );
}

#[test]
fn file_without_mutants_counts_zero() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let a = put(root, "a.py", "# if a >= 1:\n");
    let got = seed(root, std::slice::from_ref(&a), &mut || true).unwrap();
    assert_eq!(
        got,
        Seeded {
            survivor: None,
            count: 0
        }
    );
    assert_eq!(read(&a), "# if a >= 1:\n");
}

#[test]
fn files_are_restored_after_a_survivor() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let a = put(root, "a.py", A);
    let b = put(root, "b.py", B);
    seed(root, &[a.clone(), b.clone()], &mut || false).unwrap();
    assert_eq!(read(&a), A);
    assert_eq!(read(&b), B);
    assert!(!lock(root).exists());
}

#[test]
fn file_already_holding_its_text_is_not_written() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let a = put(root, "a.py", A);
    let b = put(root, "b.py", B);
    let old = UNIX_EPOCH + Duration::from_secs(1_000_000);
    fs::OpenOptions::new()
        .write(true)
        .open(&b)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let got = seed(root, &[a.clone(), b.clone()], &mut || false).unwrap();
    assert_eq!(
        got,
        Seeded {
            survivor: Some(s("a.py:1 `>=` → `>`")),
            count: 1,
        }
    );
    assert_eq!(fs::metadata(&b).unwrap().modified().unwrap(), old);
    assert_eq!(read(&b), B);
}

#[test]
fn files_are_restored_after_a_full_pass() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let a = put(root, "a.py", A);
    let b = put(root, "b.py", B);
    seed(root, &[a.clone(), b.clone()], &mut || true).unwrap();
    assert_eq!(read(&a), A);
    assert_eq!(read(&b), B);
    assert!(!lock(root).exists());
}

#[test]
fn files_are_restored_after_a_panicking_judge() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let a = put(root, "a.py", A);
    let b = put(root, "b.py", B);
    let paths = [a.clone(), b.clone()];
    let got = catch_unwind(AssertUnwindSafe(|| {
        seed(root, &paths, &mut || -> bool { panic!("judge broke") })
    }));
    assert!(got.is_err());
    assert_eq!(read(&a), A);
    assert_eq!(read(&b), B);
    assert!(!lock(root).exists());
}

#[test]
fn lock_removed_while_judging_is_not_an_error() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let a = put(root, "a.py", A);
    let got = seed(root, std::slice::from_ref(&a), &mut || {
        let _ = fs::remove_file(lock(root));
        true
    });
    assert_eq!(
        got,
        Ok(Seeded {
            survivor: None,
            count: 2
        })
    );
    assert_eq!(read(&a), A);
}

#[test]
fn lock_file_lists_this_process_and_the_originals_while_judging() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let a = put(root, "a.py", A);
    let b = put(root, "b.py", B);
    let mut seen: Vec<Value> = Vec::new();
    seed(root, &[a.clone(), b.clone()], &mut || {
        seen.push(serde_json::from_str(&read(&lock(root))).unwrap());
        true
    })
    .unwrap();
    assert_eq!(seen.len(), 4);
    for value in &seen {
        assert_eq!(value["pid"].as_u64(), Some(u64::from(std::process::id())));
        let sources = value["sources"].as_object().unwrap();
        assert_eq!(sources.len(), 2);
        assert_eq!(sources[a.to_str().unwrap()], A);
        assert_eq!(sources[b.to_str().unwrap()], B);
    }
}

#[test]
fn live_process_holding_the_lock_blocks_seeding() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let a = put(root, "a.py", A);
    write_lock(root, std::process::id(), &[(&a, A)]);
    let before = read(&lock(root));
    let mut called = false;
    let got = seed(root, std::slice::from_ref(&a), &mut || {
        called = true;
        true
    });
    assert_eq!(got, Err(s(BUSY)));
    assert!(!called);
    assert_eq!(read(&a), A);
    assert_eq!(read(&lock(root)), before);
}

#[test]
fn init_process_holding_the_lock_blocks_seeding() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let a = put(root, "a.py", A);
    write_lock(root, 1, &[(&a, A)]);
    let got = seed(root, std::slice::from_ref(&a), &mut || true);
    assert_eq!(got, Err(s(BUSY)));
    assert!(lock(root).exists());
}

#[test]
fn stale_lock_is_recovered_before_seeding() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let a = put(root, "a.py", "x = 1\n");
    let b = put(root, "b.py", B);
    write_lock(root, dead_pid(), &[(&a, A), (&b, B)]);
    let mut seen = Vec::new();
    let got = seed(root, &[a.clone(), b.clone()], &mut || {
        seen.push((read(&a), read(&b)));
        true
    })
    .unwrap();
    assert_eq!(seen[0], (s("if a > 1:\n"), s(B)));
    assert_eq!(
        got,
        Seeded {
            survivor: None,
            count: 4
        }
    );
    assert!(!lock(root).exists());
}

#[test]
fn lock_without_a_pid_is_stale() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let a = put(root, "a.py", "changed\n");
    fs::create_dir_all(root.join(".det")).unwrap();
    let body = serde_json::json!({ "sources": { a.to_str().unwrap(): A } });
    fs::write(lock(root), body.to_string()).unwrap();
    let got = seed(root, std::slice::from_ref(&a), &mut || true).unwrap();
    assert_eq!(
        got,
        Seeded {
            survivor: None,
            count: 2
        }
    );
    assert_eq!(read(&a), A);
    assert!(!lock(root).exists());
}

#[test]
fn recover_without_lock_changes_nothing() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let a = put(root, "a.py", "changed\n");
    assert!(!recover(root).unwrap());
    assert_eq!(read(&a), "changed\n");
}

#[test]
fn recover_with_live_process_changes_nothing() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let a = put(root, "a.py", "changed\n");
    write_lock(root, std::process::id(), &[(&a, A)]);
    assert!(!recover(root).unwrap());
    assert_eq!(read(&a), "changed\n");
    assert!(lock(root).exists());
}

#[test]
fn recover_with_dead_process_restores_every_source() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let a = put(root, "a.py", "x\n");
    let b = put(root, "b.py", "y\n");
    write_lock(root, dead_pid(), &[(&a, A), (&b, B)]);
    assert!(recover(root).unwrap());
    assert_eq!(read(&a), A);
    assert_eq!(read(&b), B);
    assert!(!lock(root).exists());
}

fn graph(initial: &[&str], steps: Vec<(&str, &str, Vec<&str>)>) -> Graph {
    Graph {
        initial: initial.iter().map(|s| s.to_string()).collect(),
        steps: steps
            .into_iter()
            .map(|(from, action, to)| {
                (
                    (from.to_string(), action.to_string()),
                    to.into_iter().map(|s| s.to_string()).collect(),
                )
            })
            .collect(),
    }
}

fn verified() -> Graph {
    graph(
        &["s0", "s1"],
        vec![("s0", "go", vec!["s1"]), ("s1", "go", vec!["s0", "s1"])],
    )
}

#[test]
fn only_restricts_rejects_equal_graphs() {
    assert!(!only_restricts(&verified(), &verified()));
}

#[test]
fn only_restricts_accepts_fewer_initial_states() {
    let changed = graph(
        &["s0"],
        vec![("s0", "go", vec!["s1"]), ("s1", "go", vec!["s0", "s1"])],
    );
    assert!(only_restricts(&changed, &verified()));
}

#[test]
fn only_restricts_accepts_no_initial_states() {
    let changed = graph(
        &[],
        vec![("s0", "go", vec!["s1"]), ("s1", "go", vec!["s0", "s1"])],
    );
    assert!(only_restricts(&changed, &verified()));
}

#[test]
fn only_restricts_rejects_an_initial_state_not_verified() {
    let changed = graph(
        &["s0", "s2"],
        vec![("s0", "go", vec!["s1"]), ("s1", "go", vec!["s0", "s1"])],
    );
    assert!(!only_restricts(&changed, &verified()));
}

#[test]
fn only_restricts_accepts_fewer_targets() {
    let changed = graph(
        &["s0", "s1"],
        vec![("s0", "go", vec!["s1"]), ("s1", "go", vec!["s0"])],
    );
    assert!(only_restricts(&changed, &verified()));
}

#[test]
fn only_restricts_rejects_an_extra_target() {
    let changed = graph(
        &["s0", "s1"],
        vec![
            ("s0", "go", vec!["s0", "s1"]),
            ("s1", "go", vec!["s0", "s1"]),
        ],
    );
    assert!(!only_restricts(&changed, &verified()));
}

#[test]
fn only_restricts_accepts_fewer_steps() {
    let changed = graph(&["s0", "s1"], vec![("s0", "go", vec!["s1"])]);
    assert!(only_restricts(&changed, &verified()));
}

#[test]
fn only_restricts_rejects_a_step_not_verified() {
    let changed = graph(
        &["s0", "s1"],
        vec![
            ("s0", "go", vec!["s1"]),
            ("s1", "go", vec!["s0", "s1"]),
            ("s2", "go", vec!["s0"]),
        ],
    );
    assert!(!only_restricts(&changed, &verified()));
}

#[test]
fn only_restricts_rejects_a_step_with_a_target_not_verified() {
    let changed = graph(
        &["s0", "s1"],
        vec![("s0", "go", vec!["s2"]), ("s1", "go", vec!["s0", "s1"])],
    );
    assert!(!only_restricts(&changed, &verified()));
}
