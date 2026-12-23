use std::fs;
use std::path::Path;
use std::time::Duration;

use det::config::{Config, parse};
use det::files::{Globs, seal, unsealed};
use det::state::Phase;
use det::verify::{
    Report, fix, globs, green_lines, mutant_timeout, record_green_start, record_verified,
    seed_code_in_copies, seed_spec, tests_changed,
};
use tempfile::tempdir;

const SOURCE: &str = "if a >= 1:\n";
const TWO: &str = "if a >= 1:\nif b >= 1:\n";
const FAST: &str = "mutant_timeout_floor = 1\nmutant_timeout_factor = 10\ncheck_seconds = 60\n";

const DOT: &str = r#"digraph G {
0 [label="/\\ x = 0",style = filled]
1 [label="/\\ x = 1"]
0 -> 1 [label="Inc"]
}"#;

const NARROW: &str = r#"digraph G {
0 [label="/\\ x = 0",style = filled]
}"#;

const WIDE: &str = r#"digraph G {
0 [label="/\\ x = 0",style = filled]
1 [label="/\\ x = 1"]
0 -> 1 [label="Inc"]
1 -> 0 [label="Dec"]
}"#;

fn put(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn text(root: &Path, rel: &str) -> String {
    fs::read_to_string(root.join(rel)).unwrap()
}

fn owned(text: &str) -> String {
    text.to_string()
}

fn setup(root: &Path, top: &str, check: &str, limits: &str) -> Config {
    let toml = format!(
        "mutation = \"text\"\nspec = [\"spec/*\"]\ntests = [\"tests/**/*.py\"]\nsrc = [\"src/**/*.py\"]\nfree = [\"docs/*\"]\n{top}\n[check]\nnames = false\nparse = false\n{check}\n\n[limits]\n{limits}"
    );
    put(root, "det.toml", &toml);
    parse(&toml).unwrap()
}

fn checks(spec: &str, test: &str, types: &str, extra: &str) -> String {
    format!("spec = '{spec}'\ntest = '{test}'\ntypes = {types}\n{extra}")
}

fn code(root: &Path, test: &str) -> Config {
    setup(root, "", &checks("false", test, "false", ""), FAST)
}

fn seed(root: &Path, config: &Config, everything: bool, seconds: f64) -> Report {
    seed_code_in_copies(root, config, Phase::Refactor, everything, seconds, 1).unwrap()
}

fn seeding(survivors: &[&str], count: usize, timeouts: usize, scope: &'static str) -> Report {
    Report {
        survivors: survivors.iter().map(|label| owned(label)).collect(),
        count,
        timeouts,
        scope,
    }
}

fn recorded(root: &Path) -> Config {
    put(root, "src/a.py", SOURCE);
    put(root, "tests/t.py", "t\n");
    let config = code(root, "true");
    record_verified(root, &config).unwrap();
    config
}

#[test]
fn globs_copies_the_four_lists() {
    let dir = tempdir().unwrap();
    let config = code(dir.path(), "true");
    assert_eq!(
        globs(&config),
        Globs {
            spec: vec![owned("spec/*")],
            tests: vec![owned("tests/**/*.py")],
            src: vec![owned("src/**/*.py")],
            free: vec![owned("docs/*")],
        }
    );
}

#[test]
fn record_verified_copies_src_and_tests_only() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = code(root, "true");
    put(root, "src/a.py", SOURCE);
    put(root, "tests/t.py", "t\n");
    put(root, "spec/Det.tla", "x\n");
    put(root, "docs/x.md", "d\n");
    record_verified(root, &config).unwrap();
    assert_eq!(text(root, ".det/verified/src/a.py"), SOURCE);
    assert_eq!(text(root, ".det/verified/tests/t.py"), "t\n");
    assert!(!root.join(".det/verified/spec/Det.tla").exists());
    assert!(!root.join(".det/verified/docs/x.md").exists());
}

#[test]
fn record_verified_replaces_the_old_copy() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = code(root, "true");
    put(root, "src/a.py", SOURCE);
    record_verified(root, &config).unwrap();
    fs::remove_file(root.join("src/a.py")).unwrap();
    put(root, "src/b.py", "b\n");
    record_verified(root, &config).unwrap();
    assert!(!root.join(".det/verified/src/a.py").exists());
    assert_eq!(text(root, ".det/verified/src/b.py"), "b\n");
}

#[test]
fn record_green_start_copies_src_only() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = code(root, "true");
    put(root, "src/a.py", SOURCE);
    put(root, "tests/t.py", "t\n");
    record_green_start(root, &config).unwrap();
    assert_eq!(text(root, ".det/green_start/src/a.py"), SOURCE);
    assert!(!root.join(".det/green_start/tests/t.py").exists());
}

