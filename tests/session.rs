use std::path::PathBuf;

use det::session::{Brief, Usage, offline, prompt, quote, sandboxed, usage};
use det::state::Phase;

#[test]
fn quote_empty_string() {
    assert_eq!(quote(""), "''");
}

#[test]
fn quote_plain_word_is_unchanged() {
    let plain = "abcXYZ019_@%+=:,./-";
    assert_eq!(quote(plain), plain);
}

#[test]
fn quote_wraps_other_strings() {
    assert_eq!(quote("a b"), "'a b'");
    assert_eq!(quote("$HOME"), "'$HOME'");
    assert_eq!(quote("a*b"), "'a*b'");
    assert_eq!(quote("a\nb"), "'a\nb'");
}

#[test]
fn quote_escapes_single_quote() {
    assert_eq!(quote("it's"), "'it'\"'\"'s'");
    assert_eq!(quote("'"), "''\"'\"''");
}

#[test]
fn sandboxed_without_read_only_paths() {
    assert_eq!(
        sandboxed("cargo test", &[]),
        "bwrap --dev-bind / / --die-with-parent sh -c 'cargo test'"
    );
}

#[test]
fn sandboxed_binds_paths_in_order() {
    let paths = [PathBuf::from("/a"), PathBuf::from("/b c")];
    assert_eq!(
        sandboxed("make", &paths),
        "bwrap --dev-bind / / --ro-bind /a /a --ro-bind '/b c' '/b c' --die-with-parent sh -c make"
    );
}

#[test]
fn sandboxed_quotes_command_with_single_quote() {
    assert_eq!(
        sandboxed("echo 'hi'", &[]),
        "bwrap --dev-bind / / --die-with-parent sh -c 'echo '\"'\"'hi'\"'\"''"
    );
}

#[test]
fn offline_command_line() {
    assert_eq!(
        offline("cargo test"),
        "bwrap --dev-bind / / --unshare-net --die-with-parent sh -c 'cargo test'"
    );
}

#[test]
fn offline_quotes_command_with_single_quote() {
    assert_eq!(
        offline("echo 'hi'"),
        "bwrap --dev-bind / / --unshare-net --die-with-parent sh -c 'echo '\"'\"'hi'\"'\"''"
    );
}

#[test]
fn usage_of_empty_output_is_default() {
    assert_eq!(usage(""), Usage::default());
}

