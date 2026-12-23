use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::json;
use sha2::{Digest, Sha256};

use crate::checks::{self, Conformance};
use crate::config::{self, Config};
use crate::copies::{self, Bug};
use crate::exec;
use crate::files::{self, Globs, Kind};
use crate::graph;
use crate::mutate::{self, Mutant, Rules};
use crate::objections;
use crate::seeding;
use crate::stamp;
use crate::state::Phase;
use crate::store;
use crate::syntax;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Judged {
    Passed,
    Failed,
    Slow,
}

type Env<'a> = &'a [(&'a str, &'a str)];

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

/// The first check that does not pass, with what it printed.
struct Failure {
    check: String,
    timed_out: bool,
    output: String,
}

fn first_failure(root: &Path, config: &Config, limit: Duration, env: Env) -> Option<Failure> {
    let run = |name: &str| -> Option<Failure> {
        let command = checks::command(config, name)?;
        let outcome = exec::run(&command, root, Some(limit), env);
        (!outcome.passed).then(|| Failure {
            check: name.to_string(),
            timed_out: outcome.timed_out,
            output: outcome.output,
        })
    };
    if !files::files(root, &config.tests).is_empty()
        && let Some(failure) = run("test")
    {
        return Some(failure);
    }
    if config.check("conformance").is_some() {
        let differs = |timed_out: bool, output: String| Failure {
            check: "conformance".to_string(),
            timed_out,
            output,
        };
        match checks::conformance(root, config, limit, env) {
            Conformance::TimedOut => return Some(differs(true, String::new())),
            Conformance::Differs(text) => return Some(differs(false, text)),
            Conformance::Conforms { .. } => {}
        }
    }
    std::iter::once("types")
        .chain(config.extra_checks())
        .find_map(run)
}

/// What stops bugs from being seeded: a check that already fails on the code as it
/// is would make every bug look detected.
pub fn unmet(root: &Path, config: &Config) -> Option<String> {
    let limit = Duration::from_secs(config.limits.check_seconds);
    let failure = first_failure(root, config, limit, &[])?;
    let shown: Vec<&str> = failure.output.lines().rev().take(30).collect();
    let shown: Vec<&str> = shown.into_iter().rev().collect();
    Some(format!(
        "the {} check fails before any bug is seeded:\n{}",
        failure.check,
        shown.join("\n")
    ))
}

