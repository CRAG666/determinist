use std::fs;
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::json;

use crate::behaviours;
use crate::checks::{self, Conformance};
use crate::config::Config;
use crate::copies;
use crate::examples;
use crate::files;
use crate::objections;
use crate::state::{Event, Limits, Phase, State, step};
use crate::store::{self, Record};
use crate::syntax;
use crate::taskfile;
use crate::verify;

const SPEC_CHANGED: &str =
    "the spec files changed since the spec phase: restore them, or reopen the spec with `det spec`";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Advance(Event),
    Fail(String),
    Refuse(String),
}

#[derive(Clone, Debug)]
pub struct Gate {
    pub verdict: Verdict,
    pub lines: Vec<String>,
}

/// `Quick` is what a session may ask for: every check, and only the seeded bugs that
/// already survived. `Full` is the gate that decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Depth {
    Full,
    Quick,
}

struct Run<'a> {
    lines: Vec<String>,
    slowest: f64,
    depth: Depth,
    progress: &'a mut dyn FnMut(&str),
}

impl Run<'_> {
    fn say(&mut self, line: String) {
        (self.progress)(&line);
        self.lines.push(line);
    }
}

pub fn limits(config: &Config) -> Limits {
    Limits {
        attempts: config.limits.attempts as u32,
        disputes: config.limits.disputes as u32,
    }
}

pub fn initial(root: &Path, config: &Config) -> Record {
    Record {
        state: State::initial(limits(config)),
        tests_digest: files::digest(root, &config.tests),
        spec_digest: None,
        dispute: None,
        disputed_digest: None,
        approved: Vec::new(),
    }
}

pub fn judge(root: &Path, config: &Config, record: &Record) -> io::Result<Gate> {
    judge_with(root, config, record, Depth::Full, &mut |_| {})
}

pub fn judge_with(
    root: &Path,
    config: &Config,
    record: &Record,
    depth: Depth,
    progress: &mut dyn FnMut(&str),
) -> io::Result<Gate> {
    fs::create_dir_all(root.join(".det"))?;
    if let Err(message) = checks::pinned(root, config) {
        return Ok(Gate {
            verdict: Verdict::Refuse(message),
            lines: Vec::new(),
        });
    }
    let task = taskfile::current(root).unwrap_or_default();
    if let Some(message) = examples::contradictions(&examples::parse(&task)).first() {
        return Ok(Gate {
            verdict: Verdict::Refuse(message.clone()),
            lines: Vec::new(),
        });
    }
    let mut run = Run {
        lines: Vec::new(),
        slowest: 0.0,
        depth,
        progress,
    };
    let verdict = match record.state.phase {
        Phase::Spec => spec(root, config, &mut run)?,
        Phase::Red => red(root, config, record, &mut run)?,
        Phase::Green => green(root, config, record, &mut run)?,
        Phase::Refactor => refactor(root, config, record, &mut run)?,
    };
    Ok(Gate {
        verdict,
        lines: run.lines,
    })
}

pub fn apply(
    root: &Path,
    config: &Config,
    event: Event,
    dispute: Option<&str>,
) -> io::Result<Option<Record>> {
    let (record, stepped) = store::update(
        root,
        || initial(root, config),
        |record| -> io::Result<bool> {
            let Some(state) = step(record.state, event, limits(config)) else {
                return Ok(false);
            };
            let moved = state.phase != record.state.phase;
            record.state = state;
            match event {
                Event::SpecVerified => record.spec_digest = Some(files::digest(root, &config.spec)),
                Event::CheckFailed => verify::record_green_start(root, config)?,
                Event::CycleVerified => verify::record_verified(root, config)?,
                Event::TestDisputed => {
                    record.dispute = dispute.map(str::to_string);
                    record.disputed_digest = Some(files::digest(root, &config.tests));
                }
                Event::TestsCorrected => {
                    record.dispute = None;
                    record.disputed_digest = None;
                }
                _ => {}
            }
            if moved {
                record.tests_digest = files::digest(root, &config.tests);
                record.approved.clear();
            }
            Ok(true)
        },
    )?;
    Ok(if stepped? { Some(record) } else { None })
}

fn plain(
    root: &Path,
    config: &Config,
    phase: Phase,
    name: &str,
    run: &mut Run,
) -> io::Result<bool> {
    if config.check(name).is_none() {
        return Ok(true);
    }
    (run.progress)(&format!("[det] {name}: running"));
    let Some(report) = checks::check(root, config, name) else {
        return Ok(true);
    };
    run.slowest = run.slowest.max(report.seconds);
    let status = if report.passed { "ok" } else { "failed" };
    run.say(format!("[det] {name}: {status}"));
    if !report.passed && !report.shown.is_empty() {
        let kept = root.join(".det").join("checks");
        fs::create_dir_all(&kept)?;
        fs::write(kept.join(format!("{name}.txt")), &report.shown)?;
        run.lines.push(report.shown.clone());
    }
    let shown_chars = report.shown.chars().count();
    let entry = json!({"check": name, "passed": report.passed, "raw_chars": report.raw_chars, "shown_chars": shown_chars});
    store::log(root, phase, entry)?;
    Ok(report.passed)
}

