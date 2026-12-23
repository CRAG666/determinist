use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

use det::files::{
    Globs, Kind, digest, files, guarded, kind_of, restore, seal, unsealed, write_later,
};
use sha2::{Digest, Sha256};
use tempfile::{TempDir, tempdir};

fn write(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

fn pats(list: &[&str]) -> Vec<String> {
    list.iter().map(|item| item.to_string()).collect()
}

fn globs() -> Globs {
    Globs {
        spec: pats(&["spec/**/*"]),
        tests: pats(&["tests/**/*.rs"]),
        src: pats(&["src/**/*.rs"]),
        free: pats(&["free/*"]),
    }
}

fn names(root: &Path, paths: &[PathBuf]) -> Vec<String> {
    paths
        .iter()
        .map(|path| {
            path.strip_prefix(root)
                .unwrap()
                .to_str()
                .unwrap()
                .to_string()
        })
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn sha256(parts: &[(&str, &str)]) -> String {
    let mut hasher = Sha256::new();
    for (rel, body) in parts {
        hasher.update(rel.as_bytes());
        hasher.update(body.as_bytes());
    }
    hex(&hasher.finalize())
}

fn project() -> TempDir {
    let dir = tempdir().unwrap();
    let root = dir.path();
    write(root, "det.toml", "rules");
    write(root, "spec/s.md", "spec");
    write(root, "tests/t.rs", "test");
    write(root, "src/lib.rs", "src");
    write(root, "free/f.txt", "free");
    seal(root, &globs(), None).unwrap();
    dir
}

#[test]
fn star_does_not_cross_slash() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    write(root, "src/a.rs", "");
    write(root, "src/x/b.rs", "");
    assert_eq!(
        names(root, &files(root, &pats(&["src/*.rs"]))),
        vec!["src/a.rs"]
    );
}

#[test]
fn question_mark_matches_one_character() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    write(root, "src/a.rs", "");
    write(root, "src/ab.rs", "");
    assert_eq!(
        names(root, &files(root, &pats(&["src/?.rs"]))),
        vec!["src/a.rs"]
    );
}

#[test]
fn double_star_matches_zero_or_more_directories() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    write(root, "tests/a.py", "");
    write(root, "tests/x/y/a.py", "");
    write(root, "other/a.py", "");
    assert_eq!(
        names(root, &files(root, &pats(&["tests/**/*.py"]))),
        vec!["tests/a.py", "tests/x/y/a.py"]
    );
}

#[test]
fn pattern_matches_whole_path() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    write(root, "src/a.rs", "");
    assert!(files(root, &pats(&["a.rs"])).is_empty());
    assert_eq!(
        names(root, &files(root, &pats(&["src/a.rs"]))),
        vec!["src/a.rs"]
    );
}

#[test]
fn files_skips_directories() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    write(root, "src/a.rs", "");
    write(root, "src/sub/c.rs", "");
    assert_eq!(
        names(root, &files(root, &pats(&["src/*"]))),
        vec!["src/a.rs"]
    );
}

#[test]
fn files_are_absolute_sorted_and_unique() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    write(root, "src/b.rs", "");
    write(root, "src/a.rs", "");
    write(root, "src/c/d.rs", "");
    let found = files(root, &pats(&["src/**/*.rs", "src/b.rs", "src/a.rs"]));
    assert!(found.iter().all(|path| path.starts_with(root)));
    assert_eq!(
        names(root, &found),
        vec!["src/a.rs", "src/b.rs", "src/c/d.rs"]
    );
}

#[test]
fn files_without_matches_is_empty() {
    let dir = tempdir().unwrap();
    assert!(files(dir.path(), &pats(&["none/*"])).is_empty());
}

#[test]
fn kind_outside_root_is_none() {
    let dir = tempdir().unwrap();
    let globs = Globs {
        src: pats(&["**/*"]),
        ..Globs::default()
    };
    assert_eq!(
        kind_of(dir.path(), &globs, Path::new("/elsewhere/src/lib.rs")),
        None
    );
}

#[test]
fn kind_rules_come_first() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let globs = Globs {
        src: pats(&["**/*"]),
        ..Globs::default()
    };
    assert_eq!(
        kind_of(root, &globs, &root.join("det.toml")),
        Some(Kind::Rules)
    );
    assert_eq!(kind_of(root, &globs, &root.join(".det")), Some(Kind::Rules));
    assert_eq!(
        kind_of(root, &globs, &root.join(".det/sealed/src/lib.rs")),
        Some(Kind::Rules)
    );
    assert_eq!(
        kind_of(root, &globs, &root.join("src/det.toml")),
        Some(Kind::Src)
    );
}

#[test]
fn kind_none_when_no_pattern_matches() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    assert_eq!(kind_of(root, &globs(), &root.join("other/x.txt")), None);
}

#[test]
fn kind_needs_no_existing_file() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    assert_eq!(
        kind_of(root, &globs(), &root.join("spec/missing.md")),
        Some(Kind::Spec)
    );
}

