use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use det::config::{Config, parse};
use det::run::{Setup, run};
use serde_json::Value;

static SERIAL: Mutex<()> = Mutex::new(());

const RECORDING: &str = "printf '%s\\n' \"$1\" >> efforts.log\n";
const STALE_RED: &str = r#"{"phase":"red","budget":3,"allowance":2,"disputed":false,"tests_digest":"stale","spec_digest":null,"dispute":null,"disputed_digest":null,"approved":[]}"#;
const DEFAULT_CHECKS: &str = "spec = 'true'\ntest = 'true'\ntypes = false\n";
const ASK: &str = r#"import json, os, socket
s = socket.socket(socket.AF_UNIX)
s.connect(os.environ["DET_SOCKET"])
s.sendall((json.dumps({"argv": ["ping"], "cwd": os.getcwd(), "stdin": ""}) + "\n").encode())
s.shutdown(socket.SHUT_WR)
open("reply.json", "w").write(s.recv(65536).decode())
"#;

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

fn agent(efforts: &str, sandbox: bool, task: &str) -> String {
    format!(
        "command = \"sh agent.sh {{effort}}\"\nefforts = [{efforts}]\nsandbox = {sandbox}\ntask = \"{task}\""
    )
}

fn project(root: &Path, limits: &str, agent: &str) -> Config {
    project_with(root, DEFAULT_CHECKS, limits, agent)
}

fn project_with(root: &Path, checks: &str, limits: &str, agent: &str) -> Config {
    write(root, "spec/a.tla", "MODULE a\n");
    write(root, "TASK.md", "task\n");
    let text = format!(
        "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
         [check]\n{checks}\
         [limits]\n{limits}\n[agent]\n{agent}\n"
    );
    write(root, "det.toml", &text);
    parse(&text).unwrap()
}

fn go(root: &Path, config: &Config, orchestrated: bool) -> (i32, String) {
    let setup = Setup {
        root,
        config,
        task: None,
        det: Path::new("det"),
        orchestrated,
    };
    let mut output = Vec::new();
    let code = run(&setup, &mut output);
    (code, String::from_utf8(output).unwrap())
}

fn log_entries(root: &Path) -> Vec<Value> {
    match fs::read_to_string(root.join(".det").join("log.jsonl")) {
        Ok(text) => text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect(),
        Err(_) => Vec::new(),
    }
}

fn sessions(root: &Path) -> Vec<Value> {
    log_entries(root)
        .into_iter()
        .filter(|entry| entry["session"] == "red")
        .collect()
}

fn script(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
}

/// A bwrap that writes its arguments to a log and then runs the command after `sh`.
fn fake_bwrap(dir: &Path) -> PathBuf {
    let log = dir.join("bwrap-args.txt");
    script(
        &dir.join("bwrap"),
        &format!(
            "printf '%s\\n' \"$@\" > '{}'\nwhile [ \"$1\" != sh ]; do shift; done\nexec \"$@\"\n",
            log.display()
        ),
    );
    log
}

/// Runs `body` with `tools` first on PATH and DET_ORCHESTRATED set to 0.
fn with_tools<T>(tools: &Path, body: impl FnOnce() -> T) -> T {
    let original = std::env::var_os("PATH").unwrap_or_default();
    let mut paths = vec![tools.to_path_buf()];
    paths.extend(std::env::split_paths(&original));
    let joined = std::env::join_paths(paths).unwrap();
    let inherited = std::env::var_os("DET_ORCHESTRATED");
    unsafe {
        std::env::set_var("PATH", &joined);
        std::env::set_var("DET_ORCHESTRATED", "0");
    }
    let result = body();
    unsafe {
        std::env::set_var("PATH", &original);
        match inherited {
            Some(value) => std::env::set_var("DET_ORCHESTRATED", value),
            None => std::env::remove_var("DET_ORCHESTRATED"),
        }
    }
    result
}

