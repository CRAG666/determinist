use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use regex::Regex;

use crate::files;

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

pub fn covered(root: &Path, tests: &[String], identifiers: &[String]) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for path in files::files(root, tests) {
        let Ok(body) = fs::read_to_string(&path) else {
            continue;
        };
        for identifier in identifiers {
            let pattern = format!(
                r"(^|[^A-Za-z0-9_]){}_",
                regex::escape(&identifier.to_lowercase())
            );
            if Regex::new(&pattern).unwrap().is_match(&body) {
                found.insert(identifier.clone());
            }
        }
    }
    found
}

pub fn missing(root: &Path, tests: &[String], task: &str) -> Vec<String> {
    let wanted = listed(task);
    let done = covered(root, tests, &wanted);
    wanted.into_iter().filter(|id| !done.contains(id)).collect()
}
