use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::state::{Phase, State};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    #[serde(flatten)]
    pub state: State,
    pub tests_digest: String,
    pub spec_digest: Option<String>,
    pub dispute: Option<String>,
    pub disputed_digest: Option<String>,
    pub approved: Vec<String>,
}

pub fn read(root: &Path) -> io::Result<Option<Record>> {
    match fs::read_to_string(root.join(".det").join("state.json")) {
        Ok(text) => Ok(Some(serde_json::from_str(&text)?)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub fn update<T>(
    root: &Path,
    initial: impl FnOnce() -> Record,
    change: impl FnOnce(&mut Record) -> T,
) -> io::Result<(Record, T)> {
    let directory = root.join(".det");
    fs::create_dir_all(&directory)?;
    let lock = File::create(directory.join("lock"))?;
    lock.lock()?;
    let mut record = match read(root)? {
        Some(record) => record,
        None => initial(),
    };
    let value = change(&mut record);
    fs::write(
        directory.join("state.json"),
        serde_json::to_string(&record)?,
    )?;
    Ok((record, value))
}

pub fn log(root: &Path, phase: Phase, event: Value) -> io::Result<()> {
    let Value::Object(map) = &event else {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "log event must be a JSON object",
        ));
    };
    let text = serde_json::to_string(&event)?;
    let line = if map.is_empty() {
        format!(r#"{{"phase":"{}"}}"#, phase.name())
    } else {
        format!(r#"{{"phase":"{}",{}"#, phase.name(), &text[1..])
    };
    let directory = root.join(".det");
    fs::create_dir_all(&directory)?;
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(directory.join("log.jsonl"))?;
    file.write_all(format!("{line}\n").as_bytes())
}
