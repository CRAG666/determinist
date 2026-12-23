use std::collections::BTreeSet;

use det::mutate::Mutant;
use det::syntax::{Language, language, mutants};

fn rust(text: &str) -> Vec<Mutant> {
    mutants(Language::Rust, text, None)
}

fn python(text: &str) -> Vec<Mutant> {
    mutants(Language::Python, text, None)
}

fn edits(found: &[Mutant]) -> Vec<(String, String)> {
    found
        .iter()
        .map(|found_mutant| (found_mutant.original.clone(), found_mutant.changed.clone()))
        .collect()
}

fn pair(original: &str, changed: &str) -> (String, String) {
    (original.to_string(), changed.to_string())
}

fn lines(numbers: &[usize]) -> BTreeSet<usize> {
    numbers.iter().copied().collect()
}

#[test]
fn language_reads_the_suffix() {
    assert_eq!(language(".rs"), Some(Language::Rust));
    assert_eq!(language(".py"), Some(Language::Python));
}

#[test]
fn language_is_none_for_other_suffixes() {
    for suffix in ["", "rs", "py", ".txt", ".RS", ".rs.bak", ".pyi"] {
        assert_eq!(language(suffix), None, "suffix {suffix:?}");
    }
}

#[test]
fn language_derives_copy_equality_and_debug() {
    let rust_language = Language::Rust;
    let copied = rust_language;
    assert_eq!(rust_language, copied);
    assert_ne!(rust_language, Language::Python);
    assert_eq!(format!("{:?}", Language::Python), "Python");
}

#[test]
fn rust_binary_operators_swap_to_their_pair() {
    let cases = [
        (">=", ">"),
        ("<=", "<"),
        (">", ">="),
        ("<", "<="),
        ("==", "!="),
        ("!=", "=="),
        ("+", "-"),
        ("-", "+"),
    ];
    for (symbol, changed) in cases {
        let found = rust(&format!("fn f(a: i32, b: i32) -> bool {{ a{symbol}b }}\n"));
        assert_eq!(
            edits(&found),
            vec![pair(symbol, changed)],
            "operator {symbol}"
        );
    }
}

#[test]
fn rust_operator_spacing_does_not_matter() {
    let found = rust("fn f(a: i32, b: i32) -> bool { a >= b }\n");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].text, "fn f(a: i32, b: i32) -> bool { a > b }\n");
}

#[test]
fn rust_other_operators_and_unary_minus_are_left_alone() {
    assert!(rust("fn f(a: i32, b: i32) -> i32 { a * b / a % b }\n").is_empty());
    assert!(rust("fn f(x: i32) -> i32 { -x }\n").is_empty());
    assert!(rust("fn f(mut x: i32) { x += x; }\n").is_empty());
}

#[test]
fn rust_generic_angle_brackets_are_not_operators() {
    assert!(rust("fn f(v: Vec<Vec<u8>>) -> Option<u8> { None }\n").is_empty());
}

#[test]
fn rust_whole_number_gains_one() {
    let found = rust("fn f() -> u8 { 5 }\n");
    assert_eq!(edits(&found), vec![pair("5", "6")]);
    assert_eq!(found[0].text, "fn f() -> u8 { 6 }\n");
}

#[test]
fn rust_whole_number_keeps_its_suffix() {
    let found = rust("fn f() -> u64 { 5u64 }\n");
    assert_eq!(edits(&found), vec![pair("5u64", "6u64")]);
}

#[test]
fn rust_other_bases_and_floats_are_left_alone() {
    assert!(rust("fn f() -> u8 { 0x1F }\n").is_empty());
    assert!(rust("fn f() -> u8 { 0b10 }\n").is_empty());
    assert!(rust("fn f() -> f64 { 1.5 }\n").is_empty());
}

#[test]
fn rust_string_gets_an_underscore() {
    let found = rust("fn f() -> &'static str { \"lock\" }\n");
    assert_eq!(edits(&found), vec![pair("lock", "lock_")]);
    assert_eq!(found[0].text, "fn f() -> &'static str { \"lock_\" }\n");
}

