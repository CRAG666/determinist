use det::config::{Agent, Config, Limits, parse};
use std::collections::BTreeMap;
use std::fmt::Debug;

const BASE: &str =
    "[check]\nnames = false\nparse = false\nspec = \"s\"\ntest = \"t\"\ntypes = \"ty\"\n";

fn parsed(text: &str) -> Config {
    parse(text).unwrap_or_else(|error| panic!("expected Ok, got Err({error})"))
}

fn err(text: &str) -> String {
    match parse(text) {
        Ok(config) => panic!("expected Err, got Ok({config:?})"),
        Err(error) => error,
    }
}

fn pairs(entries: &[(&str, &str)]) -> Vec<(String, String)> {
    entries
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| item.to_string()).collect()
}

fn assert_traits<T: Clone + Debug + PartialEq>() {}

#[test]
fn structs_derive_clone_debug_partial_eq() {
    assert_traits::<Config>();
    assert_traits::<Limits>();
    assert_traits::<Agent>();
}

#[test]
fn minimal_file_gives_defaults() {
    let config = parsed(BASE);
    assert!(config.spec.is_empty());
    assert!(config.tests.is_empty());
    assert!(config.src.is_empty());
    assert!(config.free.is_empty());
    assert_eq!(config.fix, None);
    assert!(config.syntax_mutation);
    assert!(config.compile_once);
    assert!(config.constants.is_empty());
    assert!(!config.offline);
    assert_eq!(config.versions, Vec::new());
    assert_eq!(config.agent, None);
    assert_eq!(
        config.checks,
        pairs(&[("spec", "s"), ("test", "t"), ("types", "ty")])
    );
}

#[test]
fn limits_defaults() {
    let limits = parsed(BASE).limits;
    assert_eq!(limits.attempts, 3);
    assert_eq!(limits.step_lines, 80);
    assert_eq!(limits.output_lines, 30);
    assert_eq!(limits.mutant_timeout_floor, 10);
    assert_eq!(limits.mutant_timeout_factor, 10);
    assert_eq!(limits.check_seconds, 600);
    assert_eq!(limits.session_seconds, 900);
    assert_eq!(limits.disputes, 2);
}

#[test]
fn limits_override_keeps_other_defaults() {
    let text = format!("{BASE}[limits]\nattempts = 5\ndisputes = 0\n");
    let limits = parsed(&text).limits;
    assert_eq!(limits.attempts, 5);
    assert_eq!(limits.disputes, 0);
    assert_eq!(limits.step_lines, 80);
    assert_eq!(limits.session_seconds, 900);
}

#[test]
fn every_limit_key_is_read() {
    let text = format!(
        "{BASE}[limits]\nattempts = 1\nstep_lines = 2\noutput_lines = 3\n\
         mutant_timeout_floor = 4\nmutant_timeout_factor = 5\ncheck_seconds = 6\n\
         session_seconds = 7\ndisputes = 8\n"
    );
    assert_eq!(
        parsed(&text).limits,
        Limits {
            attempts: 1,
            step_lines: 2,
            output_lines: 3,
            mutant_timeout_floor: 4,
            mutant_timeout_factor: 5,
            check_seconds: 6,
            session_seconds: 7,
            disputes: 8,
            sessions: 10,
            objections: 3,
        }
    );
}

#[test]
fn glob_lists_and_fix_are_read() {
    let text = format!(
        "spec = [\"spec/*\"]\ntests = [\"tests/**/*.rs\", \"t2.rs\"]\n\
         src = [\"src/**/*.rs\"]\nfree = [\"docs/**\"]\nfix = \"cargo fmt\"\n{BASE}"
    );
    let config = parsed(&text);
    assert_eq!(config.spec, strings(&["spec/*"]));
    assert_eq!(config.tests, strings(&["tests/**/*.rs", "t2.rs"]));
    assert_eq!(config.src, strings(&["src/**/*.rs"]));
    assert_eq!(config.free, strings(&["docs/**"]));
    assert_eq!(config.fix, Some("cargo fmt".to_string()));
}

