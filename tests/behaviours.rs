use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use det::behaviours::{covered, listed, missing};
use tempfile::{TempDir, tempdir};

fn write(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

fn pats(list: &[&str]) -> Vec<String> {
    list.iter().map(|item| item.to_string()).collect()
}

fn tests() -> Vec<String> {
    pats(&["tests/**/*.rs"])
}

fn project(files: &[(&str, &str)]) -> TempDir {
    let dir = tempdir().unwrap();
    for (rel, body) in files {
        write(dir.path(), rel, body);
    }
    dir
}

fn covered_by(body: &str, identifier: &str) -> bool {
    let dir = project(&[("tests/t.rs", body)]);
    covered(dir.path(), &tests(), &pats(&[identifier])).contains(identifier)
}

#[test]
fn listed_reads_dash_and_star_items() {
    let task = "- B01: first\n* B02: second\n";
    assert_eq!(listed(task), pats(&["B01", "B02"]));
}

#[test]
fn listed_reads_indented_items() {
    let task = "  - B01: two spaces\n    * B02: four spaces\n";
    assert_eq!(listed(task), pats(&["B01", "B02"]));
}

#[test]
fn listed_skips_lines_that_are_not_behaviours() {
    let task = [
        "-B01: no space after the marker",
        "-  B02: two spaces after the marker",
        "+ B03: plus is not a marker",
        "B04: no marker at all",
        "- b05: lowercase identifier",
        "- B: no digits",
        "- B06 no colon",
        "- XB07: letter before the identifier",
        "- B08x: letter after the digits",
        "The behaviour B09: is described in prose",
    ]
    .join("\n");
    assert_eq!(listed(&task), Vec::<String>::new());
}

#[test]
fn listed_returns_each_identifier_once_in_file_order() {
    let task = "- B02: x\n- B01: y\n- B02: again\n";
    assert_eq!(listed(task), pats(&["B02", "B01"]));
}

#[test]
fn listed_ignores_lines_inside_fenced_blocks() {
    let task = [
        "```",
        "- B01: inside a bare fence",
        "```",
        "```rust",
        "- B02: inside a fence with a language",
        "```",
        "- B03: after the fences",
    ]
    .join("\n");
    assert_eq!(listed(&task), pats(&["B03"]));
}

#[test]
fn covered_matches_a_function_name() {
    assert!(covered_by("fn b01_rejects_an_unknown_book() {}", "B01"));
}

#[test]
fn covered_matches_a_test_string() {
    assert!(covered_by("test \"b01_rejects\" do\n", "B01"));
}

#[test]
fn covered_ignores_a_letter_before_the_identifier() {
    assert!(!covered_by("fn ab01_x() {}", "B01"));
}

#[test]
fn covered_ignores_a_digit_before_the_identifier() {
    assert!(!covered_by("fn 1b01_x() {}", "B01"));
}

#[test]
fn covered_ignores_an_underscore_before_the_identifier() {
    assert!(!covered_by("fn _b01_x() {}", "B01"));
}

#[test]
fn covered_ignores_a_digit_after_the_identifier() {
    assert!(!covered_by("fn b011_x() {}", "B01"));
}

#[test]
fn covered_takes_the_identifier_as_the_whole_name() {
    assert!(covered_by("fn b01() {}", "B01"));
}

#[test]
fn covered_takes_capitals_and_a_test_prefix() {
    assert!(covered_by("fn B01_x() {}", "B01"));
    assert!(covered_by("func TestB01_x(t *testing.T) {", "B01"));
    assert!(covered_by("    def test_b01_x(self):", "B01"));
}

#[test]
fn covered_needs_the_identifier_in_a_test_definition() {
    assert!(!covered_by(
        "    write(root, \"tests/t.rs\", \"fn b01_x() {}\");",
        "B01"
    ));
    assert!(!covered_by("// b01_x is tested below", "B01"));
}

#[test]
fn covered_reads_several_test_files() {
    let dir = project(&[
        ("tests/a.rs", "fn b01_x() {}"),
        ("tests/nested/b.rs", "fn b02_y() {}"),
    ]);
    let found = covered(dir.path(), &tests(), &pats(&["B01", "B02"]));
    assert_eq!(
        found,
        BTreeSet::from(["B01".to_string(), "B02".to_string()])
    );
}

#[test]
fn covered_ignores_files_outside_the_globs() {
    let dir = project(&[("src/lib.rs", "fn b01_x() {}")]);
    let found = covered(dir.path(), &tests(), &pats(&["B01"]));
    assert!(found.is_empty());
}

#[test]
fn covered_returns_only_the_requested_identifiers() {
    let dir = project(&[(
        "tests/t.rs",
        "fn b01_x() {}\nfn b02_y() {}\nfn b04_z() {}\n",
    )]);
    let found = covered(dir.path(), &tests(), &pats(&["B01", "B02", "B03"]));
    assert_eq!(
        found,
        BTreeSet::from(["B01".to_string(), "B02".to_string()])
    );
}

#[test]
fn covered_is_empty_without_test_files() {
    let dir = project(&[]);
    let found = covered(dir.path(), &tests(), &pats(&["B01"]));
    assert!(found.is_empty());
}

#[test]
fn missing_is_empty_when_all_are_covered() {
    let dir = project(&[("tests/t.rs", "fn b01_x() {}\nfn b02_y() {}\n")]);
    let task = "- B01: a\n- B02: b\n";
    assert_eq!(missing(dir.path(), &tests(), task), Vec::<String>::new());
}

#[test]
fn missing_lists_the_uncovered_in_file_order() {
    let dir = project(&[("tests/t.rs", "fn b01_x() {}\nfn b03_z() {}\n")]);
    let task = "- B02: a\n- B01: b\n- B03: c\n- B04: d\n";
    assert_eq!(missing(dir.path(), &tests(), task), pats(&["B02", "B04"]));
}

#[test]
fn missing_lists_all_when_no_test_covers_anything() {
    let dir = project(&[]);
    let task = "- B01: a\n- B02: b\n";
    assert_eq!(missing(dir.path(), &tests(), task), pats(&["B01", "B02"]));
}

#[test]
fn missing_is_empty_without_behaviours() {
    let dir = project(&[]);
    assert_eq!(
        missing(dir.path(), &tests(), "no behaviours here\n"),
        Vec::<String>::new()
    );
}
