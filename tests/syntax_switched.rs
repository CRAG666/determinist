use std::path::{Path, PathBuf};
use std::process::Command;

use det::syntax::{Language, Site, mutants, seeded, sites, switched};

const EVERY_RUST_RULE: &str = r#"fn every(left: u8, right: u8, ready: bool) -> Option<u8> {
    if left >= right && !ready || left + 1 == right {
        return Some(left.min(right));
    }
    if left <= right - 2 || left != 7 {
        return Some(left.max(right));
    }
    let _name = "lock";
    let _lower = left < right;
    let _higher = left > right;
    let _never = false;
    if true { None } else { Some(0) }
}
"#;

const EVERY_PYTHON_RULE: &str = r#"def every(left, right, ready):
    if left >= right and not ready or left + 1 == right:
        return "lock"
    if left <= right - 2 or left != 7:
        return True
    lower = left < right
    higher = left > right
    return False
"#;

const PROGRAM: &str = r#"// café: the bytes before a place are not all one byte wide
fn at_least(left: i64, right: i64) -> bool {
    left >= right
}

fn total(left: i64, right: i64) -> i64 {
    left + right - 3
}

fn within(left: i64, right: i64) -> bool {
    left > 2 && right < 9
}

fn stopped(ready: bool) -> bool {
    !ready
}

fn next(count: i64) -> Option<i64> {
    Some(count + 1)
}

fn smaller(left: i64, right: i64) -> i64 {
    left.min(right)
}

fn label() -> String {
    "lock".to_string()
}

fn enabled() -> bool {
    true
}

fn spread(left: i64, right: i64) -> i64 {
    left // the first part
        - right
}

fn capped(flag: i64) -> i64 {
    let low = match flag {
        0 => 1,
        _ => flag,
    }
    .min(3);
    low
}

fn deep(first: i64, second: i64, third: i64, fourth: i64) -> i64 {
    first + (second - (third + (fourth - 1)))
}

fn main() {
    println!("{} {}", at_least(4, 4), at_least(3, 4));
    println!("{}", total(10, 20));
    println!("{} {} {}", within(3, 8), within(2, 8), within(3, 9));
    println!("{}", stopped(false));
    println!("{:?}", next(6));
    println!("{}", smaller(5, 7));
    println!("{}", label());
    println!("{}", enabled());
    println!("{}", spread(9, 4));
    println!("{} {}", capped(0), capped(9));
    println!("{}", deep(100, 50, 20, 7));
}
"#;

const EXCLUDED: &str = r#"const LIMIT: usize = 3 + 4;
static NAME: &str = "abc";

const fn doubled(value: u32) -> u32 {
    value + 2
}

#[derive(Debug)]
enum Kind {
    First = 1,
    Second = 2,
}

struct Buffer<const SIZE: usize = 8> {
    bytes: [u8; SIZE],
}

#[derive(Debug)]
struct Wrapper(u32);

extern "C" fn callback(value: u32) -> u32 {
    value + 1
}

fn table() -> &'static [u32] {
    &[10, 20, 30]
}

fn fallback(found: Option<&u32>) -> u32 {
    let value = found.unwrap_or(&0);
    *value + 1
}

fn length(value: Option<&str>) -> usize {
    value.map_or(0, |text| text.len())
}

fn numbers() -> Vec<u32> {
    vec![3, 1, 2]
}

fn classify(value: u32) -> &'static str {
    match value {
        1 => "one",
        2 | 3 => "few",
        4..=6 => "some",
        number if number > 50 => "many",
        _ => "other",
    }
}

fn main() {
    let block = const { 1 + 2 };
    let buffer = Buffer::<4> { bytes: [0u8; 4] };
    let pair = (5, 6);
    let wrapper = Wrapper { 0: 17 };
    let bytes = b"abc";
    let wide = 3000000000 as u64;
    let lowest: i8 = -128;
    let name = String::from("Ab");
    let lowered = length(Some(name.to_lowercase().as_str()));
    let smallest = *numbers().iter().min().unwrap();
    let mut items = [1, 2, 3].iter();
    let first = Some(5).as_ref();
    let signal = unsafe { std::mem::zeroed::<u8>() } == 0;
    let joined = name.clone() + "cd" + &name;
    if let Some(8) = Some(pair.0 + pair.1) {
        println!("eight");
    }
    if let Some(found) = Some(pair.0)
        && found > 4
    {
        println!("found");
    }
    println!("{LIMIT} {NAME} {} {:?} {}", doubled(4), Kind::First, Kind::Second as u8);
    println!("{:?} {:?} {}", buffer.bytes, wrapper, callback(1));
    println!("{:?} {} {}", table(), fallback(None), classify(55));
    println!("{block} {bytes:?} {wide} {lowest} {lowered} {smallest}");
    println!("{:?} {first:?} {signal} {joined}", items.next());
}
"#;

