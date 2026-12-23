use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use det::config::parse;
use det::files::digest;
use det::state::{Phase, State};
use det::store::{Record, update};
use tempfile::{TempDir, tempdir};

const DET: &str = env!("CARGO_BIN_EXE_det");

fn project(limits: &str) -> TempDir {
    let dir = tempdir().unwrap();
    let text = format!(
        "spec = [\"spec/*\"]\ntests = [\"tests/*.rs\"]\nsrc = [\"src/*.rs\"]\n\
{limits}\
[check]\nnames = false\nparse = false\nspec = \"true\"\ntest = \"true\"\ntypes = false\n"
    );
    fs::write(dir.path().join("det.toml"), &text).unwrap();
    fs::create_dir_all(dir.path().join("spec")).unwrap();
    fs::write(dir.path().join("spec/s.md"), "spec\n").unwrap();
    fs::create_dir_all(dir.path().join("tests")).unwrap();
    fs::write(dir.path().join("tests/t.rs"), "fn t() {}\n").unwrap();
    fs::create_dir_all(dir.path().join("src")).unwrap();
    fs::write(dir.path().join("src/lib.rs"), "fn lib() {}\n").unwrap();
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
fn wrong_type_for_memory_gb_is_a_config_error() {
    let dir = project("[limits]\nmemory_gb = \"4\"\n");
    let out = det_test(dir.path());
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("[det] det.toml: memory_gb has the wrong type"),
        "{stderr}"
    );
}

#[test]
fn negative_memory_gb_is_a_config_error() {
    let dir = project("[limits]\nmemory_gb = -1\n");
    let out = det_test(dir.path());
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("[det] det.toml: memory_gb has the wrong type"),
        "{stderr}"
    );
}
