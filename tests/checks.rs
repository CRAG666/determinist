use std::fs;
use std::path::Path;
use std::time::Duration;

use det::checks::{Conformance, check, command, conformance, model_check, pinned};
use det::config::{Config, parse};
use det::session::offline;

fn config(top: &str, body: &str, tables: &str) -> Config {
    parse(&format!(
        "{top}\n[check]\nnames = false\nparse = false\n{body}\n{tables}"
    ))
    .unwrap()
}

fn checks(spec: &str, extra: &str) -> String {
    format!("spec = '{spec}'\ntest = 'true'\ntypes = false\n{extra}")
}

fn write(root: &Path, relative_path: &str, text: &str) {
    let path = root.join(relative_path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

const DOT: &str = r#"digraph G {
0 [label="/\\ x = 0",style = filled]
1 [label="/\\ x = 1"]
0 -> 1 [label="Inc"]
}"#;

const DOT_INIT_ONLY: &str = r#"digraph G {
0 [label="/\\ x = 0",style = filled]
}"#;

const DOT_TWO_UNLINKED: &str = r#"digraph G {
0 [label="/\\ x = 0",style = filled]
1 [label="/\\ x = 1"]
}"#;

const INIT_X0: &str = r#"{"init": {"x":0}}"#;

// command

#[test]
fn command_is_the_check_text() {
    let project_config = config("", &checks("true", "lint = 'echo hi'"), "");
    assert_eq!(
        command(&project_config, "lint"),
        Some("echo hi".to_string())
    );
}

#[test]
fn command_is_none_when_missing() {
    let project_config = config("", &checks("true", ""), "");
    assert_eq!(command(&project_config, "lint"), None);
}

#[test]
fn command_is_wrapped_when_offline() {
    let project_config = config("offline = true", &checks("true", "lint = 'echo hi'"), "");
    assert_eq!(command(&project_config, "lint"), Some(offline("echo hi")));
}

// check

#[test]
fn check_is_none_when_missing() {
    let project_config = config("", &checks("true", ""), "");
    let directory = tempfile::tempdir().unwrap();
    assert_eq!(check(directory.path(), &project_config, "lint"), None);
}

