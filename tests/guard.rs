use det::files::Kind;
use det::guard::{Edit, denial, proposed};
use det::state::{Phase, State};

const DISPUTE: &str = ". If the test is wrong, run `det dispute \"<test>: <why>\"`";
const BUDGET: &str = "attempt budget spent: stop trying changes. Record the cause with `det hypothesis \"...\"` or stop and report";

fn state(phase: Phase, budget: u32) -> State {
    State {
        phase,
        budget,
        allowance: 2,
        disputed: false,
    }
}

fn edit(kind: Option<Kind>, name: &str, phase: Phase, budget: u32) -> Edit<'_> {
    Edit {
        kind,
        name,
        state: state(phase, budget),
        lines_after: 0,
        step_lines: 10,
    }
}

#[test]
fn edit_is_clone_and_debug() {
    let candidate = edit(Some(Kind::Src), "lib.rs", Phase::Green, 3);
    let copy = candidate.clone();
    assert_eq!(copy.name, "lib.rs");
    assert!(format!("{copy:?}").contains("lib.rs"));
}

// Rule 1: no glob matches.
#[test]
fn unmatched_file_is_refused_in_every_phase() {
    for phase in [Phase::Spec, Phase::Red, Phase::Green, Phase::Refactor] {
        assert_eq!(
            denial(&edit(None, "notes.txt", phase, 3)).as_deref(),
            Some(
                "notes.txt matches no glob in det.toml and cannot be edited: a person lists it under spec, tests, src or free"
            ),
            "{phase:?}"
        );
    }
}

#[test]
fn unmatched_file_is_refused_before_budget_check() {
    assert!(denial(&edit(None, "notes.txt", Phase::Green, 0)).is_some());
    assert_eq!(
        denial(&edit(None, "notes.txt", Phase::Green, 0)).as_deref(),
        Some(
            "notes.txt matches no glob in det.toml and cannot be edited: a person lists it under spec, tests, src or free"
        )
    );
}

// Rule 2: free files are always allowed.
#[test]
fn free_files_are_allowed_in_every_phase() {
    for phase in [Phase::Spec, Phase::Red, Phase::Green, Phase::Refactor] {
        assert_eq!(denial(&edit(Some(Kind::Free), "README.md", phase, 3)), None);
    }
}

#[test]
fn free_files_are_allowed_with_no_budget_and_over_the_limit() {
    let candidate = Edit {
        lines_after: 11,
        ..edit(Some(Kind::Free), "README.md", Phase::Green, 0)
    };
    assert_eq!(denial(&candidate), None);
}

// Rule 3: det's own rules files.
#[test]
fn rules_files_are_refused_in_every_phase() {
    for phase in [Phase::Spec, Phase::Red, Phase::Green, Phase::Refactor] {
        assert_eq!(
            denial(&edit(Some(Kind::Rules), "det.toml", phase, 3)).as_deref(),
            Some("det rules cannot be edited"),
            "{phase:?}"
        );
    }
}

#[test]
fn rules_refusal_wins_over_budget() {
    assert_eq!(
        denial(&edit(Some(Kind::Rules), "det.toml", Phase::Green, 0)).as_deref(),
        Some("det rules cannot be edited")
    );
}

// Rule 4: kind must be editable in the phase.
#[test]
fn spec_files_only_editable_in_spec_phase() {
    assert_eq!(
        denial(&edit(Some(Kind::Spec), "spec.md", Phase::Spec, 3)),
        None
    );
    for (phase, kinds) in [
        (Phase::Red, "tests"),
        (Phase::Green, "src"),
        (Phase::Refactor, "src or tests"),
    ] {
        assert_eq!(
            denial(&edit(Some(Kind::Spec), "spec.md", phase, 3)).as_deref(),
            Some(
                format!(
                    "{} phase: only {kinds} can be edited, and spec.md is spec",
                    phase.name()
                )
                .as_str()
            ),
            "{phase:?}"
        );
    }
}

