use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::config::{Config, parse};
use crate::files::{self, Kind};
use crate::gates::{self, Verdict};
use crate::guard::{self, Edit};
use crate::state::{Event, Phase};
use crate::store::{self, Record};
use crate::taskfile;
use crate::verify;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub code: i32,
    pub message: String,
}

impl From<io::Error> for Answer {
    fn from(error: io::Error) -> Answer {
        fail(error.to_string())
    }
}

type Flow = Result<(), Answer>;

fn refuse(reason: impl Into<String>) -> Answer {
    Answer {
        code: 2,
        message: format!("[det] {}", reason.into()),
    }
}

fn fail(message: String) -> Answer {
    Answer { code: 1, message }
}

pub fn find_root(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .find(|directory| directory.join("det.toml").is_file())
        .map(Path::to_path_buf)
}

pub fn hook(name: &str, event: &Value, home: &Path, orchestrated: bool) -> Answer {
    let flow = match name {
        "guard" => guard(event, home),
        "edited" => edited(event),
        "shell" => shell(event),
        "prompt" => prompt(event, orchestrated),
        "stop" => stop(event, orchestrated),
        _ => Err(fail(format!("[det] unknown hook: {name}"))),
    };
    flow.err().unwrap_or_default()
}

fn cwd(event: &Value) -> PathBuf {
    PathBuf::from(event["cwd"].as_str().unwrap_or(""))
}

fn file_of(event: &Value) -> PathBuf {
    PathBuf::from(event["tool_input"]["file_path"].as_str().unwrap_or(""))
}

fn field<'a>(event: &'a Value, key: &str) -> Option<&'a str> {
    event["tool_input"][key].as_str()
}

fn approval_of(file: &Path, event: &Value) -> String {
    match event["tool_use_id"].as_str() {
        Some(id) => format!("{}\t{id}", shown(file)),
        None => shown(file),
    }
}

fn shown(path: &Path) -> String {
    path.display().to_string()
}

fn load_config(root: &Path) -> Result<Config, Answer> {
    let text = fs::read_to_string(root.join("det.toml"))?;
    crate::exec::limit_memory(crate::config::memory_gb(&text).map_err(fail)?);
    let config = parse(&text).map_err(fail)?;
    if !root.join(".det/sealed").exists() {
        files::seal(root, &verify::globs(&config), None)?;
    }
    Ok(config)
}

fn load_record(root: &Path, config: &Config) -> io::Result<Record> {
    Ok(store::read(root)?.unwrap_or_else(|| gates::initial(root, config)))
}

fn undo(root: &Path, config: &Config) -> Flow {
    if root.join(".det/mutating.json").exists() {
        return Ok(());
    }
    let paths = files::restore(root, &verify::globs(config))?;
    if paths.is_empty() {
        return Ok(());
    }
    let list = paths.join(", ");
    let phase = load_record(root, config)?.state.phase;
    store::log(root, phase, json!({"restored": paths}))?;
    Err(refuse(format!(
        "{list} changed outside the edit tools and was restored: change spec, tests and code only with the edit tools, following the phases"
    )))
}

