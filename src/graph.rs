use crate::tla::{canonical, parse_state};
use regex::Regex;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Graph {
    pub initial: BTreeSet<String>,
    pub steps: BTreeMap<(String, String), BTreeSet<String>>,
}

impl Graph {
    pub fn states(&self) -> usize {
        let mut all: BTreeSet<&str> = self.initial.iter().map(String::as_str).collect();
        for ((from, _), to) in &self.steps {
            all.insert(from);
            all.extend(to.iter().map(String::as_str));
        }
        all.len()
    }
}

pub fn read(dot: &str) -> Result<Graph, String> {
    let node =
        Regex::new(r#"(?m)^\s*(-?\d+)\s*\[label="((?:[^"\\]|\\.)*)"(,\s*style\s*=\s*filled)?.*$"#)
            .unwrap();
    let edge =
        Regex::new(r#"(?m)^\s*(-?\d+)\s*->\s*(-?\d+)\s*\[label="((?:[^"\\]|\\.)*)""#).unwrap();

    let mut ids = BTreeMap::new();
    let mut initial = BTreeSet::new();
    for captures in node.captures_iter(dot) {
        let state = canonical(&parse_state(&unescape(&captures[2]))?);
        if captures.get(3).is_some() {
            initial.insert(state.clone());
        }
        ids.insert(captures[1].to_string(), state);
    }

    let mut steps: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    for captures in edge.captures_iter(dot) {
        let Some(from) = ids.get(&captures[1]) else {
            continue;
        };
        let action: String = unescape(&captures[3]).split_whitespace().collect();
        let targets = steps.entry((from.clone(), action)).or_default();
        if let Some(to) = ids.get(&captures[2]) {
            targets.insert(to.clone());
        }
    }
    Ok(Graph { initial, steps })
}

pub fn conformance(graph: &Graph, lines: &[&str]) -> Result<usize, String> {
    let mut visited = BTreeSet::new();
    let mut taken = BTreeSet::new();
    for line in lines.iter().filter(|candidate| candidate.starts_with('{')) {
        let bad = || {
            format!(
                "invalid record from the conformance command: {}",
                line.chars().take(200).collect::<String>()
            )
        };
        let record: Value = serde_json::from_str(line).map_err(|_| bad())?;
        if let Some(init) = record.get("init") {
            let state = canonical(init);
            if !graph.initial.contains(&state) {
                return Err(format!(
                    "the code starts in {}; the spec starts in {}",
                    cut(&state),
                    cut(&first(&graph.initial))
                ));
            }
            visited.insert(state);
            continue;
        }
        let (Some(from), Some(action), Some(to)) = (
            record.get("from"),
            record.get("action").and_then(Value::as_str),
            record.get("to"),
        ) else {
            return Err(bad());
        };
        let (from, to) = (canonical(from), canonical(to));
        let action: String = action.split_whitespace().collect();
        let targets = graph
            .steps
            .get(&(from.clone(), action.clone()))
            .ok_or_else(|| {
                format!(
                    "the code accepts {action} in state {}; the spec forbids it",
                    cut(&from)
                )
            })?;
        if !targets.contains(&to) {
            return Err(format!(
                "after {action} in state {} the code reaches {}; the spec says {}",
                cut(&from),
                cut(&to),
                cut(&first(targets))
            ));
        }
        visited.insert(from.clone());
        visited.insert(to);
        taken.insert((from, action));
    }
    if visited.is_empty() {
        return Err("the conformance command printed no states".into());
    }
    for key in graph.steps.keys() {
        if visited.contains(&key.0) && !taken.contains(key) {
            return Err(format!(
                "the spec allows {} in state {}; the code rejects it",
                key.1,
                cut(&key.0)
            ));
        }
    }
    Ok(visited.len())
}

fn unescape(text: &str) -> String {
    let mut unescaped = String::new();
    let mut chars = text.chars();
    while let Some(character) = chars.next() {
        if character != '\\' {
            unescaped.push(character);
        } else if let Some(escaped) = chars.next() {
            unescaped.push(if escaped == 'n' { '\n' } else { escaped });
        }
    }
    unescaped
}

fn first(set: &BTreeSet<String>) -> String {
    set.first().cloned().unwrap_or_default()
}

fn cut(text: &str) -> String {
    match text.char_indices().nth(300) {
        Some((index, _)) => format!("{}…", &text[..index]),
        None => text.to_string(),
    }
}
