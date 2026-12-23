use std::fs;
use std::path::Path;
use std::time::Duration;

use det::checks::{Conformance, check, command, conformance, model_check, pinned};
use det::config::{Config, parse};
use det::session::offline;

fn config(top: &str, body: &str, tables: &str) -> Config {
    parse(&format!("{top}\n[check]\n{body}\n{tables}")).unwrap()
}

fn checks(spec: &str, extra: &str) -> String {
    format!("spec = '{spec}'\ntest = 'true'\ntypes = false\n{extra}")
}

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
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
    let c = config("", &checks("true", "lint = 'echo hi'"), "");
    assert_eq!(command(&c, "lint"), Some("echo hi".to_string()));
}

#[test]
fn command_is_none_when_missing() {
    let c = config("", &checks("true", ""), "");
    assert_eq!(command(&c, "lint"), None);
}

#[test]
fn command_is_wrapped_when_offline() {
    let c = config("offline = true", &checks("true", "lint = 'echo hi'"), "");
    assert_eq!(command(&c, "lint"), Some(offline("echo hi")));
}

// check

#[test]
fn check_is_none_when_missing() {
    let c = config("", &checks("true", ""), "");
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(check(dir.path(), &c, "lint"), None);
}

#[test]
fn check_passing_has_empty_shown_and_output_size() {
    let c = config("", &checks("true", r#"lint = 'printf "ok\n"'"#), "");
    let dir = tempfile::tempdir().unwrap();
    let r = check(dir.path(), &c, "lint").unwrap();
    assert!(r.passed);
    assert_eq!(r.shown, "");
    assert_eq!(r.raw_chars, 3);
}

#[test]
fn check_runs_in_the_project_root() {
    let c = config("", &checks("true", "lint = 'touch made'"), "");
    let dir = tempfile::tempdir().unwrap();
    check(dir.path(), &c, "lint").unwrap();
    assert!(dir.path().join("made").exists());
}

#[test]
fn check_failing_shows_last_output_lines() {
    let c = config(
        "",
        &checks("true", "lint = 'echo 1; echo 2; echo 3; echo 4; exit 1'"),
        "[limits]\noutput_lines = 2\n",
    );
    let dir = tempfile::tempdir().unwrap();
    let r = check(dir.path(), &c, "lint").unwrap();
    assert!(!r.passed);
    assert_eq!(r.shown, "3\n4");
    assert_eq!(r.raw_chars, 8);
}

#[test]
fn check_failing_shows_all_lines_when_fewer_than_limit() {
    let c = config("", &checks("true", "lint = 'echo a; exit 1'"), "");
    let dir = tempfile::tempdir().unwrap();
    let r = check(dir.path(), &c, "lint").unwrap();
    assert!(!r.passed);
    assert_eq!(r.shown, "a");
}

#[test]
fn check_stops_at_the_time_limit() {
    let c = config(
        "",
        &checks("true", "lint = 'sleep 5'"),
        "[limits]\ncheck_seconds = 1\n",
    );
    let dir = tempfile::tempdir().unwrap();
    let r = check(dir.path(), &c, "lint").unwrap();
    assert!(!r.passed);
    assert!(r.seconds < 4.0, "took {} seconds", r.seconds);
}

#[test]
fn check_spec_runs_the_model_checker_and_removes_new_traces() {
    let c = config(r#"spec = ["*.trace"]"#, &checks("touch new.trace", ""), "");
    let dir = tempfile::tempdir().unwrap();
    let r = check(dir.path(), &c, "spec").unwrap();
    assert!(r.passed);
    assert!(!dir.path().join("new.trace").exists());
}

// model_check

#[test]
fn model_check_deletes_new_trace_and_keeps_old_ones() {
    let c = config(
        r#"spec = ["*.trace"]"#,
        &checks("touch new.trace; touch other.txt", ""),
        "",
    );
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "old.trace", "");
    let out = model_check(dir.path(), &c, Duration::from_secs(10));
    assert!(out.passed);
    assert!(!dir.path().join("new.trace").exists());
    assert!(dir.path().join("old.trace").exists());
    assert!(dir.path().join("other.txt").exists());
}

#[test]
fn model_check_deletes_new_trace_when_it_fails() {
    let c = config(
        r#"spec = ["*.trace"]"#,
        &checks("touch new.trace; exit 1", ""),
        "",
    );
    let dir = tempfile::tempdir().unwrap();
    let out = model_check(dir.path(), &c, Duration::from_secs(10));
    assert!(!out.passed);
    assert!(!dir.path().join("new.trace").exists());
}

// pinned

#[test]
fn pinned_ok_when_every_output_matches() {
    let c = config(
        "",
        &checks("true", ""),
        "[versions]\n'echo one' = 'one'\n'echo two' = 'two'\n",
    );
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(pinned(dir.path(), &c), Ok(()));
}

#[test]
fn pinned_ok_when_nothing_is_pinned() {
    let c = config("", &checks("true", ""), "");
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(pinned(dir.path(), &c), Ok(()));
}

#[test]
fn pinned_reports_the_first_difference_only() {
    let c = config(
        "",
        &checks("true", ""),
        "[versions]\n'echo one' = 'one'\n'echo two' = 'nope'\n'echo three' = 'bad'\n",
    );
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        pinned(dir.path(), &c),
        Err("`echo two` prints `two` and det.toml pins `nope`".to_string())
    );
}

// conformance

#[test]
fn conformance_without_graph_is_differs_and_runs_nothing() {
    let c = config("", &checks("true", "conformance = 'touch ran'"), "");
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        conformance(dir.path(), &c, Duration::from_secs(10)),
        Conformance::Differs(
            "the spec check left no state graph at .det/spec.dot (TLC: -dump dot,actionlabels .det/spec.dot)"
                .to_string()
        )
    );
    assert!(!dir.path().join("ran").exists());
}

