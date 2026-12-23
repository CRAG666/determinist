use std::collections::{HashSet, VecDeque};

use det::state::{Event, Limits, State, step};

const LIMITS: Limits = Limits {
    attempts: 2,
    disputes: 2,
};
const EVENTS: [(Event, &str); 10] = [
    (Event::GateFailed, "GateFailed"),
    (Event::Hypothesis, "Hypothesis"),
    (Event::SpecVerified, "SpecVerified"),
    (Event::CheckFailed, "CheckFailed"),
    (Event::NewTestsPassed, "NewTestsPassed"),
    (Event::ChecksPassed, "ChecksPassed"),
    (Event::CycleVerified, "CycleVerified"),
    (Event::TestDisputed, "TestDisputed"),
    (Event::TestsCorrected, "TestsCorrected"),
    (Event::SpecReopened, "SpecReopened"),
];

fn json(state: State) -> String {
    format!(
        r#"{{"phase":"{}","budget":{},"allowance":{},"disputed":{}}}"#,
        state.phase.name(),
        state.budget,
        state.allowance,
        state.disputed
    )
}

fn main() {
    let start = State::initial(LIMITS);
    println!(r#"{{"init":{}}}"#, json(start));
    let mut seen = HashSet::from([start]);
    let mut pending = VecDeque::from([start]);
    while let Some(state) = pending.pop_front() {
        for (event, action) in EVENTS {
            let Some(next) = step(state, event, LIMITS) else {
                continue;
            };
            println!(
                r#"{{"from":{},"action":"{}","to":{}}}"#,
                json(state),
                action,
                json(next)
            );
            if seen.insert(next) {
                pending.push_back(next);
            }
        }
    }
}
