use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use det::config::{Config, parse};
use det::run::{Setup, run};
use serde_json::Value;

static SERIAL: Mutex<()> = Mutex::new(());

const CHECKS: &str = "spec = 'true'\ntest = 'true'\ntypes = false\n";

fn serial() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn project(root: &Path, limits: &str, agent: &str) -> Config {
    project_with(root, CHECKS, limits, agent)
}

fn project_with(root: &Path, checks: &str, limits: &str, agent: &str) -> Config {
    write(root, "spec/a.tla", "MODULE a\n");
    write(root, "TASK.md", "task\n");
    let text = format!(
        "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
         [check]\nnames = false\nparse = false\n{checks}[limits]\n{limits}\n[agent]\n{agent}\n"
    );
    write(root, "det.toml", &text);
    parse(&text).unwrap()
}

fn agent(efforts: &str, extra: &str, sandbox: bool) -> String {
    format!(
        "command = \"sh agent.sh {{effort}} {{prompt}}\"\nefforts = [{efforts}]\n\
         sandbox = {sandbox}\ntask = \"TASK.md\"\n{extra}"
    )
}

fn drive(root: &Path, config: &Config, task: Option<&str>) -> (i32, String) {
    let setup = Setup {
        root,
        config,
        task,
        det: Path::new("det"),
        orchestrated: false,
    };
    let mut output = Vec::new();
    let code = run(&setup, &mut output);
    (code, String::from_utf8(output).unwrap())
}

fn sessions(root: &Path) -> Vec<Value> {
    fs::read_to_string(root.join(".det").join("log.jsonl"))
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|entry| entry.get("session").is_some())
        .collect()
}

fn script(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
}

/// Writes a fake `bwrap` into `tools`, and returns the path where it logs its arguments.
fn fake_bwrap(tools: &Path) -> PathBuf {
    let log = tools.join("bwrap-args.txt");
    script(
        &tools.join("bwrap"),
        &format!(
            "printf '%s\\n' \"$@\" > '{}'\nwhile [ \"$1\" != sh ]; do shift; done\nexec \"$@\"\n",
            log.display()
        ),
    );
    log
}

fn with_path<T>(tools: &Path, body: impl FnOnce() -> T) -> T {
    let original = std::env::var_os("PATH").unwrap_or_default();
    let mut paths = vec![tools.to_path_buf()];
    paths.extend(std::env::split_paths(&original));
    unsafe { std::env::set_var("PATH", std::env::join_paths(paths).unwrap()) };
    let result = body();
    unsafe { std::env::set_var("PATH", &original) };
    result
}

#[test]
fn task_argument_replaces_the_agent_task_file() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", &agent("\"low\"", "", false));
    write(root, "OTHER.md", "other\n");
    write(root, "agent.sh", "printf '%s' \"$2\" > prompt.txt\n");
    let (code, _) = drive(root, &config, Some("OTHER.md"));
    assert_eq!(code, 1);
    let prompt = fs::read_to_string(root.join("prompt.txt")).unwrap();
    assert!(prompt.contains("OTHER.md"));
}

#[test]
fn missing_task_argument_refuses_even_when_the_agent_task_exists() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", &agent("\"low\"", "", false));
    let (code, output) = drive(root, &config, Some("missing.md"));
    assert_eq!(code, 1);
    assert_eq!(output, "[det] there is no task file at missing.md\n");
}

#[test]
fn phase_efforts_replace_the_efforts_for_that_phase() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(
        root,
        "",
        &agent(
            "\"low\", \"medium\"",
            "phase_efforts = { red = [\"high\"] }\n",
            false,
        ),
    );
    write(root, "agent.sh", "printf '%s\\n' \"$1\" >> efforts.log\n");
    let (code, output) = drive(root, &config, None);
    assert_eq!(code, 1);
    assert_eq!(
        fs::read_to_string(root.join("efforts.log")).unwrap(),
        "high\n"
    );
    assert!(output.ends_with(
        "[det] red: there are no tests yet: write the tests first, then the code, even at effort high. A person has to look\n"
    ));
}

#[test]
fn efforts_are_used_for_a_phase_without_its_own_list() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(
        root,
        "",
        &agent("\"low\"", "phase_efforts = { green = [\"high\"] }\n", false),
    );
    write(root, "agent.sh", "printf '%s\\n' \"$1\" >> efforts.log\n");
    let (code, _) = drive(root, &config, None);
    assert_eq!(code, 1);
    assert_eq!(
        fs::read_to_string(root.join("efforts.log")).unwrap(),
        "low\n"
    );
}

#[test]
fn passing_red_tests_name_only_src_as_editable_in_green() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let checks = "spec = 'true'\ntest = 'false'\ntypes = false\n";
    let config = project_with(root, checks, "", &agent("\"low\"", "", false));
    write(root, "tests/a.rs", "test\n");
    write(root, "agent.sh", "true\n");
    let (code, output) = drive(root, &config, None);
    assert_eq!(code, 1);
    assert!(output.contains("[det] phase: green – only src can be edited\n"));
}

#[test]
fn sandbox_binds_only_the_files_the_phase_may_not_edit_that_exist() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", &agent("\"low\"", "", true));
    write(root, "tests/a.rs", "test\n");
    write(root, "src/a.rs", "code\n");
    write(root, "agent.sh", "true\n");
    let tools = tempfile::tempdir().unwrap();
    let log = fake_bwrap(tools.path());
    let det = tools.path().join("det");
    let setup = Setup {
        root,
        config: &config,
        task: None,
        det: &det,
        orchestrated: false,
    };
    let mut output = Vec::new();
    let code = with_path(tools.path(), || run(&setup, &mut output));
    assert_eq!(code, 0);
    let args = fs::read_to_string(log).unwrap();
    let lines: Vec<&str> = args.lines().collect();
    let src = root.join("src").join("a.rs").to_string_lossy().into_owned();
    let spec = root
        .join("spec")
        .join("a.tla")
        .to_string_lossy()
        .into_owned();
    let tests = root
        .join("tests")
        .join("a.rs")
        .to_string_lossy()
        .into_owned();
    assert!(lines.contains(&src.as_str()));
    assert!(lines.contains(&spec.as_str()));
    assert!(!lines.contains(&tests.as_str()));
    assert!(!lines.iter().any(|line| line.ends_with(".opencode/plugins")));
}

#[test]
fn each_failed_round_gives_the_phase_its_whole_budget_back() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "attempts = 7", &agent("\"low\"", "", false));
    write(
        root,
        ".det/state.json",
        r#"{"phase":"red","budget":0,"allowance":2,"disputed":false,"tests_digest":"stale","spec_digest":null,"dispute":null,"disputed_digest":null,"approved":[]}"#,
    );
    write(root, "agent.sh", "true\n");
    let (code, _) = drive(root, &config, None);
    assert_eq!(code, 1);
    let state: Value =
        serde_json::from_str(&fs::read_to_string(root.join(".det/state.json")).unwrap()).unwrap();
    assert_eq!(state["budget"], 7);
    assert_eq!(sessions(root).len(), 1);
}
