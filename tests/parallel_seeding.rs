use std::fs;
use std::path::Path;

use det::commands::command;
use det::config::{Config, jobs, parse};
use det::files::digest;
use det::gates::{Verdict, judge};
use det::mutate::{Mutant, Rules, mutants};
use det::run::{Setup, run};
use det::state::{Phase, State};
use det::store::Record;
use det::verify::{Report, seed_code_in_copies, survivors_file};
use serde_json::{Value, json};
use tempfile::tempdir;

const SOURCE: &str = "if a >= 1:\n";
const TWO: &str = "if a >= 1:\nif b >= 1:\n";
const SURVIVOR_LINES: &str = "src/a.py:1 `>=` → `>`\nsrc/a.py:3 `>=` → `>`";

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn read(root: &Path, relative: &str) -> String {
    fs::read_to_string(root.join(relative)).unwrap()
}

fn label(mutant: &Mutant) -> String {
    let changed = if mutant.changed.is_empty() {
        "nothing"
    } else {
        mutant.changed.as_str()
    };
    format!(
        "src/a.py:{} `{}` → `{}`",
        mutant.line, mutant.original, changed
    )
}

fn labels(text: &str) -> Vec<String> {
    mutants(".py", text, Rules::Code, None)
        .iter()
        .map(label)
        .collect()
}

fn project(root: &Path, test: &str, limits: &str) -> Config {
    let escaped = test.replace('\\', "\\\\").replace('"', "\\\"");
    let text = format!(
        "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
         [check]\nnames = false\nparse = false\nspec = 'true'\ntest = \"{escaped}\"\ntypes = false\nstatic = 'true'\n\
         [limits]\nmutant_timeout_floor = 1\n{limits}\n"
    );
    write(root, "det.toml", &text);
    parse(&text).unwrap()
}

fn seed(root: &Path, config: &Config, workers: u64) -> Report {
    seed_code_in_copies(root, config, Phase::Refactor, true, 0.2, workers).unwrap()
}

fn log_entries(root: &Path) -> Vec<Value> {
    match fs::read_to_string(root.join(".det/log.jsonl")) {
        Ok(text) => text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect(),
        Err(_) => Vec::new(),
    }
}

fn record(root: &Path, config: &Config) -> Record {
    Record {
        state: State {
            phase: Phase::Refactor,
            budget: 3,
            allowance: 2,
            disputed: false,
        },
        tests_digest: digest(root, &config.tests),
        spec_digest: Some(digest(root, &config.spec)),
        dispute: None,
        disputed_digest: None,
        approved: Vec::new(),
    }
}

#[test]
fn jobs_is_four_when_the_table_or_the_key_is_missing() {
    assert_eq!(jobs(""), Ok(4));
    assert_eq!(jobs("[limits]\nmemory_gb = 6\n"), Ok(4));
    assert_eq!(jobs("jobs = 3\n"), Ok(4));
}

#[test]
fn jobs_is_the_whole_number_it_is_given() {
    assert_eq!(jobs("[limits]\njobs = 1\n"), Ok(1));
    assert_eq!(jobs("[limits]\njobs = 12\n"), Ok(12));
}

#[test]
fn jobs_rejects_zero_negative_and_non_integer_values() {
    let wrong = Err("det.toml: jobs has the wrong type".to_string());
    assert_eq!(jobs("[limits]\njobs = 0\n"), wrong);
    assert_eq!(jobs("[limits]\njobs = -3\n"), wrong);
    assert_eq!(jobs("[limits]\njobs = 2.0\n"), wrong);
    assert_eq!(jobs("[limits]\njobs = \"4\"\n"), wrong);
}

#[test]
fn jobs_reports_text_that_is_not_toml() {
    let message = jobs("[limits\njobs = 2\n").unwrap_err();
    assert!(
        message.starts_with("det.toml is not valid TOML: "),
        "{message}"
    );
}

#[test]
fn every_survivor_is_reported_in_order_in_the_file_and_the_log() {
    for workers in [1, 3] {
        let directory = tempdir().unwrap();
        let root = directory.path();
        let config = project(root, "true", &format!("jobs = {workers}"));
        write(root, "src/a.py", TWO);
        write(root, "tests/t.py", "t\n");
        let expected = labels(TWO);
        assert!(expected.len() >= 2, "{expected:?}");

        let report = seed(root, &config, workers);

        assert_eq!(
            report,
            Report {
                survivors: expected.clone(),
                count: expected.len(),
                timeouts: 0,
                scope: "all the code",
            },
            "workers {workers}"
        );
        let file = fs::read_to_string(survivors_file(root)).unwrap();
        assert_eq!(
            file.lines().map(str::to_string).collect::<Vec<_>>(),
            expected,
            "workers {workers}"
        );
        let logged: Vec<String> = log_entries(root)
            .iter()
            .filter_map(|entry| entry["seeding"].as_str().map(str::to_string))
            .collect();
        for survivor in &expected {
            assert!(logged.contains(survivor), "workers {workers}: {survivor}");
        }
    }
}