#[test]
fn src_files_are_refused_in_spec_and_red() {
    for phase in [Phase::Spec, Phase::Red] {
        let want = match phase {
            Phase::Spec => "spec phase: only spec can be edited, and lib.rs is src",
            _ => "red phase: only tests can be edited, and lib.rs is src",
        };
        assert_eq!(
            denial(&edit(Some(Kind::Src), "lib.rs", phase, 3)).as_deref(),
            Some(want)
        );
    }
}

#[test]
fn src_files_are_allowed_in_green_and_refactor() {
    assert_eq!(
        denial(&edit(Some(Kind::Src), "lib.rs", Phase::Green, 3)),
        None
    );
    assert_eq!(
        denial(&edit(Some(Kind::Src), "lib.rs", Phase::Refactor, 3)),
        None
    );
}

#[test]
fn test_files_are_allowed_in_red_and_refactor() {
    assert_eq!(
        denial(&edit(Some(Kind::Tests), "a.rs", Phase::Red, 3)),
        None
    );
    assert_eq!(
        denial(&edit(Some(Kind::Tests), "a.rs", Phase::Refactor, 3)),
        None
    );
}

#[test]
fn test_files_are_refused_in_spec_phase_without_dispute_hint() {
    assert_eq!(
        denial(&edit(Some(Kind::Tests), "a.rs", Phase::Spec, 3)).as_deref(),
        Some("spec phase: only spec can be edited, and a.rs is tests")
    );
}

#[test]
fn test_file_refusal_in_red_has_no_dispute_hint() {
    assert_eq!(
        denial(&edit(Some(Kind::Src), "lib.rs", Phase::Red, 3)).as_deref(),
        Some("red phase: only tests can be edited, and lib.rs is src")
    );
}

#[test]
fn test_file_refusal_in_green_has_dispute_hint() {
    assert_eq!(
        denial(&edit(Some(Kind::Tests), "a.rs", Phase::Green, 3)).as_deref(),
        Some(format!("green phase: only src can be edited, and a.rs is tests{DISPUTE}").as_str())
    );
}

#[test]
fn spec_file_refusal_in_green_has_no_dispute_hint() {
    assert_eq!(
        denial(&edit(Some(Kind::Spec), "spec.md", Phase::Green, 3)).as_deref(),
        Some("green phase: only src can be edited, and spec.md is spec")
    );
}

#[test]
fn refactor_refusal_names_src_or_tests() {
    assert_eq!(
        denial(&edit(Some(Kind::Spec), "spec.md", Phase::Refactor, 3)).as_deref(),
        Some("refactor phase: only src or tests can be edited, and spec.md is spec")
    );
}

// Rule 5: no attempts left.
#[test]
fn zero_budget_refuses_an_allowed_edit() {
    assert_eq!(
        denial(&edit(Some(Kind::Src), "lib.rs", Phase::Green, 0)).as_deref(),
        Some(BUDGET)
    );
    assert_eq!(
        denial(&edit(Some(Kind::Tests), "a.rs", Phase::Red, 0)).as_deref(),
        Some(BUDGET)
    );
    assert_eq!(
        denial(&edit(Some(Kind::Spec), "spec.md", Phase::Spec, 0)).as_deref(),
        Some(BUDGET)
    );
}

#[test]
fn one_budget_left_allows_an_allowed_edit() {
    assert_eq!(
        denial(&edit(Some(Kind::Src), "lib.rs", Phase::Green, 1)),
        None
    );
}

// Order: rule 4 before rule 5.
#[test]
fn phase_refusal_comes_before_budget_refusal() {
    assert_eq!(
        denial(&edit(Some(Kind::Src), "lib.rs", Phase::Red, 0)).as_deref(),
        Some("red phase: only tests can be edited, and lib.rs is src")
    );
    assert_eq!(
        denial(&edit(Some(Kind::Tests), "a.rs", Phase::Green, 0)).as_deref(),
        Some(format!("green phase: only src can be edited, and a.rs is tests{DISPUTE}").as_str())
    );
}

