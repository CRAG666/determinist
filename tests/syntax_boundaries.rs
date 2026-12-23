use std::collections::BTreeSet;

use det::mutate::Mutant;
use det::syntax::{Language, mutants};

fn edits(found: &[Mutant]) -> Vec<(String, String)> {
    found
        .iter()
        .map(|found_mutant| (found_mutant.original.clone(), found_mutant.changed.clone()))
        .collect()
}

fn pair(original: &str, changed: &str) -> (String, String) {
    (original.to_string(), changed.to_string())
}

#[test]
fn rust_string_with_backslashes_but_no_whitespace_gets_underscore() {
    let found = mutants(
        Language::Rust,
        r#"fn f() -> &'static str { "a\\b" }
"#,
        None,
    );
    assert_eq!(edits(&found), vec![pair(r"a\\b", r"a\\b_")]);
}

#[test]
fn python_single_quoted_string_with_double_quote_gets_underscore() {
    let found = mutants(Language::Python, "ok = 'a\"b'\n", None);
    assert_eq!(edits(&found), vec![pair("a\"b", "a\"b_")]);
}

#[test]
fn python_text_after_a_syntax_error_is_still_walked() {
    let found = mutants(Language::Python, "ok = 1 >= 2\ndef broken(:\n", None);
    assert_eq!(
        edits(&found),
        vec![pair("1", "2"), pair(">=", ">"), pair("2", "3")]
    );
}

#[test]
fn python_wanted_lines_restrict_the_mutants() {
    let source = "a = 1\nb = 2\n";
    let wanted: BTreeSet<usize> = [2].into_iter().collect();
    let found = mutants(Language::Python, source, Some(&wanted));
    assert_eq!(edits(&found), vec![pair("2", "3")]);
    assert_eq!(found[0].line, 2);
    assert_eq!(found[0].text, "a = 1\nb = 3\n");
}

#[test]
fn python_string_equal_to_a_keyword_gets_only_the_underscore() {
    let found = mutants(Language::Python, "ok = \"and\"\n", None);
    assert_eq!(edits(&found), vec![pair("and", "and_")]);
}