/// An agent that asks the relay to run `det`, and records the socket path it was given.
fn relay_fixture(root: &Path) {
    write(
        root,
        "agent.sh",
        "echo \"$DET_SOCKET\" > socket.txt\npython3 ask.py\n",
    );
    write(root, "ask.py", ASK);
}

#[test]
fn orchestrated_run_refuses_to_start() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", &agent("\"low\"", false, "TASK.md"));
    let (code, output) = go(root, &config, true);
    assert_eq!(code, 1);
    assert_eq!(output, "[det] `det run` is already driving this session\n");
}

#[test]
fn config_without_agent_table_refuses_to_start() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let text = "[check]\nspec = 'true'\ntest = 'true'\ntypes = false\n";
    write(root, "det.toml", text);
    let config = parse(text).unwrap();
    let (code, output) = go(root, &config, false);
    assert_eq!(code, 1);
    assert_eq!(output, "[det] det.toml has no [agent] table\n");
}

#[test]
fn missing_task_file_refuses_to_start() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", &agent("\"low\"", false, "missing.md"));
    let (code, output) = go(root, &config, false);
    assert_eq!(code, 1);
    assert!(output.starts_with("[det] there is no task file at "));
    assert!(output.ends_with("missing.md\n"));
}

#[test]
fn sandbox_without_bwrap_on_path_refuses_to_start() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", &agent("\"low\"", true, "TASK.md"));
    let empty = tempfile::tempdir().unwrap();
    let original = std::env::var_os("PATH");
    unsafe { std::env::set_var("PATH", empty.path()) };
    let (code, output) = go(root, &config, false);
    match original {
        Some(path) => unsafe { std::env::set_var("PATH", path) },
        None => unsafe { std::env::remove_var("PATH") },
    }
    assert_eq!(code, 1);
    assert_eq!(
        output,
        "[det] the sandbox needs bubblewrap (bwrap): install it, or set `sandbox = false` under [agent]\n"
    );
}

#[test]
fn sandbox_with_bwrap_on_path_does_not_refuse_to_start() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", &agent("\"low\"", true, "TASK.md"));
    write(root, "tests/a.rs", "test\n");
    write(root, ".det/state.json", STALE_RED);
    let fake = tempfile::tempdir().unwrap();
    fs::write(fake.path().join("bwrap"), "").unwrap();
    let original = std::env::var_os("PATH").unwrap_or_default();
    let mut paths = std::env::split_paths(&original).collect::<Vec<_>>();
    paths.insert(0, fake.path().to_path_buf());
    let joined = std::env::join_paths(paths).unwrap();
    unsafe { std::env::set_var("PATH", &joined) };
    let (code, output) = go(root, &config, false);
    unsafe { std::env::set_var("PATH", &original) };
    assert_eq!(code, 0);
    assert!(!output.contains("bubblewrap"));
    assert!(output.ends_with("[det] complete: 0 sessions, 0 output tokens, $0.0000\n"));
}

#[test]
fn det_called_through_the_sandbox_relay_is_told_it_is_orchestrated() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", &agent("\"low\"", true, "TASK.md"));
    relay_fixture(root);
    let tools = tempfile::tempdir().unwrap();
    let seen = tools.path().join("seen.txt");
    fake_bwrap(tools.path());
    let det = tools.path().join("det");
    script(
        &det,
        &format!(
            "#!/bin/sh\necho \"$DET_ORCHESTRATED\" > '{}'\nkill -9 $$\n",
            seen.display()
        ),
    );
    let setup = Setup {
        root,
        config: &config,
        task: None,
        det: &det,
        orchestrated: false,
    };
    let mut output = Vec::new();
    let code = with_tools(tools.path(), || run(&setup, &mut output));
    assert_eq!(code, 1);
    assert_eq!(fs::read_to_string(seen).unwrap(), "1\n");
    let reply: Value =
        serde_json::from_str(&fs::read_to_string(root.join("reply.json")).unwrap()).unwrap();
    assert_eq!(reply["code"], 1);
    assert_eq!(
        fs::read_to_string(root.join("socket.txt")).unwrap(),
        format!("{}\n", root.join(".det").join("socket").display())
    );
}