fn rust(text: &str) -> Vec<Site> {
    sites(Language::Rust, text, None)
}

fn scopes(text: &str) -> Vec<(String, Option<String>)> {
    rust(text)
        .iter()
        .map(|site| {
            let scope = site.scope.map(|(start, end)| text[start..end].to_string());
            (site.original.clone(), scope)
        })
        .collect()
}

fn expected(pairs: &[(&str, Option<&str>)]) -> Vec<(String, Option<String>)> {
    pairs
        .iter()
        .map(|(original, scope)| (original.to_string(), scope.map(str::to_string)))
        .collect()
}

fn numbered(found: &[Site]) -> Vec<(u32, &Site)> {
    (1..).zip(found).collect()
}

fn wrapped(number: u32, mutated: &str, original: &str) -> String {
    format!(
        "(if ::std::env::var(\"DET_BUG\").is_ok_and(|bug| bug == \"{number}\") {{ {mutated} }} else {{ {original} }})"
    )
}

fn assert_sites_agree_with_mutants(language: Language, text: &str, rules: &[(&str, &str)]) {
    let found = sites(language, text, None);
    let seeds = mutants(language, text, None);
    assert_eq!(found.len(), seeds.len());
    for (site, mutant) in found.iter().zip(&seeds) {
        assert_eq!(site.line, mutant.line);
        assert_eq!(site.original, mutant.original);
        assert_eq!(site.changed, mutant.changed);
        assert_eq!(site.replacement, mutant.changed);
        assert_eq!(&text[site.start..site.end], mutant.original);
        assert_eq!(seeded(text, site), mutant.text);
    }
    for (original, changed) in rules {
        assert!(
            found
                .iter()
                .any(|site| site.original.trim() == *original && site.changed == *changed),
            "no site for {original} -> {changed}"
        );
    }
}

fn build(directory: &Path, name: &str, text: &str) -> PathBuf {
    let source = directory.join(format!("{name}.rs"));
    std::fs::write(&source, text).unwrap();
    let binary = directory.join(name);
    let output = Command::new("rustc")
        .args(["--edition", "2024", "-A", "warnings", "-o"])
        .arg(&binary)
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{name} does not compile:\n{}\n{text}",
        String::from_utf8_lossy(&output.stderr)
    );
    binary
}

fn run(binary: &Path, bug: Option<&str>) -> (Option<i32>, String) {
    let mut command = Command::new(binary);
    command.env_remove("DET_BUG");
    if let Some(value) = bug {
        command.env("DET_BUG", value);
    }
    let output = command.output().unwrap();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
    )
}

#[test]
fn sites_agree_with_mutants_on_every_rust_rule() {
    assert_sites_agree_with_mutants(
        Language::Rust,
        EVERY_RUST_RULE,
        &[
            (">=", ">"),
            ("<=", "<"),
            (">", ">="),
            ("<", "<="),
            ("==", "!="),
            ("!=", "=="),
            ("+", "-"),
            ("-", "+"),
            ("7", "8"),
            ("lock", "lock_"),
            ("true", "false"),
            ("false", "true"),
            ("&&", "||"),
            ("||", "&&"),
            ("!", ""),
            ("Some(0)", "None"),
            ("min", "max"),
            ("max", "min"),
        ],
    );
}

#[test]
fn sites_agree_with_mutants_on_every_python_rule() {
    assert_sites_agree_with_mutants(
        Language::Python,
        EVERY_PYTHON_RULE,
        &[
            (">=", ">"),
            ("<=", "<"),
            (">", ">="),
            ("<", "<="),
            ("==", "!="),
            ("!=", "=="),
            ("+", "-"),
            ("-", "+"),
            ("7", "8"),
            ("lock", "lock_"),
            ("True", "False"),
            ("False", "True"),
            ("and", "or"),
            ("or", "and"),
            ("not", ""),
        ],
    );
}

#[test]
fn sites_keep_only_the_wanted_lines_like_mutants() {
    let wanted = [2, 5].into_iter().collect();
    let found = sites(Language::Rust, EVERY_RUST_RULE, Some(&wanted));
    let seeds = mutants(Language::Rust, EVERY_RUST_RULE, Some(&wanted));
    assert_eq!(found.len(), seeds.len());
    assert!(found.iter().all(|site| site.line == 2 || site.line == 5));
    assert!(found.iter().any(|site| site.line == 2));
    assert!(found.iter().any(|site| site.line == 5));
}

