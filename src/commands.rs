use std::io;
use std::path::Path;

use serde_json::json;

use crate::checks;
use crate::config::Config;
use crate::cost;
use crate::files;
use crate::gates::{self, Gate, Verdict};
use crate::state::{Event, Phase, attempts_used};
use crate::store::{self, Record};
use crate::taskfile;
use crate::verify;
use crate::worktasks;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Output {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

pub fn command(
    root: &Path,
    config: &Config,
    name: &str,
    argument: Option<&str>,
    orchestrated: bool,
) -> Output {
    run(root, config, name, argument, orchestrated)
        .unwrap_or_else(|error| refusal(&error.to_string()))
}

fn run(
    root: &Path,
    config: &Config,
    name: &str,
    argument: Option<&str>,
    orchestrated: bool,
) -> io::Result<Output> {
    let argument = argument.unwrap_or_default();
    match name {
        "status" => status(root, config),
        "test" => test(root, config),
        "next" => next(root, config, orchestrated),
        "spec" => spec(root, config),
        "dispute" => dispute(root, config, argument),
        "hypothesis" => hypothesis(root, config, argument),
        "mutate" => mutate(root, config),
        "trust" => trust(root, config, orchestrated),
        "task" => task(root, config, argument),
        "spent" => spent(root, config, argument),
        "cost" => Ok(printed(cost::line(&cost::totals(root)))),
        other => Ok(refusal(&format!("unknown command: {other}"))),
    }
}

fn refusal(message: &str) -> Output {
    Output {
        code: 1,
        stderr: format!("[det] {message}\n"),
        ..Default::default()
    }
}

fn printed(text: String) -> Output {
    Output {
        code: 0,
        stdout: format!("{text}\n"),
        ..Default::default()
    }
}

fn lines_text(lines: &[String]) -> String {
    lines.iter().map(|line| format!("{line}\n")).collect()
}

fn phase_text(phase: Phase) -> String {
    let kinds = match phase {
        Phase::Spec => "spec",
        Phase::Red => "tests",
        Phase::Green => "src",
        Phase::Refactor => "src or tests",
    };
    format!("[det] phase: {} – only {kinds} can be edited", phase.name())
}

fn current(root: &Path, config: &Config) -> io::Result<Record> {
    Ok(store::read(root)?.unwrap_or_else(|| gates::initial(root, config)))
}

fn status(root: &Path, config: &Config) -> io::Result<Output> {
    let record = current(root, config)?;
    let phase = record.state.phase;
    let lines = match phase {
        Phase::Green => verify::green_lines(root, config, None),
        _ => 0,
    };
    let used = attempts_used(record.state, gates::limits(config));
    let limit = config.limits.attempts;
    let step = taskfile::step_limit(root, config);
    Ok(printed(format!(
        "{} – attempts {used}/{limit} – changed lines in green {lines}/{step}",
        phase_text(phase)
    )))
}

fn test(root: &Path, config: &Config) -> io::Result<Output> {
    let record = current(root, config)?;
    let Gate { verdict, lines } = gates::judge(root, config, &record)?;
    match verdict {
        Verdict::Advance(_) => Ok(Output {
            code: 0,
            stdout: format!(
                "{}[det] {} is complete\n",
                lines_text(&lines),
                record.state.phase.name()
            ),
            ..Default::default()
        }),
        Verdict::Fail(reason) => fail(root, config, record.state.phase, &lines, &reason),
        Verdict::Refuse(message) => Ok(refusal(&message)),
    }
}

fn fail(
    root: &Path,
    config: &Config,
    phase: Phase,
    lines: &[String],
    reason: &str,
) -> io::Result<Output> {
    let mut stdout = lines_text(lines);
    if phase != Phase::Red {
        let after = gates::apply(root, config, Event::GateFailed, None)?;
        let record = match after {
            Some(record) => record,
            None => current(root, config)?,
        };
        let used = attempts_used(record.state, gates::limits(config));
        let limit = config.limits.attempts;
        stdout.push_str(&format!("[det] attempt {used}/{limit}\n"));
    }
    Ok(Output {
        code: 1,
        stdout,
        stderr: format!("[det] {reason}\n"),
    })
}

fn next(root: &Path, config: &Config, orchestrated: bool) -> io::Result<Output> {
    if orchestrated {
        return Ok(refusal(
            "`det run` advances the phases: stop when `det test` says the phase is complete",
        ));
    }
    let mut stdout = String::new();
    loop {
        let record = current(root, config)?;
        let Gate { verdict, lines } = gates::judge(root, config, &record)?;
        stdout.push_str(&lines_text(&lines));
        match verdict {
            Verdict::Advance(event) => {
                gates::apply(root, config, event, None)?;
                if event == Event::TestsCorrected {
                    continue;
                }
                let phase = current(root, config)?.state.phase;
                stdout.push_str(&format!("{}\n", phase_text(phase)));
                return Ok(Output {
                    code: 0,
                    stdout,
                    ..Default::default()
                });
            }
            Verdict::Fail(reason) => {
                return fail(root, config, record.state.phase, &lines, &reason);
            }
            Verdict::Refuse(message) => return Ok(refusal(&message)),
        }
    }
}

fn spec(root: &Path, config: &Config) -> io::Result<Output> {
    if current(root, config)?.state.phase != Phase::Red {
        return Ok(refusal("the spec can only be reopened from the red phase"));
    }
    match gates::apply(root, config, Event::SpecReopened, None)? {
        Some(record) => Ok(printed(phase_text(record.state.phase))),
        None => Ok(refusal(
            "a disputed test must be corrected before the spec is reopened",
        )),
    }
}

fn dispute(root: &Path, config: &Config, reason: &str) -> io::Result<Output> {
    let record = current(root, config)?;
    let phase = record.state.phase;
    if phase != Phase::Green {
        return Ok(refusal("a test can only be disputed from the green phase"));
    }
    if record.state.allowance == 0 {
        return Ok(refusal(
            "this cycle has used its disputes: stop and report what is wrong",
        ));
    }
    store::log(root, phase, json!({"dispute": reason}))?;
    let after = gates::apply(root, config, Event::TestDisputed, Some(reason))?.unwrap_or(record);
    Ok(printed(phase_text(after.state.phase)))
}

fn hypothesis(root: &Path, config: &Config, cause: &str) -> io::Result<Output> {
    let record = current(root, config)?;
    if record.state.budget > 0 {
        return Ok(refusal(
            "a hypothesis is only needed once the attempt budget is spent",
        ));
    }
    store::log(root, record.state.phase, json!({"hypothesis": cause}))?;
    gates::apply(root, config, Event::Hypothesis, None)?;
    Ok(printed(
        "[det] hypothesis recorded, attempt budget reset".to_string(),
    ))
}

fn mutate(root: &Path, config: &Config) -> io::Result<Output> {
    let mut seconds = 0.0;
    if !files::files(root, &config.tests).is_empty()
        && let Some(report) = checks::check(root, config, "test")
    {
        if !report.passed {
            return Ok(Output {
                code: 1,
                stdout: format!("[det] test: failed\n{}\n", report.shown),
                ..Default::default()
            });
        }
        seconds = report.seconds;
    }
    let seeding = match verify::seed_in_copies(root, config, Phase::Refactor, true, seconds) {
        Ok(seeding) => seeding,
        Err(message) => return Ok(refusal(&message)),
    };
    match seeding.survivors.first() {
        Some(change) => Ok(Output {
            code: 1,
            stdout: format!(
                "[det] mutation: failed. With the change {change} every check still passes. That code is unverified: remove it if nothing requires it, or add the test that tells the difference\n"
            ),
            ..Default::default()
        }),
        None => {
            let timeouts = if seeding.timeouts == 0 {
                String::new()
            } else {
                format!(" ({} by timeout)", seeding.timeouts)
            };
            Ok(printed(format!(
                "[det] mutation: ok, {} bugs seeded in {}, all detected{timeouts}",
                seeding.count, seeding.scope
            )))
        }
    }
}

fn task(root: &Path, config: &Config, argument: &str) -> io::Result<Output> {
    let words: Vec<&str> = argument.split_whitespace().collect();
    match words.as_slice() {
        ["start", name] => match worktasks::start(root, name) {
            Ok(path) => Ok(printed(format!(
                "[det] task {name}: work in {}",
                path.display()
            ))),
            Err(message) => Ok(refusal(&message)),
        },
        ["accept", name] => match worktasks::accept(root, config, name) {
            Ok(()) => Ok(printed(format!("[det] task {name}: accepted"))),
            Err(message) => Ok(refusal(&message)),
        },
        _ => Ok(refusal("usage: det task start NAME | det task accept NAME")),
    }
}

fn spent(root: &Path, config: &Config, argument: &str) -> io::Result<Output> {
    let mut parts = argument.splitn(3, ' ');
    let tokens = parts.next().and_then(|text| text.parse::<u64>().ok());
    let usd = parts
        .next()
        .and_then(|text| text.parse::<f64>().ok())
        .filter(|usd| usd.is_finite());
    let (Some(tokens), Some(usd)) = (tokens, usd) else {
        return Ok(refusal("usage: det spent TOKENS USD [NOTE]"));
    };
    let note = parts.next().unwrap_or_default();
    let phase = current(root, config)?.state.phase;
    cost::spent(root, phase, tokens, usd, note)?;
    Ok(printed(cost::line(&cost::totals(root))))
}

fn trust(root: &Path, config: &Config, orchestrated: bool) -> io::Result<Output> {
    if orchestrated {
        return Ok(refusal("only a person takes code as verified"));
    }
    verify::record_verified(root, config)?;
    Ok(printed(
        "[det] the current code and tests are taken as verified: from now on bugs are seeded only in the lines that change".to_string(),
    ))
}
