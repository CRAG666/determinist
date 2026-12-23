use det::config::parse;

const AGENT_MSG: &str = "det.toml: [agent] needs `command` and `efforts`";
const MUTATION_MSG: &str = "det.toml: `mutation` is \"text\" or \"syntax\"";

#[test]
fn agent_row_is_checked_before_wrong_type_row() {
    let text = "fix = 1\n[check]\nnames = false\nparse = false\nspec = \"s\"\ntest = \"t\"\ntypes = \"ty\"\n\
                [agent]\nefforts = [\"low\"]\n";
    assert_eq!(parse(text).unwrap_err(), AGENT_MSG);
}

#[test]
fn mutation_row_is_checked_before_agent_row() {
    let text = "mutation = \"bogus\"\n[check]\nnames = false\nparse = false\nspec = \"s\"\ntest = \"t\"\ntypes = \"ty\"\n\
                [agent]\nefforts = [\"low\"]\n";
    assert_eq!(parse(text).unwrap_err(), MUTATION_MSG);
}
