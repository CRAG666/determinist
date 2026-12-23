use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard};
use std::time::UNIX_EPOCH;

use det::config::{Config, parse};
use det::files::{Globs, digest, restore, seal};
use det::gates::judge;
use det::graph::read;
use det::mutate::Rules;
use det::run::{Setup, run};
use det::seeding::{first_survivor, recover};
use det::state::{Phase, State};
use det::store::{Record, update};
use serde_json::json;
use tempfile::tempdir;

static SERIAL: Mutex<()> = Mutex::new(());

const SOURCE: &str = "if a >= 1:\n";
const ORIGINAL: &str = "original\n";

fn serial() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn write(root: &Path, relative: &str, text: &str) -> PathBuf {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, text).unwrap();
    path
}

fn seconds(path: &Path) -> u64 {
    fs::metadata(path)
        .unwrap()
        .modified()
        .unwrap()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn assert_each_version_moves_to_a_later_second(seconds: &[u64]) {
    for pair in seconds.windows(2) {
        assert_ne!(pair[0], pair[1], "versions share a second: {seconds:?}");
    }
}

fn no_wanted(_: &Path) -> Option<BTreeSet<usize>> {
    None
}

fn dead_pid() -> u32 {
    let mut child = Command::new("true").spawn().unwrap();
    let pid = child.id();
    child.wait().unwrap();
    pid
}

// 1. The state directory exists before any check runs

#[test]
fn spec_check_may_write_the_state_graph_into_a_new_state_directory() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = parse(
        "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
         [check]\nnames = false\nspec = 'touch .det/spec.dot'\ntest = 'true'\ntypes = false\n",
    )
    .unwrap();
    write(root, "spec/Det.tla", "Init == x = 0\n");
    assert!(!root.join(".det").exists());
    let record = Record {
        state: State {
            phase: Phase::Spec,
            budget: 3,
            allowance: 2,
            disputed: false,
        },
        tests_digest: digest(root, &config.tests),
        spec_digest: None,
        dispute: None,
        disputed_digest: None,
        approved: Vec::new(),
    };
    let gate = judge(root, &config, &record).unwrap();
    assert_eq!(
        gate.lines.first().map(String::as_str),
        Some("[det] spec: ok")
    );
    assert!(root.join(".det/spec.dot").is_file());
}

// 2. A node line of the state graph may go on after the label

const TLC_LINES: &str = r#"digraph G {
-3351482475997630441 [label="/\\ available = (b1 :> 2)\n/\\ loans = {}",style = filled]
1534854783016212599 [label="/\\ available = (b1 :> 1)\n/\\ loans = {<<m1, b1>>}",tooltip="/\\ available = (b1 :> 1)\n/\\ loans = {<<m1, b1>>}"];
-3351482475997630441 -> 1534854783016212599 [label="Loan(m1,b1)",color="black",fontcolor="black"];
}"#;

#[test]
fn tlc_node_lines_with_attributes_after_the_label_are_read() {
    let graph = read(TLC_LINES).unwrap();
    assert_eq!(graph.initial.len(), 1);
    assert_eq!(graph.states(), 2);
    assert_eq!(graph.steps.len(), 1);
    assert!(
        graph
            .steps
            .keys()
            .any(|(_, action)| action == "Loan(m1,b1)")
    );
}

#[test]
fn attributes_between_the_label_and_style_do_not_make_a_state_initial() {
    let dot = r#"1 [label="/\\ x = 0",tooltip="t",style = filled]"#;
    assert!(read(dot).unwrap().initial.is_empty());
}

#[test]
fn attributes_after_style_do_not_stop_a_state_being_initial() {
    let dot = r#"1 [label="/\\ x = 0",style = filled,shape=box];"#;
    assert_eq!(read(dot).unwrap().initial.len(), 1);
}

// 3. A write that must be seen really lands in a later second

#[test]
fn first_survivor_changes_each_version_to_a_later_second_when_it_stops_early() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let path = write(root, "a.py", SOURCE);
    let mut seen = vec![seconds(&path)];
    let watched = path.clone();
    let seeded = first_survivor(
        root,
        std::slice::from_ref(&path),
        Rules::Code,
        &no_wanted,
        true,
        &mut || {
            seen.push(seconds(&watched));
            false
        },
    )
    .unwrap();
    assert!(seeded.survivor.is_some());
    seen.push(seconds(&path));
    assert_eq!(fs::read_to_string(&path).unwrap(), SOURCE);
    assert_each_version_moves_to_a_later_second(&seen);
}

#[test]
fn first_survivor_changes_each_version_to_a_later_second_after_a_full_pass() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let path = write(root, "a.py", SOURCE);
    let mut seen = vec![seconds(&path)];
    let watched = path.clone();
    let seeded = first_survivor(
        root,
        std::slice::from_ref(&path),
        Rules::Code,
        &no_wanted,
        true,
        &mut || {
            seen.push(seconds(&watched));
            true
        },
    )
    .unwrap();
    assert!(seeded.survivor.is_none());
    assert!(seeded.count >= 2);
    seen.push(seconds(&path));
    assert_each_version_moves_to_a_later_second(&seen);
}

