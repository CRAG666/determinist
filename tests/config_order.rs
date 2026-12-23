use det::config::parse;

const MUTATION_MSG: &str = "det.toml: `mutation` is \"text\" or \"syntax\"";

#[test]
fn wrong_type_is_checked_after_the_mutation_row() {
    let text = "fix = 1\nmutation = \"bogus\"\n[check]\nnames = false\nparse = false\nspec = \"s\"\ntest = \"t\"\ntypes = \"ty\"\n";
    assert_eq!(parse(text).unwrap_err(), MUTATION_MSG);
}

#[test]
fn wrong_type_alone_is_still_reported() {
    let text = "fix = 1\nmutation = \"text\"\n[check]\nnames = false\nparse = false\nspec = \"s\"\ntest = \"t\"\ntypes = \"ty\"\n";
    assert_eq!(parse(text).unwrap_err(), "det.toml: fix has the wrong type");
}
