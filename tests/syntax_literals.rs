use det::syntax::{Language, mutants};

#[test]
fn rust_whole_number_with_separators_gains_one() {
    let found = mutants(Language::Rust, "fn f() -> u32 { 1_000 }\n", None);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].original, "1_000");
    assert_eq!(found[0].changed.replace('_', ""), "1001");
    assert_eq!(found[0].text.replace('_', ""), "fn f() -> u32 { 1001 }\n");
}

#[test]
fn rust_whole_number_with_separators_keeps_its_suffix() {
    let found = mutants(Language::Rust, "fn f() -> u64 { 1_000u64 }\n", None);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].changed.replace('_', ""), "1001u64");
}

#[test]
fn python_whole_number_with_separators_gains_one() {
    let found = mutants(Language::Python, "def f():\n    return 1_000\n", None);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].changed.replace('_', ""), "1001");
}

#[test]
fn python_triple_quoted_string_gets_an_underscore() {
    let found = mutants(Language::Python, "ok = \"\"\"lock\"\"\"\n", None);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].original, "lock");
    assert_eq!(found[0].changed, "lock_");
    assert_eq!(found[0].text, "ok = \"\"\"lock_\"\"\"\n");
}

#[test]
fn python_triple_quoted_string_with_whitespace_is_left_alone() {
    assert!(mutants(Language::Python, "ok = \"\"\"a b\"\"\"\n", None).is_empty());
}
