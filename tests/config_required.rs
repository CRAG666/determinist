use det::config::parse;

const NAMES_MESSAGE: &str = "det.toml needs `names` under [check]: a lint command that refuses short and abbreviated names, or `false` to turn it off";
const TYPES_MESSAGE: &str =
    "det.toml needs `types` under [check]: a strict type check command, or `false` to turn it off";

fn with_check(top: &str, check: &str) -> String {
    format!("{top}\n[check]\nspec = \"true\"\ntest = \"true\"\n{check}\n")
}

fn with_src(suffix: &str, check: &str) -> String {
    with_check(&format!("src = [\"src/*{suffix}\"]"), check)
}

fn error_of(text: &str) -> String {
    parse(text).unwrap_err()
}

#[test]
fn missing_names_is_refused() {
    assert_eq!(error_of(&with_check("", "types = false")), NAMES_MESSAGE);
}

#[test]
fn names_set_to_true_is_refused() {
    assert_eq!(
        error_of(&with_check("", "types = false\nnames = true")),
        NAMES_MESSAGE
    );
}

#[test]
fn names_set_to_a_number_is_refused() {
    assert_eq!(
        error_of(&with_check("", "types = false\nnames = 1")),
        NAMES_MESSAGE
    );
}

#[test]
fn names_false_is_accepted_and_is_not_a_check() {
    let config = parse(&with_check("", "types = false\nnames = false")).unwrap();
    assert_eq!(config.check("names"), None);
    assert_eq!(
        config.checks,
        vec![
            ("spec".to_string(), "true".to_string()),
            ("test".to_string(), "true".to_string())
        ]
    );
}

#[test]
fn names_command_is_accepted_and_is_a_check() {
    let config = parse(&with_check("", "types = false\nnames = \"lint names\"")).unwrap();
    assert_eq!(config.check("names"), Some("lint names"));
}

#[test]
fn types_is_checked_before_names() {
    assert_eq!(error_of(&with_check("", "")), TYPES_MESSAGE);
}

#[test]
fn types_error_ends_with_the_hint_for_python() {
    assert_eq!(
        error_of(&with_src(".py", "")),
        format!(
            "{TYPES_MESSAGE}. For Python the usual one is `basedpyright` in strict mode, or `mypy --strict`"
        )
    );
}

#[test]
fn types_error_ends_with_the_hint_for_typescript() {
    assert_eq!(
        error_of(&with_src(".ts", "")),
        format!("{TYPES_MESSAGE}. For TypeScript the usual one is `tsc --noEmit --strict`")
    );
}

#[test]
fn types_error_ends_with_the_hint_for_rust() {
    assert_eq!(
        error_of(&with_src(".rs", "")),
        format!("{TYPES_MESSAGE}. For Rust the usual one is `cargo check --all-targets`")
    );
}

#[test]
fn types_error_ends_with_the_hint_for_go() {
    assert_eq!(
        error_of(&with_src(".go", "")),
        format!("{TYPES_MESSAGE}. For Go the usual one is `go vet ./...`")
    );
}

#[test]
fn types_error_ends_with_the_hint_for_elixir() {
    assert_eq!(
        error_of(&with_src(".ex", "")),
        format!("{TYPES_MESSAGE}. For Elixir the usual one is `mix dialyzer`")
    );
}

#[test]
fn names_error_ends_with_the_hint_for_python() {
    assert_eq!(
        error_of(&with_src(".py", "types = false")),
        format!(
            "{NAMES_MESSAGE}. For Python the usual one is `pylint --disable=all --enable=invalid-name,disallowed-name` with a minimum length in its name patterns"
        )
    );
}

#[test]
fn names_error_ends_with_the_hint_for_typescript() {
    assert_eq!(
        error_of(&with_src(".ts", "types = false")),
        format!(
            "{NAMES_MESSAGE}. For TypeScript the usual one is `eslint` with the rules `id-length` and `id-denylist`"
        )
    );
}

#[test]
fn names_error_ends_with_the_hint_for_rust() {
    assert_eq!(
        error_of(&with_src(".rs", "types = false")),
        format!(
            "{NAMES_MESSAGE}. For Rust the usual one is `cargo clippy -- -D clippy::min_ident_chars -D clippy::disallowed_names` with a clippy.toml"
        )
    );
}

#[test]
fn names_error_ends_with_the_hint_for_go() {
    assert_eq!(
        error_of(&with_src(".go", "types = false")),
        format!("{NAMES_MESSAGE}. For Go the usual one is `revive` with the rule `var-naming`")
    );
}

#[test]
fn names_error_ends_with_the_hint_for_elixir() {
    assert_eq!(
        error_of(&with_src(".ex", "types = false")),
        format!("{NAMES_MESSAGE}. For Elixir the usual one is `mix credo --strict`")
    );
}

#[test]
fn unknown_suffix_gets_no_hint() {
    assert_eq!(error_of(&with_src(".zig", "")), TYPES_MESSAGE);
    assert_eq!(error_of(&with_src(".zig", "types = false")), NAMES_MESSAGE);
}

fn base(top: &str) -> String {
    with_check(top, "types = false\nnames = false")
}

#[test]
fn constants_default_to_empty() {
    assert!(parse(&base("")).unwrap().constants.is_empty());
}

#[test]
fn constants_globs_are_read() {
    let config = parse(&base(
        "constants = [\"src/constants.rs\", \"src/limits/*.rs\"]",
    ))
    .unwrap();
    assert_eq!(config.constants, ["src/constants.rs", "src/limits/*.rs"]);
}

#[test]
fn constants_of_the_wrong_type_are_refused() {
    assert_eq!(
        error_of(&base("constants = \"src/constants.rs\"")),
        "det.toml: constants has the wrong type"
    );
    assert_eq!(
        error_of(&base("constants = [1]")),
        "det.toml: constants has the wrong type"
    );
}

#[test]
fn compile_once_defaults_to_true_and_can_be_turned_off() {
    assert!(parse(&base("")).unwrap().compile_once);
    assert!(!parse(&base("compile_once = false")).unwrap().compile_once);
}

#[test]
fn mutation_defaults_to_the_syntax_rules() {
    assert!(parse(&base("")).unwrap().syntax_mutation);
    assert!(
        parse(&base("mutation = \"syntax\""))
            .unwrap()
            .syntax_mutation
    );
}

#[test]
fn mutation_text_turns_the_syntax_rules_off() {
    assert!(!parse(&base("mutation = \"text\"")).unwrap().syntax_mutation);
}

#[test]
fn session_and_objection_limits_have_defaults() {
    let limits = parse(&base("")).unwrap().limits;
    assert_eq!(limits.sessions, 10);
    assert_eq!(limits.objections, 3);
}

#[test]
fn session_and_objection_limits_can_be_set() {
    let text = format!("{}\n[limits]\nsessions = 4\nobjections = 7\n", base(""));
    let limits = parse(&text).unwrap().limits;
    assert_eq!(limits.sessions, 4);
    assert_eq!(limits.objections, 7);
}

#[test]
fn extra_checks_leave_out_names_and_parse() {
    let text = with_check(
        "",
        "types = \"check types\"\nnames = \"lint names\"\nparse = \"check parse\"\nlicence = \"check licence\"",
    );
    let config = parse(&text).unwrap();
    assert_eq!(config.check("names"), Some("lint names"));
    assert_eq!(config.check("parse"), Some("check parse"));
    assert_eq!(config.extra_checks(), ["licence"]);
}
