use det::mutate::{Mutant, Rules, mutants};

const SPEC: &str = concat!(
    "VARIABLES count\n",
    "Init ==\n",
    "    /\\ count = 5\n",
    "    /\\ limit = 7\n",
    "Next == count < 9\n"
);

fn show(found: Vec<Mutant>) -> Vec<String> {
    found
        .into_iter()
        .map(|mutation| {
            format!(
                "{}: {} -> {}",
                mutation.line, mutation.original, mutation.changed
            )
        })
        .collect()
}

fn on_lines(found: &[Mutant], lines: &[usize]) -> Vec<String> {
    found
        .iter()
        .filter(|mutation| lines.contains(&mutation.line))
        .map(|mutation| format!("{} -> {}", mutation.original, mutation.changed))
        .collect()
}

#[test]
fn numbers_inside_init_are_not_changed() {
    let found = mutants(".tla", SPEC, Rules::Spec, None);
    assert!(
        found
            .iter()
            .all(|mutation| !matches!(mutation.original.as_str(), "5" | "7")),
        "{:?}",
        show(found)
    );
}

#[test]
fn operators_inside_init_are_still_changed() {
    let found = mutants(".tla", SPEC, Rules::Spec, None);
    assert!(
        on_lines(&found, &[3, 4]).contains(&"= -> #".to_string()),
        "{:?}",
        show(found)
    );
}

#[test]
fn the_first_unindented_line_ends_the_init_region() {
    let found = mutants(".tla", SPEC, Rules::Spec, None);
    assert!(
        on_lines(&found, &[5]).contains(&"9 -> 10".to_string()),
        "{:?}",
        show(found)
    );
}

#[test]
fn numbers_after_the_init_region_are_changed_again() {
    let text = "Init ==\n    /\\ count = 5\nTotal == 3\n";
    let found = mutants(".tla", text, Rules::Spec, None);
    assert_eq!(on_lines(&found, &[3]).len(), 1, "{:?}", show(found));
    assert_eq!(on_lines(&found, &[2]), ["= -> #"]);
}

#[test]
fn tab_indented_lines_stay_in_the_init_region() {
    let text = "Init ==\n\t/\\ count = 5\n";
    let found = mutants(".tla", text, Rules::Spec, None);
    assert!(
        found.iter().all(|mutation| mutation.original != "5"),
        "{:?}",
        show(found)
    );
}

#[test]
fn code_rules_give_init_no_special_treatment() {
    let found = mutants(".tla", SPEC, Rules::Code, None);
    assert!(
        on_lines(&found, &[3])
            .iter()
            .any(|text| text.starts_with("5 -> ")),
        "{:?}",
        show(found)
    );
}

#[test]
fn a_line_that_does_not_start_with_init_opens_no_region() {
    let text = "  Init ==\n    /\\ count = 5\n";
    let found = mutants(".tla", text, Rules::Spec, None);
    assert!(
        on_lines(&found, &[2])
            .iter()
            .any(|text| text.starts_with("5 -> ")),
        "{:?}",
        show(found)
    );
}
