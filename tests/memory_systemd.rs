use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

use det::config::parse;
use det::files::digest;
use det::state::{Phase, State};
use det::store::{Record, update};
use tempfile::{TempDir, tempdir};

const DET: &str = env!("CARGO_BIN_EXE_det");

fn project() -> TempDir {
    let dir = tempdir().unwrap();
    let text = "spec = [\"spec/*\"]\ntests = [\"tests/*.rs\"]\nsrc = [\"src/*.rs\"]\n\
[limits]\nmemory_gb = 1\n\
[check]\nnames = false\nparse = false\nspec = \"true\"\ntest = \"true\"\ntypes = false\n";
    fs::write(dir.path().join("det.toml"), text).unwrap();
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
        tests_digest: digest(dir.path(), &parse(text).unwrap().tests),
        spec_digest: None,
        dispute: None,
        disputed_digest: None,
        approved: Vec::new(),
    };
    update(dir.path(), || record.clone(), |_| ()).unwrap();
    dir
}

fn fake_systemd_run(bin: &Path, record: &Path) {
    fs::create_dir_all(bin).unwrap();
    let script = bin.join("systemd-run");
    let text = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$*\" > '{}'\n",
        record.display()
    );
    fs::write(&script, text).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
}

fn with_path(bin: &Path) -> String {
    let inherited = std::env::var("PATH").unwrap_or_default();
    format!("{}:{inherited}", bin.display())
}

fn det_test(dir: &Path, path: &str) -> Output {
    Command::new(DET)
        .arg("test")
        .current_dir(dir)
        .env("PATH", path)
        .env_remove("DET_SOCKET")
        .env_remove("DET_ORCHESTRATED")
        .env("HOME", dir.join("home"))
        .output()
        .unwrap()
}

#[test]
fn a_systemd_run_on_path_is_used_for_the_limit() {
    let dir = project();
    let bin = dir.path().join("bin");
    let record = dir.path().join("record.txt");
    fake_systemd_run(&bin, &record);
    let out = det_test(dir.path(), &with_path(&bin));
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let used = fs::read_to_string(&record).unwrap();
    assert!(
        used.contains("-p MemoryMax=1G -p MemorySwapMax=0 sh -c"),
        "{used}"
    );
}
