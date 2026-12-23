use std::collections::BTreeMap;
use toml::{Table, Value};

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub spec: Vec<String>,
    pub tests: Vec<String>,
    pub src: Vec<String>,
    pub free: Vec<String>,
    pub constants: Vec<String>,
    pub fix: Option<String>,
    pub syntax_mutation: bool,
    pub compile_once: bool,
    pub parse_tests: bool,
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
    pub sessions: u64,
    pub objections: u64,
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
        const BUILT_IN: [&str; 9] = [
            "spec",
            "test",
            "focus",
            "conformance",
            "static",
            "types",
            "names",
            "parse",
            "build",
        ];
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
const NAMES_MSG: &str = "det.toml needs `names` under [check]: a lint command that refuses short and abbreviated names, or `false` to turn it off";
const TYPES_USUAL: [(&str, &str); 5] = [
    (
        ".py",
        "For Python the usual one is `basedpyright` in strict mode, or `mypy --strict`",
    ),
    (
        ".ts",
        "For TypeScript the usual one is `tsc --noEmit --strict`",
    ),
    (
        ".rs",
        "For Rust the usual one is `cargo check --all-targets`",
    ),
    (".go", "For Go the usual one is `go vet ./...`"),
    (".ex", "For Elixir the usual one is `mix dialyzer`"),
];
const NAMES_USUAL: [(&str, &str); 5] = [
    (
        ".py",
        "For Python the usual one is `pylint --disable=all --enable=invalid-name,disallowed-name` with a minimum length in its name patterns",
    ),
    (
        ".ts",
        "For TypeScript the usual one is `eslint` with the rules `id-length` and `id-denylist`",
    ),
    (
        ".rs",
        "For Rust the usual one is `cargo clippy -- -D clippy::min_ident_chars -D clippy::disallowed_names` with a clippy.toml",
    ),
    (
        ".go",
        "For Go the usual one is `revive` with the rule `var-naming`",
    ),
    (".ex", "For Elixir the usual one is `mix credo --strict`"),
];
const MUTATION_MSG: &str = "det.toml: `mutation` is \"text\" or \"syntax\"";
const AGENT_MSG: &str = "det.toml: [agent] needs `command` and `efforts`";

fn required(message: &str, usual: &[(&str, &str)], src: &[String]) -> String {
    let hint = usual
        .iter()
        .find(|(suffix, _)| src.iter().any(|glob| glob.ends_with(suffix)));
    match hint {
        Some((_, text)) => format!("{message}. {text}"),
        None => message.to_string(),
    }
}

fn switch(check: &Table, key: &str) -> bool {
    matches!(
        check.get(key),
        Some(Value::String(_)) | Some(Value::Boolean(false))
    )
}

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
    let tests = globs(&root, "tests")?;
    let src = globs(&root, "src")?;
    if !switch(check, "types") {
        return Err(required(TYPES_MSG, &TYPES_USUAL, &src));
    }
    if !switch(check, "names") {
        return Err(required(NAMES_MSG, &NAMES_USUAL, &src));
    }
    let free = globs(&root, "free")?;
    let constants = globs(&root, "constants")?;
    let compile_once = flag(&root, "compile_once", true)?;
    let parse_tests = check.get("parse").is_none();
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
        sessions: number(limits_table, "sessions", 10)?,
        objections: number(limits_table, "objections", 3)?,
    };

    let syntax_mutation = match root.get("mutation").map(|value| value.as_str()) {
        Some(Some("text")) => false,
        None | Some(Some("syntax")) => true,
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
        constants,
        fix,
        syntax_mutation,
        compile_once,
        parse_tests,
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
