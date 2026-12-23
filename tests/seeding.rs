use det::graph::Graph;
use det::seeding::only_restricts;

fn graph(initial: &[&str], steps: Vec<(&str, &str, Vec<&str>)>) -> Graph {
    Graph {
        initial: initial.iter().map(|string| string.to_string()).collect(),
        steps: steps
            .into_iter()
            .map(|(from, action, to)| {
                (
                    (from.to_string(), action.to_string()),
                    to.into_iter().map(|string| string.to_string()).collect(),
                )
            })
            .collect(),
    }
}

fn verified() -> Graph {
    graph(
        &["s0", "s1"],
        vec![("s0", "go", vec!["s1"]), ("s1", "go", vec!["s0", "s1"])],
    )
}

#[test]
fn only_restricts_rejects_equal_graphs() {
    assert!(!only_restricts(&verified(), &verified()));
}

#[test]
fn only_restricts_accepts_fewer_initial_states() {
    let changed = graph(
        &["s0"],
        vec![("s0", "go", vec!["s1"]), ("s1", "go", vec!["s0", "s1"])],
    );
    assert!(only_restricts(&changed, &verified()));
}

#[test]
fn only_restricts_accepts_no_initial_states() {
    let changed = graph(
        &[],
        vec![("s0", "go", vec!["s1"]), ("s1", "go", vec!["s0", "s1"])],
    );
    assert!(only_restricts(&changed, &verified()));
}

#[test]
fn only_restricts_rejects_an_initial_state_not_verified() {
    let changed = graph(
        &["s0", "s2"],
        vec![("s0", "go", vec!["s1"]), ("s1", "go", vec!["s0", "s1"])],
    );
    assert!(!only_restricts(&changed, &verified()));
}

#[test]
fn only_restricts_accepts_fewer_targets() {
    let changed = graph(
        &["s0", "s1"],
        vec![("s0", "go", vec!["s1"]), ("s1", "go", vec!["s0"])],
    );
    assert!(only_restricts(&changed, &verified()));
}

#[test]
fn only_restricts_rejects_an_extra_target() {
    let changed = graph(
        &["s0", "s1"],
        vec![
            ("s0", "go", vec!["s0", "s1"]),
            ("s1", "go", vec!["s0", "s1"]),
        ],
    );
    assert!(!only_restricts(&changed, &verified()));
}

#[test]
fn only_restricts_accepts_fewer_steps() {
    let changed = graph(&["s0", "s1"], vec![("s0", "go", vec!["s1"])]);
    assert!(only_restricts(&changed, &verified()));
}

#[test]
fn only_restricts_rejects_a_step_not_verified() {
    let changed = graph(
        &["s0", "s1"],
        vec![
            ("s0", "go", vec!["s1"]),
            ("s1", "go", vec!["s0", "s1"]),
            ("s2", "go", vec!["s0"]),
        ],
    );
    assert!(!only_restricts(&changed, &verified()));
}

#[test]
fn only_restricts_rejects_a_step_with_a_target_not_verified() {
    let changed = graph(
        &["s0", "s1"],
        vec![("s0", "go", vec!["s2"]), ("s1", "go", vec!["s0", "s1"])],
    );
    assert!(!only_restricts(&changed, &verified()));
}
