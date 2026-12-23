use det::syntax::{Language, mutants};

#[test]
fn rust_octal_literal_is_left_alone() {
    assert!(mutants(Language::Rust, "fn f() -> u8 { 0o17 }\n", None).is_empty());
}

#[test]
fn python_octal_literal_is_left_alone() {
    assert!(mutants(Language::Python, "def f():\n    return 0o17\n", None).is_empty());
}

#[test]
fn rust_doc_comment_is_never_changed() {
    let found = mutants(Language::Rust, "/// a >= 2 && !done()\nfn f() {}\n", None);
    assert!(found.is_empty());
}

#[test]
fn rust_negated_parenthesis_is_removed_and_inner_operator_still_swaps() {
    let found = mutants(
        Language::Rust,
        "fn f(a: bool, b: bool) -> bool { !(a && b) }\n",
        None,
    );
    assert_eq!(found.len(), 2);
    let texts: Vec<&str> = found.iter().map(|mutant| mutant.text.as_str()).collect();
    assert!(texts.contains(&"fn f(a: bool, b: bool) -> bool { (a && b) }\n"));
    assert!(texts.contains(&"fn f(a: bool, b: bool) -> bool { !(a || b) }\n"));
}
