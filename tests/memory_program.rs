use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use std::time::Instant;

use det::config::parse;
use det::files::digest;
use det::state::{Phase, State};
use det::store::{Record, update};
use tempfile::{TempDir, tempdir};

const DET: &str = env!("CARGO_BIN_EXE_det");

const HOG: &str = "python3 -c \"x = bytearray(3 * 1024**3)\"";

fn config(limits: &str) -> String {
    format!(
        "spec = [\"spec/*\"]\ntests = [\"tests/*.rs\"]\nsrc = [\"src/*.rs\"]\n\
{limits}\
[check]\nnames = false\nparse = false\nspec = \"true\"\ntest = '{HOG}'\ntypes = false\n"
    )
}

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn project(limits: &str) -> TempDir {
    let dir = tempdir().unwrap();
    let text = config(limits);
    write(dir.path(), "det.toml", &text);
    write(dir.path(), "spec/s.md", "spec\n");
    write(dir.path(), "tests/t.rs", "fn t() {}\n");
    write(dir.path(), "src/lib.rs", "fn lib() {}\n");
    let record = Record {
        state: State {
            phase: Phase::Refactor,
            budget: 3,
            allowance: 1,
            disputed: false,
        },
        tests_digest: digest(dir.path(), &parse(&text).unwrap().tests),
        spec_digest: None,
        dispute: None,
        disputed_digest: None,
        approved: Vec::new(),
    };
    update(dir.path(), || record.clone(), |_| ()).unwrap();
    dir
}

fn det_test(dir: &Path) -> Output {
    Command::new(DET)
        .arg("test")
        .current_dir(dir)
        .env_remove("DET_SOCKET")
        .env_remove("DET_ORCHESTRATED")
        .env("HOME", dir.join("home"))
        .output()
        .unwrap()
}

#[test]
fn hog_passes_without_a_limit() {
    let dir = project("[limits]\nmemory_gb = 0\n");
    let out = det_test(dir.path());
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out.stdout).contains("refactor is complete"));
}

#[test]
fn hog_fails_quickly_under_one_gigabyte() {
    let dir = project("[limits]\nmemory_gb = 1\n");
    let started = Instant::now();
    let out = det_test(dir.path());
    assert_ne!(out.status.code(), Some(0));
    assert!(started.elapsed().as_secs() < 60);
}
