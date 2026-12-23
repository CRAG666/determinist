use std::time::Duration;

use det::examples::{Example, contradictions, failures, parse};

const LIMIT: Duration = Duration::from_secs(10);

fn task(lines: &[&str]) -> String {
    lines.iter().map(|line| format!("{line}\n")).collect()
}

fn example(line: usize, command: &str, output: &str, code: i32) -> Example {
    Example {
        line,
        command: command.into(),
        output: output.into(),
        code,
    }
}

fn here() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

#[test]
fn spec_example_gives_two_examples() {
    let text = task(&[
        "```example",
        "$ printf 'a\\nb\\n'",
        "a",
        "b",
        "$ sh -c 'echo no; exit 3'",
        "no",
        "[exit 3]",
        "```",
    ]);
    assert_eq!(
        parse(&text),
        vec![
            example(2, "printf 'a\\nb\\n'", "a\nb\n", 0),
            example(5, "sh -c 'echo no; exit 3'", "no\n", 3),
        ]
    );
}

#[test]
fn command_without_output_has_empty_output() {
    let text = task(&["```example", "$ true", "```"]);
    assert_eq!(parse(&text), vec![example(2, "true", "", 0)]);
}

#[test]
fn empty_output_line_is_kept_as_a_line_break() {
    let text = task(&["```example", "$ echo", "", "```"]);
    assert_eq!(parse(&text), vec![example(2, "echo", "\n", 0)]);
}

#[test]
fn explicit_exit_zero_is_code_zero() {
    let text = task(&["```example", "$ true", "[exit 0]", "```"]);
    assert_eq!(parse(&text), vec![example(2, "true", "", 0)]);
}

#[test]
fn exit_line_takes_any_whole_number() {
    let text = task(&["```example", "$ false", "[exit 255]", "```"]);
    assert_eq!(parse(&text), vec![example(2, "false", "", 255)]);
}

#[test]
fn exit_line_must_be_exact_to_set_a_code() {
    let text = task(&["```example", "$ echo x", "[exit 3] x", "```"]);
    assert_eq!(parse(&text), vec![example(2, "echo x", "[exit 3] x\n", 0)]);
}

#[test]
fn dollar_without_space_is_output_not_a_command() {
    let text = task(&["```example", "$ echo x", "$echo y", "```"]);
    assert_eq!(parse(&text), vec![example(2, "echo x", "$echo y\n", 0)]);
}

#[test]
fn lines_before_the_first_command_are_ignored() {
    let text = task(&["```example", "noise", "$ true", "```"]);
    assert_eq!(parse(&text), vec![example(3, "true", "", 0)]);
}

#[test]
fn text_outside_blocks_is_ignored() {
    let text = task(&[
        "$ echo outside",
        "```example",
        "$ echo in",
        "```",
        "$ echo after",
    ]);
    assert_eq!(parse(&text), vec![example(3, "echo in", "", 0)]);
}

#[test]
fn blocks_with_another_word_after_the_fence_are_ignored() {
    let text = task(&[
        "```text",
        "$ echo no",
        "```",
        "```examples",
        "$ echo no",
        "```",
        "```bash",
        "$ echo no",
        "```",
    ]);
    assert_eq!(parse(&text), vec![]);
}

#[test]
fn several_blocks_give_their_examples_in_order() {
    let text = task(&[
        "Intro.",
        "```example",
        "$ echo one",
        "one",
        "```",
        "Between.",
        "```example",
        "$ echo two",
        "two",
        "```",
    ]);
    assert_eq!(
        parse(&text),
        vec![
            example(3, "echo one", "one\n", 0),
            example(8, "echo two", "two\n", 0),
        ]
    );
}

#[test]
fn no_blocks_gives_no_examples() {
    assert_eq!(parse("just prose\n$ echo no\n"), vec![]);
}

#[test]
fn contradictions_of_nothing_are_none() {
    assert_eq!(contradictions(&[]), Vec::<String>::new());
}

#[test]
fn same_command_with_same_result_is_not_a_contradiction() {
    let examples = [
        example(1, "echo a", "a\n", 0),
        example(4, "echo a", "a\n", 0),
    ];
    assert_eq!(contradictions(&examples), Vec::<String>::new());
}

#[test]
fn different_commands_never_contradict() {
    let examples = [
        example(1, "echo a", "a\n", 0),
        example(4, "echo b", "a\n", 0),
    ];
    assert_eq!(contradictions(&examples), Vec::<String>::new());
}

#[test]
fn same_command_with_different_output_contradicts() {
    let examples = [
        example(2, "echo a", "a\n", 0),
        example(5, "echo a", "b\n", 0),
    ];
    assert_eq!(
        contradictions(&examples),
        vec!["the examples at lines 2 and 5 give different results for `echo a`".to_string()]
    );
}