fn contract(root: &Path, config: &Config, phase: Phase, run: &mut Run) -> io::Result<bool> {
    let task = taskfile::current(root).unwrap_or_default();
    let found = examples::parse(&task);
    if found.is_empty() {
        return Ok(true);
    }
    let limit = Duration::from_secs(config.limits.check_seconds);
    let messages = examples::failures(root, &found, limit);
    let passed = messages.is_empty();
    let text = messages.join("\n");
    run.say(format!(
        "[det] contract: {}",
        if passed { "ok" } else { "failed" }
    ));
    if !passed {
        run.lines.push(text.clone());
    }
    let length = text.chars().count();
    store::log(
        root,
        phase,
        json!({"check": "contract", "passed": passed, "raw_chars": length, "shown_chars": length}),
    )?;
    Ok(passed)
}

fn conformance(
    root: &Path,
    config: &Config,
    record: &Record,
    phase: Phase,
    run: &mut Run,
) -> io::Result<bool> {
    if config.check("conformance").is_none() {
        return Ok(true);
    }
    let started = Instant::now();
    let now = files::digest(root, &config.spec);
    let outcome = if record.spec_digest.as_deref() != Some(now.as_str()) {
        Conformance::Differs(SPEC_CHANGED.to_string())
    } else {
        (run.progress)("[det] conformance: running");
        checks::conformance(
            root,
            config,
            Duration::from_secs(config.limits.check_seconds),
            &[],
        )
    };
    run.slowest = run.slowest.max(started.elapsed().as_secs_f64());
    let difference = match outcome {
        Conformance::Conforms { reached, states } => {
            run.say(format!(
                "[det] conformance: ok, {reached} of {states} spec states reached"
            ));
            None
        }
        Conformance::Differs(text) => Some(text),
        Conformance::TimedOut => Some("the conformance command timed out".to_string()),
    };
    if let Some(text) = &difference {
        run.say(format!("[det] conformance: failed – {text}"));
    }
    let passed = difference.is_none();
    store::log(
        root,
        phase,
        json!({"check": "conformance", "passed": passed, "difference": difference}),
    )?;
    Ok(passed)
}

