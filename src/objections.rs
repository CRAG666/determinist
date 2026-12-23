use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use regex::Regex;

fn path(root: &Path) -> PathBuf {
    root.join(".det").join("objections.json")
}

/// A seeded bug without its line number, so that it is still recognised after an
/// edit moves the line. Several bugs of one file can share it.
pub fn loose(label: &str) -> String {
    Regex::new(r"^(.*?):[0-9]+ ")
        .unwrap()
        .replace(label, "$1 ")
        .into_owned()
}

/// A seeded bug named by the text of its line instead of the line's number: it stays
/// the same bug when the line moves, and no other line shares it by accident.
pub fn key(root: &Path, label: &str) -> Option<String> {
    let parts = Regex::new(r"^(.*?):([0-9]+) `(.*)` → `.*`$")
        .unwrap()
        .captures(label)?;
    let number: usize = parts[2].parse().ok()?;
    let source = fs::read_to_string(root.join(&parts[1])).ok()?;
    let line = source.lines().nth(number.checked_sub(1)?)?.trim();
    line.contains(&parts[3])
        .then(|| format!("{} in `{line}`", loose(label)))
}

pub fn read(root: &Path) -> BTreeMap<String, String> {
    fs::read_to_string(path(root))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn add(root: &Path, key: &str, reason: &str) -> io::Result<()> {
    let mut objections = read(root);
    objections.insert(key.to_string(), reason.to_string());
    fs::create_dir_all(root.join(".det"))?;
    let text = serde_json::to_string(&objections).map_err(io::Error::other)?;
    fs::write(path(root), text)
}

pub fn clear(root: &Path) -> io::Result<()> {
    match fs::remove_file(path(root)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

pub fn waived(root: &Path, survivors: &[String]) -> (Vec<String>, Vec<String>) {
    let objections = read(root);
    survivors
        .iter()
        .cloned()
        .partition(|survivor| key(root, survivor).is_some_and(|key| objections.contains_key(&key)))
}
