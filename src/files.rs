use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use sha2::{Digest, Sha256};

use crate::stamp;
pub use crate::stamp::write_later;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Rules,
    Spec,
    Tests,
    Src,
    Free,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Globs {
    pub spec: Vec<String>,
    pub tests: Vec<String>,
    pub src: Vec<String>,
    pub free: Vec<String>,
}

fn matcher(patterns: &[String]) -> GlobSet {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        if let Ok(glob) = GlobBuilder::new(pattern).literal_separator(true).build() {
            builder.add(glob);
        }
    }
    builder.build().unwrap_or_else(|_| GlobSet::empty())
}

fn rel(root: &Path, path: &Path) -> Option<String> {
    path.strip_prefix(root).ok()?.to_str().map(str::to_owned)
}

fn all_files(directory: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(file_type) if file_type.is_dir() => all_files(&path, found),
            Ok(file_type) if file_type.is_file() => found.push(path),
            _ => {}
        }
    }
}

fn order(root: &Path, mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.sort_by_key(|path| rel(root, path));
    paths.dedup();
    paths
}

pub fn kind_of(root: &Path, globs: &Globs, path: &Path) -> Option<Kind> {
    let name = rel(root, path)?;
    let first = name.split('/').next().unwrap_or("");
    if first == "det.toml" || first == ".det" {
        return Some(Kind::Rules);
    }
    [
        (Kind::Spec, &globs.spec),
        (Kind::Tests, &globs.tests),
        (Kind::Src, &globs.src),
        (Kind::Free, &globs.free),
    ]
    .into_iter()
    .find(|(_, patterns)| matcher(patterns).is_match(&name))
    .map(|(kind, _)| kind)
}

pub fn files(root: &Path, patterns: &[String]) -> Vec<PathBuf> {
    let set = matcher(patterns);
    let mut all = Vec::new();
    all_files(root, &mut all);
    let found = all
        .into_iter()
        .filter(|path| rel(root, path).is_some_and(|name| set.is_match(&name)))
        .collect();
    order(root, found)
}

fn hex(hasher: Sha256) -> String {
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn hash(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex(hasher)
}

pub fn digest(root: &Path, patterns: &[String]) -> String {
    let mut hasher = Sha256::new();
    for path in files(root, patterns) {
        hasher.update(rel(root, &path).unwrap_or_default().as_bytes());
        hasher.update(fs::read(&path).unwrap_or_default());
    }
    hex(hasher)
}

pub fn matches(root: &Path, patterns: &[String], path: &Path) -> bool {
    rel(root, path).is_some_and(|name| matcher(patterns).is_match(&name))
}

pub fn guarded(root: &Path, globs: &Globs) -> Vec<PathBuf> {
    let mut guarded_paths = Vec::new();
    let toml = root.join("det.toml");
    if toml.is_file() {
        guarded_paths.push(toml);
    }
    for patterns in [&globs.spec, &globs.tests, &globs.src] {
        guarded_paths.extend(files(root, patterns));
    }
    guarded_paths
}

fn sealed_of(root: &Path, path: &Path) -> Option<PathBuf> {
    let name = path.strip_prefix(root).ok()?;
    Some(root.join(".det/sealed").join(name))
}

fn copy_sealed(root: &Path, path: &Path) -> io::Result<()> {
    let Some(dest) = sealed_of(root, path) else {
        return Ok(());
    };
    if path.is_file() {
        fs::create_dir_all(dest.parent().unwrap_or(root))?;
        fs::copy(path, &dest)?;
        return Ok(());
    }
    match fs::remove_file(&dest) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

pub fn seal(root: &Path, globs: &Globs, only: Option<&Path>) -> io::Result<()> {
    match only {
        Some(path) => copy_sealed(root, path),
        None => {
            match fs::remove_dir_all(root.join(".det/sealed")) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
            for path in guarded(root, globs) {
                copy_sealed(root, &path)?;
            }
            Ok(())
        }
    }
}

fn is_sealed(root: &Path, path: &Path) -> bool {
    let Some(sealed) = sealed_of(root, path) else {
        return false;
    };
    match (fs::read(path), fs::read(sealed)) {
        (Ok(actual), Ok(expected)) => actual == expected,
        _ => false,
    }
}

pub fn unsealed(root: &Path, globs: &Globs) -> Vec<PathBuf> {
    let sealed_dir = root.join(".det/sealed");
    let mut candidates = guarded(root, globs);
    let mut copies = Vec::new();
    all_files(&sealed_dir, &mut copies);
    for copy in copies {
        if let Ok(name) = copy.strip_prefix(&sealed_dir) {
            candidates.push(root.join(name));
        }
    }
    order(root, candidates)
        .into_iter()
        .filter(|path| !is_sealed(root, path))
        .collect()
}

pub fn restore(root: &Path, globs: &Globs) -> io::Result<Vec<String>> {
    let mut done = Vec::new();
    for path in unsealed(root, globs) {
        let name = rel(root, &path).unwrap_or_default();
        if path.is_file() {
            let rejected = root.join(".det/rejected").join(format!("{name}.rejected"));
            fs::create_dir_all(rejected.parent().unwrap_or(root))?;
            fs::copy(&path, &rejected)?;
        }
        match sealed_of(root, &path).filter(|candidate| candidate.is_file()) {
            Some(sealed) => {
                fs::create_dir_all(path.parent().unwrap_or(root))?;
                stamp::write(&path, &fs::read_to_string(&sealed)?)?;
            }
            None => {
                if path.is_file() {
                    fs::remove_file(&path)?;
                }
            }
        }
        done.push(name);
    }
    Ok(done)
}