fn checks_run(
    root: &Path,
    config: &Config,
    record: &Record,
    phase: Phase,
    run: &mut Run,
) -> io::Result<bool> {
    if files::files(root, &config.tests).is_empty() {
        run.say("[det] test: no test files yet".to_string());
    } else if !plain(root, config, phase, "test", run)? {
        return Ok(false);
    }
    if !contract(root, config, phase, run)? {
        return Ok(false);
    }
    if !conformance(root, config, record, phase, run)? {
        return Ok(false);
    }
    if phase != Phase::Red && !plain(root, config, phase, "types", run)? {
        return Ok(false);
    }
    for name in config.extra_checks() {
        if !plain(root, config, phase, name, run)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn spec(root: &Path, config: &Config, run: &mut Run) -> io::Result<Verdict> {
    if !plain(root, config, Phase::Spec, "spec", run)? {
        return Ok(Verdict::Fail("the spec check fails".to_string()));
    }
    if run.depth == Depth::Quick {
        return Ok(Verdict::Advance(Event::SpecVerified));
    }
    (run.progress)("[det] spec mutation: seeding bugs in the spec");
    let seeding = match verify::seed_spec(root, config, run.slowest) {
        Ok(Some(seeding)) => seeding,
        Ok(None) => {
            run.say("[det] spec mutation: skipped, there is no .det/spec.dot".to_string());
            return Ok(Verdict::Advance(Event::SpecVerified));
        }
        Err(message) => return Ok(Verdict::Refuse(message)),
    };
    let entry = json!({"check": "spec mutation", "passed": seeding.survivors.is_empty(), "mutants": seeding.count, "survivor": seeding.survivors.first(), "survivors": seeding.survivors});
    store::log(root, Phase::Spec, entry)?;
    match seeding.survivors.first() {
        Some(change) => {
            run.say(format!("[det] spec mutation: failed. With the change {change} the model checker still verifies every invariant, and the spec allows the same behaviour or more. Add the invariant that forbids the new behaviour, or remove the text if it changes nothing"));
            Ok(Verdict::Fail("a seeded spec bug survives".to_string()))
        }
        None => {
            run.say(format!(
                "[det] spec mutation: ok, {} bugs seeded in {}, all detected",
                seeding.count, seeding.scope
            ));
            Ok(Verdict::Advance(Event::SpecVerified))
        }
    }
}

/// A test file whose own syntax is broken fails for the wrong reason: red would pass
/// on it and green would be asked to fix what it may not edit.
fn unreadable(root: &Path, config: &Config) -> Option<String> {
    files::files(root, &config.tests)
        .into_iter()
        .find_map(|path| {
            let language = syntax::language(&copies::suffix(&path))?;
            let line = syntax::broken(language, &fs::read_to_string(&path).ok()?)?;
            let name = path.strip_prefix(root).unwrap_or(&path).display();
            Some(format!("{name}:{line}"))
        })
}

fn red(root: &Path, config: &Config, record: &Record, run: &mut Run) -> io::Result<Verdict> {
    let now = files::digest(root, &config.tests);
    if !config.tests.is_empty() && files::files(root, &config.tests).is_empty() {
        return Ok(Verdict::Fail(
            "there are no tests yet: write the tests first, then the code".to_string(),
        ));
    }
    if let Some(text) = &record.dispute {
        if record.disputed_digest.as_deref() == Some(now.as_str()) {
            return Ok(Verdict::Fail(format!(
                "a test is disputed – {text}. Correct it if it is wrong"
            )));
        }
        return Ok(Verdict::Advance(Event::TestsCorrected));
    }
    if taskfile::current_front(root).refactor_only {
        run.say("[det] the task only restructures code: no failing test is needed".to_string());
        return Ok(Verdict::Advance(Event::NewTestsPassed));
    }
    if !plain(root, config, Phase::Red, "parse", run)? {
        return Ok(Verdict::Fail(
            "the tests do not parse: correct their syntax".to_string(),
        ));
    }
    if config.parse_tests
        && let Some(place) = unreadable(root, config)
    {
        return Ok(Verdict::Fail(format!(
            "{place} does not parse: correct its syntax"
        )));
    }
    if !checks_run(root, config, record, Phase::Red, run)? {
        return Ok(Verdict::Advance(Event::CheckFailed));
    }
    let task = taskfile::current(root).unwrap_or_default();
    let missing = behaviours::missing(root, &config.tests, &task);
    if !missing.is_empty() {
        return Ok(Verdict::Fail(format!(
            "these behaviours have no test yet: {}",
            missing.join(", ")
        )));
    }
    if now == record.tests_digest {
        return Ok(Verdict::Fail(
            "nothing fails: write a failing test first".to_string(),
        ));
    }
    run.say("[det] the new tests already pass: nothing to implement".to_string());
    Ok(Verdict::Advance(Event::NewTestsPassed))
}

fn green(root: &Path, config: &Config, record: &Record, run: &mut Run) -> io::Result<Verdict> {
    if files::digest(root, &config.tests) != record.tests_digest {
        return Ok(Verdict::Fail(
            "the tests changed since the red phase: restore them".to_string(),
        ));
    }
    if checks_run(root, config, record, Phase::Green, run)? {
        Ok(Verdict::Advance(Event::ChecksPassed))
    } else {
        Ok(Verdict::Fail("the checks fail".to_string()))
    }
}

fn refactor(root: &Path, config: &Config, record: &Record, run: &mut Run) -> io::Result<Verdict> {
    if !checks_run(root, config, record, Phase::Refactor, run)? {
        return Ok(Verdict::Fail("the checks fail".to_string()));
    }
    verify::fix(root, config)?;
    if !plain(root, config, Phase::Refactor, "static", run)? {
        return Ok(Verdict::Fail("the static checks fail".to_string()));
    }
    if !plain(root, config, Phase::Refactor, "names", run)? {
        return Ok(Verdict::Fail(
            "the names check fails: write every name as full words".to_string(),
        ));
    }
    (run.progress)("[det] mutation: seeding bugs in the code");
    let seeded = match run.depth {
        Depth::Full => verify::seed_in_copies(root, config, Phase::Refactor, false, run.slowest),
        Depth::Quick => verify::reseed_known(root, config, Phase::Refactor, run.slowest),
    };
    let seeding = match seeded {
        Ok(seeding) => seeding,
        Err(message) => return Ok(Verdict::Refuse(message)),
    };
    let (waived, standing) = objections::waived(root, &seeding.survivors);
    let entry = json!({"check": "mutation", "scope": seeding.scope, "passed": standing.is_empty(), "mutants": seeding.count, "timeouts": seeding.timeouts, "survivor": standing.first(), "survivors": standing, "waived": waived});
    store::log(root, Phase::Refactor, entry)?;
    match standing.first() {
        Some(change) => {
            run.say(format!("[det] mutation: failed. With the change {change} every check still passes. That code is unverified: remove it if nothing requires it, or add the test that tells the difference"));
            Ok(Verdict::Fail("a seeded bug survives".to_string()))
        }
        None => {
            let timeouts = if seeding.timeouts == 0 {
                String::new()
            } else {
                format!(" ({} by timeout)", seeding.timeouts)
            };
            let detected = if waived.is_empty() {
                "all detected".to_string()
            } else {
                format!(
                    "{} left to a person by objection, the rest detected",
                    waived.len()
                )
            };
            run.say(format!(
                "[det] mutation: ok, {} bugs seeded in {}, {detected}{timeouts}",
                seeding.count, seeding.scope
            ));
            Ok(Verdict::Advance(Event::CycleVerified))
        }
    }
}
