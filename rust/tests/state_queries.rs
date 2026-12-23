use det::state::{Kind, Limits, Phase, State, attempts_used, editable};

const LIMITS: Limits = Limits {
    attempts: 3,
    disputes: 2,
};

fn state(phase: Phase, budget: u32) -> State {
    State {
        phase,
        budget,
        allowance: LIMITS.disputes,
        disputed: false,
    }
}

#[test]
fn phase_names() {
    assert_eq!(Phase::Spec.name(), "spec");
    assert_eq!(Phase::Red.name(), "red");
    assert_eq!(Phase::Green.name(), "green");
    assert_eq!(Phase::Refactor.name(), "refactor");
}

#[test]
fn no_edits_without_budget() {
    for phase in [Phase::Spec, Phase::Red, Phase::Green, Phase::Refactor] {
        for kind in [Kind::Spec, Kind::Tests, Kind::Src] {
            assert!(!editable(state(phase, 0), kind), "{phase:?} {kind:?}");
        }
    }
}

#[test]
fn spec_files_only_in_spec_phase() {
    assert!(editable(state(Phase::Spec, 1), Kind::Spec));
    assert!(!editable(state(Phase::Red, 1), Kind::Spec));
    assert!(!editable(state(Phase::Green, 1), Kind::Spec));
    assert!(!editable(state(Phase::Refactor, 1), Kind::Spec));
}

#[test]
fn test_files_in_red_and_refactor() {
    assert!(!editable(state(Phase::Spec, 1), Kind::Tests));
    assert!(editable(state(Phase::Red, 1), Kind::Tests));
    assert!(!editable(state(Phase::Green, 1), Kind::Tests));
    assert!(editable(state(Phase::Refactor, 1), Kind::Tests));
}

#[test]
fn code_files_in_green_and_refactor() {
    assert!(!editable(state(Phase::Spec, 1), Kind::Src));
    assert!(!editable(state(Phase::Red, 1), Kind::Src));
    assert!(editable(state(Phase::Green, 1), Kind::Src));
    assert!(editable(state(Phase::Refactor, 1), Kind::Src));
}

#[test]
fn last_attempt_still_allows_edits() {
    assert!(editable(state(Phase::Green, 1), Kind::Src));
    assert!(editable(state(Phase::Red, 1), Kind::Tests));
}

#[test]
fn attempts_used_counts_spent_budget() {
    assert_eq!(attempts_used(state(Phase::Red, LIMITS.attempts), LIMITS), 0);
    assert_eq!(attempts_used(state(Phase::Red, 2), LIMITS), 1);
    assert_eq!(attempts_used(state(Phase::Green, 1), LIMITS), 2);
    assert_eq!(
        attempts_used(state(Phase::Green, 0), LIMITS),
        LIMITS.attempts
    );
}
