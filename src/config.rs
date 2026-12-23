use std::collections::BTreeMap;
use toml::{Table, Value};

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub spec: Vec<String>,
    pub tests: Vec<String>,
    pub src: Vec<String>,
    pub free: Vec<String>,
    pub fix: Option<String>,
    pub syntax_mutation: bool,
    pub offline: bool,
    pub checks: Vec<(String, String)>,
    pub versions: Vec<(String, String)>,
    pub limits: Limits,
    pub agent: Option<Agent>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Limits {
    pub attempts: u64,
    pub step_lines: u64,
    pub output_lines: u64,
    pub mutant_timeout_floor: u64,
    pub mutant_timeout_factor: u64,
    pub check_seconds: u64,
    pub session_seconds: u64,
    pub disputes: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Agent {
    pub command: String,
    pub efforts: Vec<String>,
    pub phase_efforts: BTreeMap<String, Vec<String>>,
    pub sandbox: bool,
    pub task: String,
}

impl Config {
    pub fn check(&self, name: &str) -> Option<&str> {
        self.checks
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    pub fn extra_checks(&self) -> Vec<&str> {
        const BUILT_IN: [&str; 6] = ["spec", "test", "focus", "conformance", "static", "types"];
        self.checks
            .iter()
            .map(|(key, _)| key.as_str())
            .filter(|key| !BUILT_IN.contains(key))
            .collect()
    }
}

const CHECK_MSG: &str = "det.toml needs a [check] table";
const SPEC_MSG: &str = "det.toml needs a `spec` command under [check]: the model checker";
const TEST_MSG: &str = "det.toml needs a `test` command under [check]";
const TYPES_MSG: &str =
    "det.toml needs `types` under [check]: a strict type check command, or `false` to turn it off";
const MUTATION_MSG: &str = "det.toml: `mutation` is \"text\" or \"syntax\"";
const AGENT_MSG: &str = "det.toml: [agent] needs `command` and `efforts`";

fn wrong(key: &str) -> String {
    format!("det.toml: {key} has the wrong type")
}

fn globs(section: &Table, key: &str) -> Result<Vec<String>, String> {
    match section.get(key) {
        None => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|value| value.as_str().map(String::from).ok_or_else(|| wrong(key)))
            .collect(),
        Some(_) => Err(wrong(key)),
    }
}

fn opt_str(section: &Table, key: &str) -> Result<Option<String>, String> {
    match section.get(key) {
        None => Ok(None),
        Some(value) => value
            .as_str()
            .map(|string| Some(string.to_string()))
            .ok_or_else(|| wrong(key)),
    }
}

fn flag(section: &Table, key: &str, default: bool) -> Result<bool, String> {
    match section.get(key) {
        None => Ok(default),
        Some(value) => value.as_bool().ok_or_else(|| wrong(key)),
    }
}

fn number(section: &Table, key: &str, default: u64) -> Result<u64, String> {
    match section.get(key) {
        None => Ok(default),
        Some(value) => value
            .as_integer()
            .and_then(|integer| u64::try_from(integer).ok())
            .ok_or_else(|| wrong(key)),
    }
}

fn table<'items>(section: &'items Table, key: &str) -> Result<Option<&'items Table>, String> {
    match section.get(key) {
        None => Ok(None),
        Some(value) => value.as_table().map(Some).ok_or_else(|| wrong(key)),
    }
}

pub fn jobs(text: &str) -> Result<u64, String> {
    let root: Table = text
        .parse()
        .map_err(|error| format!("det.toml is not valid TOML: {error}"))?;
    let Some(limits) = table(&root, "limits")? else {
        return Ok(4);
    };
    match limits.get("jobs") {
        None => Ok(4),
        Some(value) => value
            .as_integer()
            .and_then(|integer| u64::try_from(integer).ok())
            .filter(|integer| *integer >= 1)
            .ok_or_else(|| wrong("jobs")),
    }
}