#[test]
fn conformance_with_unreadable_graph_is_differs() {
    let bad = r#"1 [label="nonsense",style = filled]"#;
    let c = config("", &checks("true", "conformance = 'true'"), "");
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), ".det/spec.dot", bad);
    assert_eq!(
        conformance(dir.path(), &c, Duration::from_secs(10)),
        Conformance::Differs(det::graph::read(bad).unwrap_err())
    );
}

#[test]
fn conformance_that_runs_out_of_time_is_timed_out() {
    let c = config("", &checks("true", "conformance = 'sleep 5'"), "");
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), ".det/spec.dot", DOT_INIT_ONLY);
    assert_eq!(
        conformance(dir.path(), &c, Duration::from_secs(1)),
        Conformance::TimedOut
    );
}

#[test]
fn conformance_reports_a_forbidden_step_the_code_takes() {
    let c = config("", &checks("true", "conformance = 'cat conf.txt'"), "");
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), ".det/spec.dot", DOT);
    write(
        dir.path(),
        "conf.txt",
        &format!(
            "{INIT_X0}\n{{\"from\": {{\"x\":0}}, \"action\": \"Dec\", \"to\": {{\"x\":1}}}}\n"
        ),
    );
    let Conformance::Differs(msg) = conformance(dir.path(), &c, Duration::from_secs(10)) else {
        panic!("expected Differs");
    };
    assert!(msg.starts_with("the code accepts Dec"), "{msg}");
    assert!(msg.contains("the spec forbids it"), "{msg}");
}

#[test]
fn conformance_reports_an_allowed_step_the_code_rejects() {
    let c = config("", &checks("true", "conformance = 'cat conf.txt'"), "");
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), ".det/spec.dot", DOT);
    write(dir.path(), "conf.txt", &format!("{INIT_X0}\n"));
    let Conformance::Differs(msg) = conformance(dir.path(), &c, Duration::from_secs(10)) else {
        panic!("expected Differs");
    };
    assert!(msg.starts_with("the spec allows Inc"), "{msg}");
    assert!(msg.ends_with("the code rejects it"), "{msg}");
}

#[test]
fn conformance_failed_command_shows_last_lines_without_records() {
    let c = config(
        "",
        &checks("true", "conformance = 'cat conf.txt; exit 1'"),
        "[limits]\noutput_lines = 2\n",
    );
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), ".det/spec.dot", DOT_INIT_ONLY);
    write(dir.path(), "conf.txt", &format!("l1\nl2\nl3\n{INIT_X0}\n"));
    assert_eq!(
        conformance(dir.path(), &c, Duration::from_secs(10)),
        Conformance::Differs("the conformance command failed:\nl2\nl3".to_string())
    );
}

#[test]
fn conformance_matching_records_conform() {
    let c = config("", &checks("true", "conformance = 'cat conf.txt'"), "");
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), ".det/spec.dot", DOT);
    write(
        dir.path(),
        "conf.txt",
        &format!(
            "{INIT_X0}\n{{\"from\": {{\"x\":0}}, \"action\": \"Inc\", \"to\": {{\"x\":1}}}}\n"
        ),
    );
    assert_eq!(
        conformance(dir.path(), &c, Duration::from_secs(10)),
        Conformance::Conforms {
            reached: 2,
            states: 2
        }
    );
}

#[test]
fn conformance_counts_reached_states_apart_from_all_states() {
    let c = config("", &checks("true", "conformance = 'cat conf.txt'"), "");
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), ".det/spec.dot", DOT_TWO_UNLINKED);
    write(dir.path(), "conf.txt", &format!("{INIT_X0}\n"));
    assert_eq!(
        conformance(dir.path(), &c, Duration::from_secs(10)),
        Conformance::Conforms {
            reached: 1,
            states: 1
        }
    );
}