#[test]
fn relay_answers_a_det_that_cannot_start_with_code_1() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", &agent("\"low\"", true, "TASK.md"));
    relay_fixture(root);
    let tools = tempfile::tempdir().unwrap();
    fake_bwrap(tools.path());
    let missing = tools.path().join("missing-det");
    let setup = Setup {
        root,
        config: &config,
        task: None,
        det: &missing,
        orchestrated: false,
    };
    let mut output = Vec::new();
    let code = with_tools(tools.path(), || run(&setup, &mut output));
    assert_eq!(code, 1);
    let reply: Value =
        serde_json::from_str(&fs::read_to_string(root.join("reply.json")).unwrap()).unwrap();
    assert_eq!(reply["code"], 1);
    assert!(reply["stderr"].as_str().unwrap().contains("No such file"));
}

#[test]
fn run_completes_when_every_gate_already_passes() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", &agent("\"low\", \"high\"", false, "TASK.md"));
    write(root, "tests/a.rs", "test\n");
    write(root, ".det/state.json", STALE_RED);
    write(root, "agent.sh", RECORDING);
    let (code, output) = go(root, &config, false);
    assert_eq!(code, 0);
    assert!(output.contains("[det] the new tests already pass: nothing to implement\n"));
    assert!(output.contains("[det] phase: refactor – only src or tests can be edited\n"));
    assert!(output.ends_with("[det] complete: 0 sessions, 0 output tokens, $0.0000\n"));
    assert!(!root.join("efforts.log").exists());
}

#[test]
fn agent_that_changes_nothing_once_the_tests_fail_to_fail_completes_the_run() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", &agent("\"low\"", false, "TASK.md"));
    write(root, "tests/a.rs", "test\n");
    write(root, "agent.sh", "true\n");
    let (code, output) = go(root, &config, false);
    assert_eq!(code, 0);
    assert!(output.ends_with("[det] complete: 1 sessions, 0 output tokens, $0.0000\n"));
}

#[test]
fn agent_that_never_satisfies_the_gate_is_tried_at_each_effort_then_refused() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", &agent("\"low\", \"high\"", false, "TASK.md"));
    write(root, "agent.sh", RECORDING);
    let (code, output) = go(root, &config, false);
    assert_eq!(code, 1);
    assert!(output.contains("[det] phase: red – only tests can be edited\n"));
    assert!(output.ends_with(
        "[det] red: there are no tests yet: write the tests first, then the code, even at effort high. A person has to look\n"
    ));
    assert_eq!(
        fs::read_to_string(root.join("efforts.log")).unwrap(),
        "low\nhigh\n"
    );
}

#[test]
fn agent_without_efforts_is_refused_without_a_session() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", &agent("", false, "TASK.md"));
    write(root, "agent.sh", RECORDING);
    let (code, output) = go(root, &config, false);
    assert_eq!(code, 1);
    assert!(output.ends_with(
        "[det] red: there are no tests yet: write the tests first, then the code, even at effort . A person has to look\n"
    ));
    assert!(!root.join("efforts.log").exists());
}

