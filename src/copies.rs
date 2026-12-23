use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use crate::mutate::{Mutant, Rules, mutants};
use crate::stamp;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub survivors: Vec<String>,
    pub count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bug {
    pub rel: PathBuf,
    pub line: usize,
    pub label: String,
    pub original: String,
    pub text: String,
}

pub fn seed(
    root: &Path,
    sources: &[PathBuf],
    rules: Rules,
    wanted: &(dyn Fn(&Path) -> Option<BTreeSet<usize>> + Sync),
    jobs: usize,
    announce: &(dyn Fn(&str) + Sync),
    detected: &(dyn Fn(&Path) -> bool + Sync),
) -> io::Result<Outcome> {
    let generate = |source: &Path, text: &str| {
        let lines = wanted(source);
        mutants(&suffix(source), text, rules, lines.as_ref())
    };
    let bugs = bugs(root, sources, &generate)?;
    let flags = with_copies(root, jobs.max(1).min(bugs.len()), |copies| {
        each(copies, bugs.len(), &|copy, index| {
            let bug = &bugs[index];
            announce(&bug.label);
            seeded(copy, bug, &bug.original, || detected(copy))
        })
    })?;
    let survivors = bugs
        .iter()
        .zip(flags)
        .filter(|(_, found)| !found)
        .map(|(bug, _)| bug.label.clone())
        .collect();
    Ok(Outcome {
        survivors,
        count: bugs.len(),
    })
}

pub fn suffix(source: &Path) -> String {
    source
        .extension()
        .map(|extension| format!(".{}", extension.to_string_lossy()))
        .unwrap_or_default()
}

pub fn label(rel: &Path, mutant: &Mutant) -> String {
    let changed = if mutant.changed.is_empty() {
        "nothing"
    } else {
        mutant.changed.as_str()
    };
    format!(
        "{}:{} `{}` → `{changed}`",
        rel.display(),
        mutant.line,
        mutant.original
    )
}

pub fn bugs(
    root: &Path,
    sources: &[PathBuf],
    generate: &dyn Fn(&Path, &str) -> Vec<Mutant>,
) -> io::Result<Vec<Bug>> {
    let mut bugs = Vec::new();
    for source in sources {
        let original = fs::read_to_string(source)?;
        let rel = source.strip_prefix(root).unwrap_or(source);
        for mutant in generate(source, &original) {
            bugs.push(Bug {
                rel: rel.to_path_buf(),
                line: mutant.line,
                label: label(rel, &mutant),
                original: original.clone(),
                text: mutant.text,
            });
        }
    }
    Ok(bugs)
}

/// Runs `judge` with the bug written into the copy, then puts `base` back.
pub fn seeded<T>(copy: &Path, bug: &Bug, base: &str, judge: impl FnOnce() -> T) -> io::Result<T> {
    let target = copy.join(&bug.rel);
    stamp::write(&target, &bug.text)?;
    let verdict = judge();
    stamp::write(&target, base)?;
    Ok(verdict)
}

fn clear(root: &Path) -> io::Result<()> {
    match fs::remove_dir_all(root.join(".det/copies")) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Gives `body` as many fresh copies of the project as `jobs`, and removes them after.
pub fn with_copies<T>(
    root: &Path,
    jobs: usize,
    body: impl FnOnce(&[PathBuf]) -> io::Result<T>,
) -> io::Result<T> {
    clear(root)?;
    let made = (0..jobs).try_fold(Vec::new(), |mut copies, number| {
        let copy = root.join(".det/copies").join(number.to_string());
        make_copy(root, &copy)?;
        copies.push(copy);
        Ok::<_, io::Error>(copies)
    });
    let result = made.and_then(|copies| body(&copies));
    let cleared = clear(root);
    let value = result?;
    cleared?;
    Ok(value)
}

/// Does `work` for every index below `count`, one worker per copy. The results come
/// back in index order, whichever worker finished first.
pub fn each<T: Send>(
    copies: &[PathBuf],
    count: usize,
    work: &(dyn Fn(&Path, usize) -> io::Result<T> + Sync),
) -> io::Result<Vec<T>> {
    let next = AtomicUsize::new(0);
    let finished: Vec<io::Result<Vec<(usize, T)>>> = thread::scope(|scope| {
        let handles: Vec<_> = copies
            .iter()
            .map(|copy| {
                let next = &next;
                scope.spawn(move || {
                    let mut done = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::SeqCst);
                        if index >= count {
                            return Ok(done);
                        }
                        done.push((index, work(copy, index)?));
                    }
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect()
    });
    let mut indexed = Vec::with_capacity(count);
    for done in finished {
        indexed.extend(done?);
    }
    indexed.sort_by_key(|(index, _)| *index);
    Ok(indexed.into_iter().map(|(_, value)| value).collect())
}

/// Does `work` once in every copy, all at the same time.
pub fn all(copies: &[PathBuf], work: &(dyn Fn(&Path) -> io::Result<()> + Sync)) -> io::Result<()> {
    thread::scope(|scope| {
        let handles: Vec<_> = copies
            .iter()
            .map(|copy| scope.spawn(move || work(copy)))
            .collect();
        handles
            .into_iter()
            .try_for_each(|handle| handle.join().unwrap())
    })
}

fn make_copy(root: &Path, copy: &Path) -> io::Result<()> {
    fs::create_dir_all(copy)?;
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name == ".det" || name == ".git" {
            continue;
        }
        let status = Command::new("cp")
            .args(["-a", "--reflink=auto"])
            .arg(entry.path())
            .arg(format!("{}/", copy.display()))
            .status()?;
        if !status.success() {
            return Err(io::Error::other("cp failed"));
        }
    }
    let spec = root.join(".det/spec.dot");
    if spec.exists() {
        fs::create_dir_all(copy.join(".det"))?;
        fs::copy(&spec, copy.join(".det/spec.dot"))?;
    }
    Ok(())
}
