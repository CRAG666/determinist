use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::exec::{Outcome, run};
use crate::files::{digest, files, matches};
use crate::objections;
use crate::session::quote;
use crate::store::{read, update};
use crate::verify::record_verified;

const LEFT_OUT: [&str; 4] = ["copies", "socket", "lock", "mutating.json"];

pub fn start(root: &Path, name: &str) -> Result<PathBuf, String> {
    if !valid_name(name) {
        return Err("a task name is made of lowercase letters, digits and -".to_string());
    }
    let (top, inside) = top_and_inside(root)?;
    let checkout = checkout_of(&top, name);
    checked(
        &top,
        &format!(
            "worktree add -q {} -b det/{name}",
            quote(&checkout.to_string_lossy())
        ),
    )?;
    let from = root.join(".det");
    if from.is_dir() {
        copy_tree(&from, &checkout.join(&inside).join(".det"), true)
            .map_err(|error| error.to_string())?;
    }
    Ok(checkout.join(inside))
}

pub fn accept(root: &Path, config: &Config, name: &str) -> Result<(), String> {
    let initial = read(root)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "the project has no det state yet".to_string())?;
    let (top, inside) = top_and_inside(root)?;
    let checkout = checkout_of(&top, name);
    if !checked(&checkout, "status --porcelain")?.trim().is_empty() {
        return Err("the task's checkout has changes that are not committed".to_string());
    }
    let waiting = objections::read(&checkout.join(inside)).len();
    if waiting > 0 {
        return Err(format!(
            "the task left {waiting} objections for a person: look at each one in its checkout, then run `det settle` there"
        ));
    }
    let merged = git(&top, &format!("merge -q --no-edit det/{name}"));
    if !merged.passed {
        git(&top, "merge --abort");
        return Err(format!(
            "the task does not merge cleanly: {}",
            merged.output.trim()
        ));
    }
    record_verified(root, config).map_err(|error| error.to_string())?;
    let tests_digest = digest(root, &config.tests);
    update(
        root,
        || initial,
        |record| record.tests_digest = tests_digest,
    )
    .map_err(|error| error.to_string())?;
    checked(
        &top,
        &format!(
            "worktree remove --force {}",
            quote(&checkout.to_string_lossy())
        ),
    )?;
    checked(&top, &format!("branch -D det/{name}"))?;
    Ok(())
}

fn claims_path(root: &Path) -> PathBuf {
    root.join(".det").join("tasks.json")
}

fn claims(root: &Path) -> BTreeMap<String, Vec<String>> {
    fs::read_to_string(claims_path(root))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn write_claims(root: &Path, claims: &BTreeMap<String, Vec<String>>) -> Result<(), String> {
    fs::create_dir_all(root.join(".det"))
        .and_then(|()| fs::write(claims_path(root), serde_json::to_string(claims)?))
        .map_err(|error| error.to_string())
}

fn shared(root: &Path, ours: &[String], theirs: &[String]) -> Option<String> {
    let existing = files(root, ours)
        .into_iter()
        .find(|path| matches(root, theirs, path))
        .map(|path| {
            path.strip_prefix(root)
                .unwrap_or(&path)
                .display()
                .to_string()
        });
    let named = |patterns: &[String], others: &[String]| {
        patterns
            .iter()
            .find(|pattern| matches(root, others, &root.join(pattern)))
            .cloned()
    };
    existing
        .or_else(|| named(ours, theirs))
        .or_else(|| named(theirs, ours))
}

/// Registers the files a task may write. Two open tasks may not write the same file:
/// each would pass its gates alone and the merge would conflict.
pub fn claim(root: &Path, name: &str, writes: &[String]) -> Result<(), String> {
    let mut claims = claims(root);
    for (other, theirs) in &claims {
        if other != name
            && let Some(file) = shared(root, writes, theirs)
        {
            return Err(format!(
                "the task {name} writes {file}, and so does the open task {other}: run one after the other, or give each its own files"
            ));
        }
    }
    claims.insert(name.to_string(), writes.to_vec());
    write_claims(root, &claims)
}

pub fn release(root: &Path, name: &str) -> Result<(), String> {
    let mut claims = claims(root);
    if claims.remove(name).is_some() {
        write_claims(root, &claims)?;
    }
    Ok(())
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
        })
}

fn checkout_of(top: &Path, name: &str) -> PathBuf {
    let last = top.file_name().unwrap_or_default().to_string_lossy();
    top.with_file_name(format!("{last}.det-{name}"))
}

fn top_and_inside(root: &Path) -> Result<(PathBuf, PathBuf), String> {
    let text = checked(root, "rev-parse --show-toplevel")?;
    let top = fs::canonicalize(text.trim()).map_err(|error| error.to_string())?;
    let root = fs::canonicalize(root).map_err(|error| error.to_string())?;
    let inside = root
        .strip_prefix(&top)
        .map_err(|error| error.to_string())?
        .to_path_buf();
    Ok((top, inside))
}

fn copy_tree(from: &Path, to: &Path, top: bool) -> io::Result<()> {
    if !from.is_dir() {
        return fs::copy(from, to).map(drop);
    }
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        if top
            && name
                .to_str()
                .is_some_and(|file_name| LEFT_OUT.contains(&file_name))
        {
            continue;
        }
        copy_tree(&entry.path(), &to.join(&name), false)?;
    }
    Ok(())
}

fn git(directory: &Path, command: &str) -> Outcome {
    run(&format!("git {command}"), directory, None, &[])
}

fn checked(directory: &Path, command: &str) -> Result<String, String> {
    let outcome = git(directory, command);
    if outcome.passed {
        Ok(outcome.output)
    } else {
        Err(outcome.output.trim().to_string())
    }
}
