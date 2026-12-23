use det::config::memory_gb;

fn wrong_type() -> String {
    "det.toml: memory_gb has the wrong type".to_string()
}

#[test]
fn missing_limits_table_gives_six_gigabytes() {
    assert_eq!(
        memory_gb("[check]\nnames = false\nparse = false\n"),
        Ok(Some(6))
    );
}

#[test]
fn empty_text_gives_six_gigabytes() {
    assert_eq!(memory_gb(""), Ok(Some(6)));
}

#[test]
fn limits_table_without_the_key_gives_six_gigabytes() {
    assert_eq!(memory_gb("[limits]\n"), Ok(Some(6)));
}

#[test]
fn key_outside_the_limits_table_is_ignored() {
    assert_eq!(memory_gb("memory_gb = 3\n"), Ok(Some(6)));
}

#[test]
fn zero_means_no_limit() {
    assert_eq!(memory_gb("[limits]\nmemory_gb = 0\n"), Ok(None));
}

#[test]
fn one_gigabyte_is_read() {
    assert_eq!(memory_gb("[limits]\nmemory_gb = 1\n"), Ok(Some(1)));
}

#[test]
fn larger_whole_number_is_read() {
    assert_eq!(memory_gb("[limits]\nmemory_gb = 12\n"), Ok(Some(12)));
}

#[test]
fn negative_number_is_the_wrong_type() {
    assert_eq!(memory_gb("[limits]\nmemory_gb = -1\n"), Err(wrong_type()));
}

#[test]
fn fraction_is_the_wrong_type() {
    assert_eq!(memory_gb("[limits]\nmemory_gb = 1.5\n"), Err(wrong_type()));
}

#[test]
fn whole_float_is_the_wrong_type() {
    assert_eq!(memory_gb("[limits]\nmemory_gb = 2.0\n"), Err(wrong_type()));
}

#[test]
fn text_is_the_wrong_type() {
    assert_eq!(
        memory_gb("[limits]\nmemory_gb = \"4\"\n"),
        Err(wrong_type())
    );
}

#[test]
fn boolean_is_the_wrong_type() {
    assert_eq!(memory_gb("[limits]\nmemory_gb = true\n"), Err(wrong_type()));
}

#[test]
fn array_is_the_wrong_type() {
    assert_eq!(memory_gb("[limits]\nmemory_gb = []\n"), Err(wrong_type()));
}

#[test]
fn text_that_is_not_toml_is_an_error_with_the_parser_message() {
    let err = memory_gb("[limits\n").unwrap_err();
    assert!(
        err.starts_with("det.toml is not valid TOML: "),
        "got {err:?}"
    );
    assert!(err.len() > "det.toml is not valid TOML: ".len());
}