#[test]
fn same_command_with_different_code_contradicts() {
    let examples = [example(2, "false", "", 1), example(5, "false", "", 0)];
    assert_eq!(
        contradictions(&examples),
        vec!["the examples at lines 2 and 5 give different results for `false`".to_string()]
    );
}

#[test]
fn contradictions_are_listed_by_the_later_example() {
    let examples = [
        example(1, "echo a", "1\n", 0),
        example(3, "echo a", "2\n", 0),
        example(5, "echo a", "3\n", 0),
    ];
    assert_eq!(
        contradictions(&examples),
        vec![
            "the examples at lines 1 and 3 give different results for `echo a`".to_string(),
            "the examples at lines 1 and 5 give different results for `echo a`".to_string(),
            "the examples at lines 3 and 5 give different results for `echo a`".to_string(),
        ]
    );
}

#[test]
fn holding_example_has_no_failures() {
    let dir = here();
    let examples = [example(1, "echo a", "a\n", 0)];
    assert_eq!(failures(dir.path(), &examples, LIMIT), Vec::<String>::new());
}

#[test]
fn command_runs_in_root() {
    let dir = here();
    std::fs::write(dir.path().join("marker"), "here\n").unwrap();
    let examples = [example(1, "cat marker", "here\n", 0)];
    assert_eq!(failures(dir.path(), &examples, LIMIT), Vec::<String>::new());
}

#[test]
fn wrong_code_is_reported() {
    let dir = here();
    let examples = [example(4, "false", "", 0)];
    assert_eq!(
        failures(dir.path(), &examples, LIMIT),
        vec!["line 4: `false` exited with 1, the contract says 0".to_string()]
    );
}

#[test]
fn signal_counts_as_code_minus_one() {
    let dir = here();
    let examples = [example(1, "sh -c 'kill -9 $$'", "", 0)];
    assert_eq!(
        failures(dir.path(), &examples, LIMIT),
        vec!["line 1: `sh -c 'kill -9 $$'` exited with -1, the contract says 0".to_string()]
    );
}

#[test]
fn signal_holds_for_a_contract_of_code_minus_one() {
    let dir = here();
    let examples = [example(1, "sh -c 'kill -9 $$'", "", -1)];
    assert_eq!(failures(dir.path(), &examples, LIMIT), Vec::<String>::new());
}

#[test]
fn wrong_output_with_right_code_is_reported_with_escaped_breaks() {
    let dir = here();
    let examples = [example(2, "echo a", "b\n", 0)];
    assert_eq!(
        failures(dir.path(), &examples, LIMIT),
        vec!["line 2: `echo a` printed `a\\n`, the contract says `b\\n`".to_string()]
    );
}

#[test]
fn wrong_code_is_reported_before_wrong_output() {
    let dir = here();
    let examples = [example(1, "echo a; exit 2", "b\n", 0)];
    assert_eq!(
        failures(dir.path(), &examples, LIMIT),
        vec!["line 1: `echo a; exit 2` exited with 2, the contract says 0".to_string()]
    );
}

#[test]
fn timeout_is_reported_and_stops_the_checks_of_that_example() {
    let dir = here();
    let examples = [example(7, "sleep 5", "x\n", 3)];
    assert_eq!(
        failures(dir.path(), &examples, Duration::from_millis(100)),
        vec!["line 7: `sleep 5` did not finish".to_string()]
    );
}

#[test]
fn failures_come_in_example_order() {
    let dir = here();
    let examples = [
        example(1, "echo a", "b\n", 0),
        example(3, "echo c", "c\n", 0),
        example(5, "false", "", 0),
    ];
    assert_eq!(
        failures(dir.path(), &examples, LIMIT),
        vec![
            "line 1: `echo a` printed `a\\n`, the contract says `b\\n`".to_string(),
            "line 5: `false` exited with 1, the contract says 0".to_string(),
        ]
    );
}

#[test]
fn output_of_exactly_200_characters_is_not_cut() {
    let dir = here();
    let actual = "x".repeat(200);
    let examples = [example(1, "head -c 200 /dev/zero | tr '\\0' x", "y\n", 0)];
    assert_eq!(
        failures(dir.path(), &examples, LIMIT),
        vec![format!(
            "line 1: `head -c 200 /dev/zero | tr '\\0' x` printed `{actual}`, the contract says `y\\n`"
        )]
    );
}

#[test]
fn output_and_expected_text_are_cut_at_200_characters() {
    let dir = here();
    let actual = "x".repeat(200);
    let expected = "y".repeat(200);
    let examples = [example(
        1,
        "head -c 300 /dev/zero | tr '\\0' x",
        &expected,
        0,
    )];
    assert_eq!(
        failures(dir.path(), &examples, LIMIT),
        vec![format!(
            "line 1: `head -c 300 /dev/zero | tr '\\0' x` printed `{actual}`, the contract says `{expected}`"
        )]
    );
}
