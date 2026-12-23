use det::config::parse;

const SPEC_MSG: &str = "det.toml needs a `spec` command under [check]: the model checker";

#[test]
fn missing_check_spec_is_reported_before_missing_check_test() {
    let text = "[check]\nnames = false\nparse = false\ntypes = \"ty\"\n";
    assert_eq!(parse(text).unwrap_err(), SPEC_MSG);
}

#[test]
fn missing_check_spec_beats_wrong_type_of_root_spec() {
    let text = "spec = 1\n[check]\nnames = false\nparse = false\ntest = \"t\"\ntypes = \"ty\"\n";
    assert_eq!(parse(text).unwrap_err(), SPEC_MSG);
}