#[test]
fn rust_empty_or_spaced_strings_are_left_alone() {
    assert!(rust("fn f() -> &'static str { \"\" }\n").is_empty());
    assert!(rust("fn f() -> &'static str { \"a b\" }\n").is_empty());
}

#[test]
fn rust_booleans_flip() {
    assert_eq!(
        edits(&rust("fn f() -> bool { true }\n")),
        vec![pair("true", "false")]
    );
    assert_eq!(
        edits(&rust("fn f() -> bool { false }\n")),
        vec![pair("false", "true")]
    );
}

#[test]
fn rust_identifiers_that_contain_booleans_are_left_alone() {
    assert!(rust("fn f(istrue: bool) -> bool { istrue }\n").is_empty());
}

#[test]
fn rust_and_or_swap() {
    assert_eq!(
        edits(&rust("fn f(a: bool, b: bool) -> bool { a && b }\n")),
        vec![pair("&&", "||")]
    );
    assert_eq!(
        edits(&rust("fn f(a: bool, b: bool) -> bool { a || b }\n")),
        vec![pair("||", "&&")]
    );
}

#[test]
fn rust_negation_is_removed() {
    let found = rust("fn f(ready: bool) -> bool { !ready }\n");
    assert_eq!(edits(&found), vec![pair("!", "")]);
    assert_eq!(found[0].text, "fn f(ready: bool) -> bool { ready }\n");
}

#[test]
fn rust_macro_bang_is_not_a_negation() {
    let found = rust("fn f() -> Vec<u8> { vec![1] }\n");
    assert_eq!(edits(&found), vec![pair("1", "2")]);
}

#[test]
fn rust_some_call_becomes_none() {
    let found = rust("fn f(count: u8) -> Option<u8> { Some(count) }\n");
    assert_eq!(edits(&found), vec![pair("Some(count)", "None")]);
    assert_eq!(found[0].text, "fn f(count: u8) -> Option<u8> { None }\n");
}

#[test]
fn rust_other_calls_and_none_are_left_alone() {
    assert!(rust("fn f(count: u8) -> Wrapper { Wrapper(count) }\n").is_empty());
    assert!(rust("fn f() -> Option<u8> { None }\n").is_empty());
}

#[test]
fn rust_min_and_max_method_names_swap() {
    let found = rust("fn f(x: u8, y: u8) -> u8 { x.min(y) }\n");
    assert_eq!(edits(&found), vec![pair("min", "max")]);
    assert_eq!(found[0].text, "fn f(x: u8, y: u8) -> u8 { x.max(y) }\n");
    assert_eq!(
        edits(&rust("fn f(x: u8, y: u8) -> u8 { x.max(y) }\n")),
        vec![pair("max", "min")]
    );
}

#[test]
fn rust_min_function_call_is_not_a_method_call() {
    assert!(rust("fn f(x: u8, y: u8) -> u8 { std::cmp::min(x, y) }\n").is_empty());
}

#[test]
fn rust_comments_are_never_changed() {
    assert!(rust("// a >= 2 && !done()\nfn f() {}\n").is_empty());
    assert!(rust("/* 5 && !done() */\nfn f() {}\n").is_empty());
    let found = rust("fn f() -> u8 { 1 } // 7 + 8\n");
    assert_eq!(edits(&found), vec![pair("1", "2")]);
}

#[test]
fn rust_example_one_is_exact() {
    let found = rust("fn f(a: u8) -> bool { a>=2 && !done() }\n");
    assert_eq!(
        edits(&found),
        vec![
            pair(">=", ">"),
            pair("2", "3"),
            pair("&&", "||"),
            pair("!", ""),
        ]
    );
    assert_eq!(found[0].text, "fn f(a: u8) -> bool { a>2 && !done() }\n");
}

