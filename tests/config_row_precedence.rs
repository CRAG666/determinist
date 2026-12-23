use det::config::parse;

const SPEC_MSG: &str = "det.toml needs a `spec` command under [check]: the model checker";
const TEST_MSG: &str = "det.toml needs a `test` command under [check]";
const TYPES_MSG: &str =
    "det.toml needs `types` under [check]: a strict type check command, or `false` to turn it off";

#[test]
fn missing_check_test_beats_wrong_type_of_root_spec() {
    let text = "spec = 1\n[check]\nnames = false\nparse = false\nspec = \"s\"\ntypes = \"ty\"\n";
    assert_eq!(parse(text).unwrap_err(), TEST_MSG);
}

#[test]
fn missing_check_spec_beats_wrong_type_of_offline() {
    let text =
        "offline = \"no\"\n[check]\nnames = false\nparse = false\ntest = \"t\"\ntypes = \"ty\"\n";
    assert_eq!(parse(text).unwrap_err(), SPEC_MSG);
}

#[test]
fn missing_types_beats_wrong_type_of_limits() {
    let text = "limits = 1\n[check]\nnames = false\nparse = false\nspec = \"s\"\ntest = \"t\"\n";
    assert_eq!(parse(text).unwrap_err(), TYPES_MSG);
}
