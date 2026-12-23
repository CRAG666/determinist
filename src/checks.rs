use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::config::Config;
use crate::exec::{self, Outcome};
use crate::files;
use crate::graph;
use crate::session::offline;

#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub passed: bool,
    pub seconds: f64,
    pub raw_chars: usize,
    pub shown: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Conformance {
    Conforms { reached: usize, states: usize },
    Differs(String),
    TimedOut,
}

pub fn command(config: &Config, name: &str) -> Option<String> {
    let text = config.check(name)?;
    Some(if config.offline {
        offline(text)
    } else {
        text.to_string()
    })
}

fn tail(lines: &[&str], count: u64) -> String {
    let start = lines.len().saturating_sub(count as usize);
    lines[start..].join("\n")
}

pub fn check(root: &Path, config: &Config, name: &str) -> Option<Report> {
    let shell_command = command(config, name)?;
    let limit = Duration::from_secs(config.limits.check_seconds);
    let started = Instant::now();
    let outcome = if name == "spec" {
        model_check(root, config, limit)
    } else {
        exec::run(&shell_command, root, Some(limit), &[])
    };
    let lines: Vec<&str> = outcome.output.lines().collect();
    Some(Report {
        passed: outcome.passed,
        seconds: started.elapsed().as_secs_f64(),
        raw_chars: outcome.output.chars().count(),
        shown: if outcome.passed {
            String::new()
        } else {
            tail(&lines, config.limits.output_lines)
        },
    })
}

pub fn model_check(root: &Path, config: &Config, timeout: Duration) -> Outcome {
    let before: Vec<PathBuf> = files::files(root, &config.spec);
    let shell_command = command(config, "spec").unwrap_or_default();
    let outcome = exec::run(&shell_command, root, Some(timeout), &[]);
    for path in files::files(root, &config.spec) {
        if !before.contains(&path) {
            let _ = fs::remove_file(path);
        }
    }
    outcome
}

pub fn pinned(root: &Path, config: &Config) -> Result<(), String> {
    let limit = Duration::from_secs(config.limits.check_seconds);
    for (shell_command, pinned) in &config.versions {
        let outcome = exec::run(shell_command, root, Some(limit), &[]);
        let printed = outcome.output.trim();
        if printed != pinned.trim() {
            return Err(format!(
                "`{shell_command}` prints `{printed}` and det.toml pins `{pinned}`"
            ));
        }
    }
    Ok(())
}

pub fn conformance(
    root: &Path,
    config: &Config,
    timeout: Duration,
    env: &[(&str, &str)],
) -> Conformance {
    let Ok(dot) = fs::read_to_string(root.join(".det/spec.dot")) else {
        return Conformance::Differs(
            "the spec check left no state graph at .det/spec.dot (TLC: -dump dot,actionlabels .det/spec.dot)"
                .to_string(),
        );
    };
    let graph = match graph::read(&dot) {
        Ok(graph) => graph,
        Err(error) => return Conformance::Differs(error),
    };
    let shell_command = command(config, "conformance").unwrap_or_default();
    let outcome = exec::run(&shell_command, root, Some(timeout), env);
    if outcome.timed_out {
        return Conformance::TimedOut;
    }
    let lines: Vec<&str> = outcome.output.lines().collect();
    match graph::conformance(&graph, &lines) {
        Err(error) => Conformance::Differs(error),
        Ok(reached) if outcome.passed => Conformance::Conforms {
            reached,
            states: graph.states(),
        },
        Ok(_) => {
            let records_free: Vec<&str> = lines
                .iter()
                .copied()
                .filter(|line| !line.starts_with('{'))
                .collect();
            Conformance::Differs(format!(
                "the conformance command failed:\n{}",
                tail(&records_free, config.limits.output_lines)
            ))
        }
    }
}
