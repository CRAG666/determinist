use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Spec,
    Red,
    Green,
    Refactor,
}

impl Phase {
    pub fn name(self) -> &'static str {
        match self {
            Phase::Spec => "spec",
            Phase::Red => "red",
            Phase::Green => "green",
            Phase::Refactor => "refactor",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Limits {
    pub attempts: u32,
    pub disputes: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct State {
    pub phase: Phase,
    pub budget: u32,
    pub allowance: u32,
    pub disputed: bool,
}

impl State {
    pub fn initial(limits: Limits) -> State {
        State {
            phase: Phase::Spec,
            budget: limits.attempts,
            allowance: limits.disputes,
            disputed: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    GateFailed,
    Hypothesis,
    SpecVerified,
    CheckFailed,
    NewTestsPassed,
    ChecksPassed,
    CycleVerified,
    TestDisputed,
    TestsCorrected,
    SpecReopened,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Spec,
    Tests,
    Src,
}

pub fn step(state: State, event: Event, limits: Limits) -> Option<State> {
    use Phase::*;
    let State {
        phase,
        budget,
        allowance,
        disputed,
    } = state;
    let full = limits.attempts;
    let moved = |phase| State {
        phase,
        budget: full,
        allowance,
        disputed,
    };
    match event {
        Event::GateFailed if phase != Red && budget > 0 => Some(State {
            budget: budget - 1,
            ..state
        }),
        Event::Hypothesis if budget == 0 => Some(State {
            budget: full,
            ..state
        }),
        Event::SpecVerified if phase == Spec => Some(moved(Red)),
        Event::CheckFailed if phase == Red && !disputed => Some(moved(Green)),
        Event::NewTestsPassed if phase == Red && !disputed => Some(moved(Refactor)),
        Event::ChecksPassed if phase == Green => Some(moved(Refactor)),
        Event::CycleVerified if phase == Refactor => Some(State {
            allowance: limits.disputes,
            ..moved(Red)
        }),
        Event::TestDisputed if phase == Green && allowance > 0 => Some(State {
            allowance: allowance - 1,
            disputed: true,
            ..moved(Red)
        }),
        Event::TestsCorrected if phase == Red && disputed => Some(State {
            disputed: false,
            ..state
        }),
        Event::SpecReopened if phase == Red && !disputed => Some(moved(Spec)),
        _ => None,
    }
}

pub fn editable(state: State, kind: Kind) -> bool {
    use Phase::*;
    if state.budget == 0 {
        return false;
    }
    match kind {
        Kind::Spec => state.phase == Spec,
        Kind::Tests => matches!(state.phase, Red | Refactor),
        Kind::Src => matches!(state.phase, Green | Refactor),
    }
}

pub fn attempts_used(state: State, limits: Limits) -> u32 {
    limits.attempts - state.budget
}
