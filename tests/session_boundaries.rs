use std::path::PathBuf;

use det::session::{Brief, Usage, offline, prompt, quote, sandboxed, usage};
use det::state::Phase;

fn globs(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| item.to_string()).collect()
}

#[test]
fn quote_single_quote_alone() {
    assert_eq!(quote("'"), "''\"'\"''");
}

#[test]
fn sandboxed_empty_command_and_empty_path() {
    assert_eq!(
        sandboxed("", &[PathBuf::from("")]),
        "bwrap --dev-bind / / --ro-bind '' '' --die-with-parent sh -c ''"
    );
}

#[test]
fn sandboxed_quotes_path_with_single_quote() {
    assert_eq!(
        sandboxed("make", &[PathBuf::from("/it's")]),
        "bwrap --dev-bind / / --ro-bind '/it'\"'\"'s' '/it'\"'\"'s' --die-with-parent sh -c make"
    );
}

#[test]
fn offline_empty_command() {
    assert_eq!(
        offline(""),
        "bwrap --dev-bind / / --unshare-net --die-with-parent sh -c ''"
    );
}

#[test]
fn usage_zero_is_a_number() {
    assert_eq!(
        usage(r#"{"num_turns":0,"total_cost_usd":0}"#),
        Usage {
            turns: Some(0),
            cost_usd: Some(0.0),
            ..Usage::default()
        }
    );
}

#[test]
fn usage_one_field_leaves_others_none() {
    assert_eq!(
        usage(r#"{"usage":{"output_tokens":7}}"#),
        Usage {
            output_tokens: Some(7),
            ..Usage::default()
        }
    );
}

#[test]
fn prompt_substitutes_attempts() {
    let report = globs(&["[det] test: failed"]);
    let empty = globs(&[]);
    let brief = Brief {
        task: "tasks/x.md",
        det: "det",
        attempts: 5,
        phase: Phase::Red,
        spec: &empty,
        tests: &empty,
        src: &empty,
        lines: 10,
        covered_by_spec: false,
        behaviour: None,
        report: &report,
    };
    let text = prompt(&brief);
    assert!(text.contains("The checks may fail 5 times before your edits are blocked"));
    assert!(!text.contains("fail 3 times"));
}

#[test]
fn prompt_refactor_joins_each_list_with_commas() {
    let src = globs(&["src/a.rs", "src/b.rs"]);
    let tests = globs(&["tests/x.rs", "tests/y.rs"]);
    let empty = globs(&[]);
    let report = globs(&[]);
    let brief = Brief {
        task: "tasks/x.md",
        det: "det",
        attempts: 3,
        phase: Phase::Refactor,
        spec: &empty,
        tests: &tests,
        src: &src,
        lines: 10,
        covered_by_spec: false,
        behaviour: None,
        report: &report,
    };
    assert!(
        prompt(&brief).contains("You may edit: src/a.rs, src/b.rs and tests/x.rs, tests/y.rs.")
    );
}