#[test]
fn rust_example_two_is_exact() {
    let found = rust("fn g<'a>(x: &'a str) -> Option<usize> { Some(x.len().min(3)) }\n");
    assert_eq!(
        edits(&found),
        vec![
            pair("Some(x.len().min(3))", "None"),
            pair("min", "max"),
            pair("3", "4"),
        ]
    );
    assert_eq!(
        found[1].text,
        "fn g<'a>(x: &'a str) -> Option<usize> { Some(x.len().max(3)) }\n"
    );
}

#[test]
fn python_binary_operators_swap_to_their_pair() {
    let cases = [
        (">=", ">"),
        ("<=", "<"),
        (">", ">="),
        ("<", "<="),
        ("==", "!="),
        ("!=", "=="),
        ("+", "-"),
        ("-", "+"),
    ];
    for (symbol, changed) in cases {
        let found = python(&format!("def f(a, b):\n    return a{symbol}b\n"));
        assert_eq!(
            edits(&found),
            vec![pair(symbol, changed)],
            "operator {symbol}"
        );
    }
}

#[test]
fn python_other_operators_and_unary_minus_are_left_alone() {
    assert!(python("def f(a, b, c, d):\n    return a * b // c % d\n").is_empty());
    assert!(python("def f(x):\n    return -x\n").is_empty());
}

#[test]
fn python_whole_number_gains_one() {
    let found = python("def f():\n    return 5\n");
    assert_eq!(edits(&found), vec![pair("5", "6")]);
    assert_eq!(found[0].text, "def f():\n    return 6\n");
}

#[test]
fn python_other_bases_and_floats_are_left_alone() {
    assert!(python("def f():\n    return 0x1F\n").is_empty());
    assert!(python("def f():\n    return 0b10\n").is_empty());
    assert!(python("def f():\n    return 1.5\n").is_empty());
}

#[test]
fn python_string_gets_an_underscore() {
    let found = python("ok = \"lock\"\n");
    assert_eq!(edits(&found), vec![pair("lock", "lock_")]);
    assert_eq!(found[0].text, "ok = \"lock_\"\n");
}

#[test]
fn python_prefixed_string_keeps_its_prefix() {
    let found = python("ok = r\"lock\"\n");
    assert_eq!(edits(&found), vec![pair("lock", "lock_")]);
    assert_eq!(found[0].text, "ok = r\"lock_\"\n");
}

#[test]
fn python_empty_or_spaced_strings_are_left_alone() {
    assert!(python("ok = \"\"\n").is_empty());
    assert!(python("ok = \"a b\"\n").is_empty());
}

#[test]
fn python_booleans_flip() {
    assert_eq!(
        edits(&python("def f():\n    return True\n")),
        vec![pair("True", "False")]
    );
    assert_eq!(
        edits(&python("def f():\n    return False\n")),
        vec![pair("False", "True")]
    );
}

#[test]
fn python_lowercase_true_is_a_name_and_is_left_alone() {
    assert!(python("x = true\n").is_empty());
}

#[test]
fn python_and_or_swap() {
    assert_eq!(
        edits(&python("def f(a, b):\n    return a and b\n")),
        vec![pair("and", "or")]
    );
    assert_eq!(
        edits(&python("def f(a, b):\n    return a or b\n")),
        vec![pair("or", "and")]
    );
}

#[test]
fn python_names_containing_and_or_are_left_alone() {
    assert!(python("andrew = orange\n").is_empty());
}

#[test]
fn python_negation_is_removed_with_its_space() {
    let found = python("def f(ready):\n    return not ready\n");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].original.trim(), "not");
    assert_eq!(found[0].changed, "");
    assert_eq!(found[0].text, "def f(ready):\n    return ready\n");
}

#[test]
fn python_not_in_is_left_alone() {
    assert!(python("def f(x, y):\n    return x not in y\n").is_empty());
}

#[test]
fn python_comments_are_never_changed() {
    let found = python("x = 1  # 1 >= 2 and not ok\n");
    assert_eq!(edits(&found), vec![pair("1", "2")]);
}

