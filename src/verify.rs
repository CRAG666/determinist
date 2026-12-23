use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::json;

use crate::checks::{self, Conformance};
use crate::config::{self, Config};
use crate::copies;
use crate::exec;
use crate::files::{self, Globs, Kind};
use crate::graph;
use crate::mutate::{self, Rules};
use crate::seeding::{self, first_survivor};
use crate::state::Phase;
use crate::store;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seeding {
    pub survivor: Option<String>,
    pub count: usize,
    pub timeouts: usize,
    pub scope: &'static str,
}

enum Judged {
    Passed,
    Failed,
    Slow,
}

pub fn globs(config: &Config) -> Globs {
    Globs {
        spec: config.spec.clone(),
        tests: config.tests.clone(),
        src: config.src.clone(),
        free: config.free.clone(),
    }
}

fn snapshot(root: &Path, directory: &str, paths: Vec<PathBuf>) -> io::Result<()> {
    let base = root.join(".det").join(directory);
    match fs::remove_dir_all(&base) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    for path in paths {
        let dest = base.join(path.strip_prefix(root).unwrap_or(&path));
        fs::create_dir_all(dest.parent().unwrap_or(&base))?;
        fs::copy(&path, &dest)?;
    }
    Ok(())
}

pub fn record_verified(root: &Path, config: &Config) -> io::Result<()> {
    let mut paths = files::files(root, &config.src);
    paths.extend(files::files(root, &config.tests));
    snapshot(root, "verified", paths)
}

pub fn record_green_start(root: &Path, config: &Config) -> io::Result<()> {
    snapshot(root, "green_start", files::files(root, &config.src))
}

pub fn green_lines(root: &Path, config: &Config, edited: Option<(&Path, &str)>) -> usize {
    changed_lines(root, config, edited, "green_start")
}

pub fn refactor_lines(root: &Path, config: &Config, edited: Option<(&Path, &str)>) -> usize {
    changed_lines(root, config, edited, "verified")
}

fn changed_lines(root: &Path, config: &Config, edited: Option<(&Path, &str)>, base: &str) -> usize {
    let mut paths = files::files(root, &config.src);
    if let Some((path, _)) = edited
        && !paths.iter().any(|candidate| candidate.as_path() == path)
    {
        paths.push(path.to_path_buf());
    }
    let start = root.join(".det").join(base);
    paths
        .iter()
        .map(|path| {
            let text = match edited {
                Some((edited_path, edited_text)) if edited_path == path.as_path() => {
                    edited_text.to_string()
                }
                _ => fs::read_to_string(path).unwrap_or_default(),
            };
            let original = path
                .strip_prefix(root)
                .ok()
                .and_then(|relative| fs::read_to_string(start.join(relative)).ok());
            mutate::new_lines(original.as_deref(), &text).len()
        })
        .sum()
}

pub fn tests_changed(root: &Path, config: &Config) -> bool {
    let base = root.join(".det/verified");
    if !base.is_dir() {
        return true;
    }
    let globs = globs(config);
    files::files(&base, &config.tests).iter().any(|copy| {
        if files::kind_of(&base, &globs, copy) != Some(Kind::Tests) {
            return false;
        }
        let Ok(rel) = copy.strip_prefix(&base) else {
            return false;
        };
        fs::read(root.join(rel)).ok() != fs::read(copy).ok()
    })
}

pub fn fix(root: &Path, config: &Config) -> io::Result<()> {
    let Some(command) = &config.fix else {
        return Ok(());
    };
    let globs = globs(config);
    let open = files::unsealed(root, &globs);
    let noted: Vec<PathBuf> = files::guarded(root, &globs)
        .into_iter()
        .filter(|path| !open.contains(path))
        .collect();
    exec::run(
        command,
        root,
        Some(Duration::from_secs(config.limits.check_seconds)),
        &[],
    );
    for path in noted {
        files::seal(root, &globs, Some(&path))?;
    }
    Ok(())
}