fn judge(root: &Path, config: &Config, limit: Duration, env: Env) -> Judged {
    match first_failure(root, config, limit, env) {
        None => Judged::Passed,
        Some(failure) if failure.timed_out => Judged::Slow,
        Some(_) => Judged::Failed,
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
    env: Env,
) -> Option<exec::Outcome> {
    let command = focus_command(config, source)?;
    Some(exec::run(&command, root, Some(limit), env))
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

pub fn known_survivors(root: &Path) -> Vec<String> {
    fs::read_to_string(survivors_file(root))
        .map(|text| text.lines().map(str::to_string).collect())
        .unwrap_or_default()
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

/// The code that gets seeded: constants files are left out, a person answers for them.
pub fn sources(root: &Path, config: &Config) -> Vec<PathBuf> {
    files::files(root, &config.src)
        .into_iter()
        .filter(|path| !files::matches(root, &config.constants, path))
        .collect()
}

fn generated(
    config: &Config,
    source: &Path,
    text: &str,
    wanted: Option<&BTreeSet<usize>>,
) -> Vec<Mutant> {
    let suffix = copies::suffix(source);
    match syntax::language(&suffix).filter(|_| config.syntax_mutation) {
        Some(language) => syntax::mutants(language, text, wanted),
        None => mutate::mutants(&suffix, text, Rules::Code, wanted),
    }
}

fn code_bugs(root: &Path, config: &Config, all: bool) -> io::Result<Vec<Bug>> {
    let verified = root.join(".det/verified");
    let generate = |source: &Path, text: &str| {
        if all {
            return generated(config, source, text, None);
        }
        let original = source
            .strip_prefix(root)
            .ok()
            .and_then(|relative| fs::read_to_string(verified.join(relative)).ok());
        let lines = mutate::new_lines(original.as_deref(), text);
        generated(config, source, text, Some(&lines))
    };
    copies::bugs(root, &sources(root, config), &generate)
}

fn verdict(
    root: &Path,
    copy: &Path,
    config: &Config,
    bug: &Bug,
    focused: bool,
    limit: Duration,
    env: Env,
) -> Judged {
    let source = root.join(&bug.rel);
    if focused {
        let key = verdict_key(root, config, &source, &bug.text);
        if key.as_deref().is_some_and(|key| remembered(root, key)) {
            return Judged::Failed;
        }
        if focus_run(copy, config, &source, limit, env)
            .is_some_and(|outcome| !outcome.passed && !outcome.timed_out)
        {
            if let Some(key) = &key {
                let _ = remember(root, key);
            }
            return Judged::Failed;
        }
    }
    judge(copy, config, limit, env)
}

/// Sources rewritten so that every bug is inside, switched off. A test run turns one
/// on through the environment variable `DET_BUG`, and nothing is compiled again.
struct Switches {
    texts: BTreeMap<PathBuf, String>,
    numbers: Vec<Option<u32>>,
}

impl Switches {
    fn none(bugs: &[Bug]) -> Switches {
        Switches {
            texts: BTreeMap::new(),
            numbers: vec![None; bugs.len()],
        }
    }

    fn number(&self, index: usize) -> Option<u32> {
        self.numbers[index]
    }
}

fn switchable(bug: &Bug) -> bool {
    syntax::language(&copies::suffix(&bug.rel)) == Some(syntax::Language::Rust)
}

fn switches(bugs: &[Bug], allowed: &dyn Fn(usize) -> bool) -> Switches {
    let mut found = Switches::none(bugs);
    let mut by_file: BTreeMap<&Path, Vec<usize>> = BTreeMap::new();
    for (index, bug) in bugs.iter().enumerate() {
        if switchable(bug) && allowed(index) {
            by_file.entry(&bug.rel).or_default().push(index);
        }
    }
    for (rel, indexes) in by_file {
        let original = &bugs[indexes[0]].original;
        let sites = syntax::sites(syntax::Language::Rust, original, None);
        let by_text: HashMap<String, &syntax::Site> = sites
            .iter()
            .map(|site| (syntax::seeded(original, site), site))
            .collect();
        let numbered: Vec<(u32, &syntax::Site)> = indexes
            .iter()
            .filter_map(|&index| Some((index as u32 + 1, *by_text.get(&bugs[index].text)?)))
            .collect();
        let (text, kept) = syntax::switched(original, &numbered);
        if kept.is_empty() {
            continue;
        }
        for number in kept {
            found.numbers[number as usize - 1] = Some(number);
        }
        found.texts.insert(rel.to_path_buf(), text);
    }
    found
}

fn unswitchable_path(root: &Path) -> PathBuf {
    root.join(".det").join("unswitchable.json")
}

fn unswitchable(root: &Path) -> BTreeSet<String> {
    fs::read_to_string(unswitchable_path(root))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn switch_key(bug: &Bug) -> String {
    files::hash(format!("{}\0{}", bug.rel.display(), bug.text).as_bytes())
}

/// The members of `candidates` that do not hold on their own, found by halving. Gives
/// `None` when there are more than `most`: then something else is wrong.
fn failing(
    candidates: &[usize],
    holds: &mut dyn FnMut(&[usize]) -> io::Result<bool>,
    most: usize,
) -> io::Result<Option<Vec<usize>>> {
    let mut bad = Vec::new();
    let (left, right) = candidates.split_at(candidates.len() / 2);
    let mut pending = vec![left.to_vec(), right.to_vec()];
    while let Some(group) = pending.pop() {
        if group.is_empty() || holds(&group)? {
            continue;
        }
        if let [only] = group.as_slice() {
            bad.push(*only);
            if bad.len() > most {
                return Ok(None);
            }
            continue;
        }
        let (left, right) = group.split_at(group.len() / 2);
        pending.extend([left.to_vec(), right.to_vec()]);
    }
    Ok(Some(bad))
}

fn put(path: &Path, text: &str) -> io::Result<()> {
    if fs::read_to_string(path).ok().as_deref() == Some(text) {
        return Ok(());
    }
    stamp::write(path, text)
}

/// Writes the switched sources into every copy. A seeded bug that does not compile
/// would break the build for all of them, so those are found once, remembered, and
/// seeded the plain way. With every switch off the checks must pass as before.
fn switched_base(
    root: &Path,
    config: &Config,
    phase: Phase,
    bugs: &[Bug],
    copies: &[PathBuf],
) -> io::Result<Switches> {
    let originals: BTreeMap<&Path, &str> = bugs
        .iter()
        .filter(|bug| switchable(bug))
        .map(|bug| (bug.rel.as_path(), bug.original.as_str()))
        .collect();
    if !(config.compile_once && config.syntax_mutation) || originals.is_empty() {
        return Ok(Switches::none(bugs));
    }
    let limit = Duration::from_secs(config.limits.check_seconds);
    let write = |copy: &Path, switches: &Switches| -> io::Result<()> {
        for (rel, original) in &originals {
            let text = switches.texts.get(*rel).map_or(*original, String::as_str);
            put(&copy.join(rel), text)?;
        }
        Ok(())
    };
    let first = &copies[0];
    let builds = |switches: &Switches| -> io::Result<bool> {
        write(first, switches)?;
        let command = checks::command(config, "build").or_else(|| checks::command(config, "types"));
        Ok(match command {
            Some(command) => exec::run(&command, first, Some(limit), &[]).passed,
            None => judge(first, config, limit, &[]) == Judged::Passed,
        })
    };
    let mut known = unswitchable(root);
    let good = |known: &BTreeSet<String>| {
        switches(bugs, &|index| !known.contains(&switch_key(&bugs[index])))
    };
    let mut plan = good(&known);
    if !builds(&plan)? {
        let candidates: Vec<usize> = (0..bugs.len())
            .filter(|index| plan.number(*index).is_some())
            .collect();
        let most = (candidates.len() / 20).max(8);
        let mut holds = |group: &[usize]| builds(&switches(bugs, &|index| group.contains(&index)));
        let Some(bad) = failing(&candidates, &mut holds, most)? else {
            store::log(
                root,
                phase,
                json!({"switching": "abandoned", "check": "build", "bugs": candidates.len()}),
            )?;
            write(first, &Switches::none(bugs))?;
            return Ok(Switches::none(bugs));
        };
        known.extend(bad.iter().map(|index| switch_key(&bugs[*index])));
        fs::write(
            unswitchable_path(root),
            serde_json::to_string(&known).map_err(io::Error::other)?,
        )?;
        plan = good(&known);
    }
    write(first, &plan)?;
    if let Some(failure) = first_failure(first, config, limit, &[]) {
        let shown: Vec<&str> = failure.output.lines().rev().take(30).collect();
        store::log(
            root,
            phase,
            json!({
                "switching": "abandoned",
                "check": failure.check,
                "timed_out": failure.timed_out,
                "output": shown.into_iter().rev().collect::<Vec<_>>().join("\n"),
            }),
        )?;
        write(first, &Switches::none(bugs))?;
        return Ok(Switches::none(bugs));
    }
    copies::all(&copies[1..], &|copy| {
        write(copy, &plan)?;
        judge(copy, config, limit, &[]);
        Ok(())
    })?;
    Ok(plan)
}

struct Found {
    survivors: Vec<String>,
    timeouts: usize,
}

/// Tries every bug in a copy of the project, several at a time. A bug that only ran
/// out of time is tried again alone with twice the time before it counts as detected.
fn seed(
    root: &Path,
    config: &Config,
    phase: Phase,
    bugs: &[Bug],
    seconds: f64,
    jobs: u64,
) -> io::Result<Found> {
    let limit = mutant_timeout(config, seconds);
    let seeded_sources: BTreeSet<PathBuf> = bugs.iter().map(|bug| root.join(&bug.rel)).collect();
    let focused: BTreeSet<PathBuf> = seeded_sources
        .into_iter()
        .filter(|source| {
            focus_run(root, config, source, limit, &[]).is_some_and(|outcome| outcome.passed)
        })
        .collect();
    copies::with_copies(root, (jobs as usize).max(1).min(bugs.len()), |copies| {
        let switches = switched_base(root, config, phase, bugs, copies)?;
        let switched = switches.numbers.iter().flatten().count();
        store::log(
            root,
            phase,
            json!({"seeding": "start", "bugs": bugs.len(), "switched": switched}),
        )?;
        let tried = |copy: &Path, index: usize, limit: Duration| -> io::Result<Judged> {
            let bug = &bugs[index];
            let focused = focused.contains(&root.join(&bug.rel));
            let judged = |env: Env| verdict(root, copy, config, bug, focused, limit, env);
            match switches.number(index) {
                Some(number) => Ok(judged(&[("DET_BUG", number.to_string().as_str())])),
                None => {
                    let base = switches.texts.get(&bug.rel).unwrap_or(&bug.original);
                    copies::seeded(copy, bug, base, || judged(&[]))
                }
            }
        };
        let first = copies::each(copies, bugs.len(), &|copy, index| {
            let _ = store::log(root, phase, json!({"seeding": bugs[index].label}));
            tried(copy, index, limit)
        })?;
        let mut found = Found {
            survivors: Vec::new(),
            timeouts: 0,
        };
        for (index, (bug, judged)) in bugs.iter().zip(first).enumerate() {
            let settled = match judged {
                Judged::Slow => tried(&copies[0], index, limit * 2)?,
                other => other,
            };
            match settled {
                Judged::Passed => found.survivors.push(bug.label.clone()),
                Judged::Slow => found.timeouts += 1,
                Judged::Failed => {}
            }
        }
        Ok(found)
    })
}

fn report(
    root: &Path,
    config: &Config,
    phase: Phase,
    bugs: &[Bug],
    seconds: f64,
    jobs: u64,
    scope: &'static str,
) -> Result<Report, String> {
    let found = seed(root, config, phase, bugs, seconds, jobs)
        .and_then(|found| write_survivors(root, &found.survivors).map(|()| found))
        .map_err(|error| error.to_string())?;
    Ok(Report {
        survivors: found.survivors,
        count: bugs.len(),
        timeouts: found.timeouts,
        scope,
    })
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
    let bugs = code_bugs(root, config, all).map_err(|error| error.to_string())?;
    let scope = if all {
        "all the code"
    } else {
        "the changed lines"
    };
    report(root, config, phase, &bugs, seconds, jobs, scope)
}

fn jobs(root: &Path) -> Result<u64, String> {
    match fs::read_to_string(root.join("det.toml")) {
        Ok(text) => config::jobs(&text),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(4),
        Err(error) => Err(error.to_string()),
    }
}

pub fn seed_in_copies(
    root: &Path,
    config: &Config,
    phase: Phase,
    everything: bool,
    seconds: f64,
) -> Result<Report, String> {
    seed_code_in_copies(root, config, phase, everything, seconds, jobs(root)?)
}

/// Seeds again only the bugs that survived the last full seeding. It is the quick
/// answer for a session; the full seeding stays with the gate that decides.
pub fn reseed_known(
    root: &Path,
    config: &Config,
    phase: Phase,
    seconds: f64,
) -> Result<Report, String> {
    let known: BTreeSet<String> = known_survivors(root)
        .iter()
        .map(|survivor| objections::loose(survivor))
        .collect();
    let mut bugs = code_bugs(root, config, true).map_err(|error| error.to_string())?;
    bugs.retain(|bug| known.contains(&objections::loose(&bug.label)));
    report(
        root,
        config,
        phase,
        &bugs,
        seconds,
        jobs(root)?,
        "the bugs that survived before",
    )
}

pub fn seed_spec(root: &Path, config: &Config, seconds: f64) -> Result<Option<Report>, String> {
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
    let generate = |source: &Path, text: &str| {
        mutate::mutants(&copies::suffix(source), text, Rules::Spec, None)
    };
    let bugs = copies::bugs(root, &paths, &generate).map_err(|error| error.to_string())?;
    let limit = mutant_timeout(config, seconds);
    let detected = |copy: &Path, bug: &Bug| -> io::Result<bool> {
        let target = copy.join(&bug.rel);
        let dump = copy.join(".det/spec.dot");
        fs::write(&target, &bug.text)?;
        let _ = fs::remove_file(&dump);
        let outcome = checks::model_check(copy, config, limit);
        let found = !outcome.passed
            || fs::read_to_string(&dump)
                .ok()
                .and_then(|text| graph::read(&text).ok())
                .is_none_or(|candidate| seeding::only_restricts(&candidate, &verified));
        fs::write(&target, &bug.original)?;
        Ok(found)
    };
    let workers = (jobs(root)? as usize).max(1).min(bugs.len());
    let flags = copies::with_copies(root, workers, |copies| {
        copies::each(copies, bugs.len(), &|copy, index| {
            let _ = store::log(root, Phase::Spec, json!({"seeding": bugs[index].label}));
            detected(copy, &bugs[index])
        })
    })
    .map_err(|error| error.to_string())?;
    let survivors: Vec<String> = bugs
        .iter()
        .zip(flags)
        .filter(|(_, found)| !found)
        .map(|(bug, _)| bug.label.clone())
        .collect();
    write_survivors(root, &survivors).map_err(|error| error.to_string())?;
    Ok(Some(Report {
        survivors,
        count: bugs.len(),
        timeouts: 0,
        scope: "the spec",
    }))
}
