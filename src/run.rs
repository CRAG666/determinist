use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::behaviours;
use crate::config::Config;
use crate::examples;
use crate::exec;
use crate::files;
use crate::gates::{self, Verdict};
use crate::guard;
use crate::relay::{self, Reply, Request};
use crate::session::{self, Brief};
use crate::state::{self, Event, Phase, State, editable};

use crate::store;
use crate::taskfile;
use crate::verify;

pub struct Setup<'a> {
    pub root: &'a Path,
    pub config: &'a Config,
    pub task: Option<&'a str>,
    pub det: &'a Path,
    pub orchestrated: bool,
}

pub fn run(setup: &Setup, output: &mut dyn Write) -> i32 {
    match drive(setup, output) {
        Ok(code) => code,
        Err(error) => {
            let _ = writeln!(output, "[det] {error}");
            1
        }
    }
}

fn refuse(output: &mut dyn Write, message: impl std::fmt::Display) -> io::Result<i32> {
    writeln!(output, "[det] {message}")?;
    Ok(1)
}

fn on_path(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| {
        std::env::split_paths(&paths).any(|directory| directory.join(program).is_file())
    })
}

fn answer(det: &Path, root: &Path, request: Request) -> io::Result<Reply> {
    let given = PathBuf::from(&request.cwd);
    let directory = if given.starts_with(root) {
        given
    } else {
        root.to_path_buf()
    };
    let mut child = Command::new(det)
        .args(&request.argv)
        .current_dir(directory)
        .env("DET_ORCHESTRATED", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut input) = child.stdin.take() {
        input.write_all(request.stdin.as_bytes())?;
    }
    let output = child.wait_with_output()?;
    Ok(Reply {
        code: output.status.code().unwrap_or(1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

fn may_not_edit(state: State, kind: files::Kind) -> bool {
    let mapped = match kind {
        files::Kind::Spec => state::Kind::Spec,
        files::Kind::Tests => state::Kind::Tests,
        files::Kind::Src => state::Kind::Src,
        _ => return false,
    };
    !editable(state, mapped)
}

fn drive(setup: &Setup, output: &mut dyn Write) -> io::Result<i32> {
    let root = setup.root;
    let config = setup.config;
    if setup.orchestrated {
        return refuse(output, "`det run` is already driving this session");
    }
    let Some(agent) = &config.agent else {
        return refuse(output, "det.toml has no [agent] table");
    };
    let task = setup.task.unwrap_or(&agent.task);
    if !root.join(task).is_file() {
        return refuse(output, format!("there is no task file at {task}"));
    }
    taskfile::remember(root, task)?;
    let task_text = fs::read_to_string(root.join(task))?;
    if let Some(message) = examples::contradictions(&examples::parse(&task_text)).first() {
        return refuse(output, message);
    }
    let behaved = !behaviours::listed(&task_text).is_empty();
    let socket = root.join(".det").join("socket");
    if agent.sandbox {
        if !on_path("bwrap") {
            return refuse(
                output,
                "the sandbox needs bubblewrap (bwrap): install it, or set `sandbox = false` under [agent]",
            );
        }
        fs::create_dir_all(root.join(".det"))?;
        let (serve_root, det) = (root.to_path_buf(), setup.det.to_path_buf());
        relay::serve(&socket, move |request| {
            answer(&det, &serve_root, request).unwrap_or_else(|error| Reply {
                code: 1,
                stdout: String::new(),
                stderr: error.to_string(),
            })
        })?;
    }
    let globs = verify::globs(config);
    files::seal(root, &globs, None)?;

    let limits = gates::limits(config);
    let det_text = setup.det.to_string_lossy().into_owned();
    let socket_text = socket.to_string_lossy().into_owned();
    let mut level = 0usize;
    let (mut sessions, mut tokens, mut cost) = (0u64, 0u64, 0f64);
    let mut red_passed = false;
    loop {
        let record = match store::read(root)? {
            Some(record) => record,
            None => gates::initial(root, config),
        };
        let phase = record.state.phase;
        let gate = gates::judge(root, config, &record)?;
        for line in &gate.lines {
            writeln!(output, "{line}")?;
        }
        match gate.verdict {
            Verdict::Refuse(message) => return refuse(output, message),
            Verdict::Advance(event) => {
                let Some(next) = gates::apply(root, config, event, None)? else {
                    return refuse(
                        output,
                        format!(
                            "{}: the gate passed but the phase did not move",
                            phase.name()
                        ),
                    );
                };
                let now = next.state.phase;
                if now != phase {
                    writeln!(
                        output,
                        "[det] phase: {} – only {} can be edited",
                        now.name(),
                        guard::kinds(now)
                    )?;
                }
                level = 0;
                if phase == Phase::Red {
                    red_passed = event == Event::NewTestsPassed;
                }
                if phase == Phase::Refactor && red_passed {
                    return complete(output, sessions, tokens, cost);
                }
            }
            Verdict::Fail(reason) => {
                if reason == "nothing fails: write a failing test first" && (behaved || level > 0) {
                    return complete(output, sessions, tokens, cost);
                }
                let efforts = agent
                    .phase_efforts
                    .get(phase.name())
                    .unwrap_or(&agent.efforts);
                if level == efforts.len() {
                    let last = efforts.last().map_or("", String::as_str);
                    return refuse(
                        output,
                        format!(
                            "{}: {reason}, even at effort {last}. A person has to look",
                            phase.name()
                        ),
                    );
                }
                let effort = efforts[level].as_str();
                store::update(
                    root,
                    || gates::initial(root, config),
                    |saved| {
                        saved.state.budget = limits.attempts;
                    },
                )?;
                let mut report = gate.lines.clone();
                report.push(reason);
                if let Ok(text) = fs::read_to_string(verify::survivors_file(root)) {
                    report.push("Seeded bugs that survive:".to_string());
                    report.extend(text.lines().map(str::to_string));
                }
                let lines = (taskfile::step_limit(root, config) as usize)
                    .saturating_sub(verify::green_lines(root, config, None))
                    as u32;
                let prompt = session::prompt(&Brief {
                    task,
                    det: &det_text,
                    attempts: limits.attempts,
                    phase,
                    spec: &config.spec,
                    tests: &config.tests,
                    src: &config.src,
                    lines,
                    covered_by_spec: config.check("conformance").is_some(),
                    report: &report,
                });
                let mut command = agent
                    .command
                    .replace("{effort}", effort)
                    .replace("{prompt}", &session::quote(&prompt));
                let mut env = vec![
                    ("DET_ORCHESTRATED", "1"),
                    ("DET_PHASE", phase.name()),
                    ("DET_EFFORT", effort),
                ];
                if agent.sandbox {
                    let mut read_only = vec![
                        root.join(".det"),
                        root.join("det.toml"),
                        root.join(".opencode").join("plugins"),
                        setup.det.to_path_buf(),
                    ];
                    if let Some(directory) = setup.det.parent() {
                        read_only
                            .extend(["hooks", "pi", "opencode"].map(|name| directory.join(name)));
                    }
                    for path in files::guarded(root, &globs) {
                        let blocked = files::kind_of(root, &globs, &path)
                            .is_some_and(|kind| may_not_edit(record.state, kind));
                        if blocked {
                            read_only.push(path);
                        }
                    }
                    read_only.retain(|path| path.exists());
                    command = session::sandboxed(&command, &read_only);
                    env.push(("DET_SOCKET", socket_text.as_str()));
                }
                let started = Instant::now();
                let outcome = exec::run(
                    &command,
                    root,
                    Some(Duration::from_secs(config.limits.session_seconds)),
                    &env,
                );
                let restored = files::restore(root, &globs)?;
                if !restored.is_empty() {
                    writeln!(
                        output,
                        "[det] restored after shell writes: {}",
                        restored.join(", ")
                    )?;
                }
                if !outcome.passed && !outcome.timed_out {
                    let all: Vec<&str> = outcome.output.lines().collect();
                    let tail = &all[all
                        .len()
                        .saturating_sub(config.limits.output_lines as usize)..];
                    return refuse(
                        output,
                        format!("the agent command failed:\n{}", tail.join("\n")),
                    );
                }
                let seconds = started.elapsed().as_secs();
                let usage = session::usage(&outcome.output);
                let mut event = json!({
                    "session": phase.name(),
                    "effort": effort,
                    "seconds": seconds,
                    "timed_out": outcome.timed_out,
                });
                let mut shown = String::new();
                let counts = [
                    ("turns", usage.turns),
                    ("output_tokens", usage.output_tokens),
                    ("cache_read_input_tokens", usage.cache_read_input_tokens),
                    (
                        "cache_creation_input_tokens",
                        usage.cache_creation_input_tokens,
                    ),
                ];
                for (name, value) in counts {
                    if let Some(value) = value {
                        event[name] = json!(value);
                        shown.push_str(&format!(", {value} {name}"));
                    }
                }
                if let Some(cost_usd) = usage.cost_usd {
                    event["cost_usd"] = json!(cost_usd);
                    shown.push_str(&format!(", {cost_usd} cost_usd"));
                }
                store::log(root, phase, event)?;
                writeln!(
                    output,
                    "[det] {}: session at effort {effort} – {seconds} s{shown}",
                    phase.name()
                )?;
                sessions += 1;
                tokens += usage.output_tokens.unwrap_or(0);
                cost += usage.cost_usd.unwrap_or(0.0);
                let same = store::read(root)?.is_some_and(|saved| saved.state.phase == phase);
                level = if same { level + 1 } else { 0 };
            }
        }
    }
}

fn complete(output: &mut dyn Write, sessions: u64, tokens: u64, cost: f64) -> io::Result<i32> {
    writeln!(
        output,
        "[det] complete: {sessions} sessions, {tokens} output tokens, ${cost:.4}"
    )?;
    Ok(0)
}