#[test]
fn the_scope_of_an_operator_is_its_binary_expression() {
    for (operator, scope) in [
        (">=", "left >= right"),
        ("==", "left == right"),
        ("+", "left + right"),
        ("-", "left - right"),
        ("&&", "left && right"),
        ("||", "left || right"),
    ] {
        let text = format!("fn check() {{ let _value = {scope}; }}\n");
        assert_eq!(scopes(&text), expected(&[(operator, Some(scope))]));
    }
}

#[test]
fn the_scope_of_a_removed_negation_is_the_unary_expression() {
    assert_eq!(
        scopes("fn stopped(ready: bool) -> bool { !ready }\n"),
        expected(&[("!", Some("!ready"))])
    );
    assert_eq!(
        scopes("fn neither(left: bool, right: bool) -> bool { !(left || right) }\n"),
        expected(&[
            ("!", Some("!(left || right)")),
            ("||", Some("left || right"))
        ])
    );
}

#[test]
fn the_scope_of_a_number_or_a_boolean_is_the_literal() {
    assert_eq!(
        scopes("fn five() -> u64 { 5u64 }\n"),
        expected(&[("5u64", Some("5u64"))])
    );
    assert_eq!(
        scopes("fn yes() -> bool { true }\n"),
        expected(&[("true", Some("true"))])
    );
}

#[test]
fn the_scope_of_string_content_is_the_literal_with_its_quotes() {
    assert_eq!(
        scopes("fn name() -> &'static str { \"lock\" }\n"),
        expected(&[("lock", Some("\"lock\""))])
    );
    assert_eq!(
        scopes("fn name() -> &'static std::ffi::CStr { c\"lock\" }\n"),
        expected(&[("lock", Some("c\"lock\""))])
    );
}

#[test]
fn the_scope_of_some_is_the_whole_call() {
    assert_eq!(
        scopes("fn wrap(count: u8) -> Option<u8> { Some(count) }\n"),
        expected(&[("Some(count)", Some("Some(count)"))])
    );
}

#[test]
fn the_scope_of_min_and_max_is_the_call_with_receiver_and_arguments() {
    assert_eq!(
        scopes("fn capped(text: &str) -> usize { text.len().min(3) }\n"),
        expected(&[("min", Some("text.len().min(3)")), ("3", Some("3"))])
    );
    assert_eq!(
        scopes("fn larger(left: u8, right: u8) -> u8 { left.max(right) }\n"),
        expected(&[("max", Some("left.max(right)"))])
    );
}

#[test]
fn scopes_nest_inside_one_another() {
    assert_eq!(
        scopes("fn check(count: u8) -> bool { count>=2 && !done() }\n"),
        expected(&[
            (">=", Some("count>=2")),
            ("2", Some("2")),
            ("&&", Some("count>=2 && !done()")),
            ("!", Some("!done()")),
        ])
    );
}

#[test]
fn scope_and_replaced_range_are_exact_bytes() {
    let text = "// é\nfn name(left: u8) -> bool { left >= 2 || \"lock\" == \"key\" }\n";
    let found = rust(text);
    let compare = text.find("left >= 2").unwrap();
    assert_eq!(found[0].original, ">=");
    assert_eq!((found[0].start, found[0].end), (compare + 5, compare + 7));
    assert_eq!(found[0].scope, Some((compare, compare + 9)));
    let literal = text.find("\"lock\"").unwrap();
    assert_eq!(found[3].original, "lock");
    assert_eq!((found[3].start, found[3].end), (literal + 1, literal + 5));
    assert_eq!(found[3].scope, Some((literal, literal + 6)));
    assert_eq!(found[2].original, "||");
    assert_eq!(found[2].scope, Some((compare, text.find(" }").unwrap())));
}

#[test]
fn python_sites_have_no_scope() {
    let found = sites(Language::Python, EVERY_PYTHON_RULE, None);
    assert!(!found.is_empty());
    assert!(found.iter().all(|site| site.scope.is_none()));
    assert!(
        rust(EVERY_RUST_RULE)
            .iter()
            .all(|site| site.scope.is_some())
    );
}

#[test]
fn const_and_static_items_have_no_scope() {
    assert_eq!(
        scopes("const LIMIT: usize = 3 + 4;\nstatic NAME: &str = \"abc\";\n"),
        expected(&[("3", None), ("+", None), ("4", None), ("abc", None)])
    );
    assert_eq!(
        scopes(
            "trait Shape { const SIDES: u32 = 4; }\nimpl Shape for Square { const SIDES: u32 = 5; }\n"
        ),
        expected(&[("4", None), ("5", None)])
    );
    assert_eq!(
        scopes("fn limit() -> usize { 3 + 4 }\nfn name() -> &'static str { \"abc\" }\n"),
        expected(&[
            ("3", Some("3")),
            ("+", Some("3 + 4")),
            ("4", Some("4")),
            ("abc", Some("\"abc\"")),
        ])
    );
}

