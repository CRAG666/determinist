use det::config::parse;

const BASE: &str =
    "[check]\nnames = false\nparse = false\nspec = \"s\"\ntest = \"t\"\ntypes = \"ty\"\n";
const TEST_MSG: &str = "det.toml needs a `test` command under [check]";
const MUTATION_MSG: &str = "det.toml: `mutation` is \"text\" or \"syntax\"";

#[test]
fn missing_test_is_reported_before_wrong_type_of_tests() {
    let text = "tests = 1\n[check]\nnames = false\nparse = false\nspec = \"s\"\ntypes = \"ty\"\n";
    assert_eq!(parse(text).unwrap_err(), TEST_MSG);
}

#[test]
fn negative_limit_is_wrong_type() {
    let text = format!("{BASE}[limits]\nattempts = -1\n");
    assert_eq!(
        parse(&text).unwrap_err(),
        "det.toml: attempts has the wrong type"
    );
}

#[test]
fn largest_i64_limit_is_accepted() {
    let text = format!("{BASE}[limits]\ndisputes = 9223372036854775807\n");
    assert_eq!(
        parse(&text).unwrap().limits.disputes,
        9223372036854775807u64
    );
}

#[test]
fn non_string_glob_entry_is_wrong_type() {
    let text = format!("spec = [\"spec/*\", 1]\n{BASE}");
    assert_eq!(
        parse(&text).unwrap_err(),
        "det.toml: spec has the wrong type"
    );
}

#[test]
fn non_string_version_names_its_key() {
    let text = format!("{BASE}[versions]\n\"cargo --version\" = 1\n");
    assert_eq!(
        parse(&text).unwrap_err(),
        "det.toml: cargo --version has the wrong type"
    );
}

#[test]
fn limits_not_a_table_is_wrong_type() {
    let text = format!("limits = 1\n{BASE}");
    assert_eq!(
        parse(&text).unwrap_err(),
        "det.toml: limits has the wrong type"
    );
}

#[test]
fn non_string_mutation_is_the_mutation_row() {
    let text = format!("mutation = 1\n{BASE}");
    assert_eq!(parse(&text).unwrap_err(), MUTATION_MSG);
}

#[test]
fn agent_efforts_not_a_list_is_wrong_type() {
    let text = format!("{BASE}[agent]\ncommand = \"c\"\nefforts = \"low\"\n");
    assert_eq!(
        parse(&text).unwrap_err(),
        "det.toml: efforts has the wrong type"
    );
}

#[test]
fn check_not_a_table_needs_check_table() {
    assert_eq!(
        parse("check = 1\n").unwrap_err(),
        "det.toml needs a [check] table"
    );
}
