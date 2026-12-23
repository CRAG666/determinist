use std::fs;
use std::path::Path;

use det::config::parse;
use det::gates::{Verdict, initial, judge};
use det::state::Phase;
use det::syntax::{Language, broken};

#[test]
fn every_source_and_test_of_this_crate_parses() {
    for directory in ["src", "tests", "spec"] {
        for entry in fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|extension| extension == "rs") {
                let text = fs::read_to_string(&path).unwrap();
                assert_eq!(broken(Language::Rust, &text), None, "{}", path.display());
            }
        }
    }
}

#[test]
fn broken_names_the_line_of_an_unclosed_string_in_rust() {
    let text = "fn first() {}\n\nfn second() {\n    let text = r#\"never closed;\n}\n";
    assert_eq!(broken(Language::Rust, text), Some(4));
}

#[test]
fn broken_names_the_line_of_a_missing_colon_in_python() {
    let text = "def first():\n    pass\n\ndef second()\n    pass\n";
    assert_eq!(broken(Language::Python, text), Some(4));
}

#[test]
fn broken_accepts_a_reference_to_code_that_does_not_exist_yet() {
    let text = "#[test]\nfn adds() {\n    assert_eq!(missing::add(1, 2), 3);\n}\n";
    assert_eq!(broken(Language::Rust, text), None);
}

fn write(root: &Path, name: &str, text: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn red_verdict(checks: &str, test_text: &str) -> Verdict {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let config = parse(&format!(
        "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
         [check]\nspec = 'true'\ntest = 'false'\ntypes = false\nnames = false\n{checks}"
    ))
    .unwrap();
    write(root, "tests/new.py", test_text);
    let mut record = initial(root, &config);
    record.state.phase = Phase::Red;
    judge(root, &config, &record).unwrap().verdict
}

#[test]
fn red_does_not_advance_on_a_test_file_with_broken_syntax() {
    assert_eq!(
        red_verdict("", "def test_adds()\n    assert add(1, 2) == 3\n"),
        Verdict::Fail("tests/new.py:1 does not parse: correct its syntax".to_string())
    );
}

#[test]
fn red_advances_on_a_failing_test_that_parses() {
    assert!(matches!(
        red_verdict("", "def test_adds():\n    assert add(1, 2) == 3\n"),
        Verdict::Advance(_)
    ));
}

#[test]
fn a_parse_command_replaces_the_built_in_reading() {
    assert!(matches!(
        red_verdict("parse = 'true'\n", "def test_adds()\n    pass\n"),
        Verdict::Advance(_)
    ));
}

#[test]
fn parse_false_turns_the_reading_off() {
    assert!(matches!(
        red_verdict("parse = false\n", "def test_adds()\n    pass\n"),
        Verdict::Advance(_)
    ));
}