#[test]
fn recover_puts_a_file_back_in_a_later_second() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let path = write(root, "a.py", "changed\n");
    let before = seconds(&path);
    let lock = json!({
        "pid": dead_pid(),
        "sources": { path.to_string_lossy(): SOURCE },
    });
    write(root, ".det/mutating.json", &lock.to_string());
    assert!(recover(root).unwrap());
    assert_eq!(fs::read_to_string(&path).unwrap(), SOURCE);
    assert!(seconds(&path) > before);
}

#[test]
fn restore_puts_each_overwritten_file_in_a_later_second() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let globs = Globs {
        spec: vec!["spec/**/*".to_string()],
        tests: vec!["tests/**/*.rs".to_string()],
        src: vec!["src/**/*.rs".to_string()],
        free: vec!["free/*".to_string()],
    };
    let path = write(root, "src/lib.rs", ORIGINAL);
    seal(root, &globs, None).unwrap();
    for _ in 0..2 {
        write(root, "src/lib.rs", "changed\n");
        let before = seconds(&path);
        restore(root, &globs).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), ORIGINAL);
        assert!(seconds(&path) > before);
    }
}

// 4. det run undoes every shell write, in every phase

fn project(root: &Path, checks: &str) -> Config {
    write(root, "spec/a.tla", "MODULE a\n");
    write(root, "TASK.md", "task\n");
    let text = format!(
        "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
         [check]\nnames = false\n{checks}\n[agent]\ncommand = \"sh agent.sh {{effort}}\"\n\
         efforts = [\"low\"]\nsandbox = false\ntask = \"TASK.md\"\n"
    );
    write(root, "det.toml", &text);
    parse(&text).unwrap()
}

fn put_state(root: &Path, config: &Config, phase: Phase) {
    let record = Record {
        state: State {
            phase,
            budget: 3,
            allowance: 2,
            disputed: false,
        },
        tests_digest: digest(root, &config.tests),
        spec_digest: Some(digest(root, &config.spec)),
        dispute: None,
        disputed_digest: None,
        approved: Vec::new(),
    };
    update(root, || record.clone(), |_| ()).unwrap();
}

fn drive(root: &Path, config: &Config) -> (i32, String) {
    let setup = Setup {
        root,
        config,
        task: None,
        det: Path::new(env!("CARGO_BIN_EXE_det")),
        orchestrated: false,
    };
    let mut output = Vec::new();
    let code = run(&setup, &mut output);
    (code, String::from_utf8(output).unwrap())
}

fn shell_agent(root: &Path, body: &str) {
    write(root, "agent.sh", body);
}

const RED_CHECKS: &str = "spec = 'true'\ntest = 'test ! -f tests/new.rs'\ntypes = false";
const GREEN_CHECKS: &str = "spec = 'true'\ntest = 'true'\ntypes = 'false'";

#[test]
fn test_file_written_through_the_shell_in_red_is_restored() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = project(root, RED_CHECKS);
    put_state(root, &config, Phase::Red);
    shell_agent(
        root,
        "mkdir -p tests\nprintf 'fn new() {}\\n' > tests/new.rs\nexit 1\n",
    );
    let (code, output) = drive(root, &config);
    assert_eq!(code, 1);
    assert!(!root.join("tests/new.rs").exists());
    assert!(output.contains("[det] restored after shell writes: tests/new.rs\n"));
}

#[test]
fn code_file_written_through_the_shell_in_green_is_restored() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = project(root, GREEN_CHECKS);
    put_state(root, &config, Phase::Green);
    shell_agent(
        root,
        "mkdir -p src\nprintf 'fn new() {}\\n' > src/new.rs\nexit 1\n",
    );
    let (code, output) = drive(root, &config);
    assert_eq!(code, 1);
    assert!(!root.join("src/new.rs").exists());
    assert!(output.contains("[det] restored after shell writes: src/new.rs\n"));
}

#[test]
fn test_file_written_through_the_hooks_in_red_is_kept_and_the_run_moves_on() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = project(root, RED_CHECKS);
    put_state(root, &config, Phase::Red);
    let det = env!("CARGO_BIN_EXE_det");
    shell_agent(
        root,
        &format!(
            "unset DET_SOCKET\n\
             event='{{\"cwd\": \"'$PWD'\", \"tool_input\": {{\"file_path\": \"'$PWD'/tests/new.rs\", \"content\": \"fn new() {{}}\\n\"}}}}'\n\
             mkdir -p tests\n\
             echo \"$event\" | '{det}' guard && printf 'fn new() {{}}\\n' > tests/new.rs && echo \"$event\" | '{det}' edited\n"
        ),
    );
    let (_, output) = drive(root, &config);
    assert_eq!(
        fs::read_to_string(root.join("tests/new.rs")).unwrap(),
        "fn new() {}\n"
    );
    assert!(output.contains("[det] phase: green – only src can be edited\n"));
    assert!(!output.contains("[det] restored after shell writes"));
}