#[test]
fn session_line_and_log_entry_carry_usage() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", &agent("\"low\"", false, "TASK.md"));
    write(
        root,
        "agent.sh",
        "echo '{\"type\":\"turn_end\",\"message\":{\"usage\":{\"output\":4,\"cacheRead\":3,\"cacheWrite\":2,\"cost\":{\"total\":0.25}}}}'\n",
    );
    let (code, output) = go(root, &config, false);
    assert_eq!(code, 1);
    assert!(output.contains("[det] red: session at effort low – "));
    assert!(output.contains("4 output_tokens"));
    assert!(output.contains("3 cache_read_input_tokens"));
    assert!(output.contains("2 cache_creation_input_tokens"));
    assert!(output.contains("0.25 cost_usd"));
    let entries = sessions(root);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["effort"], "low");
    assert!(entries[0]["seconds"].is_u64());
    assert_eq!(entries[0]["timed_out"], false);
    assert_eq!(entries[0]["output_tokens"], 4);
    assert_eq!(entries[0]["cache_read_input_tokens"], 3);
    assert_eq!(entries[0]["cache_creation_input_tokens"], 2);
    assert_eq!(entries[0]["cost_usd"], 0.25);
    assert_eq!(entries[0]["turns"], 1);
}

#[test]
fn completion_totals_every_session_and_its_usage() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", &agent("\"low\", \"high\"", false, "TASK.md"));
    write(
        root,
        "agent.sh",
        "if [ -e first.done ]; then\n\
         mkdir -p tests\n\
         echo 'fn new() {}' > tests/new.rs\n\
         echo '{\"type\":\"step_finish\",\"part\":{\"tokens\":{\"output\":10},\"cost\":0.25}}'\n\
         else\n\
         touch first.done\n\
         echo '{\"type\":\"step_finish\",\"part\":{\"tokens\":{\"output\":4},\"cost\":0.25}}'\n\
         fi\n",
    );
    let (code, output) = go(root, &config, false);
    assert_eq!(code, 0);
    assert!(output.ends_with("[det] complete: 2 sessions, 14 output tokens, $0.5000\n"));
    assert_eq!(sessions(root).len(), 2);
}

#[test]
fn refactor_check_that_fails_after_a_red_pass_gets_a_session_before_completion() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let checks = "spec = 'true'\ntest = 'true'\ntypes = false\nstatic = 'test -e static.ok'\n";
    let config = project_with(root, checks, "", &agent("\"low\"", false, "TASK.md"));
    write(root, "tests/a.rs", "test\n");
    write(root, ".det/state.json", STALE_RED);
    write(root, "agent.sh", "touch static.ok\n");
    let (code, output) = go(root, &config, false);
    assert_eq!(code, 0);
    assert!(output.contains("[det] refactor: session at effort low – "));
    assert!(output.ends_with("[det] complete: 1 sessions, 0 output tokens, $0.0000\n"));
}

#[test]
fn a_session_that_moves_the_phase_starts_the_next_phase_at_the_lowest_effort() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let checks = "spec = 'test -e spec.ok'\ntest = 'true'\ntypes = false\n";
    let config = project_with(
        root,
        checks,
        "",
        &agent("\"low\", \"high\"", false, "TASK.md"),
    );
    write(root, ".det/state.json", STALE_RED);
    write(
        root,
        "agent.sh",
        "printf '%s\\n' \"$1\" >> efforts.log\nif [ ! -e moved ]; then\ntouch moved\nprintf '%s' '{\"phase\":\"spec\",\"budget\":3,\"allowance\":2,\"disputed\":false,\"tests_digest\":\"stale\",\"spec_digest\":null,\"dispute\":null,\"disputed_digest\":null,\"approved\":[]}' > .det/state.json\nfi\n",
    );
    let (code, _) = go(root, &config, false);
    assert_eq!(code, 1);
    assert_eq!(
        fs::read_to_string(root.join("efforts.log")).unwrap(),
        "low\nlow\nhigh\n"
    );
}

#[test]
fn agent_is_given_the_prompt_and_told_when_the_spec_covers_transitions() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let checks = "spec = 'true'\ntest = 'true'\ntypes = false\nconformance = 'true'\n";
    let agent = "command = \"sh agent.sh {effort} {prompt}\"\nefforts = [\"low\"]\nsandbox = false\ntask = \"TASK.md\"";
    let config = project_with(root, checks, "", agent);
    write(root, "agent.sh", "printf '%s' \"$2\" > prompt.txt\n");
    let (code, _) = go(root, &config, false);
    assert_eq!(code, 1);
    let prompt = fs::read_to_string(root.join("prompt.txt")).unwrap();
    assert!(prompt.contains("TASK.md"));
    assert!(prompt.contains("so do not test those again"));
}