#[test]
fn kind_takes_first_matching_group() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let path = root.join("x.rs");
    let all = Globs {
        spec: pats(&["**/*"]),
        tests: pats(&["**/*"]),
        src: pats(&["**/*"]),
        free: pats(&["**/*"]),
    };
    assert_eq!(kind_of(root, &all, &path), Some(Kind::Spec));
    let no_spec = Globs {
        spec: vec![],
        ..all.clone()
    };
    assert_eq!(kind_of(root, &no_spec, &path), Some(Kind::Tests));
    let only_src_free = Globs {
        tests: vec![],
        ..no_spec.clone()
    };
    assert_eq!(kind_of(root, &only_src_free, &path), Some(Kind::Src));
    let only_free = Globs {
        src: vec![],
        ..only_src_free.clone()
    };
    assert_eq!(kind_of(root, &only_free, &path), Some(Kind::Free));
}

#[test]
fn digest_of_no_files_is_sha256_of_nothing() {
    let dir = tempdir().unwrap();
    let expected = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    assert_eq!(digest(dir.path(), &pats(&["none/*"])), expected);
    assert_eq!(sha256(&[]), expected);
}

#[test]
fn digest_hashes_relative_path_then_bytes() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    write(root, "x/y.txt", "Y");
    assert_eq!(
        digest(root, &pats(&["x/*.txt"])),
        sha256(&[("x/y.txt", "Y")])
    );
}

#[test]
fn digest_follows_sorted_file_order() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    write(root, "a.txt", "A");
    write(root, "b.txt", "B");
    let expected = sha256(&[("a.txt", "A"), ("b.txt", "B")]);
    assert_eq!(digest(root, &pats(&["b.txt", "a.txt"])), expected);
    assert_eq!(digest(root, &pats(&["a.txt", "b.txt"])), expected);
}

#[test]
fn digest_changes_with_content() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    write(root, "a.txt", "A");
    let before = digest(root, &pats(&["a.txt"]));
    write(root, "a.txt", "B");
    assert_ne!(digest(root, &pats(&["a.txt"])), before);
}

#[test]
fn guarded_order_and_det_toml() {
    let dir = project();
    let root = dir.path();
    write(root, "src/a.rs", "");
    write(root, "tests/notes.txt", "");
    assert_eq!(
        names(root, &guarded(root, &globs())),
        vec![
            "det.toml",
            "spec/s.md",
            "tests/t.rs",
            "src/a.rs",
            "src/lib.rs"
        ]
    );
}

#[test]
fn guarded_without_det_toml() {
    let dir = project();
    let root = dir.path();
    fs::remove_file(root.join("det.toml")).unwrap();
    assert_eq!(
        names(root, &guarded(root, &globs())),
        vec!["spec/s.md", "tests/t.rs", "src/lib.rs"]
    );
}

#[test]
fn seal_copies_guarded_files_only() {
    let dir = project();
    let root = dir.path();
    assert_eq!(
        fs::read_to_string(root.join(".det/sealed/det.toml")).unwrap(),
        "rules"
    );
    assert_eq!(
        fs::read_to_string(root.join(".det/sealed/src/lib.rs")).unwrap(),
        "src"
    );
    assert!(!root.join(".det/sealed/free/f.txt").exists());
}

#[test]
fn unchanged_project_has_nothing_unsealed() {
    let dir = project();
    let root = dir.path();
    assert!(unsealed(root, &globs()).is_empty());
    write(root, "free/f.txt", "changed");
    assert!(unsealed(root, &globs()).is_empty());
}

#[test]
fn changed_file_is_restored_and_rejected() {
    let dir = project();
    let root = dir.path();
    write(root, "src/lib.rs", "changed");
    assert_eq!(names(root, &unsealed(root, &globs())), vec!["src/lib.rs"]);
    assert_eq!(restore(root, &globs()).unwrap(), vec!["src/lib.rs"]);
    assert_eq!(fs::read_to_string(root.join("src/lib.rs")).unwrap(), "src");
    assert_eq!(
        fs::read_to_string(root.join(".det/rejected/src/lib.rs.rejected")).unwrap(),
        "changed"
    );
    assert!(unsealed(root, &globs()).is_empty());
}

#[test]
fn deleted_file_is_restored_without_rejected_copy() {
    let dir = project();
    let root = dir.path();
    fs::remove_file(root.join("tests/t.rs")).unwrap();
    assert_eq!(names(root, &unsealed(root, &globs())), vec!["tests/t.rs"]);
    assert_eq!(restore(root, &globs()).unwrap(), vec!["tests/t.rs"]);
    assert_eq!(fs::read_to_string(root.join("tests/t.rs")).unwrap(), "test");
    assert!(!root.join(".det/rejected/tests/t.rs.rejected").exists());
}