#[test]
fn green_lines_counts_lines_added_since_green_start() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = code(root, "true");
    put(root, "src/a.py", "x = 1\n");
    record_green_start(root, &config).unwrap();
    put(root, "src/a.py", "x = 1\ny = 2\nz = 3\n");
    assert_eq!(green_lines(root, &config, None), 2);
}

#[test]
fn green_lines_counts_every_line_without_green_start() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = code(root, "true");
    put(root, "src/a.py", "x\ny\n");
    assert_eq!(green_lines(root, &config, None), 2);
}

#[test]
fn green_lines_ignores_test_files() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = code(root, "true");
    put(root, "tests/t.py", "a\nb\nc\n");
    put(root, "src/a.py", "x\n");
    assert_eq!(green_lines(root, &config, None), 1);
}

#[test]
fn green_lines_uses_the_given_text_for_a_file_on_disk() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = code(root, "true");
    put(root, "src/a.py", "x = 1\n");
    record_green_start(root, &config).unwrap();
    put(root, "src/a.py", "x = 1\nold\n");
    let path = root.join("src/a.py");
    assert_eq!(
        green_lines(root, &config, Some((path.as_path(), "x = 1\nnew\nnew2\n"))),
        2
    );
}

#[test]
fn green_lines_counts_an_edited_new_file() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = code(root, "true");
    let path = root.join("src/new.py");
    assert_eq!(
        green_lines(root, &config, Some((path.as_path(), "a\nb\nc\n"))),
        3
    );
}

#[test]
fn tests_changed_when_nothing_is_recorded() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = code(root, "true");
    put(root, "src/a.py", SOURCE);
    put(root, "tests/t.py", "t\n");
    assert!(tests_changed(root, &config));
}

#[test]
fn tests_unchanged_right_after_recording() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = recorded(root);
    assert!(!tests_changed(root, &config));
}

#[test]
fn tests_unchanged_when_only_src_changes() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = recorded(root);
    put(root, "src/a.py", "other\n");
    assert!(!tests_changed(root, &config));
}

#[test]
fn tests_changed_when_a_test_file_differs() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = recorded(root);
    put(root, "tests/t.py", "changed\n");
    assert!(tests_changed(root, &config));
}

#[test]
fn tests_changed_when_a_test_file_is_removed() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = recorded(root);
    fs::remove_file(root.join("tests/t.py")).unwrap();
    assert!(tests_changed(root, &config));
}

#[test]
fn tests_unchanged_when_a_src_file_is_removed() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = recorded(root);
    fs::remove_file(root.join("src/a.py")).unwrap();
    assert!(!tests_changed(root, &config));
}

#[test]
fn fix_without_a_command_seals_nothing() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = code(root, "true");
    put(root, "src/a.py", "x\n");
    seal(root, &globs(&config), None).unwrap();
    put(root, "src/a.py", "y\n");
    fix(root, &config).unwrap();
    assert_eq!(unsealed(root, &globs(&config)), vec![root.join("src/a.py")]);
}

#[test]
fn fix_runs_the_command_and_seals_the_files_that_were_sealed() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = setup(
        root,
        "fix = \"sh fix.sh\"\n",
        &checks("false", "true", "false", ""),
        FAST,
    );
    put(
        root,
        "fix.sh",
        "touch ran\nprintf 'formatted\\n' > src/a.py\nprintf 'formatted\\n' > src/b.py\n",
    );
    put(root, "src/a.py", "x\n");
    put(root, "src/b.py", "x\n");
    seal(root, &globs(&config), None).unwrap();
    put(root, "src/b.py", "edited\n");
    fix(root, &config).unwrap();
    assert!(root.join("ran").exists());
    assert_eq!(unsealed(root, &globs(&config)), vec![root.join("src/b.py")]);
}

#[test]
fn mutant_timeout_is_the_factor_times_the_seconds() {
    let dir = tempdir().unwrap();
    let config = setup(
        dir.path(),
        "",
        &checks("false", "true", "false", ""),
        "mutant_timeout_floor = 2\nmutant_timeout_factor = 3\n",
    );
    assert_eq!(mutant_timeout(&config, 1.5), Duration::from_millis(4500));
}

#[test]
fn mutant_timeout_is_at_least_the_floor() {
    let dir = tempdir().unwrap();
    let config = setup(
        dir.path(),
        "",
        &checks("false", "true", "false", ""),
        "mutant_timeout_floor = 2\nmutant_timeout_factor = 3\n",
    );
    assert_eq!(mutant_timeout(&config, 0.1), Duration::from_secs(2));
}