#[test]
fn const_functions_have_no_scope() {
    assert_eq!(
        scopes("const fn doubled(value: u32) -> u32 { value + 2 }\n"),
        expected(&[("+", None), ("2", None)])
    );
    assert_eq!(
        scopes("pub const unsafe fn doubled(value: u32) -> u32 { value + 2 }\n"),
        expected(&[("+", None), ("2", None)])
    );
    assert_eq!(
        scopes("pub unsafe fn doubled(value: u32) -> u32 { value + 2 }\n"),
        expected(&[("+", Some("value + 2")), ("2", Some("2"))])
    );
}

#[test]
fn const_blocks_have_no_scope() {
    assert_eq!(
        scopes("fn limit() -> usize { const { 3 + 4 } }\n"),
        expected(&[("3", None), ("+", None), ("4", None)])
    );
    assert_eq!(
        scopes("fn limit() -> usize { { 3 + 4 } }\n"),
        expected(&[("3", Some("3")), ("+", Some("3 + 4")), ("4", Some("4"))])
    );
}

#[test]
fn attributes_have_no_scope() {
    assert_eq!(
        scopes(
            "#![doc = \"text\"]\n#[cfg(feature = \"fast\")]\n#[path = \"other.rs\"]\nfn five() -> u8 { 5 }\n"
        ),
        expected(&[
            ("text", None),
            ("fast", None),
            ("other.rs", None),
            ("5", Some("5")),
        ])
    );
}

#[test]
fn macro_token_trees_have_no_scope() {
    assert_eq!(
        scopes("fn list() -> Vec<u8> { vec![1] }\n"),
        expected(&[("1", None)])
    );
    assert_eq!(
        scopes("macro_rules! one { () => { 1 }; }\n"),
        expected(&[("1", None)])
    );
    assert_eq!(
        scopes("fn list() -> Vec<u8> { Vec::from([1]) }\n"),
        expected(&[("1", Some("1"))])
    );
}

#[test]
fn match_arm_patterns_have_no_scope_and_arm_values_do() {
    let text = "fn name(value: u32) -> u32 {\n    match value {\n        1 => 10,\n        2 | 3 => 20,\n        4..=6 => 30,\n        _ => 0,\n    }\n}\n";
    assert_eq!(
        scopes(text),
        expected(&[
            ("1", None),
            ("10", Some("10")),
            ("2", None),
            ("3", None),
            ("20", Some("20")),
            ("4", None),
            ("6", None),
            ("30", Some("30")),
            ("0", Some("0")),
        ])
    );
    assert_eq!(
        scopes("fn known(text: &str) -> bool { match text { \"one\" => true, _ => false } }\n"),
        expected(&[
            ("one", None),
            ("true", Some("true")),
            ("false", Some("false"))
        ])
    );
}

#[test]
fn let_patterns_have_no_scope_and_their_values_do() {
    let text = "fn check(value: Option<u32>, pair: (u32, u32)) {\n    if let Some(8) = value {}\n    let Some(9) = value else { return };\n    let (11, 12) = pair else { return };\n    while let Some(13) = value {}\n    for (14, true) in [(15, false)] {}\n}\n";
    assert_eq!(
        scopes(text),
        expected(&[
            ("8", None),
            ("9", None),
            ("11", None),
            ("12", None),
            ("13", None),
            ("14", None),
            ("true", None),
            ("15", Some("15")),
            ("false", Some("false")),
        ])
    );
}

#[test]
fn match_guards_keep_their_scope() {
    let text = "fn large(value: u32) -> bool {\n    match value {\n        number if number > 50 => true,\n        _ => false,\n    }\n}\n";
    assert_eq!(
        scopes(text),
        expected(&[
            (">", Some("number > 50")),
            ("50", Some("50")),
            ("true", Some("true")),
            ("false", Some("false")),
        ])
    );
}

#[test]
fn types_have_no_scope() {
    assert_eq!(
        scopes("fn fill(bytes: [u8; 4]) -> [u8; 4] { bytes }\n"),
        expected(&[("4", None), ("4", None)])
    );
    assert_eq!(
        scopes("fn make() -> Buffer<3> { build::<5>() }\n"),
        expected(&[("3", None), ("5", None)])
    );
    assert_eq!(
        scopes("fn make() -> Buffer<{ 1 + 2 }> { build() }\n"),
        expected(&[("1", None), ("+", None), ("2", None)])
    );
    assert_eq!(
        scopes("struct Buffer<const SIZE: usize = 8>;\n"),
        expected(&[("8", None)])
    );
}

#[test]
fn array_lengths_have_no_scope_and_array_elements_do() {
    assert_eq!(
        scopes("fn zeroes() -> [u8; 9] { [0u8; 9] }\n"),
        expected(&[("9", None), ("0u8", Some("0u8")), ("9", None)])
    );
    assert_eq!(
        scopes("fn pair() -> [u8; 2] { [5, 6] }\n"),
        expected(&[("2", None), ("5", Some("5")), ("6", Some("6"))])
    );
}

