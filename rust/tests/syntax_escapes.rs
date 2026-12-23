use det::syntax::{Language, mutants};

#[test]
fn rust_string_with_an_escaped_quote_gets_underscore() {
    let found = mutants(
        Language::Rust,
        "fn f() -> &'static str { \"a\\\"b\" }\n",
        None,
    );
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].original, "a\\\"b");
    assert_eq!(found[0].changed, "a\\\"b_");
}
