# Task 01: the phase state machine

`det` is being rewritten in Rust. This task builds its core: the pure state machine
that `spec/Det.tla` specifies. No files, no commands, no clocks: values in, values out.

## Contract

A library module `det::state` in `src/state.rs`, declared in `src/lib.rs` with
`pub mod state;`. `spec/conformance.rs` already uses it and cannot be changed, so the
names and signatures below are fixed.

- `pub enum Phase { Spec, Red, Green, Refactor }`, with
  `pub fn name(self) -> &'static str` returning `"spec"`, `"red"`, `"green"`, `"refactor"`.
- `pub struct Limits { pub attempts: u32, pub disputes: u32 }`.
- `pub struct State { pub phase: Phase, pub budget: u32, pub allowance: u32, pub disputed: bool }`.
  `budget` is how many failed gates are left before edits are blocked; `allowance` is how
  many disputes are left in the cycle.
  `pub fn initial(limits: Limits) -> State` is the spec's `Init`.
- `pub enum Event { GateFailed, Hypothesis, SpecVerified, CheckFailed, NewTestsPassed,
  ChecksPassed, CycleVerified, TestDisputed, TestsCorrected, SpecReopened }`, one per
  action of the spec.
- `pub fn step(state: State, event: Event, limits: Limits) -> Option<State>` returns the
  next state, or `None` when the spec does not allow that action in that state.
- `Phase`, `Limits`, `State` and `Event` derive `Clone, Copy, Debug, PartialEq, Eq, Hash`.

Outside the spec, tested by ordinary tests:

- `pub enum Kind { Spec, Tests, Src }`, deriving the same traits.
- `pub fn editable(state: State, kind: Kind) -> bool`: whether a file of that kind may be
  edited. It is false when `budget` is 0. Otherwise spec files are editable only in the
  spec phase, tests in red and refactor, code in green and refactor.
- `pub fn attempts_used(state: State, limits: Limits) -> u32`: `limits.attempts - state.budget`.

## Tests

Integration tests go in `tests/`, in a new file. The conformance check already covers
every transition of the spec, so test `editable`, `attempts_used` and `Phase::name`.