fn guard(event: &Value, home: &Path) -> Flow {
    let file = file_of(event);
    let Some(root) = file.parent().and_then(find_root) else {
        let Some(project) = find_root(&cwd(event)) else {
            return Ok(());
        };
        if file.starts_with(home.join(".claude")) {
            return Ok(());
        }
        let config = load_config(&project)?;
        let reason = format!(
            "{} is outside the project: work inside it, following the phases",
            shown(&file)
        );
        let phase = load_record(&project, &config)?.state.phase;
        store::log(&project, phase, json!({"denied": reason}))?;
        return Err(refuse(reason));
    };
    let config = load_config(&root)?;
    undo(&root, &config)?;
    let globs = verify::globs(&config);
    let name = file
        .file_name()
        .and_then(|os_name| os_name.to_str())
        .unwrap_or_default();
    let current = fs::read_to_string(&file).unwrap_or_default();
    let text = guard::proposed(
        &current,
        field(event, "content"),
        field(event, "old_string"),
        field(event, "new_string"),
        event["tool_input"]["replace_all"]
            .as_bool()
            .unwrap_or(false),
    );
    let edit = Edit {
        kind: files::kind_of(&root, &globs, &file),
        name,
        state: load_record(&root, &config)?.state,
        lines_after: verify::green_lines(&root, &config, Some((file.as_path(), text.as_str())))
            as u64,
        step_lines: taskfile::step_limit(&root, &config),
    };
    if let Some(reason) = guard::denial(&edit) {
        store::log(&root, edit.state.phase, json!({"denied": reason}))?;
        return Err(refuse(reason));
    }
    if edit.state.phase == Phase::Refactor && root.join(".det/verified").is_dir() {
        let lines =
            verify::refactor_lines(&root, &config, Some((file.as_path(), text.as_str()))) as u64;
        if lines > edit.step_lines {
            let reason = format!(
                "this edit would bring the refactor to {lines} changed lines of code and the limit is {}: refactor in smaller steps",
                edit.step_lines
            );
            store::log(&root, edit.state.phase, json!({"denied": reason}))?;
            return Err(refuse(reason));
        }
    }
    store::update(
        &root,
        || gates::initial(&root, &config),
        |record| {
            let path = shown(&file);
            record
                .approved
                .retain(|approval| approval.split('\t').next() != Some(path.as_str()));
            record.approved.push(approval_of(&file, event));
        },
    )?;
    Ok(())
}

fn edited(event: &Value) -> Flow {
    let file = file_of(event);
    let Some(root) = file.parent().and_then(find_root) else {
        return Ok(());
    };
    let config = load_config(&root)?;
    let record = load_record(&root, &config)?;
    let approval = approval_of(&file, event);
    if !record.approved.contains(&approval) {
        return Ok(());
    }
    store::update(
        &root,
        || gates::initial(&root, &config),
        |record| {
            if let Some(index) = record
                .approved
                .iter()
                .position(|candidate| *candidate == approval)
            {
                record.approved.remove(index);
            }
        },
    )?;
    let globs = verify::globs(&config);
    let limit = taskfile::step_limit(&root, &config);
    if record.state.phase == Phase::Green
        && verify::green_lines(&root, &config, None) as u64 > limit
    {
        files::restore(&root, &globs)?;
        return Err(refuse(format!(
            "the edit brought the phase past {limit} changed lines of code and was undone: make the checks pass with a smaller change"
        )));
    }
    if files::kind_of(&root, &globs, &file) != Some(Kind::Free) {
        files::seal(&root, &globs, Some(&file))?;
    }
    Ok(())
}

fn shell(event: &Value) -> Flow {
    let Some(root) = find_root(&cwd(event)) else {
        return Ok(());
    };
    let config = load_config(&root)?;
    undo(&root, &config)
}

fn prompt(event: &Value, orchestrated: bool) -> Flow {
    let Some(root) = find_root(&cwd(event)) else {
        return Ok(());
    };
    if !orchestrated {
        let config = load_config(&root)?;
        files::seal(&root, &verify::globs(&config), None)?;
    }
    Ok(())
}

fn stop(event: &Value, orchestrated: bool) -> Flow {
    let Some(root) = find_root(&cwd(event)) else {
        return Ok(());
    };
    let config = load_config(&root)?;
    undo(&root, &config)?;
    let record = load_record(&root, &config)?;
    let phase = record.state.phase;
    if !orchestrated {
        let active = event["stop_hook_active"].as_bool().unwrap_or(false);
        if !active && matches!(phase, Phase::Green | Phase::Refactor) && record.state.budget > 0 {
            return Err(refuse(format!(
                "cycle left open in the {} phase: close it with `det next`",
                phase.name()
            )));
        }
        return Ok(());
    }
    if phase == Phase::Red || record.state.budget == 0 {
        return Ok(());
    }
    match gates::judge(&root, &config, &record)?.verdict {
        Verdict::Advance(_) => Ok(()),
        Verdict::Fail(reason) => {
            gates::apply(&root, &config, Event::GateFailed, None)?;
            Err(refuse(format!(
                "{reason}: the {} phase is not complete, keep working on it",
                phase.name()
            )))
        }
        Verdict::Refuse(message) => Err(fail(message)),
    }
}