#[test]
fn enum_discriminants_have_no_scope() {
    assert_eq!(
        scopes("enum Kind { First = 1, Second = 2 }\n"),
        expected(&[("1", None), ("2", None)])
    );
    assert_eq!(
        scopes("fn second() -> u8 { Kind::First as u8 + 1 }\n"),
        expected(&[("+", Some("Kind::First as u8 + 1")), ("1", Some("1"))])
    );
}

#[test]
fn tuple_field_numbers_have_no_scope() {
    assert_eq!(
        scopes("fn sum(pair: (u8, u8)) -> u8 { pair.0 + pair.1 }\n"),
        expected(&[("0", None), ("+", Some("pair.0 + pair.1")), ("1", None)])
    );
    assert_eq!(
        scopes("fn wrap() -> Wrapper { Wrapper { 0: 17 } }\n"),
        expected(&[("0", None), ("17", Some("17"))])
    );
}

#[test]
fn abi_strings_have_no_scope() {
    assert_eq!(
        scopes("extern \"C\" fn callback() -> &'static str { \"C\" }\n"),
        expected(&[("C", None), ("C", Some("\"C\""))])
    );
    assert_eq!(
        scopes("unsafe extern \"C\" { fn puts(text: *const u8) -> i32; }\n"),
        expected(&[("C", None)])
    );
}

#[test]
fn byte_strings_have_no_scope() {
    assert_eq!(
        scopes("fn bytes() -> &'static [u8] { b\"abc\" }\n"),
        expected(&[("abc", None)])
    );
    assert_eq!(
        scopes("fn text() -> &'static str { \"abc\" }\n"),
        expected(&[("abc", Some("\"abc\""))])
    );
}

#[test]
fn numbers_under_a_cast_have_no_scope() {
    for cast in ["5 as u64", "-5 as i64", "(5) as u64"] {
        let text = format!("fn wide() {{ let _value = {cast}; }}\n");
        assert_eq!(scopes(&text), expected(&[("5", None)]), "{cast}");
    }
    assert_eq!(
        scopes("fn wide(base: u32) -> u64 { (base + 5) as u64 }\n"),
        expected(&[("+", Some("base + 5")), ("5", Some("5"))])
    );
    assert_eq!(
        scopes("fn flag() -> u8 { true as u8 }\n"),
        expected(&[("true", Some("true"))])
    );
}

#[test]
fn the_lowest_signed_number_under_its_minus_has_no_scope() {
    for lowest in [
        "128",
        "128i8",
        "32768",
        "2147483648",
        "9223372036854775808",
        "170141183460469231731687303715884105728",
    ] {
        let text = format!("fn lowest() {{ let _value = -{lowest}; }}\n");
        assert_eq!(scopes(&text), expected(&[(lowest, None)]));
    }
    assert_eq!(
        scopes("fn low() -> i8 { -127 }\n"),
        expected(&[("127", Some("127"))])
    );
    assert_eq!(
        scopes("fn high() -> u8 { 128 }\n"),
        expected(&[("128", Some("128"))])
    );
}

#[test]
fn constants_behind_a_reference_have_no_scope() {
    for (constant, originals) in [
        ("&[10, 20]", vec!["10", "20"]),
        ("&0", vec!["0"]),
        ("&(1 + 2)", vec!["1", "+", "2"]),
        ("&-5", vec!["5"]),
        ("&!false", vec!["!", "false"]),
        ("&\"abc\"", vec!["abc"]),
        ("&(7, true)", vec!["7", "true"]),
        ("&Some(5)", vec!["Some(5)", "5"]),
        ("&Shape::Round(5)", vec!["5"]),
        ("&Config { retries: 3 }", vec!["3"]),
        ("&(0..5)", vec!["0", "5"]),
        ("&[[1], [2]]", vec!["1", "2"]),
    ] {
        let text = format!("fn fixed() {{ let _value = {constant}; }}\n");
        let unscoped: Vec<(&str, Option<&str>)> =
            originals.iter().map(|original| (*original, None)).collect();
        assert_eq!(scopes(&text), expected(&unscoped), "{constant}");
    }
}

#[test]
fn values_made_at_run_time_behind_a_reference_keep_their_scope() {
    assert_eq!(
        scopes("fn rest(list: &[u32]) -> &[u32] { &list[1..] }\n"),
        expected(&[("1", Some("1"))])
    );
    assert_eq!(
        scopes("fn made() -> u32 { measure(&plain(5)) }\n"),
        expected(&[("5", Some("5"))])
    );
    assert_eq!(
        scopes("fn built() -> u32 { measure(&Wrapper::new(5)) }\n"),
        expected(&[("5", Some("5"))])
    );
    assert_eq!(
        scopes("fn least(left: u32, right: u32) -> u32 { measure(&left.min(right)) }\n"),
        expected(&[("min", Some("left.min(right)"))])
    );
}