#[test]
fn seed_code_without_a_recording_uses_all_the_code_and_lists_every_survivor() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = code(root, "true");
    put(root, "src/a.py", SOURCE);
    put(root, "tests/t.py", "t\n");
    assert_eq!(
        seed(root, &config, false, 0.2),
        seeding(
            &["src/a.py:1 `>=` → `>`", "src/a.py:1 `1` → `2`"],
            2,
            0,
            "all the code"
        )
    );
}

#[test]
fn seed_code_detects_every_mutant_when_the_test_catches_them() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = code(root, "grep -q \"if a >= 1\" src/a.py");
    put(root, "src/a.py", SOURCE);
    put(root, "tests/t.py", "t\n");
    assert_eq!(
        seed(root, &config, false, 0.2),
        seeding(&[], 2, 0, "all the code")
    );
}

#[test]
fn seed_code_everything_flag_uses_all_the_code_after_a_recording() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = recorded(root);
    assert_eq!(
        seed(root, &config, true, 0.2),
        seeding(
            &["src/a.py:1 `>=` → `>`", "src/a.py:1 `1` → `2`"],
            2,
            0,
            "all the code"
        )
    );
}

#[test]
fn seed_code_after_a_recording_seeds_only_the_changed_lines() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    recorded(root);
    put(root, "src/a.py", TWO);
    let config = code(root, "grep -q \"if b >= 1\" src/a.py");
    assert_eq!(
        seed(root, &config, false, 0.2),
        seeding(&[], 2, 0, "the changed lines")
    );
}

#[test]
fn seed_code_changed_lines_survivor_is_on_the_changed_line() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    recorded(root);
    put(root, "src/a.py", TWO);
    let config = code(root, "true");
    assert_eq!(
        seed(root, &config, false, 0.2),
        seeding(
            &["src/a.py:2 `>=` → `>`", "src/a.py:2 `1` → `2`"],
            2,
            0,
            "the changed lines"
        )
    );
}

#[test]
fn seed_code_uses_all_the_code_when_a_test_changed() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = recorded(root);
    put(root, "tests/t.py", "changed\n");
    assert_eq!(
        seed(root, &config, false, 0.2),
        seeding(
            &["src/a.py:1 `>=` → `>`", "src/a.py:1 `1` → `2`"],
            2,
            0,
            "all the code"
        )
    );
}

#[test]
fn seed_code_skips_the_test_check_without_test_files() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = code(root, "false");
    put(root, "src/a.py", SOURCE);
    assert_eq!(
        seed(root, &config, false, 0.2),
        seeding(
            &["src/a.py:1 `>=` → `>`", "src/a.py:1 `1` → `2`"],
            2,
            0,
            "all the code"
        )
    );
}

#[test]
fn seed_code_conformance_without_a_graph_detects_every_mutant() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = setup(
        root,
        "",
        &checks("false", "true", "false", "conformance = 'true'\n"),
        FAST,
    );
    put(root, "src/a.py", SOURCE);
    put(root, "tests/t.py", "t\n");
    assert_eq!(
        seed(root, &config, false, 0.2),
        seeding(&[], 2, 0, "all the code")
    );
}

#[test]
fn seed_code_types_check_detects_every_mutant() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = setup(
        root,
        "",
        &checks("false", "true", "'grep -q \"if a >= 1\" src/a.py'", ""),
        FAST,
    );
    put(root, "src/a.py", SOURCE);
    put(root, "tests/t.py", "t\n");
    assert_eq!(
        seed(root, &config, false, 0.2),
        seeding(&[], 2, 0, "all the code")
    );
}

#[test]
fn seed_code_extra_check_detects_every_mutant() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = setup(
        root,
        "",
        &checks(
            "false",
            "true",
            "false",
            "lint = 'grep -q \"if a >= 1\" src/a.py'\n",
        ),
        FAST,
    );
    put(root, "src/a.py", SOURCE);
    put(root, "tests/t.py", "t\n");
    assert_eq!(
        seed(root, &config, false, 0.2),
        seeding(&[], 2, 0, "all the code")
    );
}

#[test]
fn seed_code_stops_at_the_first_failing_check() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = setup(
        root,
        "",
        &checks("false", "false", "false", "lint = 'touch lint_ran'\n"),
        FAST,
    );
    put(root, "src/a.py", SOURCE);
    put(root, "tests/t.py", "t\n");
    assert_eq!(
        seed(root, &config, false, 0.2),
        seeding(&[], 2, 0, "all the code")
    );
    assert!(!root.join("lint_ran").exists());
}

