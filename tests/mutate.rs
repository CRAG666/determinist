use std::collections::BTreeSet;

use det::mutate::{Mutant, Rules, mutants, new_lines};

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

fn code(suffix: &str, text: &str) -> Vec<String> {
    show(mutants(suffix, text, Rules::Code, None))
}

fn spec(suffix: &str, text: &str) -> Vec<String> {
    show(mutants(suffix, text, Rules::Spec, None))
}

#[test]
fn triple_double_quote_block_is_skipped() {
    let text = "s = \"\"\" >= 1\nif a >= 1:\n\"\"\" + 1 >= 1\nif b >= 1:\n";
    assert_eq!(code(".py", text), ["4: >= -> >", "4: 1 -> 2"]);
}

#[test]
fn triple_single_quote_block_is_skipped() {
    let text = "x = '''\na >= 1\n'''\nb >= 1\n";
    assert_eq!(code(".py", text), ["4: >= -> >", "4: 1 -> 2"]);
}

#[test]
fn even_triple_quotes_on_one_line_open_no_block() {
    let text = "x = \"\"\"a\"\"\"\nb >= 1\n";
    assert_eq!(code(".py", text), ["2: >= -> >", "2: 1 -> 2"]);
}

#[test]
fn block_closes_on_odd_triple_quote_count() {
    let text = "s = \"\"\"\nx >= 1\n\"\"\" \"\"\" \"\"\"\ny >= 1\n";
    assert_eq!(code(".py", text), ["4: >= -> >", "4: 1 -> 2"]);
}

#[test]
fn comment_prefixed_lines_are_skipped() {
    assert!(code(".py", "# a >= 1\n    # b >= 1\n").is_empty());
    assert!(code(".rs", "// a >= 1\n  // b >= 1\n/* c >= 1\n* d >= 1\n").is_empty());
    assert!(code(".sql", "-- a >= 1\n").is_empty());
    assert!(code(".rs", "-- a >= 1\n  -- b >= 1\n").is_empty());
    assert!(code(".rs", "\\* a >= 1\n").is_empty());
    assert!(code(".ex", "@doc x >= 1\n  @moduledoc y >= 1\n").is_empty());
    assert!(code(".ml", "(* a >= 1 *)\n").is_empty());
    assert!(spec(".tla", "\\* a = 1\n").is_empty());
}

#[test]
fn star_not_first_does_not_skip_line() {
    assert_eq!(code(".rs", "a * b >= 1\n"), ["1: >= -> >", "1: 1 -> 2"]);
}

#[test]
fn wanted_limits_changes_to_given_lines() {
    let text = "if a >= 1:\nif b >= 2:\n";
    let only_two = BTreeSet::from([2usize]);
    assert_eq!(
        show(mutants(".py", text, Rules::Code, Some(&only_two))),
        ["2: >= -> >", "2: 2 -> 3"]
    );
    let none = BTreeSet::new();
    assert!(mutants(".py", text, Rules::Code, Some(&none)).is_empty());
    assert_eq!(mutants(".py", text, Rules::Code, None).len(), 4);
}

#[test]
fn hash_prefixed_line_is_skipped_in_rust() {
    assert!(code(".rs", "#[a] x >= 1\n").is_empty());
}

#[test]
fn hash_comment_after_whitespace() {
    assert_eq!(
        code(".py", "if a >= 1:  # b >= 2\n"),
        ["1: >= -> >", "1: 1 -> 2"]
    );
}

#[test]
fn hash_not_after_whitespace_is_code() {
    assert_eq!(code(".py", "y = a#b >= 1\n"), ["1: >= -> >", "1: 1 -> 2"]);
}

#[test]
fn slash_slash_is_not_a_python_comment() {
    assert_eq!(
        code(".py", "a = b // c >= 1\n"),
        ["1: >= -> >", "1: 1 -> 2"]
    );
}

#[test]
fn slash_slash_prefixed_line_is_skipped_in_python() {
    assert!(code(".py", "// a >= 1\n").is_empty());
}

#[test]
fn slash_slash_comment_in_rust() {
    assert_eq!(
        code(".rs", "let a = b >= 1; // c >= 2\n"),
        ["1: >= -> >", "1: 1 -> 2"]
    );
}

