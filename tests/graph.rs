use det::graph::{Graph, conformance, read};
use std::collections::{BTreeMap, BTreeSet};

fn state(value: i64) -> String {
    format!(r#"{{"x":{value}}}"#)
}

fn pair(x_value: i64, y_value: i64) -> String {
    format!(r#"{{"x":{x_value},"y":{y_value}}}"#)
}

fn of_len(length: usize) -> String {
    format!(r#"{{"s":"{}"}}"#, "x".repeat(length - 8))
}

fn cut300(text: &str) -> String {
    format!("{}…", &text[..300])
}

fn graph(initial: Vec<String>, steps: Vec<(String, &str, Vec<String>)>) -> Graph {
    Graph {
        initial: initial.into_iter().collect::<BTreeSet<_>>(),
        steps: steps
            .into_iter()
            .map(|(from, action, to)| ((from, action.to_string()), to.into_iter().collect()))
            .collect::<BTreeMap<_, _>>(),
    }
}

fn init(state: &str) -> String {
    format!(r#"{{"init": {state}}}"#)
}

fn step(from: &str, action: &str, to: &str) -> String {
    format!(r#"{{"from": {from}, "action": "{action}", "to": {to}}}"#)
}

fn run(state_graph: &Graph, lines: &[String]) -> Result<usize, String> {
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    conformance(state_graph, &refs)
}

const INVALID: &str = "invalid record from the conformance command: ";

// read: node lines

#[test]
fn filled_node_is_initial() {
    let dot = r#"digraph G {
3 [label="/\\ x = 0",style = filled]
-4 [label="/\\ x = 1"]
}"#;
    assert_eq!(read(dot).unwrap(), graph(vec![state(0)], vec![]));
}

#[test]
fn multi_line_label_joins_conjuncts() {
    let dot = r#"1 [label="/\\ x = 0\n/\\ y = 1",style = filled]"#;
    assert_eq!(read(dot).unwrap().initial, BTreeSet::from([pair(0, 1)]));
}

#[test]
fn label_escapes() {
    let dot = r#"1 [label="/\\ s = \"q\"",style = filled]
2 [label="/\\ s = \"a\\\\b\"",style = filled]
3 [label="/\\ s = \"a\zb\"",style = filled]"#;
    let initial = read(dot).unwrap().initial;
    assert!(initial.contains(r#"{"s":"q"}"#));
    assert!(initial.contains(r#"{"s":"a\\b"}"#));
    assert!(initial.contains(r#"{"s":"azb"}"#));
}

#[test]
fn bad_node_label_is_an_error() {
    assert!(read(r#"1 [label="nonsense",style = filled]"#).is_err());
}

#[test]
fn node_without_style_is_not_initial() {
    let dot = r#"1 [label="/\\ x = 0"]
1 -> 2 [label="Inc"];"#;
    assert!(read(dot).unwrap().initial.is_empty());
}

// read: edge lines

#[test]
fn edge_label_is_action() {
    let dot = r#"1 [label="/\\ x = 0",style = filled]
1 -> 2 [label="Inc",color="black",fontcolor="black"];
2 [label="/\\ x = 1"]"#;
    assert_eq!(
        read(dot).unwrap(),
        graph(vec![state(0)], vec![(state(0), "Inc", vec![state(1)])])
    );
}

#[test]
fn negative_identifiers() {
    let dot = r#"-5 [label="/\\ x = 0",style = filled]
-5 -> -7 [label="Inc"];"#;
    assert_eq!(
        read(dot).unwrap(),
        graph(vec![state(0)], vec![(state(0), "Inc", vec![])])
    );
}

#[test]
fn whitespace_removed_from_action() {
    let dot = r#"1 [label="/\\ x = 0",style = filled]
1 -> 2 [label=" Go ( a ,
 b ) "];"#;
    assert_eq!(
        read(dot).unwrap(),
        graph(vec![state(0)], vec![(state(0), "Go(a,b)", vec![])])
    );
}

#[test]
fn other_lines_are_ignored() {
    let dot = r#"digraph G {
  rankdir = LR;
  node [shape = box];

}"#;
    assert_eq!(read(dot).unwrap(), graph(vec![], vec![]));
}

#[test]
fn several_targets_for_one_step() {
    let dot = r#"1 [label="/\\ x = 0",style = filled]
1 -> 2 [label="Inc"];
1 -> 3 [label="Inc"];"#;
    let state_graph = read(dot).unwrap();
    assert_eq!(state_graph.steps.len(), 1);
}

// states

#[test]
fn states_counts_distinct_states() {
    let state_graph = graph(
        vec![state(0), state(3)],
        vec![
            (state(0), "a", vec![state(1)]),
            (state(1), "b", vec![state(0), state(2)]),
        ],
    );
    assert_eq!(state_graph.states(), 4);
}

#[test]
fn states_of_empty_graph() {
    assert_eq!(graph(vec![], vec![]).states(), 0);
}

// conformance: records

#[test]
fn non_brace_lines_are_ignored() {
    let state_graph = graph(vec![state(0)], vec![(state(0), "Inc", vec![state(1)])]);
    let lines = vec![
        "TLC 2.19".into(),
        "".into(),
        init(&state(0)),
        step(&state(0), "Inc", &state(1)),
    ];
    assert_eq!(run(&state_graph, &lines), Ok(2));
}

#[test]
fn counts_distinct_visited_states() {
    let state_graph = graph(
        vec![state(0)],
        vec![
            (state(0), "Inc", vec![state(1)]),
            (state(1), "Inc", vec![state(0)]),
        ],
    );
    let lines = vec![
        init(&state(0)),
        step(&state(0), "Inc", &state(1)),
        step(&state(1), "Inc", &state(0)),
        step(&state(0), "Inc", &state(1)),
    ];
    assert_eq!(run(&state_graph, &lines), Ok(2));
}

#[test]
fn target_only_state_is_visited() {
    let state_graph = graph(vec![state(0)], vec![(state(0), "Inc", vec![state(1)])]);
    let lines = vec![init(&state(0)), step(&state(0), "Inc", &state(1))];
    assert_eq!(run(&state_graph, &lines), Ok(2));
}

#[test]
fn states_and_action_are_canonical() {
    let state_graph = graph(
        vec![pair(0, 1)],
        vec![(pair(0, 1), "Inc()", vec![pair(1, 1)])],
    );
    let lines = vec![
        init(r#"{"y": 1, "x": 0}"#),
        step(r#"{"y": 1, "x": 0}"#, "Inc ( )", r#"{"x": 1,"y": 1}"#),
    ];
    assert_eq!(run(&state_graph, &lines), Ok(2));
}

#[test]
fn invalid_json_is_an_error() {
    let state_graph = graph(vec![state(0)], vec![]);
    let line = r#"{"init": "#.to_string();
    assert_eq!(
        run(&state_graph, std::slice::from_ref(&line)),
        Err(format!("{INVALID}{line}"))
    );
}

#[test]
fn invalid_line_cut_to_200_characters() {
    let state_graph = graph(vec![state(0)], vec![]);
    let line = format!("{{{}", "x".repeat(249));
    let cut = &line[..200];
    assert_eq!(
        run(&state_graph, std::slice::from_ref(&line)),
        Err(format!("{INVALID}{cut}"))
    );
}

#[test]
fn record_missing_a_field_is_an_error() {
    let state_graph = graph(vec![state(0)], vec![(state(0), "Inc", vec![state(1)])]);
    let line = format!(r#"{{"from": {}, "to": {}}}"#, state(0), state(1));
    assert_eq!(
        run(&state_graph, std::slice::from_ref(&line)),
        Err(format!("{INVALID}{line}"))
    );
}

#[test]
fn init_must_be_initial() {
    let state_graph = graph(vec![state(2), state(0)], vec![]);
    let lines = vec![init(&state(1))];
    assert_eq!(
        run(&state_graph, &lines),
        Err(format!(
            "the code starts in {}; the spec starts in {}",
            state(1),
            state(0)
        ))
    );
}

#[test]
fn forbidden_action_in_source_state() {
    let state_graph = graph(vec![state(0)], vec![(state(0), "Inc", vec![state(1)])]);
    let lines = vec![init(&state(0)), step(&state(0), "Dec", &state(1))];
    assert_eq!(
        run(&state_graph, &lines),
        Err(format!(
            "the code accepts Dec in state {}; the spec forbids it",
            state(0)
        ))
    );
}

#[test]
fn allowed_action_from_wrong_state_is_forbidden() {
    let state_graph = graph(vec![state(0)], vec![(state(0), "Inc", vec![state(1)])]);
    let lines = vec![
        init(&state(0)),
        step(&state(0), "Inc", &state(1)),
        step(&state(1), "Inc", &state(0)),
    ];
    assert_eq!(
        run(&state_graph, &lines),
        Err(format!(
            "the code accepts Inc in state {}; the spec forbids it",
            state(1)
        ))
    );
}

#[test]
fn target_must_be_allowed() {
    let state_graph = graph(
        vec![state(0)],
        vec![(state(0), "Inc", vec![state(2), state(1)])],
    );
    let lines = vec![init(&state(0)), step(&state(0), "Inc", &state(3))];
    assert_eq!(
        run(&state_graph, &lines),
        Err(format!(
            "after Inc in state {} the code reaches {}; the spec says {}",
            state(0),
            state(3),
            state(1)
        ))
    );
}

#[test]
fn first_difference_wins() {
    let state_graph = graph(vec![state(0)], vec![(state(0), "Inc", vec![state(1)])]);
    let lines = vec![init(&state(5)), step(&state(0), "Dec", &state(1))];
    assert_eq!(
        run(&state_graph, &lines),
        Err(format!(
            "the code starts in {}; the spec starts in {}",
            state(5),
            state(0)
        ))
    );
}

// conformance: end of the records

#[test]
fn no_states_printed() {
    let state_graph = graph(vec![state(0)], vec![(state(0), "Inc", vec![state(1)])]);
    assert_eq!(
        run(&state_graph, &[]),
        Err("the conformance command printed no states".to_string())
    );
    assert_eq!(
        run(&state_graph, &["TLC 2.19".into()]),
        Err("the conformance command printed no states".to_string())
    );
}

#[test]
fn untaken_step_from_visited_state_is_reported() {
    let state_graph = graph(
        vec![state(0)],
        vec![
            (state(0), "Dec", vec![state(1)]),
            (state(0), "Inc", vec![state(1)]),
        ],
    );
    let lines = vec![init(&state(0))];
    assert_eq!(
        run(&state_graph, &lines),
        Err(format!(
            "the spec allows Dec in state {}; the code rejects it",
            state(0)
        ))
    );
}

#[test]
fn unvisited_source_is_not_reported() {
    let state_graph = graph(
        vec![state(0)],
        vec![
            (state(0), "Inc", vec![state(1)]),
            (state(5), "Go", vec![state(6)]),
        ],
    );
    let lines = vec![init(&state(0)), step(&state(0), "Inc", &state(1))];
    assert_eq!(run(&state_graph, &lines), Ok(2));
}

// conformance: the 300-character cut

#[test]
fn state_of_300_characters_is_not_cut() {
    let state_graph = graph(vec![state(0)], vec![]);
    let lines = vec![init(&of_len(300))];
    assert_eq!(
        run(&state_graph, &lines),
        Err(format!(
            "the code starts in {}; the spec starts in {}",
            of_len(300),
            state(0)
        ))
    );
}

#[test]
fn long_code_state_is_cut() {
    let state_graph = graph(vec![state(0)], vec![]);
    let lines = vec![init(&of_len(301))];
    assert_eq!(
        run(&state_graph, &lines),
        Err(format!(
            "the code starts in {}; the spec starts in {}",
            cut300(&of_len(301)),
            state(0)
        ))
    );
}

#[test]
fn long_spec_state_is_cut() {
    let state_graph = graph(vec![of_len(301)], vec![]);
    let lines = vec![init(&state(0))];
    assert_eq!(
        run(&state_graph, &lines),
        Err(format!(
            "the code starts in {}; the spec starts in {}",
            state(0),
            cut300(&of_len(301))
        ))
    );
}

#[test]
fn long_state_in_forbidden_message_is_cut() {
    let state_graph = graph(vec![state(0)], vec![(state(0), "Inc", vec![state(1)])]);
    let lines = vec![init(&state(0)), step(&of_len(301), "Inc", &state(1))];
    assert_eq!(
        run(&state_graph, &lines),
        Err(format!(
            "the code accepts Inc in state {}; the spec forbids it",
            cut300(&of_len(301))
        ))
    );
}

#[test]
fn long_state_in_target_message_is_cut() {
    let state_graph = graph(vec![state(0)], vec![(state(0), "Inc", vec![state(1)])]);
    let lines = vec![init(&state(0)), step(&state(0), "Inc", &of_len(301))];
    assert_eq!(
        run(&state_graph, &lines),
        Err(format!(
            "after Inc in state {} the code reaches {}; the spec says {}",
            state(0),
            cut300(&of_len(301)),
            state(1)
        ))
    );
}
