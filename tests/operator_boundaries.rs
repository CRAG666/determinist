use std::fs;

use det::commands::{Output, command};
use det::config::parse;
use tempfile::{TempDir, tempdir};

const CONFIG: &str = "spec = [\"spec/*\"]\ntests = [\"tests/*\"]\nsrc = [\"src/*\"]\n\
     [check]\nnames = false\nparse = false\nspec = \"true\"\ntest = \"true\"\ntypes = false\n";

const USAGE_SPENT: &str = "[det] usage: det spent TOKENS USD [NOTE]\n";

fn plain() -> TempDir {
    let directory = tempdir().unwrap();
    fs::write(directory.path().join("det.toml"), CONFIG).unwrap();
    directory
}

#[test]
fn spent_refuses_a_usd_amount_that_is_not_a_decimal_number() {
    let config = parse(CONFIG).unwrap();
    for argument in ["120 nan", "120 NaN", "120 inf", "120 infinity"] {
        let directory = plain();
        let out = command(directory.path(), &config, "spent", Some(argument), false);
        assert_eq!(
            out,
            Output {
                code: 1,
                stdout: String::new(),
                stderr: USAGE_SPENT.to_string(),
            },
            "{argument:?}"
        );
        assert!(!directory.path().join(".det").join("log.jsonl").exists());
    }
}
