use std::fs;
use std::io::{self, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::behaviours;
use crate::commands;
use crate::config::{Agent, Config};
use crate::exec::{self, Clock};
use crate::files;
use crate::gates::{self, Depth, Gate, Verdict};
use crate::guard;
use crate::hooks;
use crate::objections;
use crate::relay::{self, Reply, Request};
use crate::session::{self, Brief, Usage};
use crate::state::{self, Event, Phase, State, editable};
use crate::store::{self, Record};
use crate::taskfile;
use crate::verify;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const NOTHING_FAILS: &str = "nothing fails: write a failing test first";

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

/// What a session reaches `det` through. The time `det` spends answering is not the
/// session's, and what a session started must not outlive it.
#[derive(Clone, Default)]
struct Relayed {
    clock: Arc<Clock>,
    groups: Arc<Mutex<Vec<u32>>>,
}

impl Relayed {
    fn answer(&self, det: &Path, root: &Path, request: Request) -> io::Result<Reply> {
        let _hold = self.clock.hold();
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
            .process_group(0)
            .spawn()?;
        let group = child.id();
        self.groups.lock().unwrap().push(group);
        if let Some(mut input) = child.stdin.take() {
            input.write_all(request.stdin.as_bytes())?;
        }
        let finished = child.wait_with_output();
        self.groups
            .lock()
            .unwrap()
            .retain(|running| *running != group);
        let finished = finished?;
        Ok(Reply {
            code: finished.status.code().unwrap_or(1),
            stdout: String::from_utf8_lossy(&finished.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&finished.stderr).into_owned(),
        })
    }

    fn stop(&self) {
        for group in self.groups.lock().unwrap().drain(..) {
            unsafe { libc::killpg(group as libc::pid_t, libc::SIGKILL) };
        }
    }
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

/// What a failure looks like to the effort ladder: the same signature after a session
/// means the session changed nothing that the gate can see.
fn signature(reason: &str, gate: &Gate, survivors: &[String]) -> String {
    let mut parts = vec![reason.to_string()];
    parts.extend(
        gate.lines
            .iter()
            .filter(|line| line.starts_with("[det] "))
            .cloned(),
    );
    parts.extend(survivors.iter().map(|survivor| objections::loose(survivor)));
    files::hash(parts.join("\n").as_bytes())
}

fn largest_refused(root: &Path, from_line: usize) -> Option<u64> {
    let text = fs::read_to_string(root.join(".det/log.jsonl")).ok()?;
    text.lines()
        .skip(from_line)
        .filter_map(|line| serde_json::from_str::<Value>(line).ok()?["lines"].as_u64())
        .max()
}

fn log_lines(root: &Path) -> usize {
    fs::read_to_string(root.join(".det/log.jsonl")).map_or(0, |text| text.lines().count())
}

struct Driver<'a> {
    setup: &'a Setup<'a>,
    agent: &'a Agent,
    task: &'a str,
    task_text: String,
    relayed: Relayed,
    socket: PathBuf,
    log_start: usize,
    sessions: u64,
    tokens: u64,
    cost: f64,
}

/// Where one visit to a phase stands on the effort ladder.
#[derive(Default)]
struct Ladder {
    level: usize,
    sessions: u64,
    last_failure: Option<String>,
    last_survivors: Vec<String>,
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
    let task_text = fs::read_to_string(root.join(task))?;
    if let Some(message) = commands::contract_fault(root, config, task, &task_text) {
        return refuse(output, message);
    }
    if let Err(message) = behaviours::open(root, &config.tests, task, &task_text) {
        return refuse(output, message);
    }
    taskfile::remember(root, task)?;
    let mut driver = Driver {
        setup,
        agent,
        task,
        task_text,
        relayed: Relayed::default(),
        socket: root.join(".det").join("socket"),
        log_start: log_lines(root),
        sessions: 0,
        tokens: 0,
        cost: 0.0,
    };
    if agent.sandbox {
        if !on_path("bwrap") {
            return refuse(
                output,
                "the sandbox needs bubblewrap (bwrap): install it, or set `sandbox = false` under [agent]",
            );
        }
        fs::create_dir_all(root.join(".det"))?;
        let (serve_root, det) = (root.to_path_buf(), setup.det.to_path_buf());
        let relayed = driver.relayed.clone();
        relay::serve(&driver.socket, move |request| {
            relayed
                .answer(&det, &serve_root, request)
                .unwrap_or_else(|error| Reply {
                    code: 1,
                    stdout: String::new(),
                    stderr: error.to_string(),
                })
        })?;
    }
    files::seal(root, &verify::globs(config), None)?;
    let build = fs::read(setup.det).map_or_else(|_| String::new(), |bytes| files::hash(&bytes));
    let record = current(root, config)?;
    store::log(
        root,
        record.state.phase,
        json!({"run": task, "det": VERSION, "build": build}),
    )?;
    driver.cycle(output)
}

fn current(root: &Path, config: &Config) -> io::Result<Record> {
    Ok(store::read(root)?.unwrap_or_else(|| gates::initial(root, config)))
}

impl Driver<'_> {
    fn cycle(&mut self, output: &mut dyn Write) -> io::Result<i32> {
        let (root, config) = (self.setup.root, self.setup.config);
        let behaved = !behaviours::listed(&self.task_text).is_empty();
        let mut ladder = Ladder::default();
        let mut red_passed = false;
        loop {
            let record = current(root, config)?;
            let phase = record.state.phase;
            let gate = {
                let mut progress = |line: &str| {
                    let _ = writeln!(output, "{line}");
                };
                gates::judge_with(root, config, &record, Depth::Full, &mut progress)?
            };
            match &gate.verdict {
                Verdict::Refuse(message) => return refuse(output, message),
                Verdict::Advance(event) => {
                    let Some(next) = gates::apply(root, config, *event, None)? else {
                        return refuse(
                            output,
                            format!(
                                "{}: the gate passed but the phase did not move",
                                phase.name()
                            ),
                        );
                    };
                    if *event == Event::CheckFailed {
                        writeln!(
                            output,
                            "[det] red: the checks fail, as they should – the tests ask for code that is not there yet"
                        )?;
                    }
                    let now = next.state.phase;
                    if now != phase {
                        writeln!(
                            output,
                            "[det] phase: {} – only {} can be edited",
                            now.name(),
                            guard::kinds(now)
                        )?;
                    }
                    ladder = Ladder::default();
                    if phase == Phase::Red {
                        red_passed = *event == Event::NewTestsPassed;
                    }
                    if phase == Phase::Refactor && red_passed {
                        return self.complete(output);
                    }
                }
                Verdict::Fail(reason) => {
                    if reason == NOTHING_FAILS && (behaved || ladder.sessions > 0) {
                        return self.complete(output);
                    }
                    let survivors = if reason.ends_with("survives") {
                        objections::waived(root, &verify::known_survivors(root)).1
                    } else {
                        Vec::new()
                    };
                    let failure = signature(reason, &gate, &survivors);
                    if ladder.last_failure.as_deref() == Some(failure.as_str()) {
                        ladder.level += 1;
                    }
                    let efforts = self
                        .agent
                        .phase_efforts
                        .get(phase.name())
                        .unwrap_or(&self.agent.efforts);
                    if ladder.level >= efforts.len() {
                        let last = efforts.last().map_or("", String::as_str);
                        return self.person(
                            output,
                            format!("{}: {reason}, even at effort {last}", phase.name()),
                        );
                    }
                    if ladder.sessions >= config.limits.sessions {
                        return self.person(
                            output,
                            format!(
                                "{}: {reason}, after {} sessions in this phase",
                                phase.name(),
                                ladder.sessions
                            ),
                        );
                    }
                    let effort = efforts[ladder.level].clone();
                    let mut report = gate.lines.clone();
                    report.push(reason.clone());
                    if !survivors.is_empty() {
                        report.push("Seeded bugs that survive:".to_string());
                        report.extend(survivors.iter().cloned());
                    }
                    let again: Vec<&String> = survivors
                        .iter()
                        .filter(|survivor| {
                            ladder.last_survivors.contains(&objections::loose(survivor))
                        })
                        .collect();
                    if !again.is_empty() {
                        report.push(format!(
                            "These survived the last session too: {}. Code that no test can tell apart may be redundant: remove it if the contract does not require it",
                            again.iter().map(|survivor| survivor.as_str()).collect::<Vec<_>>().join(", ")
                        ));
                    }
                    writeln!(
                        output,
                        "[det] {}: {reason} – starting a session at effort {effort}",
                        phase.name()
                    )?;
                    if let Some(code) = self.session(output, &record, &effort, &report)? {
                        return Ok(code);
                    }
                    ladder.sessions += 1;
                    ladder.last_failure = Some(failure);
                    ladder.last_survivors = survivors
                        .iter()
                        .map(|survivor| objections::loose(survivor))
                        .collect();
                }
            }
        }
    }

    /// Runs one session. Gives an exit code only when the run cannot go on.
    fn session(
        &mut self,
        output: &mut dyn Write,
        record: &Record,
        effort: &str,
        report: &[String],
    ) -> io::Result<Option<i32>> {
        let (root, config) = (self.setup.root, self.setup.config);
        let phase = record.state.phase;
        let limits = gates::limits(config);
        let globs = verify::globs(config);
        store::update(
            root,
            || gates::initial(root, config),
            |saved| saved.state.budget = limits.attempts,
        )?;
        let det_text = self.setup.det.to_string_lossy().into_owned();
        let socket_text = self.socket.to_string_lossy().into_owned();
        let lines = (taskfile::step_limit(root, config) as usize)
            .saturating_sub(verify::green_lines(root, config, None)) as u32;
        let missing = behaviours::missing(root, &config.tests, &self.task_text);
        let listed = behaviours::listed(&self.task_text);
        let prompt = session::prompt(&Brief {
            task: self.task,
            det: &det_text,
            attempts: limits.attempts,
            phase,
            spec: &config.spec,
            tests: &config.tests,
            src: &config.src,
            lines,
            covered_by_spec: config.check("conformance").is_some(),
            behaviour: missing.first().or(listed.first()).map(String::as_str),
            report,
        });
        let mut command = self
            .agent
            .command
            .replace("{effort}", effort)
            .replace("{prompt}", &session::quote(&prompt));
        let mut env = vec![
            ("DET_ORCHESTRATED", "1"),
            ("DET_PHASE", phase.name()),
            ("DET_EFFORT", effort),
        ];
        if self.agent.sandbox {
            let mut read_only = vec![
                root.join(".det"),
                root.join("det.toml"),
                root.join(".opencode").join("plugins"),
                self.setup.det.to_path_buf(),
            ];
            if let Some(directory) = self.setup.det.parent() {
                read_only.extend(["hooks", "pi", "opencode"].map(|name| directory.join(name)));
            }
            for path in files::guarded(root, &globs) {
                let blocked = files::kind_of(root, &globs, &path)
                    .is_some_and(|kind| may_not_edit(record.state, kind))
                    || hooks::standing_refusal(root, config, &path, record.state).is_some();
                if blocked {
                    read_only.push(path);
                }
            }
            read_only.retain(|path| path.exists());
            command = session::sandboxed(&command, &read_only);
            env.push(("DET_SOCKET", socket_text.as_str()));
        }
        let started = Instant::now();
        let (outcome, _) = exec::run_clocked(
            &command,
            root,
            Some(Duration::from_secs(config.limits.session_seconds)),
            &env,
            &self.relayed.clock,
        );
        self.relayed.stop();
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
            )
            .map(Some);
        }
        let seconds = started.elapsed().as_secs();
        let usage = session::usage(&outcome.output);
        let (event, shown) = usage_event(&usage);
        let mut entry = json!({
            "session": phase.name(),
            "effort": effort,
            "seconds": seconds,
            "timed_out": outcome.timed_out,
        });
        for (name, value) in event {
            entry[name] = value;
        }
        store::log(root, phase, entry)?;
        let cut = if outcome.timed_out {
            ", cut off at the time limit"
        } else {
            ""
        };
        writeln!(
            output,
            "[det] {}: session at effort {effort} – {seconds} s{shown}{cut}",
            phase.name()
        )?;
        self.sessions += 1;
        self.tokens += usage.output_tokens.unwrap_or(0);
        self.cost += usage.cost_usd.unwrap_or(0.0);
        Ok(None)
    }

    fn person(&self, output: &mut dyn Write, reason: String) -> io::Result<i32> {
        let (root, config) = (self.setup.root, self.setup.config);
        writeln!(output, "[det] {reason}. A person has to look")?;
        if let Some(lines) = largest_refused(root, self.log_start) {
            writeln!(
                output,
                "[det] the largest refused edit would have reached {lines} changed lines and the limit is {}: split the task, or raise `step_lines` in its front matter",
                taskfile::step_limit(root, config)
            )?;
        }
        Ok(1)
    }

    fn complete(&self, output: &mut dyn Write) -> io::Result<i32> {
        let (root, config) = (self.setup.root, self.setup.config);
        let scratch = behaviours::scratch(root, &config.tests, &self.task_text);
        if !scratch.is_empty() {
            writeln!(
                output,
                "[det] test files of this task that carry none of its behaviours: {} – drop them if they are scratch",
                scratch.join(", ")
            )?;
        }
        for (bug, reason) in objections::read(root) {
            writeln!(
                output,
                "[det] objection for a person to settle: {bug} – {reason}"
            )?;
        }
        writeln!(
            output,
            "[det] complete: {} sessions, {} output tokens, ${:.4}",
            self.sessions, self.tokens, self.cost
        )?;
        Ok(0)
    }
}

fn usage_event(usage: &Usage) -> (Vec<(&'static str, Value)>, String) {
    let counts = [
        ("turns", usage.turns),
        ("output_tokens", usage.output_tokens),
        ("cache_read_input_tokens", usage.cache_read_input_tokens),
        (
            "cache_creation_input_tokens",
            usage.cache_creation_input_tokens,
        ),
    ];
    let mut event = Vec::new();
    let mut shown = String::new();
    for (name, value) in counts {
        if let Some(value) = value {
            event.push((name, json!(value)));
            shown.push_str(&format!(", {value} {name}"));
        }
    }
    if let Some(cost_usd) = usage.cost_usd {
        event.push(("cost_usd", json!(cost_usd)));
        shown.push_str(&format!(", {cost_usd} cost_usd"));
    }
    (event, shown)
}
