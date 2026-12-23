use std::fs;
use std::path::{Path, PathBuf};

use crate::config::Config;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Front {
    pub step_lines: Option<u64>,
    pub refactor_only: bool,
    pub writes: Vec<String>,
}

pub fn remember(root: &Path, task: &str) -> std::io::Result<()> {
    fs::create_dir_all(root.join(".det"))?;
    fs::write(root.join(".det/task"), format!("{task}\n"))
}

pub fn current(root: &Path) -> Option<String> {
    let stored = fs::read_to_string(root.join(".det/task")).ok()?;
    let path: PathBuf = root.join(stored.trim_end());
    fs::read_to_string(path).ok()
}

fn block(text: &str) -> Option<Vec<&str>> {
    let mut lines = text.lines();
    if lines.next()? != "---" {
        return None;
    }
    let block: Vec<&str> = lines.take_while(|line| *line != "---").collect();
    (text.lines().count() != block.len() + 1).then_some(block)
}

fn value<'text>(block: &[&'text str], key: &str) -> Option<&'text str> {
    block
        .iter()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix(": "))
}

pub fn front(text: &str) -> Front {
    let Some(block) = block(text) else {
        return Front::default();
    };
    Front {
        step_lines: value(&block, "step_lines")
            .and_then(|number| number.parse().ok())
            .filter(|number| *number >= 1),
        refactor_only: value(&block, "kind") == Some("refactor"),
        writes: value(&block, "writes")
            .map(|globs| {
                globs
                    .split(',')
                    .map(|glob| glob.trim().to_string())
                    .filter(|glob| !glob.is_empty())
                    .collect()
            })
            .unwrap_or_default(),
    }
}

pub fn step_lines(text: &str) -> Option<u64> {
    front(text).step_lines
}

pub fn current_front(root: &Path) -> Front {
    current(root).map(|text| front(&text)).unwrap_or_default()
}

pub fn step_limit(root: &Path, config: &Config) -> u64 {
    current_front(root)
        .step_lines
        .unwrap_or(config.limits.step_lines)
}