#[test]
fn seed_code_never_changes_the_project_source_while_the_judge_runs() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let check = format!(
        "grep -q \"if a >= 1\" {0}/src/a.py && echo seen >> {0}/proof.txt",
        root.display()
    );
    let config = code(root, &check);
    put(root, "src/a.py", SOURCE);
    put(root, "tests/t.py", "t\n");
    let report = seed(root, &config, true, 0.2);
    assert_eq!(report.count, 2);
    assert_eq!(text(root, "proof.txt").lines().count(), 2);
    assert_eq!(text(root, "src/a.py"), SOURCE);
}

#[test]
fn seed_code_counts_a_mutant_that_times_out_twice_as_detected_and_a_timeout() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = setup(
        root,
        "",
        &checks(
            "false",
            "if grep -q \"a > 1\" src/a.py; then sleep 30; fi; exit 1",
            "false",
            "",
        ),
        "mutant_timeout_floor = 1\nmutant_timeout_factor = 2\ncheck_seconds = 60\n",
    );
    put(root, "src/a.py", SOURCE);
    put(root, "tests/t.py", "t\n");
    assert_eq!(
        seed(root, &config, false, 0.5),
        seeding(&[], 2, 1, "all the code")
    );
}

#[test]
fn seed_spec_without_a_graph_is_none() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = setup(root, "", &checks("sh mc.sh", "true", "false", ""), FAST);
    put(root, "spec/Det.tla", "Init == x = 0\n");
    put(root, "mc.sh", "exit 0\n");
    assert_eq!(seed_spec(root, &config, 1.0).unwrap(), None);
}

#[test]
fn seed_spec_survivor_when_the_checker_widens_the_graph() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = setup(root, "", &checks("sh mc.sh", "true", "false", ""), FAST);
    put(root, "spec/Det.cfg", "x = 0\n");
    put(root, "spec/Det.tla", "Init == x = 0\n");
    put(root, ".det/spec.dot", DOT);
    put(root, "wide.dot", WIDE);
    put(root, "mc.sh", "mkdir -p .det\ncp wide.dot .det/spec.dot\n");
    assert_eq!(
        seed_spec(root, &config, 1.0).unwrap(),
        Some(seeding(&["spec/Det.tla:1 `=` → `#`"], 1, 0, "the spec"))
    );
    assert_eq!(text(root, ".det/spec.dot"), DOT);
    assert_eq!(text(root, "spec/Det.tla"), "Init == x = 0\n");
}

#[test]
fn seed_spec_detects_a_checker_that_restricts_the_graph() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = setup(root, "", &checks("sh mc.sh", "true", "false", ""), FAST);
    put(root, "spec/Det.tla", "Init == x = 0\n");
    put(root, ".det/spec.dot", DOT);
    put(root, "narrow.dot", NARROW);
    put(
        root,
        "mc.sh",
        "mkdir -p .det\ncp narrow.dot .det/spec.dot\n",
    );
    assert_eq!(
        seed_spec(root, &config, 1.0).unwrap(),
        Some(seeding(&[], 1, 0, "the spec"))
    );
    assert_eq!(text(root, ".det/spec.dot"), DOT);
}

#[test]
fn seed_spec_detects_a_failing_checker() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = setup(root, "", &checks("sh mc.sh", "true", "false", ""), FAST);
    put(root, "spec/Det.tla", "Init == x = 0\n");
    put(root, ".det/spec.dot", DOT);
    put(root, "wide.dot", WIDE);
    put(
        root,
        "mc.sh",
        "mkdir -p .det\ncp wide.dot .det/spec.dot\nexit 1\n",
    );
    assert_eq!(
        seed_spec(root, &config, 1.0).unwrap(),
        Some(seeding(&[], 1, 0, "the spec"))
    );
    assert_eq!(text(root, ".det/spec.dot"), DOT);
}

#[test]
fn seed_spec_detects_a_checker_that_leaves_no_graph() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let config = setup(root, "", &checks("sh mc.sh", "true", "false", ""), FAST);
    put(root, "spec/Det.tla", "Init == x = 0\n");
    put(root, ".det/spec.dot", DOT);
    put(root, "mc.sh", "exit 0\n");
    assert_eq!(
        seed_spec(root, &config, 1.0).unwrap(),
        Some(seeding(&[], 1, 0, "the spec"))
    );
    assert_eq!(text(root, ".det/spec.dot"), DOT);
}