#[test]
fn agent_is_told_its_phase_and_effort() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", &agent("\"low\"", false, "TASK.md"));
    write(
        root,
        "agent.sh",
        "printf '%s %s %s\\n' \"$DET_ORCHESTRATED\" \"$DET_PHASE\" \"$DET_EFFORT\" > env.txt\n",
    );
    let tools = tempfile::tempdir().unwrap();
    let (code, _) = with_tools(tools.path(), || go(root, &config, false));
    assert_eq!(code, 1);
    assert_eq!(
        fs::read_to_string(root.join("env.txt")).unwrap(),
        "1 red low\n"
    );
}

#[test]
fn sandbox_binds_the_protected_paths_read_only() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", &agent("\"low\"", true, "TASK.md"));
    write(root, ".opencode/plugins/keep.txt", "x\n");
    write(root, "agent.sh", "true\n");
    let tools = tempfile::tempdir().unwrap();
    for name in ["hooks", "pi", "opencode"] {
        fs::create_dir_all(tools.path().join(name)).unwrap();
    }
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
    let code = with_tools(tools.path(), || run(&setup, &mut output));
    assert_eq!(code, 1);
    let args = fs::read_to_string(log).unwrap();
    let lines: Vec<&str> = args.lines().collect();
    for path in [
        root.join(".det"),
        root.join("det.toml"),
        root.join(".opencode").join("plugins"),
        tools.path().join("hooks"),
        tools.path().join("pi"),
        tools.path().join("opencode"),
    ] {
        let text = path.to_string_lossy();
        assert!(lines.contains(&text.as_ref()), "{}", path.display());
    }
}

#[test]
fn timed_out_session_is_logged_and_not_a_failed_command() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(
        root,
        "session_seconds = 1",
        &agent("\"low\"", false, "TASK.md"),
    );
    write(root, "agent.sh", "sleep 5\n");
    let (code, output) = go(root, &config, false);
    assert_eq!(code, 1);
    assert!(!output.contains("the agent command failed"));
    assert!(output.ends_with(
        "[det] red: there are no tests yet: write the tests first, then the code, even at effort low. A person has to look\n"
    ));
    let entries = sessions(root);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["timed_out"], true);
}

#[test]
fn file_the_agent_wrote_through_the_shell_is_restored() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", &agent("\"low\"", false, "TASK.md"));
    write(root, "src/a.rs", "original\n");
    write(root, "agent.sh", "mkdir -p src\necho changed > src/a.rs\n");
    let (code, output) = go(root, &config, false);
    assert_eq!(code, 1);
    assert!(output.contains("[det] restored after shell writes: src/a.rs\n"));
    assert_eq!(
        fs::read_to_string(root.join("src/a.rs")).unwrap(),
        "original\n"
    );
}

#[test]
fn failing_agent_command_refuses_with_its_last_output_lines() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(
        root,
        "output_lines = 2",
        &agent("\"low\"", false, "TASK.md"),
    );
    write(root, "agent.sh", "printf '1\\n2\\n3\\n4\\n5\\n'\nexit 1\n");
    let (code, output) = go(root, &config, false);
    assert_eq!(code, 1);
    assert!(output.ends_with("[det] the agent command failed:\n4\n5\n"));
}

struct BrokenOutput;

impl std::io::Write for BrokenOutput {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("closed"))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn output_that_cannot_be_written_ends_the_run_with_code_1() {
    let _serial = serial();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "", &agent("\"low\"", false, "TASK.md"));
    let setup = Setup {
        root,
        config: &config,
        task: None,
        det: Path::new("det"),
        orchestrated: true,
    };
    assert_eq!(run(&setup, &mut BrokenOutput), 1);
}