pub fn parse(text: &str) -> Result<Config, String> {
    let root: Table = text
        .parse()
        .map_err(|error| format!("det.toml is not valid TOML: {error}"))?;
    let check = root
        .get("check")
        .and_then(|value| value.as_table())
        .ok_or(CHECK_MSG)?;
    let string_of = |key: &str| {
        check
            .get(key)
            .and_then(|value| value.as_str())
            .map(String::from)
    };
    let empty = Table::new();
    string_of("spec").ok_or(SPEC_MSG)?;
    string_of("test").ok_or(TEST_MSG)?;
    let spec = globs(&root, "spec")?;
    match check.get("types") {
        Some(Value::String(_)) | Some(Value::Boolean(false)) => {}
        _ => return Err(TYPES_MSG.into()),
    }
    let tests = globs(&root, "tests")?;
    let src = globs(&root, "src")?;
    let free = globs(&root, "free")?;
    let offline = flag(&root, "offline", false)?;
    let limits_table = table(&root, "limits")?.unwrap_or(&empty);
    let limits = Limits {
        attempts: number(limits_table, "attempts", 3)?,
        step_lines: number(limits_table, "step_lines", 80)?,
        output_lines: number(limits_table, "output_lines", 30)?,
        mutant_timeout_floor: number(limits_table, "mutant_timeout_floor", 10)?,
        mutant_timeout_factor: number(limits_table, "mutant_timeout_factor", 10)?,
        check_seconds: number(limits_table, "check_seconds", 600)?,
        session_seconds: number(limits_table, "session_seconds", 900)?,
        disputes: number(limits_table, "disputes", 2)?,
    };

    let syntax_mutation = match root.get("mutation").map(|value| value.as_str()) {
        None | Some(Some("text")) => false,
        Some(Some("syntax")) => true,
        _ => return Err(MUTATION_MSG.into()),
    };
    let agent = match table(&root, "agent")? {
        None => None,
        Some(agent_table) => {
            if agent_table.get("command").is_none() || agent_table.get("efforts").is_none() {
                return Err(AGENT_MSG.into());
            }
            let phase_table = table(agent_table, "phase_efforts")?.unwrap_or(&empty);
            Some(Agent {
                command: opt_str(agent_table, "command")?.unwrap_or_default(),
                efforts: globs(agent_table, "efforts")?,
                phase_efforts: phase_table
                    .keys()
                    .map(|key| Ok((key.clone(), globs(phase_table, key)?)))
                    .collect::<Result<BTreeMap<_, _>, String>>()?,
                sandbox: flag(agent_table, "sandbox", true)?,
                task: opt_str(agent_table, "task")?.unwrap_or_else(|| "TASK.md".to_string()),
            })
        }
    };

    let fix = opt_str(&root, "fix")?;

    let versions_table = table(&root, "versions")?.unwrap_or(&empty);
    let versions = versions_table
        .keys()
        .map(|key| {
            Ok((
                key.clone(),
                opt_str(versions_table, key)?.unwrap_or_default(),
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;

    Ok(Config {
        spec,
        tests,
        src,
        free,
        fix,
        syntax_mutation,
        offline,
        checks: check
            .iter()
            .filter_map(|(key, value)| {
                value
                    .as_str()
                    .map(|string| (key.clone(), string.to_string()))
            })
            .collect(),
        versions,
        limits,
        agent,
    })
}

pub fn memory_gb(text: &str) -> Result<Option<u64>, String> {
    let root: Table = text
        .parse()
        .map_err(|error| format!("det.toml is not valid TOML: {error}"))?;
    let memory = table(&root, "limits")?.and_then(|section| section.get("memory_gb"));
    match memory {
        None => Ok(Some(6)),
        Some(value) => match value
            .as_integer()
            .and_then(|integer| u64::try_from(integer).ok())
        {
            Some(0) => Ok(None),
            Some(gigabytes) => Ok(Some(gigabytes)),
            None => Err(wrong("memory_gb")),
        },
    }
}
