use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};

use crate::graph::Graph;
use crate::mutate::{Rules, mutants};

const BUSY: &str = "another det process is seeding bugs in this project: wait for it";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seeded {
    pub survivor: Option<String>,
    pub count: usize,
}

pub fn first_survivor(
    root: &Path,
    paths: &[PathBuf],
    rules: Rules,
    wanted: &dyn Fn(&Path) -> Option<BTreeSet<usize>>,
    wait_for_clock: bool,
    detected: &mut dyn FnMut() -> bool,
) -> Result<Seeded, String> {
    if let Some(lock) = read_lock(root).map_err(|e| e.to_string())? {
        if alive(pid_of(&lock)) {
            return Err(BUSY.to_string());
        }
        recover(root).map_err(|e| e.to_string())?;
    }
    let originals = paths
        .iter()
        .map(fs::read_to_string)
        .collect::<io::Result<Vec<String>>>()
        .map_err(|e| e.to_string())?;
    write_lock(root, paths, &originals).map_err(|e| e.to_string())?;
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        run(
            root,
            paths,
            &originals,
            rules,
            wanted,
            wait_for_clock,
            detected,
        )
    }));
    let restored = restore(root, paths, &originals);
    let seeded = match outcome {
        Ok(result) => result.map_err(|e| e.to_string())?,
        Err(panic) => resume_unwind(panic),
    };
    restored.map_err(|e| e.to_string())?;
    Ok(seeded)
}

fn run(
    root: &Path,
    paths: &[PathBuf],
    originals: &[String],
    rules: Rules,
    wanted: &dyn Fn(&Path) -> Option<BTreeSet<usize>>,
    wait_for_clock: bool,
    detected: &mut dyn FnMut() -> bool,
) -> io::Result<Seeded> {
    let mut count = 0;
    for (i, path) in paths.iter().enumerate() {
        let suffix = path
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();
        let lines = wanted(path);
        for mutant in mutants(&suffix, &originals[i], rules, lines.as_ref()) {
            for (j, other) in paths.iter().enumerate() {
                let text = if j == i { &mutant.text } else { &originals[j] };
                put(other, text, wait_for_clock)?;
            }
            count += 1;
            if !detected() {
                let changed = if mutant.changed.is_empty() {
                    "nothing"
                } else {
                    &mutant.changed
                };
                let rel = path.strip_prefix(root).unwrap_or(path).display();
                let label = format!("{rel}:{} `{}` → `{changed}`", mutant.line, mutant.original);
                return Ok(Seeded {
                    survivor: Some(label),
                    count,
                });
            }
        }
    }
    Ok(Seeded {
        survivor: None,
        count,
    })
}

pub fn recover(root: &Path) -> io::Result<bool> {
    let Some(lock) = read_lock(root)? else {
        return Ok(false);
    };
    if alive(pid_of(&lock)) {
        return Ok(false);
    }
    for (path, text) in lock["sources"].as_object().into_iter().flatten() {
        put(Path::new(path), text.as_str().unwrap_or_default(), false)?;
    }
    fs::remove_file(lock_path(root))?;
    Ok(true)
}

pub fn only_restricts(changed: &Graph, verified: &Graph) -> bool {
    if changed.initial == verified.initial && changed.steps == verified.steps {
        return false;
    }
    changed.initial.is_subset(&verified.initial)
        && changed.steps.iter().all(|(step, targets)| {
            verified
                .steps
                .get(step)
                .is_some_and(|allowed| targets.is_subset(allowed))
        })
}

fn lock_path(root: &Path) -> PathBuf {
    root.join(".det").join("mutating.json")
}

fn read_lock(root: &Path) -> io::Result<Option<Value>> {
    match fs::read_to_string(lock_path(root)) {
        Ok(text) => serde_json::from_str(&text)
            .map(Some)
            .map_err(io::Error::other),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn pid_of(lock: &Value) -> i64 {
    lock["pid"].as_i64().unwrap_or(0)
}

fn alive(pid: i64) -> bool {
    let Ok(pid) = i32::try_from(pid) else {
        return false;
    };
    if pid <= 0 {
        return false;
    }
    let signalled = unsafe { libc::kill(pid, 0) } == 0;
    signalled || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

fn write_lock(root: &Path, paths: &[PathBuf], originals: &[String]) -> io::Result<()> {
    let sources: Map<String, Value> = paths
        .iter()
        .zip(originals)
        .map(|(path, text)| {
            (
                path.to_string_lossy().into_owned(),
                Value::from(text.as_str()),
            )
        })
        .collect();
    fs::create_dir_all(root.join(".det"))?;
    let body = json!({ "pid": std::process::id(), "sources": sources });
    fs::write(lock_path(root), body.to_string())
}

fn restore(root: &Path, paths: &[PathBuf], originals: &[String]) -> io::Result<()> {
    for (path, text) in paths.iter().zip(originals) {
        put(path, text, false)?;
    }
    match fs::remove_file(lock_path(root)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn put(path: &Path, text: &str, wait_for_clock: bool) -> io::Result<()> {
    if fs::read_to_string(path).ok().as_deref() == Some(text) {
        return Ok(());
    }
    if wait_for_clock {
        wait_past(path)?;
    }
    fs::write(path, text)
}

fn wait_past(path: &Path) -> io::Result<()> {
    let mtime = seconds(fs::metadata(path)?.modified()?)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?;
    thread::sleep(Duration::from_secs(mtime + 1).saturating_sub(now));
    Ok(())
}

fn seconds(time: SystemTime) -> io::Result<u64> {
    Ok(time
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_secs())
}