pub fn mutant_timeout(config: &Config, seconds: f64) -> Duration {
    let limit = config.limits.mutant_timeout_factor as f64 * seconds;
    Duration::from_secs_f64(limit.max(config.limits.mutant_timeout_floor as f64))
}

fn run_check(root: &Path, config: &Config, name: &str, limit: Duration) -> Judged {
    let Some(command) = checks::command(config, name) else {
        return Judged::Passed;
    };
    let output = exec::run(&command, root, Some(limit), &[]);
    if output.timed_out {
        Judged::Slow
    } else if output.passed {
        Judged::Passed
    } else {
        Judged::Failed
    }
}

fn judge(root: &Path, config: &Config, limit: Duration) -> Judged {
    if !files::files(root, &config.tests).is_empty()
        && let other @ (Judged::Failed | Judged::Slow) = run_check(root, config, "test", limit)
    {
        return other;
    }
    if config.check("conformance").is_some() {
        match checks::conformance(root, config, limit) {
            Conformance::TimedOut => return Judged::Slow,
            Conformance::Differs(_) => return Judged::Failed,
            Conformance::Conforms { .. } => {}
        }
    }
    let names = std::iter::once("types").chain(config.extra_checks());
    for name in names {
        if let other @ (Judged::Failed | Judged::Slow) = run_check(root, config, name, limit) {
            return other;
        }
    }
    Judged::Passed
}

fn judged(root: &Path, config: &Config, seconds: f64) -> Judged {
    let limit = mutant_timeout(config, seconds);
    match judge(root, config, limit) {
        Judged::Slow => judge(
            root,
            config,
            limit.mul_f64(config.limits.mutant_timeout_factor as f64),
        ),
        other => other,
    }
}

pub fn focus_command(config: &Config, source: &Path) -> Option<String> {
    let stem = source.file_stem()?.to_str()?;
    Some(checks::command(config, "focus")?.replace("{stem}", stem))
}

fn focus_run(
    root: &Path,
    config: &Config,
    source: &Path,
    limit: Duration,
) -> Option<exec::Outcome> {
    let command = focus_command(config, source)?;
    Some(exec::run(&command, root, Some(limit), &[]))
}

fn belongs(test: &Path, stem: &str) -> bool {
    test.file_stem()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name == stem || name.starts_with(&format!("{stem}_")))
}

pub fn verdict_key(root: &Path, config: &Config, source: &Path, seeded: &str) -> Option<String> {
    let command = focus_command(config, source)?;
    let stem = source.file_stem()?.to_str()?;
    let mut tests = files::files(root, &config.tests);
    tests.retain(|test| belongs(test, stem));
    let mut hasher = Sha256::new();
    let mut part = |bytes: &[u8]| {
        hasher.update(bytes);
        hasher.update([0]);
    };
    part(command.as_bytes());
    part(seeded.as_bytes());
    for test in tests {
        let rel = test.strip_prefix(root).unwrap_or(&test);
        part(rel.to_string_lossy().as_bytes());
        part(&fs::read(&test).unwrap_or_default());
    }
    Some(
        hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    )
}