#[test]
fn hash_is_code_in_rust() {
    assert_eq!(
        code(".rs", "x >= 1 # y >= 2\n"),
        ["1: >= -> >", "1: >= -> >", "1: 1 -> 2", "1: 2 -> 3"]
    );
}

#[test]
fn double_dash_comment_in_sql() {
    assert_eq!(
        code(".sql", "WHERE n >= 1 -- n >= 2\n"),
        ["1: >= -> >", "1: 1 -> 2"]
    );
}

#[test]
fn backslash_star_comment_in_tla() {
    assert_eq!(
        spec(".tla", "a = 1 \\* b = 2\n"),
        ["1: = -> #", "1: 1 -> 2"]
    );
    assert_eq!(
        code(".tla", "x + 1 \\* y + 2\n"),
        ["1: + -> -", "1: 1 -> 2"]
    );
}

#[test]
fn slash_slash_is_code_in_tla() {
    assert_eq!(code(".tla", "a // b >= 1\n"), ["1: >= -> >", "1: 1 -> 2"]);
}

#[test]
fn unknown_suffix_uses_all_markers() {
    for marker in ["#", "//", "--", "\\*"] {
        assert_eq!(
            code(".xyz", &format!("a >= 1 {marker} b >= 2\n")),
            ["1: >= -> >", "1: 1 -> 2"],
            "marker {marker}"
        );
    }
}

#[test]
fn each_suffix_has_its_own_comment_markers() {
    let rows: [(&[&str], &[&str]); 5] = [
        (
            &["#"],
            &[
                ".py", ".ex", ".exs", ".rb", ".sh", ".pl", ".r", ".jl", ".yml", ".toml",
            ],
        ),
        (&["#", "//"], &[".php"]),
        (
            &["//"],
            &[
                ".js", ".jsx", ".ts", ".tsx", ".go", ".rs", ".c", ".h", ".cc", ".cpp", ".hpp",
                ".java", ".cs", ".dart", ".kt", ".swift", ".scala", ".zig",
            ],
        ),
        (&["--"], &[".sql", ".lua", ".hs", ".elm"]),
        (&["\\*"], &[".tla"]),
    ];
    for (markers, suffixes) in rows {
        for &suffix in suffixes {
            for probe in ["#", "//", "--", "\\*"] {
                let found = code(suffix, &format!("x >= 1 {probe} y >= 2\n"));
                if markers.contains(&probe) {
                    assert_eq!(found, ["1: >= -> >", "1: 1 -> 2"], "{suffix} {probe}");
                } else {
                    assert_eq!(found.len(), 4, "{suffix} {probe}");
                }
            }
        }
    }
}

