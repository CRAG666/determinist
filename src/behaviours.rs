use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::files;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Baseline {
    pub task: String,
    pub behaviours: Vec<String>,
    pub tests: BTreeMap<String, String>,
}

pub fn listed(task: &str) -> Vec<String> {
    let item = Regex::new(r"^ *[-*] (B[0-9]+):").unwrap();
    let mut found: Vec<String> = Vec::new();
    let mut in_fence = false;
    for line in task.lines() {
        if line.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if let Some(caps) = item.captures(line) {
            let identifier = caps[1].to_string();
            if !found.contains(&identifier) {
                found.push(identifier);
            }
        }
    }
    found
}

fn baseline_path(root: &Path) -> PathBuf {
    root.join(".det").join("baseline.json")
}

pub fn baseline(root: &Path) -> Option<Baseline> {
    let text = fs::read_to_string(baseline_path(root)).ok()?;
    serde_json::from_str(&text).ok()
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

fn names(identifier: &str) -> Regex {
    Regex::new(&format!(
        r"(?i)^\s*(?:pub\s+|async\s+)*(?:fn|def|func|function|test|it|describe)\b.*?[^a-z0-9_](?:test_?)?{}(?:[^a-z0-9]|$)",
        regex::escape(identifier)
    ))
    .unwrap()
}

fn carried(body: &str, identifier: &str) -> bool {
    let pattern = names(identifier);
    body.lines().any(|line| pattern.is_match(line))
}

/// The test files a behaviour of the current task can be counted in: the ones that
/// are new or changed since the task began. Without a baseline every file counts.
fn of_task(root: &Path, tests: &[String]) -> Vec<(String, String)> {
    let before = baseline(root).map(|stored| stored.tests);
    files::files(root, tests)
        .into_iter()
        .filter_map(|path| {
            let body = fs::read_to_string(&path).ok()?;
            let name = relative(root, &path);
            let unchanged = before
                .as_ref()
                .and_then(|digests| digests.get(&name))
                .is_some_and(|digest| *digest == files::hash(body.as_bytes()));
            (!unchanged).then_some((name, body))
        })
        .collect()
}

pub fn covered(root: &Path, tests: &[String], identifiers: &[String]) -> BTreeSet<String> {
    let bodies = of_task(root, tests);
    identifiers
        .iter()
        .filter(|identifier| bodies.iter().any(|(_, body)| carried(body, identifier)))
        .cloned()
        .collect()
}

pub fn missing(root: &Path, tests: &[String], task: &str) -> Vec<String> {
    let wanted = listed(task);
    let done = covered(root, tests, &wanted);
    wanted.into_iter().filter(|id| !done.contains(id)).collect()
}

/// Test files written in this task that carry none of its behaviours.
pub fn scratch(root: &Path, tests: &[String], task: &str) -> Vec<String> {
    let wanted = listed(task);
    if wanted.is_empty() || baseline(root).is_none() {
        return Vec::new();
    }
    of_task(root, tests)
        .into_iter()
        .filter(|(_, body)| !wanted.iter().any(|identifier| carried(body, identifier)))
        .map(|(name, _)| name)
        .collect()
}

struct Opening {
    stored: Option<Baseline>,
    accepted: Vec<(String, String)>,
    wanted: Vec<String>,
    taken: Vec<String>,
}

fn opening(root: &Path, tests: &[String], task: &str, text: &str) -> Opening {
    let wanted = listed(text);
    let stored = baseline(root).filter(|stored| {
        stored.task == task
            && (stored.behaviours.is_empty() && wanted.is_empty()
                || wanted.iter().any(|id| stored.behaviours.contains(id)))
    });
    let accepted: Vec<(String, String)> = files::files(root, tests)
        .iter()
        .filter_map(|path| {
            let body = fs::read_to_string(path).ok()?;
            Some((relative(root, path), body))
        })
        .filter(|(name, body)| match &stored {
            None => true,
            Some(stored) => stored.tests.get(name) == Some(&files::hash(body.as_bytes())),
        })
        .collect();
    let known: &[String] = stored.as_ref().map_or(&[], |stored| &stored.behaviours);
    let taken = wanted
        .iter()
        .filter(|id| !known.contains(id))
        .filter_map(|id| {
            let (name, _) = accepted.iter().find(|(_, body)| carried(body, id))?;
            Some(format!("{id} ({name})"))
        })
        .collect();
    Opening {
        stored,
        accepted,
        wanted,
        taken,
    }
}

/// The task's behaviour numbers that a test from before the task already carries.
/// Such a number would count as covered without any work.
pub fn collisions(root: &Path, tests: &[String], task: &str, text: &str) -> Vec<String> {
    opening(root, tests, task, text).taken
}

pub fn collision_message(taken: &[String]) -> String {
    format!(
        "these behaviour numbers are already carried by a test: {}. Give this task's behaviours numbers no test carries, for example with the task's number in front",
        taken.join(", ")
    )
}

/// Begins or resumes a task: from here on a behaviour counts only in the test files
/// that are new or changed since this moment.
pub fn open(root: &Path, tests: &[String], task: &str, text: &str) -> Result<(), String> {
    let opening = opening(root, tests, task, text);
    if !opening.taken.is_empty() {
        return Err(collision_message(&opening.taken));
    }
    let kept = Baseline {
        task: task.to_string(),
        behaviours: opening.wanted,
        tests: match opening.stored {
            Some(stored) => stored.tests,
            None => opening
                .accepted
                .iter()
                .map(|(name, body)| (name.clone(), files::hash(body.as_bytes())))
                .collect(),
        },
    };
    write(root, &kept).map_err(|error| error.to_string())
}

fn write(root: &Path, kept: &Baseline) -> io::Result<()> {
    fs::create_dir_all(root.join(".det"))?;
    let text = serde_json::to_string(kept).map_err(io::Error::other)?;
    fs::write(baseline_path(root), text)
}