fn read_verdicts(root: &Path) -> Vec<String> {
    fs::read_to_string(root.join(".det/verdicts.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn remember(root: &Path, key: &str) -> io::Result<()> {
    let mut keys: BTreeSet<String> = read_verdicts(root).into_iter().collect();
    keys.insert(key.to_string());
    fs::create_dir_all(root.join(".det"))?;
    let text = serde_json::to_string(&keys).map_err(io::Error::other)?;
    fs::write(root.join(".det/verdicts.json"), text)
}

pub fn remembered(root: &Path, key: &str) -> bool {
    read_verdicts(root).iter().any(|stored| stored == key)
}

fn changed(originals: &[(PathBuf, String)]) -> Option<(PathBuf, String)> {
    originals.iter().find_map(|(path, before)| {
        let now = fs::read_to_string(path).ok()?;
        (now != *before).then(|| (path.clone(), now))
    })
}

pub fn seed_code(
    root: &Path,
    config: &Config,
    everything: bool,
    seconds: f64,
) -> Result<Seeding, String> {
    let all = everything || tests_changed(root, config);
    let verified = root.join(".det/verified");
    let wanted = |path: &Path| -> Option<BTreeSet<usize>> {
        if all {
            return None;
        }
        let original = path
            .strip_prefix(root)
            .ok()
            .and_then(|relative| fs::read_to_string(verified.join(relative)).ok());
        let text = fs::read_to_string(path).unwrap_or_default();
        Some(mutate::new_lines(original.as_deref(), &text))
    };
    let paths = files::files(root, &config.src);
    let limit = mutant_timeout(config, seconds);
    let originals: Vec<(PathBuf, String)> = paths
        .iter()
        .map(|path| (path.clone(), fs::read_to_string(path).unwrap_or_default()))
        .collect();
    let focused: BTreeSet<PathBuf> = paths
        .iter()
        .filter(|path| focus_run(root, config, path, limit).is_some_and(|outcome| outcome.passed))
        .cloned()
        .collect();
    let mut timeouts = 0;
    let seeded = {
        let mut detected = || {
            if let Some((path, text)) = changed(&originals)
                && focused.contains(&path)
            {
                let key = verdict_key(root, config, &path, &text);
                if key
                    .as_deref()
                    .is_some_and(|verdict| remembered(root, verdict))
                {
                    return true;
                }
                if focus_run(root, config, &path, limit)
                    .is_some_and(|outcome| !outcome.passed && !outcome.timed_out)
                {
                    if let Some(key) = &key {
                        let _ = remember(root, key);
                    }
                    return true;
                }
            }
            match judged(root, config, seconds) {
                Judged::Passed => false,
                Judged::Failed => true,
                Judged::Slow => {
                    timeouts += 1;
                    true
                }
            }
        };
        first_survivor(root, &paths, Rules::Code, &wanted, true, &mut detected)?
    };
    Ok(Seeding {
        survivor: seeded.survivor,
        count: seeded.count,
        timeouts,
        scope: if all {
            "all the code"
        } else {
            "the changed lines"
        },
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub survivors: Vec<String>,
    pub count: usize,
    pub timeouts: usize,
    pub scope: &'static str,
}

pub fn survivors_file(root: &Path) -> PathBuf {
    root.join(".det").join("survivors.txt")
}

fn changed_in(
    root: &Path,
    copy: &Path,
    originals: &[(PathBuf, String)],
) -> Option<(PathBuf, String)> {
    originals.iter().find_map(|(path, before)| {
        let rel = path.strip_prefix(root).ok()?;
        let now = fs::read_to_string(copy.join(rel)).ok()?;
        (now != *before).then(|| (path.clone(), now))
    })
}

fn write_survivors(root: &Path, survivors: &[String]) -> io::Result<()> {
    let file = survivors_file(root);
    if survivors.is_empty() {
        return match fs::remove_file(&file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }
    fs::create_dir_all(root.join(".det"))?;
    let text: String = survivors
        .iter()
        .map(|survivor| format!("{survivor}\n"))
        .collect();
    fs::write(file, text)
}

pub fn seed_code_in_copies(
    root: &Path,
    config: &Config,
    phase: Phase,
    everything: bool,
    seconds: f64,
    jobs: u64,
) -> Result<Report, String> {
    let all = everything || tests_changed(root, config);
    let verified = root.join(".det/verified");
    let wanted = |path: &Path| -> Option<BTreeSet<usize>> {
        if all {
            return None;
        }
        let original = path
            .strip_prefix(root)
            .ok()
            .and_then(|relative| fs::read_to_string(verified.join(relative)).ok());
        let text = fs::read_to_string(path).unwrap_or_default();
        Some(mutate::new_lines(original.as_deref(), &text))
    };
    let paths = files::files(root, &config.src);
    let limit = mutant_timeout(config, seconds);
    let originals: Vec<(PathBuf, String)> = paths
        .iter()
        .map(|path| (path.clone(), fs::read_to_string(path).unwrap_or_default()))
        .collect();
    let focused: BTreeSet<PathBuf> = paths
        .iter()
        .filter(|path| focus_run(root, config, path, limit).is_some_and(|outcome| outcome.passed))
        .cloned()
        .collect();
    let timeouts = AtomicUsize::new(0);
    let detected = |copy: &Path| {
        if let Some((path, text)) = changed_in(root, copy, &originals)
            && focused.contains(&path)
        {
            let key = verdict_key(root, config, &path, &text);
            if key
                .as_deref()
                .is_some_and(|verdict| remembered(root, verdict))
            {
                return true;
            }
            if focus_run(copy, config, &path, limit)
                .is_some_and(|outcome| !outcome.passed && !outcome.timed_out)
            {
                if let Some(key) = &key {
                    let _ = remember(root, key);
                }
                return true;
            }
        }
        match judged(copy, config, seconds) {
            Judged::Passed => false,
            Judged::Failed => true,
            Judged::Slow => {
                timeouts.fetch_add(1, Ordering::SeqCst);
                true
            }
        }
    };
    let announce = |label: &str| {
        let _ = store::log(root, phase, json!({"seeding": label}));
    };
    let outcome = copies::seed(
        root,
        &paths,
        Rules::Code,
        &wanted,
        jobs as usize,
        &announce,
        &detected,
    )
    .map_err(|error| error.to_string())?;
    write_survivors(root, &outcome.survivors).map_err(|error| error.to_string())?;
    Ok(Report {
        survivors: outcome.survivors,
        count: outcome.count,
        timeouts: timeouts.into_inner(),
        scope: if all {
            "all the code"
        } else {
            "the changed lines"
        },
    })
}

pub fn seed_in_copies(
    root: &Path,
    config: &Config,
    phase: Phase,
    everything: bool,
    seconds: f64,
) -> Result<Report, String> {
    let jobs = match fs::read_to_string(root.join("det.toml")) {
        Ok(text) => config::jobs(&text)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => 4,
        Err(error) => return Err(error.to_string()),
    };
    seed_code_in_copies(root, config, phase, everything, seconds, jobs)
}

pub fn seed_spec(root: &Path, config: &Config, seconds: f64) -> Result<Option<Seeding>, String> {
    let dot = root.join(".det/spec.dot");
    if !dot.exists() {
        return Ok(None);
    }
    let kept = fs::read_to_string(&dot).map_err(|error| error.to_string())?;
    let verified = graph::read(&kept)?;
    let paths: Vec<PathBuf> = files::files(root, &config.spec)
        .into_iter()
        .filter(|path| path.to_string_lossy().ends_with(".tla"))
        .collect();
    let limit = mutant_timeout(config, seconds);
    let mut detected = || {
        let _ = fs::remove_file(&dot);
        let outcome = checks::model_check(root, config, limit);
        !outcome.passed
            || !dot.exists()
            || fs::read_to_string(&dot)
                .ok()
                .and_then(|text| graph::read(&text).ok())
                .is_some_and(|candidate_graph| seeding::only_restricts(&candidate_graph, &verified))
    };
    let every_line = |_: &Path| None::<BTreeSet<usize>>;
    let result = first_survivor(root, &paths, Rules::Spec, &every_line, false, &mut detected);
    fs::write(&dot, &kept).map_err(|error| error.to_string())?;
    let seeded = result?;
    Ok(Some(Seeding {
        survivor: seeded.survivor,
        count: seeded.count,
        timeouts: 0,
        scope: "the spec",
    }))
}
