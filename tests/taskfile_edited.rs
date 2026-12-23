use std::fs;
use std::path::Path;

use det::config::{Config, parse};
use det::files::{digest, seal};
use det::hooks::{Answer, hook};
use det::state::{Phase, State};
use det::store::Record;
use det::taskfile::remember;
use det::verify::{globs, record_green_start};
use serde_json::{Value, json};

const SIX_LINES: &str = "fn lib() {}\nx\ny\nz\na\nb\nc\n";

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn project(root: &Path) -> Config {
    write(root, "spec/s.md", "spec\n");
    write(root, "tests/t.rs", "fn old() {}\n");
    write(root, "src/lib.rs", "fn lib() {}\n");
    let text = "spec = [\"spec/*\"]\ntests = [\"tests/*.rs\"]\nsrc = [\"src/*.rs\"]\n\
                [check]\nnames = false\nparse = false\nspec = \"true\"\ntest = \"true\"\ntypes = false\n\
                [limits]\nstep_lines = 3\n";
    write(root, "det.toml", text);
    let config = parse(text).unwrap();
    seal(root, &globs(&config), None).unwrap();
    record_green_start(root, &config).unwrap();
    let record = Record {
        state: State {
            phase: Phase::Green,
            budget: 3,
            allowance: 2,
            disputed: false,
        },
        tests_digest: digest(root, &config.tests),
        spec_digest: None,
        dispute: None,
        disputed_digest: None,
        approved: Vec::new(),
    };
    write(
        root,
        ".det/state.json",
        &serde_json::to_string(&record).unwrap(),
    );
    config
}

fn edit_event(root: &Path) -> Value {
    json!({
        "cwd": root.display().to_string(),
        "tool_input": {
            "file_path": root.join("src/lib.rs").display().to_string(),
            "content": SIX_LINES
        }
    })
}

#[test]
fn edited_keeps_an_edit_the_task_limit_allows_when_the_project_limit_is_smaller() {
    let dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let root = dir.path();
    project(root);
    write(root, "TASK.md", "---\nstep_lines: 400\n---\n# Task\n");
    remember(root, "TASK.md").unwrap();
    let event = edit_event(root);
    assert_eq!(hook("guard", &event, home.path(), false), Answer::default());
    write(root, "src/lib.rs", SIX_LINES);
    assert_eq!(
        hook("edited", &event, home.path(), false),
        Answer::default()
    );
    assert_eq!(
        fs::read_to_string(root.join("src/lib.rs")).unwrap(),
        SIX_LINES
    );
}

#[test]
fn guard_refuses_an_edit_over_the_project_limit_without_a_task_block() {
    let dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let root = dir.path();
    project(root);
    write(root, "TASK.md", "# Task\n");
    remember(root, "TASK.md").unwrap();
    let event = edit_event(root);
    assert_eq!(hook("guard", &event, home.path(), false).code, 2);
}
