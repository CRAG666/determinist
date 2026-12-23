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

fn tail(lines: &[&str], n: u64) -> String {
    let start = lines.len().saturating_sub(n as usize);
    lines[start..].join("\n")
}

pub fn check(root: &Path, config: &Config, name: &str) -> Option<Report> {
    let cmd = command(config, name)?;
    let limit = Duration::from_secs(config.limits.check_seconds);
    let started = Instant::now();
    let out = if name == "spec" {
        model_check(root, config, limit)
    } else {
        exec::run(&cmd, root, Some(limit), &[])
    };
    let lines: Vec<&str> = out.output.lines().collect();
    Some(Report {
        passed: out.passed,
        seconds: started.elapsed().as_secs_f64(),
        raw_chars: out.output.chars().count(),
        shown: if out.passed {
            String::new()
        } else {
            tail(&lines, config.limits.output_lines)
        },
    })
}

pub fn model_check(root: &Path, config: &Config, timeout: Duration) -> Outcome {
    let before: Vec<PathBuf> = files::files(root, &config.spec);
    let cmd = command(config, "spec").unwrap_or_default();
    let out = exec::run(&cmd, root, Some(timeout), &[]);
    for path in files::files(root, &config.spec) {
        if !before.contains(&path) {
            let _ = fs::remove_file(path);
        }
    }
    out
}

pub fn pinned(root: &Path, config: &Config) -> Result<(), String> {
    let limit = Duration::from_secs(config.limits.check_seconds);
    for (cmd, pinned) in &config.versions {
        let out = exec::run(cmd, root, Some(limit), &[]);
        let printed = out.output.trim();
        if printed != pinned.trim() {
            return Err(format!(
                "`{cmd}` prints `{printed}` and det.toml pins `{pinned}`"
            ));
        }
    }
    Ok(())
}

pub fn conformance(root: &Path, config: &Config, timeout: Duration) -> Conformance {
    let Ok(dot) = fs::read_to_string(root.join(".det/spec.dot")) else {
        return Conformance::Differs(
            "the spec check left no state graph at .det/spec.dot (TLC: -dump dot,actionlabels .det/spec.dot)"
                .to_string(),
        );
    };
    let graph = match graph::read(&dot) {
        Ok(graph) => graph,
        Err(e) => return Conformance::Differs(e),
    };
    let cmd = command(config, "conformance").unwrap_or_default();
    let out = exec::run(&cmd, root, Some(timeout), &[]);
    if out.timed_out {
        return Conformance::TimedOut;
    }
    let lines: Vec<&str> = out.output.lines().collect();
    match graph::conformance(&graph, &lines) {
        Err(e) => Conformance::Differs(e),
        Ok(reached) if out.passed => Conformance::Conforms {
            reached,
            states: graph.states(),
        },
        Ok(_) => {
            let records_free: Vec<&str> = lines
                .iter()
                .copied()
                .filter(|l| !l.starts_with('{'))
                .collect();
            Conformance::Differs(format!(
                "the conformance command failed:\n{}",
                tail(&records_free, config.limits.output_lines)
            ))
        }
    }
}