#[test]
fn new_file_is_removed_and_rejected() {
    let dir = project();
    let root = dir.path();
    write(root, "src/new.rs", "new");
    assert_eq!(names(root, &unsealed(root, &globs())), vec!["src/new.rs"]);
    assert_eq!(restore(root, &globs()).unwrap(), vec!["src/new.rs"]);
    assert!(!root.join("src/new.rs").exists());
    assert_eq!(
        fs::read_to_string(root.join(".det/rejected/src/new.rs.rejected")).unwrap(),
        "new"
    );
}

#[test]
fn restore_moves_mtime_to_a_later_second() {
    let dir = project();
    let root = dir.path();
    let secs = |path: &Path| {
        fs::metadata(path)
            .unwrap()
            .modified()
            .unwrap()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
    };
    write(root, "src/lib.rs", "changed");
    let before = secs(&root.join("src/lib.rs"));
    restore(root, &globs()).unwrap();
    assert_eq!(secs(&root.join("src/lib.rs")), before + 1);
}

#[test]
fn restore_recreates_missing_directories() {
    let dir = project();
    let root = dir.path();
    fs::remove_dir_all(root.join("tests")).unwrap();
    assert_eq!(names(root, &unsealed(root, &globs())), vec!["tests/t.rs"]);
    assert_eq!(restore(root, &globs()).unwrap(), vec!["tests/t.rs"]);
    assert_eq!(fs::read_to_string(root.join("tests/t.rs")).unwrap(), "test");
    assert!(unsealed(root, &globs()).is_empty());
}

#[test]
fn restore_returns_unsealed_in_sorted_order() {
    let dir = project();
    let root = dir.path();
    write(root, "src/lib.rs", "changed");
    fs::remove_file(root.join("tests/t.rs")).unwrap();
    write(root, "src/new.rs", "new");
    let expected = vec!["src/lib.rs", "src/new.rs", "tests/t.rs"];
    assert_eq!(names(root, &unsealed(root, &globs())), expected);
    assert_eq!(restore(root, &globs()).unwrap(), expected);
    assert!(unsealed(root, &globs()).is_empty());
}

#[test]
fn seal_one_file_updates_only_that_copy() {
    let dir = project();
    let root = dir.path();
    write(root, "src/lib.rs", "changed");
    write(root, "tests/t.rs", "changed too");
    seal(root, &globs(), Some(&root.join("src/lib.rs"))).unwrap();
    assert_eq!(
        fs::read_to_string(root.join(".det/sealed/src/lib.rs")).unwrap(),
        "changed"
    );
    assert_eq!(names(root, &unsealed(root, &globs())), vec!["tests/t.rs"]);
}

#[test]
fn seal_one_missing_file_removes_its_copy() {
    let dir = project();
    let root = dir.path();
    fs::remove_file(root.join("src/lib.rs")).unwrap();
    seal(root, &globs(), Some(&root.join("src/lib.rs"))).unwrap();
    assert!(!root.join(".det/sealed/src/lib.rs").exists());
    assert!(unsealed(root, &globs()).is_empty());
}

#[test]
fn seal_one_never_sealed_then_deleted_is_ok() {
    let dir = project();
    let root = dir.path();
    write(root, "src/gone.rs", "x");
    fs::remove_file(root.join("src/gone.rs")).unwrap();
    seal(root, &globs(), Some(&root.join("src/gone.rs"))).unwrap();
    assert!(!root.join(".det/sealed/src/gone.rs").exists());
}

#[test]
fn seal_one_new_file_creates_directories() {
    let dir = project();
    let root = dir.path();
    write(root, "src/deep/new.rs", "x");
    seal(root, &globs(), Some(&root.join("src/deep/new.rs"))).unwrap();
    assert_eq!(
        fs::read_to_string(root.join(".det/sealed/src/deep/new.rs")).unwrap(),
        "x"
    );
}

#[test]
fn seal_all_replaces_old_sealed_copies() {
    let dir = project();
    let root = dir.path();
    write(root, ".det/sealed/stale.txt", "old");
    seal(root, &globs(), None).unwrap();
    assert!(!root.join(".det/sealed/stale.txt").exists());
    assert_eq!(
        fs::read_to_string(root.join(".det/sealed/src/lib.rs")).unwrap(),
        "src"
    );
}

#[test]
fn write_later_retries_every_five_milliseconds_while_the_second_is_the_same() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("f.rs");
    fs::write(&path, "a").unwrap();
    let old = 1_000_000_000_u64;
    let stamp = |millis: u64| {
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_millis(old * 1000 + millis))
            .unwrap();
    };
    stamp(500);
    let retries = 200;
    let mut calls = 0;
    let started = Instant::now();
    write_later(&path, || {
        calls += 1;
        stamp(if calls <= retries { 500 } else { 1500 });
        Ok(())
    })
    .unwrap();
    let elapsed = started.elapsed();
    assert_eq!(calls, retries + 1);
    assert!(elapsed >= Duration::from_millis(1000), "{elapsed:?}");
    assert!(elapsed < Duration::from_millis(1100), "{elapsed:?}");
}