#[test]
fn usage_can_be_cloned() {
    let parsed = usage(r#"{"total_cost_usd":0.5}"#);
    assert_eq!(parsed.clone(), parsed);
}

#[test]
fn usage_reads_claude_result_line() {
    let line = r#"{"num_turns":3,"usage":{"output_tokens":10,"cache_read_input_tokens":20,"cache_creation_input_tokens":30},"total_cost_usd":0.5}"#;
    assert_eq!(
        usage(line),
        Usage {
            turns: Some(3),
            output_tokens: Some(10),
            cache_read_input_tokens: Some(20),
            cache_creation_input_tokens: Some(30),
            cost_usd: Some(0.5),
        }
    );
}

#[test]
fn usage_reads_turn_end_line() {
    let line = r#"{"type":"turn_end","message":{"usage":{"output":1,"cacheRead":2,"cacheWrite":3,"cost":{"total":0.25}}}}"#;
    assert_eq!(
        usage(line),
        Usage {
            turns: Some(1),
            output_tokens: Some(1),
            cache_read_input_tokens: Some(2),
            cache_creation_input_tokens: Some(3),
            cost_usd: Some(0.25),
        }
    );
}

#[test]
fn usage_reads_step_finish_line() {
    let line = r#"{"type":"step_finish","part":{"tokens":{"output":4,"cache":{"read":5,"write":6}},"cost":0.125}}"#;
    assert_eq!(
        usage(line),
        Usage {
            turns: Some(1),
            output_tokens: Some(4),
            cache_read_input_tokens: Some(5),
            cache_creation_input_tokens: Some(6),
            cost_usd: Some(0.125),
        }
    );
}

#[test]
fn usage_adds_all_three_kinds() {
    let output = [
        r#"{"num_turns":3,"usage":{"output_tokens":10,"cache_read_input_tokens":20,"cache_creation_input_tokens":30},"total_cost_usd":0.5}"#,
        r#"{"type":"turn_end","message":{"usage":{"output":1,"cacheRead":2,"cacheWrite":3,"cost":{"total":0.25}}}}"#,
        r#"{"type":"step_finish","part":{"tokens":{"output":4,"cache":{"read":5,"write":6}},"cost":0.125}}"#,
    ]
    .join("\n");
    assert_eq!(
        usage(&output),
        Usage {
            turns: Some(5),
            output_tokens: Some(15),
            cache_read_input_tokens: Some(27),
            cache_creation_input_tokens: Some(39),
            cost_usd: Some(0.875),
        }
    );
}

#[test]
fn usage_turn_end_without_usage_still_counts_a_turn() {
    assert_eq!(
        usage(r#"{"type":"turn_end"}"#),
        Usage {
            turns: Some(1),
            ..Usage::default()
        }
    );
}

#[test]
fn usage_null_values_add_nothing() {
    let line = r#"{"num_turns":null,"usage":{"output_tokens":null,"cache_read_input_tokens":null,"cache_creation_input_tokens":null},"total_cost_usd":null}"#;
    assert_eq!(usage(line), Usage::default());
}

#[test]
fn usage_object_without_known_key_is_ignored() {
    assert_eq!(
        usage(r#"{"type":"other","num_turns":null}"#),
        Usage::default()
    );
    assert_eq!(usage("{}"), Usage::default());
}

#[test]
fn usage_ignores_lines_that_are_not_json_objects() {
    let output = [
        "plain text",
        "",
        "[1,2]",
        "\"5\"",
        "{not json",
        " {\"num_turns\":9}",
        "{\"num_turns\":2}",
    ]
    .join("\n");
    assert_eq!(
        usage(&output),
        Usage {
            turns: Some(2),
            ..Usage::default()
        }
    );
}

#[test]
fn usage_rounds_cost_to_four_decimals() {
    assert_eq!(
        usage(r#"{"total_cost_usd":0.12344}"#).cost_usd,
        Some(0.1234)
    );
    assert_eq!(
        usage(r#"{"total_cost_usd":0.12346}"#).cost_usd,
        Some(0.1235)
    );
}

#[test]
fn usage_rounds_only_the_sum() {
    let output = [r#"{"total_cost_usd":0.1}"#, r#"{"total_cost_usd":0.2}"#].join("\n");
    assert_eq!(usage(&output).cost_usd, Some(0.3));
}

fn brief<'a>(
    phase: Phase,
    spec: &'a [String],
    tests: &'a [String],
    src: &'a [String],
    covered_by_spec: bool,
    report: &'a [String],
) -> Brief<'a> {
    Brief {
        task: "tasks/08-session.md",
        det: "/x/det",
        attempts: 3,
        phase,
        spec,
        tests,
        src,
        lines: 320,
        covered_by_spec,
        behaviour: None,
        report,
    }
}

fn globs(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| item.to_string()).collect()
}

const HEAD: &str = "Work in this directory on the task described in tasks/08-session.md. A program runs the work in phases and verifies each one, so do only what this phase asks and then stop. `/x/det test` tells you whether the phase is complete. The checks may fail 3 times before your edits are blocked, so read a failure before you change anything. Do not explain or summarise your work.";

#[test]
fn prompt_spec_phase() {
    let spec = globs(&["spec/*"]);
    let empty = globs(&[]);
    let report = globs(&["[det] test: ok", "[det] conformance: ok"]);
    let text = prompt(&brief(Phase::Spec, &spec, &empty, &empty, false, &report));
    assert_eq!(
        text,
        format!(
            "{HEAD}\n\nPhase spec: make the specification pass its check. You may edit only: spec/*.\n\nOutput of the checks:\n[det] test: ok\n[det] conformance: ok"
        )
    );
}

#[test]
fn prompt_red_phase_without_spec_coverage() {
    let tests = globs(&["tests/**/*.rs"]);
    let empty = globs(&[]);
    let report = globs(&["[det] nothing fails: write a failing test first"]);
    let text = prompt(&brief(Phase::Red, &empty, &tests, &empty, false, &report));
    assert_eq!(
        text,
        format!(
            "{HEAD}\n\nPhase red: if the task requires behaviour that no test covers yet, add tests for it, with its boundary cases, in a new test file. You may edit only: tests/**/*.rs. If every required behaviour is already tested, change nothing. Every literal the code must return or depend on needs a test that pins it. Do not change a test file that is already accepted: add a new one.\n\nOutput of the checks:\n[det] nothing fails: write a failing test first"
        )
    );
}

#[test]
fn prompt_red_phase_with_spec_coverage() {
    let tests = globs(&["tests/**/*.rs"]);
    let empty = globs(&[]);
    let report = globs(&["[det] test: ok"]);
    let text = prompt(&brief(Phase::Red, &empty, &tests, &empty, true, &report));
    assert_eq!(
        text,
        format!(
            "{HEAD}\n\nPhase red: if the task requires behaviour that no test covers yet, add tests for it, with its boundary cases, in a new test file. You may edit only: tests/**/*.rs. If every required behaviour is already tested, change nothing. Every literal the code must return or depend on needs a test that pins it. Do not change a test file that is already accepted: add a new one. The spec conformance check already verifies every transition of the specification, so do not test those again.\n\nOutput of the checks:\n[det] test: ok"
        )
    );
}

#[test]
fn prompt_green_phase() {
    let src = globs(&["src/**/*.rs"]);
    let empty = globs(&[]);
    let report = globs(&["[det] test: failed"]);
    let text = prompt(&brief(Phase::Green, &empty, &empty, &src, false, &report));
    assert_eq!(
        text,
        format!(
            "{HEAD}\n\nPhase green: make the failing checks pass with the smallest change. You may edit only: src/**/*.rs. Change at most 320 lines of code in total, counting every edit: a larger change is rejected. If a test cannot be satisfied because it is wrong – it contradicts the task or the specification – do not work around it and do not break the code to please it: run `/x/det dispute \"<test name>: <why>\"` and stop. Code accepted in an earlier cycle is part of the contract: a test that contradicts it is wrong.\n\nOutput of the checks:\n[det] test: failed"
        )
    );
}

#[test]
fn prompt_refactor_phase_joins_globs() {
    let src = globs(&["src/**/*.rs", "src/*.toml"]);
    let tests = globs(&["tests/**/*.rs"]);
    let report = globs(&["[det] test: ok"]);
    let text = prompt(&brief(
        Phase::Refactor,
        &globs(&[]),
        &tests,
        &src,
        false,
        &report,
    ));
    assert_eq!(
        text,
        format!(
            "{HEAD}\n\nPhase refactor: make the failing checks pass without changing behaviour. You may edit: src/**/*.rs, src/*.toml and tests/**/*.rs. For a seeded bug that survives, add the test that tells the difference, or remove the code if nothing requires it. If the contract requires the code and no test can tell the difference, run `/x/det object \"<file>:<line> <why>\"` and go on with the rest.\n\nOutput of the checks:\n[det] test: ok"
        )
    );
}

#[test]
fn prompt_spec_phase_joins_multiple_globs() {
    let spec = globs(&["spec/*", "spec/Det.cfg"]);
    let empty = globs(&[]);
    let report = globs(&[]);
    let text = prompt(&brief(Phase::Spec, &spec, &empty, &empty, false, &report));
    assert!(text.ends_with(
        "\n\nPhase spec: make the specification pass its check. You may edit only: spec/*, spec/Det.cfg.\n\nOutput of the checks:"
    ));
}