#[test]
fn mutation_text_and_syntax() {
    assert!(!parsed(&format!("mutation = \"text\"\n{BASE}")).syntax_mutation);
    assert!(parsed(&format!("mutation = \"syntax\"\n{BASE}")).syntax_mutation);
}

#[test]
fn offline_true_is_read() {
    assert!(parsed(&format!("offline = true\n{BASE}")).offline);
}

#[test]
fn checks_keep_file_order() {
    let text = "[check]\nnames = false\nparse = false\nvectors = \"v\"\ntypes = \"ty\"\ntest = \"t\"\n\
                spec = \"s\"\nconformance = \"c\"\n";
    assert_eq!(
        parsed(text).checks,
        pairs(&[
            ("vectors", "v"),
            ("types", "ty"),
            ("test", "t"),
            ("spec", "s"),
            ("conformance", "c"),
        ])
    );
}

#[test]
fn types_false_leaves_types_out() {
    let text = "[check]\nnames = false\nparse = false\nspec = \"s\"\ntest = \"t\"\ntypes = false\n";
    let config = parsed(text);
    assert_eq!(config.checks, pairs(&[("spec", "s"), ("test", "t")]));
    assert_eq!(config.check("types"), None);
}

#[test]
fn types_command_is_a_check() {
    let config = parsed(BASE);
    assert_eq!(config.check("types"), Some("ty"));
    assert_eq!(config.check("spec"), Some("s"));
    assert_eq!(config.check("missing"), None);
}

#[test]
fn non_string_check_entries_are_skipped() {
    let text = "[check]\nnames = false\nparse = false\nspec = \"s\"\ntest = \"t\"\ntypes = \"ty\"\nflag = true\n";
    assert_eq!(
        parsed(text).checks,
        pairs(&[("spec", "s"), ("test", "t"), ("types", "ty")])
    );
}

#[test]
fn extra_checks_are_the_other_names_in_file_order() {
    let text = "[check]\nnames = false\nparse = false\nvectors = \"v\"\nspec = \"s\"\nstatic = \"st\"\n\
                test = \"t\"\nzeta = \"z\"\ntypes = \"ty\"\nconformance = \"c\"\n";
    assert_eq!(parsed(text).extra_checks(), vec!["vectors", "zeta"]);
}

#[test]
fn extra_checks_empty_for_base() {
    assert!(parsed(BASE).extra_checks().is_empty());
}

#[test]
fn versions_keep_file_order() {
    let text = format!(
        "{BASE}[versions]\n\"zeta --version\" = \"zeta 1\"\n\"alpha --version\" = \"alpha 2\"\n"
    );
    assert_eq!(
        parsed(&text).versions,
        pairs(&[("zeta --version", "zeta 1"), ("alpha --version", "alpha 2")])
    );
}

#[test]
fn agent_defaults() {
    let text = format!(
        "{BASE}[agent]\ncommand = \"claude -p {{prompt}}\"\nefforts = [\"low\", \"high\"]\n"
    );
    let agent = parsed(&text).agent.expect("agent present");
    assert_eq!(agent.command, "claude -p {prompt}");
    assert_eq!(agent.efforts, strings(&["low", "high"]));
    assert_eq!(agent.phase_efforts, BTreeMap::new());
    assert!(agent.sandbox);
    assert_eq!(agent.task, "TASK.md");
}

#[test]
fn agent_values_are_read() {
    let text = format!(
        "{BASE}[agent]\ncommand = \"run {{prompt}}\"\nefforts = [\"low\"]\n\
         sandbox = false\ntask = \"X.md\"\n\n[agent.phase_efforts]\nred = [\"medium\", \"high\"]\n"
    );
    let agent = parsed(&text).agent.expect("agent present");
    assert!(!agent.sandbox);
    assert_eq!(agent.task, "X.md");
    let mut want = BTreeMap::new();
    want.insert("red".to_string(), strings(&["medium", "high"]));
    assert_eq!(agent.phase_efforts, want);
}