#[test]
fn no_survivors_removes_the_survivors_file() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "grep -q \"if a >= 1\" src/a.py", "jobs = 2");
    write(root, "src/a.py", SOURCE);
    write(root, "tests/t.py", "t\n");
    write(root, ".det/survivors.txt", "stale\n");

    let report = seed(root, &config, 2);

    assert!(report.survivors.is_empty());
    assert_eq!(report.count, labels(SOURCE).len());
    assert_eq!(report.timeouts, 0);
    assert!(!survivors_file(root).exists());
}

#[test]
fn project_files_are_never_changed_while_bugs_are_tried() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    let seen = root.join("seen.txt");
    let test = format!("pwd >> {}; true", seen.display());
    let config = project(root, &test, "jobs = 2");
    write(root, "src/a.py", TWO);
    write(root, "tests/t.py", "t\n");

    seed(root, &config, 2);

    assert_eq!(read(root, "src/a.py"), TWO);
    let places = fs::read_to_string(&seen).unwrap();
    let places: Vec<&str> = places.lines().collect();
    assert!(!places.is_empty());
    for place in places {
        assert!(place.contains(".det/copies/"), "{place}");
    }
}

#[test]
fn judge_refactor_reports_the_first_survivor_and_lists_all_of_them() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "true", "jobs = 2");
    write(root, "src/a.py", TWO);
    write(root, "tests/t.py", "t\n");
    let expected = labels(TWO);

    let gate = judge(root, &config, &record(root, &config)).unwrap();

    assert_eq!(
        gate.verdict,
        Verdict::Fail("a seeded bug survives".to_string())
    );
    assert_eq!(
        gate.lines.last().unwrap(),
        &format!(
            "[det] mutation: failed. With the change {} every check still passes. That code is unverified: remove it if nothing requires it, or add the test that tells the difference",
            expected[0]
        )
    );
    let entry = log_entries(root)
        .into_iter()
        .find(|entry| entry["check"] == "mutation")
        .unwrap();
    assert_eq!(entry["survivors"], json!(expected));
}

#[test]
fn mutate_reports_every_survivor_and_fails() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "true", "jobs = 2");
    write(root, "src/a.py", TWO);
    write(root, "tests/t.py", "t\n");
    let expected = labels(TWO);

    let output = command(root, &config, "mutate", None, false);

    assert_eq!(output.code, 1, "{}", output.stdout);
    assert_eq!(
        output.stdout,
        format!(
            "[det] mutation: failed. {count} of {count} seeded bugs leave every check passing. That code is unverified: remove it if nothing requires it, or add the test that tells the difference\n{}\n",
            expected.join("\n"),
            count = expected.len()
        )
    );
}

#[test]
fn mutate_with_every_bug_detected_returns_zero() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    let config = project(root, "grep -q \"if a >= 1\" src/a.py", "jobs = 2");
    write(root, "src/a.py", SOURCE);
    write(root, "tests/t.py", "t\n");

    let output = command(root, &config, "mutate", None, false);

    assert_eq!(output.code, 0, "{}", output.stdout);
    assert!(
        output.stdout.contains(&format!(
            "[det] mutation: ok, {} bugs seeded in all the code, all detected",
            labels(SOURCE).len()
        )),
        "{}",
        output.stdout
    );
}

#[test]
fn session_prompt_lists_the_surviving_bugs() {
    let directory = tempdir().unwrap();
    let root = directory.path();
    write(root, "spec/a.tla", "MODULE a\n");
    write(root, "TASK.md", "task\n");
    write(root, "agent.sh", "printf '%s' \"$2\" > prompt.txt\n");
    write(
        root,
        "src/a.py",
        "if a >= b:\n    pass\nif c >= d:\n    pass\n",
    );
    write(root, "tests/t.py", "t\n");
    write(
        root,
        ".det/state.json",
        r#"{"phase":"refactor","budget":3,"allowance":2,"disputed":false,"tests_digest":"","spec_digest":null,"dispute":null,"disputed_digest":null,"approved":[]}"#,
    );
    let text = "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
         [check]\nnames = false\nparse = false\nspec = 'true'\ntest = 'true'\ntypes = false\n\
         [limits]\n\n[agent]\ncommand = \"sh agent.sh {effort} {prompt}\"\n\
         efforts = [\"low\"]\nsandbox = false\ntask = \"TASK.md\"\n";
    write(root, "det.toml", text);
    let config = parse(text).unwrap();
    let setup = Setup {
        root,
        config: &config,
        task: None,
        det: Path::new("det"),
        orchestrated: false,
    };

    let code = run(&setup, &mut Vec::new());

    assert_eq!(code, 1);
    let prompt = read(root, "prompt.txt");
    assert!(
        prompt.contains(&format!("Seeded bugs that survive:\n{SURVIVOR_LINES}")),
        "{prompt}"
    );
}
