use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::checks::{self, Conformance};
use crate::config::Config;
use crate::exec;
use crate::files::{self, Globs, Kind};
use crate::graph;
use crate::mutate::{self, Rules};
use crate::seeding::{self, first_survivor};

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

fn snapshot(root: &Path, dir: &str, paths: Vec<PathBuf>) -> io::Result<()> {
    let base = root.join(".det").join(dir);
    match fs::remove_dir_all(&base) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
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
    let mut paths = files::files(root, &config.src);
    if let Some((path, _)) = edited
        && !paths.iter().any(|p| p.as_path() == path)
    {
        paths.push(path.to_path_buf());
    }
    let start = root.join(".det/green_start");
    paths
        .iter()
        .map(|path| {
            let text = match edited {
                Some((p, t)) if p == path.as_path() => t.to_string(),
                _ => fs::read_to_string(path).unwrap_or_default(),
            };
            let original = path
                .strip_prefix(root)
                .ok()
                .and_then(|r| fs::read_to_string(start.join(r)).ok());
            mutate::new_lines(original.as_deref(), &text).len()
        })
        .sum()
}

pub fn tests_changed(root: &Path, config: &Config) -> bool {
    let base = root.join(".det/verified");
    if !base.is_dir() {
        return true;
    }
    let g = globs(config);
    files::files(&base, &config.tests).iter().any(|copy| {
        if files::kind_of(&base, &g, copy) != Some(Kind::Tests) {
            return false;
        }
        let Ok(rel) = copy.strip_prefix(&base) else {
            return false;
        };
        fs::read(root.join(rel)).ok() != fs::read(copy).ok()
    })
}

pub fn fix(root: &Path, config: &Config) -> io::Result<()> {
    let Some(cmd) = &config.fix else {
        return Ok(());
    };
    let g = globs(config);
    let open = files::unsealed(root, &g);
    let noted: Vec<PathBuf> = files::guarded(root, &g)
        .into_iter()
        .filter(|p| !open.contains(p))
        .collect();
    exec::run(
        cmd,
        root,
        Some(Duration::from_secs(config.limits.check_seconds)),
        &[],
    );
    for path in noted {
        files::seal(root, &g, Some(&path))?;
    }
    Ok(())
}

pub fn mutant_timeout(config: &Config, seconds: f64) -> Duration {
    let limit = config.limits.mutant_timeout_factor as f64 * seconds;
    Duration::from_secs_f64(limit.max(config.limits.mutant_timeout_floor as f64))
}

fn run_check(root: &Path, config: &Config, name: &str, limit: Duration) -> Judged {
    let Some(cmd) = checks::command(config, name) else {
        return Judged::Passed;
    };
    let out = exec::run(&cmd, root, Some(limit), &[]);
    if out.timed_out {
        Judged::Slow
    } else if out.passed {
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
            .and_then(|r| fs::read_to_string(verified.join(r)).ok());
        let text = fs::read_to_string(path).unwrap_or_default();
        Some(mutate::new_lines(original.as_deref(), &text))
    };
    let paths = files::files(root, &config.src);
    let mut timeouts = 0;
    let seeded = {
        let mut detected = || match judged(root, config, seconds) {
            Judged::Passed => false,
            Judged::Failed => true,
            Judged::Slow => {
                timeouts += 1;
                true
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

pub fn seed_spec(root: &Path, config: &Config, seconds: f64) -> Result<Option<Seeding>, String> {
    let dot = root.join(".det/spec.dot");
    if !dot.exists() {
        return Ok(None);
    }
    let kept = fs::read_to_string(&dot).map_err(|e| e.to_string())?;
    let verified = graph::read(&kept)?;
    let paths: Vec<PathBuf> = files::files(root, &config.spec)
        .into_iter()
        .filter(|p| p.to_string_lossy().ends_with(".tla"))
        .collect();
    let limit = mutant_timeout(config, seconds);
    let mut detected = || {
        let _ = fs::remove_file(&dot);
        let out = checks::model_check(root, config, limit);
        !out.passed
            || !dot.exists()
            || fs::read_to_string(&dot)
                .ok()
                .and_then(|t| graph::read(&t).ok())
                .is_some_and(|g| seeding::only_restricts(&g, &verified))
    };
    let every_line = |_: &Path| None::<BTreeSet<usize>>;
    let result = first_survivor(root, &paths, Rules::Spec, &every_line, false, &mut detected);
    fs::write(&dot, &kept).map_err(|e| e.to_string())?;
    let seeded = result?;
    Ok(Some(Seeding {
        survivor: seeded.survivor,
        count: seeded.count,
        timeouts: 0,
        scope: "the spec",
    }))
}