#[test]
fn comment_marker_inside_string_does_not_start_comment() {
    assert_eq!(
        code(".py", r##"x = "a # b >= 1" + 2"##),
        ["1: + -> -", "1: 2 -> 3"]
    );
}

#[test]
fn string_contents_are_not_changed() {
    assert_eq!(
        code(".py", r##"x = "a >= 1" + 'b'"##),
        ["1: + -> -", "1: 'b' -> 'b_'"]
    );
}

#[test]
fn escaped_quote_does_not_close_string() {
    assert_eq!(
        code(".py", r##"x = "a\"b >= 1" + 2"##),
        ["1: + -> -", "1: 2 -> 3"]
    );
}

#[test]
fn string_with_backslash_gets_no_suffix() {
    assert!(code(".py", r##"x = "a\b""##).is_empty());
}

#[test]
fn string_rule_rejects_space_quote_and_backslash() {
    assert_eq!(
        code(".py", r##"x = "a b" + "c'd" + 'e"f'"##),
        ["1: + -> -", "1: + -> -"]
    );
}

#[test]
fn string_in_comment_gets_no_suffix() {
    assert_eq!(code(".py", r##"x = 1  # "no_copies""##), ["1: 1 -> 2"]);
}

#[test]
fn string_in_code_gets_underscore() {
    assert_eq!(
        code(".py", r##"x = "no_copies""##),
        [r##"1: "no_copies" -> "no_copies_""##]
    );
}

#[test]
fn spec_example_string_and_operator() {
    assert_eq!(
        code(".py", r##"x = "a b" + 'ok'  # n == 1"##),
        ["1: + -> -", "1: 'ok' -> 'ok_'"]
    );
}

#[test]
fn operator_swaps() {
    let cases = [
        ("a >= b", ">=", ">"),
        ("a <= b", "<=", "<"),
        ("a > b", ">", ">="),
        ("a < b", "<", "<="),
        ("a == b", "==", "!="),
        ("a != b", "!=", "=="),
        ("a + b", "+", "-"),
        ("a - b", "-", "+"),
        ("a and b", "and", "or"),
        ("a or b", "or", "and"),
        ("a && b", "&&", "||"),
        ("a || b", "||", "&&"),
    ];
    for (line, original, changed) in cases {
        assert_eq!(
            code(".py", line),
            vec![format!("1: {original} -> {changed}")],
            "line {line}"
        );
    }
}

#[test]
fn operators_need_spaces_on_both_sides() {
    assert!(code(".py", "a>=b\n").is_empty());
    assert!(code(".py", "a and_b\n").is_empty());
}

#[test]
fn not_is_removed() {
    let found = mutants(".py", "x = not y\n", Rules::Code, None);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].original, "not");
    assert!(found[0].changed.is_empty());
    assert_eq!(found[0].text, "x = y\n");
}

#[test]
fn not_inside_word_is_kept() {
    assert!(code(".py", "x = nothing\n").is_empty());
    assert!(code(".py", "x = knot y\n").is_empty());
}

#[test]
fn code_rules_do_not_include_equals() {
    assert!(code(".tla", "a = b\n").is_empty());
}

#[test]
fn digit_run_plus_one() {
    assert_eq!(code(".py", "x = 9\n"), ["1: 9 -> 10"]);
    assert_eq!(code(".py", "x = 10\n"), ["1: 10 -> 11"]);
    assert_eq!(code(".py", "f(1, 2)\n"), ["1: 1 -> 2", "1: 2 -> 3"]);
}

#[test]
fn digit_run_not_preceded_by_word_char() {
    assert!(code(".py", "x = a1\n").is_empty());
    assert!(code(".py", "x = _1\n").is_empty());
    assert!(code(".py", "x = b.1\n").is_empty());
    assert!(code(".py", "x = &1\n").is_empty());
    assert!(code(".py", "x = a/1\n").is_empty());
    assert!(code(".py", "x = a12\n").is_empty());
}

#[test]
fn digit_run_not_followed_by_word_char_or_dot() {
    assert!(code(".py", "x = 1a\n").is_empty());
    assert!(code(".py", "x = 1_\n").is_empty());
    assert!(code(".py", "x = 1.5\n").is_empty());
}

#[test]
fn digit_run_preceded_by_space_or_bracket_is_changed() {
    assert_eq!(code(".py", "x = a[0]\n"), ["1: 0 -> 1"]);
    assert_eq!(code(".py", "x = (1)\n"), ["1: 1 -> 2"]);
}

#[test]
fn atom_gets_underscore() {
    assert_eq!(code(".py", "x = :ok\n"), ["1: :ok -> :ok_"]);
    assert_eq!(code(".py", "x = :_a1\n"), ["1: :_a1 -> :_a1_"]);
}

#[test]
fn atom_needs_lowercase_start() {
    assert!(code(".py", "x = :Ok\n").is_empty());
}

#[test]
fn atom_not_preceded_by_word_char_colon_or_ampersand() {
    assert!(code(".py", "x = a:ok\n").is_empty());
    assert!(code(".py", "x = _:ok\n").is_empty());
    assert!(code(".py", "x = &:ok\n").is_empty());
    assert!(code(".py", "x = ::ok\n").is_empty());
    assert_eq!(code(".py", "x = 1:ok\n"), ["1: 1 -> 2"]);
}

#[test]
fn spec_operator_swaps() {
    let cases = [
        ("a >= b", ">=", ">"),
        ("a <= b", "<=", "<"),
        ("a > b", ">", ">="),
        ("a < b", "<", "<="),
        ("a = b", "=", "#"),
        ("a # b", "#", "="),
        ("a + b", "+", "-"),
        ("a - b", "-", "+"),
        ("x \\in S", "\\in", "\\notin"),
        ("x \\notin S", "\\notin", "\\in"),
    ];
    for (line, original, changed) in cases {
        assert_eq!(
            spec(".tla", line),
            vec![format!("1: {original} -> {changed}")],
            "line {line}"
        );
    }
}

#[test]
fn spec_rules_exclude_code_operators() {
    assert!(spec(".tla", "a and b\n").is_empty());
    assert!(spec(".tla", "a == b\n").is_empty());
}

#[test]
fn spec_junction_swaps_after_non_blank() {
    assert_eq!(
        spec(".tla", "x = a /\\ b\n"),
        ["1: = -> #", "1: /\\ -> \\/"]
    );
    assert_eq!(spec(".tla", "a \\/ b\n"), ["1: \\/ -> /\\"]);
}

#[test]
fn spec_junction_at_line_start_is_left_alone() {
    assert!(spec(".tla", "  /\\ a\n").is_empty());
    assert!(spec(".tla", "/\\ a\n").is_empty());
}

#[test]
fn spec_junction_in_comment_is_left_alone() {
    assert_eq!(spec(".tla", "a /\\ b \\* c /\\ d\n"), ["1: /\\ -> \\/"]);
}

#[test]
fn spec_digits_follow_digit_rule() {
    assert_eq!(spec(".tla", "x = 1..3\n"), ["1: = -> #"]);
    assert_eq!(
        spec(".tla", "x \\in {1, 2}\n"),
        ["1: \\in -> \\notin", "1: 1 -> 2", "1: 2 -> 3"]
    );
}

#[test]
fn rule_order_puts_operators_before_digits() {
    assert_eq!(
        code(".py", "x = 1 + 2\n"),
        ["1: + -> -", "1: 1 -> 2", "1: 2 -> 3"]
    );
}

#[test]
fn lines_are_reported_top_to_bottom() {
    assert_eq!(
        code(".py", "a >= 1\n# b >= 1\nc + 1\n"),
        ["1: >= -> >", "1: 1 -> 2", "3: + -> -", "3: 1 -> 2"]
    );
}

#[test]
fn spec_example_condition() {
    assert_eq!(
        code(".py", "if copies >= 2:\n"),
        ["1: >= -> >", "1: 2 -> 3"]
    );
}

#[test]
fn spec_example_identifier_digits() {
    assert_eq!(
        code(".py", "return v1.2 + a[0]\n"),
        ["1: + -> -", "1: 0 -> 1"]
    );
}

#[test]
fn mutant_text_is_whole_file_with_one_change() {
    let found = mutants(".py", "a = 1\nif b >= 2:\n", Rules::Code, None);
    assert_eq!(
        found[0],
        Mutant {
            line: 1,
            original: "1".to_string(),
            changed: "2".to_string(),
            text: "a = 2\nif b >= 2:\n".to_string(),
        }
    );
}

#[test]
fn new_lines_without_original_marks_every_line() {
    assert_eq!(new_lines(None, "a\nb\n"), BTreeSet::from([1, 2]));
    assert_eq!(new_lines(None, ""), BTreeSet::new());
}

#[test]
fn new_lines_unchanged_text_marks_nothing() {
    assert_eq!(new_lines(Some("a\nb\n"), "a\nb\n"), BTreeSet::new());
}

#[test]
fn new_lines_inserted_line() {
    assert_eq!(new_lines(Some("a\nc\n"), "a\nb\nc\n"), BTreeSet::from([2]));
}

#[test]
fn new_lines_replaced_line_marks_new_side() {
    assert_eq!(
        new_lines(Some("a\nb\nc\n"), "a\nX\nc\n"),
        BTreeSet::from([2])
    );
}

#[test]
fn new_lines_removed_line_marks_nothing() {
    assert_eq!(new_lines(Some("a\nb\nc\n"), "a\nc\n"), BTreeSet::new());
}

#[test]
fn new_lines_last_line_without_newline() {
    assert_eq!(new_lines(Some("a\n"), "a\nb"), BTreeSet::from([2]));
}

#[test]
fn new_lines_prepended_line() {
    assert_eq!(new_lines(Some("b\n"), "a\nb\n"), BTreeSet::from([1]));
}
