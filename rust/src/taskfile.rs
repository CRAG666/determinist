use std::fs;
use std::path::{Path, PathBuf};

use crate::config::Config;

pub fn remember(root: &Path, task: &str) -> std::io::Result<()> {
    fs::create_dir_all(root.join(".det"))?;
    fs::write(root.join(".det/task"), format!("{task}\n"))
}

pub fn current(root: &Path) -> Option<String> {
    let stored = fs::read_to_string(root.join(".det/task")).ok()?;
    let path: PathBuf = root.join(stored.trim_end());
    fs::read_to_string(path).ok()
}

pub fn step_lines(text: &str) -> Option<u64> {
    let mut lines = text.lines();
    if lines.next()? != "---" {
        return None;
    }
    let block: Vec<&str> = lines.take_while(|line| *line != "---").collect();
    if text.lines().count() == block.len() + 1 {
        return None;
    }
    let value = block
        .iter()
        .find_map(|line| line.strip_prefix("step_lines: "))?;
    let number: u64 = value.parse().ok()?;
    (number >= 1).then_some(number)
}

pub fn step_limit(root: &Path, config: &Config) -> u64 {
    current(root)
        .and_then(|text| step_lines(&text))
        .unwrap_or(config.limits.step_lines)
}