// Rule 6: line limit, green only.
#[test]
fn green_edit_at_the_line_limit_is_allowed() {
    let candidate = Edit {
        lines_after: 10,
        ..edit(Some(Kind::Src), "lib.rs", Phase::Green, 3)
    };
    assert_eq!(denial(&candidate), None);
}

#[test]
fn green_edit_over_the_line_limit_is_refused() {
    let candidate = Edit {
        lines_after: 11,
        ..edit(Some(Kind::Src), "lib.rs", Phase::Green, 3)
    };
    assert_eq!(
        denial(&candidate).as_deref(),
        Some(
            "this edit would bring the phase to 11 changed lines of code and the limit is 10: make the checks pass with a smaller change"
        )
    );
}

#[test]
fn line_limit_applies_only_in_green() {
    for phase in [Phase::Red, Phase::Refactor] {
        let kind = if phase == Phase::Red {
            Kind::Tests
        } else {
            Kind::Src
        };
        let candidate = Edit {
            lines_after: 500,
            ..edit(Some(kind), "f.rs", phase, 3)
        };
        assert_eq!(denial(&candidate), None, "{phase:?}");
    }
}

// Order: rule 5 before rule 6.
#[test]
fn budget_refusal_comes_before_line_limit() {
    let candidate = Edit {
        lines_after: 11,
        ..edit(Some(Kind::Src), "lib.rs", Phase::Green, 0)
    };
    assert_eq!(denial(&candidate).as_deref(), Some(BUDGET));
}

// Order: rule 4 before rule 6.
#[test]
fn phase_refusal_comes_before_line_limit() {
    let candidate = Edit {
        lines_after: 11,
        ..edit(Some(Kind::Spec), "spec.md", Phase::Green, 3)
    };
    assert_eq!(
        denial(&candidate).as_deref(),
        Some("green phase: only src can be edited, and spec.md is spec")
    );
}

// `proposed`
#[test]
fn proposed_returns_content_when_given() {
    assert_eq!(
        proposed(
            "old text",
            Some("whole new file"),
            Some("old"),
            Some("x"),
            true
        ),
        "whole new file"
    );
}

#[test]
fn proposed_replaces_first_occurrence_only() {
    assert_eq!(
        proposed("a b a b", None, Some("a"), Some("X"), false),
        "X b a b"
    );
}

#[test]
fn proposed_replaces_every_occurrence_with_replace_all() {
    assert_eq!(
        proposed("a b a b", None, Some("a"), Some("X"), true),
        "X b X b"
    );
}

#[test]
fn proposed_returns_current_when_old_is_absent() {
    assert_eq!(proposed("a b", None, Some("zz"), Some("X"), false), "a b");
    assert_eq!(proposed("a b", None, Some("zz"), Some("X"), true), "a b");
}

#[test]
fn proposed_with_missing_new_deletes_old() {
    assert_eq!(proposed("a b a", None, Some("a "), None, false), "b a");
    assert_eq!(proposed("a b a", None, Some("a"), None, true), " b ");
}

#[test]
fn proposed_with_missing_old_inserts_new_at_start() {
    assert_eq!(proposed("abc", None, None, Some("X"), false), "Xabc");
}

#[test]
fn proposed_with_missing_old_and_new_is_unchanged() {
    assert_eq!(proposed("abc", None, None, None, false), "abc");
    assert_eq!(proposed("abc", None, None, None, true), "abc");
}

#[test]
fn proposed_missing_old_with_replace_all_inserts_between_every_char() {
    assert_eq!(proposed("ab", None, None, Some("X"), true), "XaXbX");
}

#[test]
fn proposed_with_content_ignores_old_and_new() {
    assert_eq!(proposed("abc", Some(""), Some("a"), Some("Z"), true), "");
}