#[test]
fn constant_collections_used_as_receivers_have_no_scope() {
    assert_eq!(
        scopes("fn first() -> Option<&'static u32> { [1, 2].iter().next() }\n"),
        expected(&[("1", None), ("2", None)])
    );
    assert_eq!(
        scopes("fn held() -> Option<&'static u32> { Some(5).as_ref() }\n"),
        expected(&[("Some(5)", None), ("5", None)])
    );
    assert_eq!(
        scopes("fn second() -> u32 { [1, 2][1] }\n"),
        expected(&[("1", None), ("2", None), ("1", Some("1"))])
    );
}

#[test]
fn single_constants_used_as_receivers_keep_their_scope() {
    assert_eq!(
        scopes("fn text() -> String { \"abc\".to_string() }\n"),
        expected(&[("abc", Some("\"abc\""))])
    );
    assert_eq!(
        scopes("fn larger(other: u32) -> u32 { 5.max(other) }\n"),
        expected(&[("5", Some("5")), ("max", Some("5.max(other)"))])
    );
    assert_eq!(
        scopes("fn square() -> u32 { (1 + 2).pow(2) }\n"),
        expected(&[
            ("1", Some("1")),
            ("+", Some("1 + 2")),
            ("2", Some("2")),
            ("2", Some("2")),
        ])
    );
}

#[test]
fn some_holding_a_borrowed_temporary_has_no_scope() {
    for argument in [
        "&name.to_lowercase()",
        "name.to_lowercase().as_str()",
        "name.trim().to_string()",
        "&[name]",
        "match name.take() { Some(value) => value, None => other }",
        "make().field",
    ] {
        let text = format!("fn pass() {{ consume(Some({argument})); }}\n");
        assert_eq!(scopes(&text)[0].1, None, "{argument}");
    }
}

#[test]
fn some_holding_places_and_owned_values_keeps_its_scope() {
    for argument in [
        "name",
        "&name",
        "&mut *name",
        "&self.names[index]",
        "name.as_str()",
        "self.name.clone()",
        "(left.as_str(), right.as_str())",
        "make(&name, index)",
        "Wrapper { name }",
        "format!(\"{name}\")",
        "\"abc\".to_string()",
        "&0",
        "move || name.to_lowercase().len()",
        "match name { Some(value) => value, None => other }",
    ] {
        let text = format!("fn pass() {{ consume(Some({argument})); }}\n");
        let call = format!("Some({argument})");
        assert_eq!(scopes(&text)[0], (call.clone(), Some(call)), "{argument}");
    }
}

#[test]
fn min_and_max_holding_a_borrowed_temporary_have_no_scope() {
    assert_eq!(
        scopes("fn least() -> u32 { *numbers().iter().min().unwrap() }\n"),
        expected(&[("min", None)])
    );
    assert_eq!(
        scopes(
            "fn longest(left: &str, right: &String) -> usize { left.len().max(right.trim().len()) }\n"
        ),
        expected(&[("max", None)])
    );
    assert_eq!(
        scopes("fn least(list: &[u32]) -> u32 { *list.iter().min().unwrap() }\n"),
        expected(&[("min", Some("list.iter().min()"))])
    );
    assert_eq!(
        scopes("fn least(left: u32, right: u32) -> u32 { (left + 1).min(spread(right)) }\n"),
        expected(&[
            ("+", Some("left + 1")),
            ("1", Some("1")),
            ("min", Some("(left + 1).min(spread(right))")),
        ])
    );
}

#[test]
fn operators_whose_left_side_opens_with_a_block_have_no_scope() {
    assert_eq!(
        scopes(
            "fn zero(pid: i32) -> bool { let signalled = unsafe { kill(pid) } == 0; signalled }\n"
        ),
        expected(&[("==", None), ("0", Some("0"))])
    );
    assert_eq!(
        scopes("fn pick(flag: bool) -> u8 { let total = if flag { 1 } else { 2 } + 3; total }\n"),
        expected(&[
            ("1", Some("1")),
            ("2", Some("2")),
            ("+", None),
            ("3", Some("3")),
        ])
    );
    assert_eq!(
        scopes("fn same(other: Vec<u8>) -> bool { let same = vec! { 1 } == other; same }\n"),
        expected(&[("1", None), ("==", None)])
    );
    assert_eq!(
        scopes("fn zero(pid: i32) -> bool { (unsafe { kill(pid) }) == 0 }\n"),
        expected(&[
            ("==", Some("(unsafe { kill(pid) }) == 0")),
            ("0", Some("0"))
        ])
    );
    assert_eq!(
        scopes("fn same(other: Vec<u8>) -> bool { vec![1] == other }\n"),
        expected(&[("1", None), ("==", Some("vec![1] == other"))])
    );
    assert_eq!(
        scopes("fn low(flag: u8) -> u8 { let low = match flag { _ => flag }.min(3); low }\n"),
        expected(&[
            ("min", Some("match flag { _ => flag }.min(3)")),
            ("3", Some("3"))
        ])
    );
}

