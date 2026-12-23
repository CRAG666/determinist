use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::mutate::{Rules, mutants};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub survivors: Vec<String>,
    pub count: usize,
}

struct Bug {
    rel: PathBuf,
    label: String,
    original: String,
    text: String,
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
    clear(root)?;
    let result = run(root, sources, rules, wanted, jobs, announce, detected);
    let cleared = clear(root);
    let outcome = result?;
    cleared?;
    Ok(outcome)
}

fn clear(root: &Path) -> io::Result<()> {
    match fs::remove_dir_all(root.join(".det/copies")) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

fn run(
    root: &Path,
    sources: &[PathBuf],
    rules: Rules,
    wanted: &(dyn Fn(&Path) -> Option<BTreeSet<usize>> + Sync),
    jobs: usize,
    announce: &(dyn Fn(&str) + Sync),
    detected: &(dyn Fn(&Path) -> bool + Sync),
) -> io::Result<Outcome> {
    let bugs = bugs(root, sources, rules, wanted)?;
    if bugs.is_empty() {
        return Ok(Outcome {
            survivors: Vec::new(),
            count: 0,
        });
    }
    let workers = jobs.max(1).min(bugs.len());
    let copies_dir = root.join(".det/copies");
    for number in 0..workers {
        make_copy(root, &copies_dir.join(number.to_string()))?;
    }
    let next = AtomicUsize::new(0);
    let results: Vec<io::Result<Vec<(usize, bool)>>> = thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|number| {
                let copy = copies_dir.join(number.to_string());
                let (bugs, next) = (&bugs, &next);
                scope.spawn(move || work(&copy, bugs, next, announce, detected))
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect()
    });
    let mut flags = vec![true; bugs.len()];
    for result in results {
        for (idx, found) in result? {
            flags[idx] = found;
        }
    }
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

fn bugs(
    root: &Path,
    sources: &[PathBuf],
    rules: Rules,
    wanted: &(dyn Fn(&Path) -> Option<BTreeSet<usize>> + Sync),
) -> io::Result<Vec<Bug>> {
    let mut bugs = Vec::new();
    for source in sources {
        let original = fs::read_to_string(source)?;
        let suffix = source
            .extension()
            .map(|ext| format!(".{}", ext.to_string_lossy()))
            .unwrap_or_default();
        let lines = wanted(source);
        let rel = source.strip_prefix(root).unwrap_or(source);
        for mutant in mutants(&suffix, &original, rules, lines.as_ref()) {
            let changed = if mutant.changed.is_empty() {
                "nothing"
            } else {
                mutant.changed.as_str()
            };
            bugs.push(Bug {
                rel: rel.to_path_buf(),
                label: format!(
                    "{}:{} `{}` → `{}`",
                    rel.display(),
                    mutant.line,
                    mutant.original,
                    changed
                ),
                original: original.clone(),
                text: mutant.text,
            });
        }
    }
    Ok(bugs)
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

fn work(
    copy: &Path,
    bugs: &[Bug],
    next: &AtomicUsize,
    announce: &(dyn Fn(&str) + Sync),
    detected: &(dyn Fn(&Path) -> bool + Sync),
) -> io::Result<Vec<(usize, bool)>> {
    let mut done = Vec::new();
    loop {
        let idx = next.fetch_add(1, Ordering::SeqCst);
        let Some(bug) = bugs.get(idx) else {
            return Ok(done);
        };
        announce(&bug.label);
        let target = copy.join(&bug.rel);
        write_stamped(&target, &bug.text)?;
        let found = detected(copy);
        write_stamped(&target, &bug.original)?;
        done.push((idx, found));
    }
}

fn seconds(time: SystemTime) -> io::Result<u64> {
    Ok(time
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_secs())
}

fn modified_seconds(path: &Path) -> io::Result<u64> {
    seconds(fs::metadata(path)?.modified()?)
}

fn write_stamped(path: &Path, text: &str) -> io::Result<()> {
    let before = modified_seconds(path)?;
    while seconds(SystemTime::now())? <= modified_seconds(path)? {
        thread::sleep(Duration::from_millis(5));
    }
    fs::write(path, text)?;
    while modified_seconds(path)? <= before {
        thread::sleep(Duration::from_millis(5));
        fs::write(path, text)?;
    }
    Ok(())
}