#[test]
fn unknown_keys_are_ignored() {
    let text = format!("unknown = 1\n{BASE}");
    assert_eq!(parsed(&text).checks.len(), 3);
}

#[test]
fn error_not_toml() {
    assert!(err("spec = ").starts_with("det.toml is not valid TOML: "));
    assert!(err("spec = ").len() > "det.toml is not valid TOML: ".len());
}

#[test]
fn error_no_check_table() {
    assert_eq!(err("spec = []\n"), "det.toml needs a [check] table");
}

#[test]
fn error_no_spec() {
    assert_eq!(
        err("[check]\nnames = false\nparse = false\ntest = \"t\"\ntypes = \"ty\"\n"),
        "det.toml needs a `spec` command under [check]: the model checker"
    );
}

#[test]
fn error_no_test() {
    assert_eq!(
        err("[check]\nnames = false\nparse = false\nspec = \"s\"\ntypes = \"ty\"\n"),
        "det.toml needs a `test` command under [check]"
    );
}

#[test]
fn error_types_missing() {
    assert_eq!(
        err("[check]\nnames = false\nparse = false\nspec = \"s\"\ntest = \"t\"\n"),
        "det.toml needs `types` under [check]: a strict type check command, or `false` to turn it off"
    );
}

#[test]
fn error_types_true() {
    assert_eq!(
        err("[check]\nnames = false\nparse = false\nspec = \"s\"\ntest = \"t\"\ntypes = true\n"),
        "det.toml needs `types` under [check]: a strict type check command, or `false` to turn it off"
    );
}

#[test]
fn error_mutation_value() {
    assert_eq!(
        err(&format!("mutation = \"both\"\n{BASE}")),
        "det.toml: `mutation` is \"text\" or \"syntax\""
    );
}

#[test]
fn error_agent_without_command() {
    assert_eq!(
        err(&format!("{BASE}[agent]\nefforts = [\"low\"]\n")),
        "det.toml: [agent] needs `command` and `efforts`"
    );
}

#[test]
fn error_agent_without_efforts() {
    assert_eq!(
        err(&format!("{BASE}[agent]\ncommand = \"c\"\n")),
        "det.toml: [agent] needs `command` and `efforts`"
    );
}

#[test]
fn error_wrong_type_top_level() {
    assert_eq!(
        err(&format!("spec = \"spec/*\"\n{BASE}")),
        "det.toml: spec has the wrong type"
    );
    assert_eq!(
        err(&format!("fix = 1\n{BASE}")),
        "det.toml: fix has the wrong type"
    );
    assert_eq!(
        err(&format!("offline = \"no\"\n{BASE}")),
        "det.toml: offline has the wrong type"
    );
}

#[test]
fn error_wrong_type_limits() {
    assert_eq!(
        err(&format!("{BASE}[limits]\nattempts = \"3\"\n")),
        "det.toml: attempts has the wrong type"
    );
}

#[test]
fn errors_follow_table_order() {
    assert_eq!(
        err("mutation = \"bogus\"\n"),
        "det.toml needs a [check] table"
    );
    assert_eq!(
        err(
            "spec = 1\n[check]\nnames = false\nparse = false\nspec = \"s\"\ntest = \"t\"\ntypes = \"ty\"\n"
        ),
        "det.toml: spec has the wrong type"
    );
    assert_eq!(
        err(
            "mutation = \"bogus\"\n[check]\nnames = false\nparse = false\ntest = \"t\"\ntypes = \"ty\"\n"
        ),
        "det.toml needs a `spec` command under [check]: the model checker"
    );
    assert_eq!(
        err(
            "mutation = \"bogus\"\n[check]\nnames = false\nparse = false\nspec = \"s\"\ntypes = \"ty\"\n"
        ),
        "det.toml needs a `test` command under [check]"
    );
}