#[test]
fn string_concatenation_has_no_scope() {
    assert_eq!(
        scopes("fn join(name: String, rest: String) -> String { name + \"cd\" + &rest }\n"),
        expected(&[("+", None), ("cd", Some("\"cd\"")), ("+", None)])
    );
    assert_eq!(
        scopes("fn gap(left: u8, right: u8) -> u8 { left - &right }\n"),
        expected(&[("-", Some("left - &right"))])
    );
    assert_eq!(
        scopes("fn sum(left: u8, right: u8) -> u8 { left + right }\n"),
        expected(&[("+", Some("left + right"))])
    );
}

#[test]
fn switched_wraps_one_site() {
    let text = "fn check(left: u8, right: u8) -> bool { left >= right }\n";
    let found = rust(text);
    let (output, numbers) = switched(text, &[(17, &found[0])]);
    assert_eq!(
        output,
        "fn check(left: u8, right: u8) -> bool { (if ::std::env::var(\"DET_BUG\").is_ok_and(|bug| bug == \"17\") { left > right } else { left >= right }) }\n"
    );
    assert_eq!(numbers, vec![17]);
}

#[test]
fn switched_wraps_sites_side_by_side() {
    let text = "fn check(left: u8, right: u8) -> bool {\n    let low = left < 4;\n    low || right > 6\n}\n";
    let found = rust(text);
    let (output, numbers) = switched(text, &numbered(&found));
    let four = wrapped(2, "5", "4");
    let low = wrapped(1, &format!("left <= {four}"), &format!("left < {four}"));
    let six = wrapped(5, "7", "6");
    let high = wrapped(4, &format!("right >= {six}"), &format!("right > {six}"));
    let either = wrapped(3, &format!("low && {high}"), &format!("low || {high}"));
    assert_eq!(
        output,
        format!(
            "fn check(left: u8, right: u8) -> bool {{\n    let low = {low};\n    {either}\n}}\n"
        )
    );
    assert_eq!(numbers, vec![1, 2, 3, 4, 5]);
}

#[test]
fn switched_wraps_inner_sites_in_both_branches() {
    let text = "fn check(count: u8, ready: bool) -> bool { count >= 2 && !ready }\n";
    let found = rust(text);
    let (output, numbers) = switched(text, &numbered(&found));
    let two = wrapped(2, "3", "2");
    let compare = wrapped(1, &format!("count > {two}"), &format!("count >= {two}"));
    let negation = wrapped(4, "ready", "!ready");
    let both = wrapped(
        3,
        &format!("{compare} || {negation}"),
        &format!("{compare} && {negation}"),
    );
    assert_eq!(
        output,
        format!("fn check(count: u8, ready: bool) -> bool {{ {both} }}\n")
    );
    assert_eq!(numbers, vec![1, 2, 3, 4]);
}

#[test]
fn switched_keeps_inner_sites_only_where_the_replacement_leaves_them() {
    let text = "fn next(count: u8) -> Option<u8> { Some(count + 1) }\n";
    let found = rust(text);
    let (output, numbers) = switched(text, &numbered(&found));
    let one = wrapped(3, "2", "1");
    let sum = wrapped(2, &format!("count - {one}"), &format!("count + {one}"));
    let call = wrapped(1, "None", &format!("Some({sum})"));
    assert_eq!(
        output,
        format!("fn next(count: u8) -> Option<u8> {{ {call} }}\n")
    );
    assert_eq!(numbers, vec![1, 2, 3]);
}

#[test]
fn switched_leaves_sites_inside_three_switched_scopes() {
    let text = "fn sum(first: u8, second: u8, third: u8, fourth: u8) -> u8 { first + (second + (third + (fourth + 1))) }\n";
    let found = rust(text);
    assert_eq!(found.len(), 5);
    assert!(found.iter().all(|site| site.scope.is_some()));
    let (output, numbers) = switched(text, &numbered(&found));
    let third = wrapped(3, "third - (fourth + 1)", "third + (fourth + 1)");
    let second = wrapped(
        2,
        &format!("second - ({third})"),
        &format!("second + ({third})"),
    );
    let first = wrapped(
        1,
        &format!("first - ({second})"),
        &format!("first + ({second})"),
    );
    assert_eq!(
        output,
        format!("fn sum(first: u8, second: u8, third: u8, fourth: u8) -> u8 {{ {first} }}\n")
    );
    assert_eq!(numbers, vec![1, 2, 3]);
}