#[test]
fn check_passing_has_empty_shown_and_output_size() {
    let project_config = config("", &checks("true", r#"lint = 'printf "ok\n"'"#), "");
    let directory = tempfile::tempdir().unwrap();
    let report = check(directory.path(), &project_config, "lint").unwrap();
    assert!(report.passed);
    assert_eq!(report.shown, "");
    assert_eq!(report.raw_chars, 3);
}

#[test]
fn check_runs_in_the_project_root() {
    let project_config = config("", &checks("true", "lint = 'touch made'"), "");
    let directory = tempfile::tempdir().unwrap();
    check(directory.path(), &project_config, "lint").unwrap();
    assert!(directory.path().join("made").exists());
}

#[test]
fn check_failing_shows_last_output_lines() {
    let project_config = config(
        "",
        &checks("true", "lint = 'echo 1; echo 2; echo 3; echo 4; exit 1'"),
        "[limits]\noutput_lines = 2\n",
    );
    let directory = tempfile::tempdir().unwrap();
    let report = check(directory.path(), &project_config, "lint").unwrap();
    assert!(!report.passed);
    assert_eq!(report.shown, "3\n4");
    assert_eq!(report.raw_chars, 8);
}

#[test]
fn check_failing_shows_all_lines_when_fewer_than_limit() {
    let project_config = config("", &checks("true", "lint = 'echo a; exit 1'"), "");
    let directory = tempfile::tempdir().unwrap();
    let report = check(directory.path(), &project_config, "lint").unwrap();
    assert!(!report.passed);
    assert_eq!(report.shown, "a");
}

#[test]
fn check_stops_at_the_time_limit() {
    let project_config = config(
        "",
        &checks("true", "lint = 'sleep 5'"),
        "[limits]\ncheck_seconds = 1\n",
    );
    let directory = tempfile::tempdir().unwrap();
    let report = check(directory.path(), &project_config, "lint").unwrap();
    assert!(!report.passed);
    assert!(report.seconds < 4.0, "took {} seconds", report.seconds);
}

#[test]
fn check_spec_runs_the_model_checker_and_removes_new_traces() {
    let project_config = config(r#"spec = ["*.trace"]"#, &checks("touch new.trace", ""), "");
    let directory = tempfile::tempdir().unwrap();
    let report = check(directory.path(), &project_config, "spec").unwrap();
    assert!(report.passed);
    assert!(!directory.path().join("new.trace").exists());
}

// model_check

#[test]
fn model_check_deletes_new_trace_and_keeps_old_ones() {
    let project_config = config(
        r#"spec = ["*.trace"]"#,
        &checks("touch new.trace; touch other.txt", ""),
        "",
    );
    let directory = tempfile::tempdir().unwrap();
    write(directory.path(), "old.trace", "");
    let output = model_check(directory.path(), &project_config, Duration::from_secs(10));
    assert!(output.passed);
    assert!(!directory.path().join("new.trace").exists());
    assert!(directory.path().join("old.trace").exists());
    assert!(directory.path().join("other.txt").exists());
}

#[test]
fn model_check_deletes_new_trace_when_it_fails() {
    let project_config = config(
        r#"spec = ["*.trace"]"#,
        &checks("touch new.trace; exit 1", ""),
        "",
    );
    let directory = tempfile::tempdir().unwrap();
    let output = model_check(directory.path(), &project_config, Duration::from_secs(10));
    assert!(!output.passed);
    assert!(!directory.path().join("new.trace").exists());
}

// pinned

#[test]
fn pinned_ok_when_every_output_matches() {
    let project_config = config(
        "",
        &checks("true", ""),
        "[versions]\n'echo one' = 'one'\n'echo two' = 'two'\n",
    );
    let directory = tempfile::tempdir().unwrap();
    assert_eq!(pinned(directory.path(), &project_config), Ok(()));
}

#[test]
fn pinned_ok_when_nothing_is_pinned() {
    let project_config = config("", &checks("true", ""), "");
    let directory = tempfile::tempdir().unwrap();
    assert_eq!(pinned(directory.path(), &project_config), Ok(()));
}

#[test]
fn pinned_reports_the_first_difference_only() {
    let project_config = config(
        "",
        &checks("true", ""),
        "[versions]\n'echo one' = 'one'\n'echo two' = 'nope'\n'echo three' = 'bad'\n",
    );
    let directory = tempfile::tempdir().unwrap();
    assert_eq!(
        pinned(directory.path(), &project_config),
        Err("`echo two` prints `two` and det.toml pins `nope`".to_string())
    );
}

// conformance

#[test]
fn conformance_without_graph_is_differs_and_runs_nothing() {
    let project_config = config("", &checks("true", "conformance = 'touch ran'"), "");
    let directory = tempfile::tempdir().unwrap();
    assert_eq!(
        conformance(directory.path(), &project_config, Duration::from_secs(10), &[]),
        Conformance::Differs(
            "the spec check left no state graph at .det/spec.dot (TLC: -dump dot,actionlabels .det/spec.dot)"
                .to_string()
        )
    );
    assert!(!directory.path().join("ran").exists());
}

#[test]
fn conformance_with_unreadable_graph_is_differs() {
    let bad = r#"1 [label="nonsense",style = filled]"#;
    let project_config = config("", &checks("true", "conformance = 'true'"), "");
    let directory = tempfile::tempdir().unwrap();
    write(directory.path(), ".det/spec.dot", bad);
    assert_eq!(
        conformance(
            directory.path(),
            &project_config,
            Duration::from_secs(10),
            &[]
        ),
        Conformance::Differs(det::graph::read(bad).unwrap_err())
    );
}

#[test]
fn conformance_that_runs_out_of_time_is_timed_out() {
    let project_config = config("", &checks("true", "conformance = 'sleep 5'"), "");
    let directory = tempfile::tempdir().unwrap();
    write(directory.path(), ".det/spec.dot", DOT_INIT_ONLY);
    assert_eq!(
        conformance(
            directory.path(),
            &project_config,
            Duration::from_secs(1),
            &[]
        ),
        Conformance::TimedOut
    );
}

#[test]
fn conformance_reports_a_forbidden_step_the_code_takes() {
    let project_config = config("", &checks("true", "conformance = 'cat conf.txt'"), "");
    let directory = tempfile::tempdir().unwrap();
    write(directory.path(), ".det/spec.dot", DOT);
    write(
        directory.path(),
        "conf.txt",
        &format!(
            "{INIT_X0}\n{{\"from\": {{\"x\":0}}, \"action\": \"Dec\", \"to\": {{\"x\":1}}}}\n"
        ),
    );
    let Conformance::Differs(message) = conformance(
        directory.path(),
        &project_config,
        Duration::from_secs(10),
        &[],
    ) else {
        panic!("expected Differs");
    };
    assert!(message.starts_with("the code accepts Dec"), "{message}");
    assert!(message.contains("the spec forbids it"), "{message}");
}

#[test]
fn conformance_reports_an_allowed_step_the_code_rejects() {
    let project_config = config("", &checks("true", "conformance = 'cat conf.txt'"), "");
    let directory = tempfile::tempdir().unwrap();
    write(directory.path(), ".det/spec.dot", DOT);
    write(directory.path(), "conf.txt", &format!("{INIT_X0}\n"));
    let Conformance::Differs(message) = conformance(
        directory.path(),
        &project_config,
        Duration::from_secs(10),
        &[],
    ) else {
        panic!("expected Differs");
    };
    assert!(message.starts_with("the spec allows Inc"), "{message}");
    assert!(message.ends_with("the code rejects it"), "{message}");
}

#[test]
fn conformance_failed_command_shows_last_lines_without_records() {
    let project_config = config(
        "",
        &checks("true", "conformance = 'cat conf.txt; exit 1'"),
        "[limits]\noutput_lines = 2\n",
    );
    let directory = tempfile::tempdir().unwrap();
    write(directory.path(), ".det/spec.dot", DOT_INIT_ONLY);
    write(
        directory.path(),
        "conf.txt",
        &format!("l1\nl2\nl3\n{INIT_X0}\n"),
    );
    assert_eq!(
        conformance(
            directory.path(),
            &project_config,
            Duration::from_secs(10),
            &[]
        ),
        Conformance::Differs("the conformance command failed:\nl2\nl3".to_string())
    );
}

#[test]
fn conformance_matching_records_conform() {
    let project_config = config("", &checks("true", "conformance = 'cat conf.txt'"), "");
    let directory = tempfile::tempdir().unwrap();
    write(directory.path(), ".det/spec.dot", DOT);
    write(
        directory.path(),
        "conf.txt",
        &format!(
            "{INIT_X0}\n{{\"from\": {{\"x\":0}}, \"action\": \"Inc\", \"to\": {{\"x\":1}}}}\n"
        ),
    );
    assert_eq!(
        conformance(
            directory.path(),
            &project_config,
            Duration::from_secs(10),
            &[]
        ),
        Conformance::Conforms {
            reached: 2,
            states: 2
        }
    );
}

#[test]
fn conformance_counts_reached_states_apart_from_all_states() {
    let project_config = config("", &checks("true", "conformance = 'cat conf.txt'"), "");
    let directory = tempfile::tempdir().unwrap();
    write(directory.path(), ".det/spec.dot", DOT_TWO_UNLINKED);
    write(directory.path(), "conf.txt", &format!("{INIT_X0}\n"));
    assert_eq!(
        conformance(
            directory.path(),
            &project_config,
            Duration::from_secs(10),
            &[]
        ),
        Conformance::Conforms {
            reached: 1,
            states: 1
        }
    );
}