#[test]
fn python_example_is_exact() {
    let found = python("ok = not a or b < 1  # x == 2\n");
    assert_eq!(found.len(), 4);
    assert_eq!(found[0].original.trim(), "not");
    assert_eq!(found[0].changed, "");
    assert_eq!(found[0].text, "ok = a or b < 1  # x == 2\n");
    assert_eq!(
        edits(&found)[1..],
        [pair("or", "and"), pair("<", "<="), pair("1", "2")]
    );
}

#[test]
fn wanted_lines_restrict_the_mutants() {
    let source = "fn f(a: u8) -> bool {\n    a >= 2\n}\nfn g() -> u8 { 5 }\n";
    assert_eq!(
        edits(&mutants(Language::Rust, source, None)),
        vec![pair(">=", ">"), pair("2", "3"), pair("5", "6")]
    );
    assert_eq!(
        edits(&mutants(Language::Rust, source, Some(&lines(&[2])))),
        vec![pair(">=", ">"), pair("2", "3")]
    );
    assert_eq!(
        edits(&mutants(Language::Rust, source, Some(&lines(&[4])))),
        vec![pair("5", "6")]
    );
    assert_eq!(
        edits(&mutants(Language::Rust, source, Some(&lines(&[2, 4])))),
        vec![pair(">=", ">"), pair("2", "3"), pair("5", "6")]
    );
    assert!(mutants(Language::Rust, source, Some(&lines(&[3]))).is_empty());
    assert!(mutants(Language::Rust, source, Some(&BTreeSet::new())).is_empty());
}

#[test]
fn mutants_come_in_position_order_across_lines() {
    let source = "fn f() -> u8 {\n    7\n}\nfn g() -> u8 {\n    8 + 9\n}\n";
    let found = rust(source);
    let found_lines: Vec<usize> = found.iter().map(|found_mutant| found_mutant.line).collect();
    assert_eq!(found_lines, vec![2, 5, 5, 5]);
    assert_eq!(
        edits(&found),
        vec![
            pair("7", "8"),
            pair("8", "9"),
            pair("+", "-"),
            pair("9", "10")
        ]
    );
}

#[test]
fn line_is_one_based() {
    let found = rust("fn f() -> u8 {\n    5\n}\n");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].line, 2);
}

#[test]
fn each_text_holds_exactly_one_change() {
    let source = "fn f(a: u8) -> bool { a>=2 && !done() }\n";
    let found = rust(source);
    assert_eq!(found.len(), 4);
    for found_mutant in found {
        let expected_length =
            source.len() - found_mutant.original.len() + found_mutant.changed.len();
        assert_eq!(
            found_mutant.text.len(),
            expected_length,
            "{}",
            found_mutant.original
        );
        assert_ne!(found_mutant.text, source);
    }
}

#[test]
fn text_that_does_not_parse_is_still_walked() {
    let found = rust("fn f() { let x = a >= 2; }\nfn broken(\n");
    assert_eq!(edits(&found), vec![pair(">=", ">"), pair("2", "3")]);
}

#[test]
fn rust_swaps_the_presence_and_success_questions() {
    let text = "fn ask(value: Option<u8>, done: Result<u8, u8>) -> bool {\n    value.is_some() || value.is_none() || done.is_ok() || done.is_err()\n}\n";
    let changes: Vec<(String, String)> =
        det::syntax::mutants(det::syntax::Language::Rust, text, None)
            .into_iter()
            .filter(|mutant| mutant.original.starts_with("is_"))
            .map(|mutant| (mutant.original, mutant.changed))
            .collect();
    let expected = [
        ("is_some", "is_none"),
        ("is_none", "is_some"),
        ("is_ok", "is_err"),
        ("is_err", "is_ok"),
    ]
    .map(|(original, changed)| (original.to_string(), changed.to_string()));
    assert_eq!(changes, expected);
}