#[test]
fn the_nesting_cap_counts_only_switched_sites() {
    let text = "fn sum(first: u8, second: u8, third: u8, fourth: u8) -> u8 { first + (second + (third + (fourth + 1))) }\n";
    let found = rust(text);
    let (_, without_the_outermost) = switched(text, &numbered(&found)[1..]);
    assert_eq!(without_the_outermost, vec![2, 3, 4]);
    let mut unscoped = found[0].clone();
    unscoped.scope = None;
    assert_ne!(unscoped, found[0]);
    let mut all = numbered(&found);
    all[0] = (1, &unscoped);
    let (output, with_the_outermost_unscoped) = switched(text, &all);
    assert_eq!(with_the_outermost_unscoped, vec![2, 3, 4]);
    assert!(
        output.starts_with(
            "fn sum(first: u8, second: u8, third: u8, fourth: u8) -> u8 { first + ((if "
        )
    );
    assert!(!output.contains("bug == \"5\""));
}

#[test]
fn switched_ignores_sites_without_scope() {
    let text = "const LIMIT: usize = 3 + 4;\nfn limit() -> usize { LIMIT + 5 }\n";
    let found = rust(text);
    let (output, numbers) = switched(text, &numbered(&found));
    let five = wrapped(5, "6", "5");
    let sum = wrapped(4, &format!("LIMIT - {five}"), &format!("LIMIT + {five}"));
    assert_eq!(
        output,
        format!("const LIMIT: usize = 3 + 4;\nfn limit() -> usize {{ {sum} }}\n")
    );
    assert_eq!(numbers, vec![4, 5]);
    let python = sites(Language::Python, EVERY_PYTHON_RULE, None);
    assert_eq!(
        switched(EVERY_PYTHON_RULE, &numbered(&python)),
        (EVERY_PYTHON_RULE.to_string(), Vec::new())
    );
}

#[test]
fn switched_returns_the_numbers_in_the_given_order() {
    let text = "fn check(left: u8, right: u8) -> bool { left >= right && right > 2 }\n";
    let found = rust(text);
    let given: Vec<(u32, &Site)> = [40, 30, 20, 10].into_iter().zip(&found).collect();
    let (output, numbers) = switched(text, &given);
    assert_eq!(numbers, vec![40, 30, 20, 10]);
    assert!(output.contains("bug == \"40\") { left > right }"));
}

#[test]
fn switched_without_sites_returns_the_text() {
    assert_eq!(
        switched(EVERY_RUST_RULE, &[]),
        (EVERY_RUST_RULE.to_string(), Vec::new())
    );
}

#[test]
fn switched_program_runs_like_the_original_and_like_each_seeded_program() {
    let found = rust(PROGRAM);
    let all = numbered(&found);
    let (text, numbers) = switched(PROGRAM, &all);
    assert_eq!(numbers.len(), 23);
    let capped = all
        .iter()
        .filter(|(number, site)| site.scope.is_some() && !numbers.contains(number))
        .count();
    assert_eq!(capped, 2);
    let directory = tempfile::tempdir().unwrap();
    let original = run(&build(directory.path(), "original", PROGRAM), None);
    assert_eq!(original.0, Some(0));
    let binary = build(directory.path(), "switched", &text);
    assert_eq!(run(&binary, None), original);
    assert_eq!(run(&binary, Some("")), original);
    assert_eq!(run(&binary, Some("0")), original);
    for (number, site) in all {
        if !numbers.contains(&number) {
            continue;
        }
        let name = format!("seeded_{number}");
        let seeded_run = run(
            &build(directory.path(), &name, &seeded(PROGRAM, site)),
            None,
        );
        let change = format!("bug {number}: {} -> {}", site.original, site.changed);
        assert_ne!(seeded_run, original, "{change}");
        assert_eq!(
            run(&binary, Some(&number.to_string())),
            seeded_run,
            "{change}"
        );
    }
}

#[test]
fn switched_program_of_the_constructs_without_scope_compiles_and_runs_like_the_original() {
    let found = rust(EXCLUDED);
    let (text, numbers) = switched(EXCLUDED, &numbered(&found));
    assert!(numbers.len() > 20);
    assert!(numbers.len() < found.len());
    let directory = tempfile::tempdir().unwrap();
    let original = run(&build(directory.path(), "original", EXCLUDED), None);
    assert_eq!(original.0, Some(0));
    let binary = build(directory.path(), "switched", &text);
    assert_eq!(run(&binary, None), original);
}
