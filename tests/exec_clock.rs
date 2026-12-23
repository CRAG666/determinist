use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use det::exec::{Clock, run_clocked};

const LIMIT: Duration = Duration::from_millis(400);

fn millis(count: u64) -> Duration {
    Duration::from_millis(count)
}

fn sleeping(seconds: &str, clock: &Clock) -> (bool, Duration) {
    let started = Instant::now();
    let (outcome, _) = run_clocked(
        &format!("sleep {seconds}"),
        Path::new("."),
        Some(LIMIT),
        &[],
        clock,
    );
    (outcome.timed_out, started.elapsed())
}

#[test]
fn a_clock_nobody_holds_times_out_a_slow_command() {
    let clock = Clock::default();
    let (timed_out, elapsed) = sleeping("5", &clock);
    assert!(timed_out);
    assert!(elapsed < millis(3000), "{elapsed:?}");
}

#[test]
fn a_clock_nobody_holds_lets_a_fast_command_pass() {
    let clock = Clock::default();
    let (outcome, code) = run_clocked("true", Path::new("."), Some(LIMIT), &[], &clock);
    assert!(outcome.passed);
    assert!(!outcome.timed_out);
    assert_eq!(code, Some(0));
}

#[test]
fn a_command_finishing_within_the_limit_plus_the_held_time_does_not_time_out() {
    let clock = Clock::default();
    thread::scope(|scope| {
        scope.spawn(|| {
            let hold = clock.hold();
            thread::sleep(millis(1200));
            drop(hold);
        });
        thread::sleep(millis(50));
        let (timed_out, _) = sleeping("0.9", &clock);
        assert!(!timed_out);
    });
}

#[test]
fn time_held_before_and_released_extends_the_limit() {
    let clock = Clock::default();
    let hold = clock.hold();
    thread::sleep(millis(300));
    drop(hold);
    let (timed_out, _) = sleeping("0.6", &clock);
    assert!(!timed_out);
}

#[test]
fn time_held_and_released_does_not_extend_the_limit_past_itself() {
    let clock = Clock::default();
    let hold = clock.hold();
    thread::sleep(millis(300));
    drop(hold);
    let (timed_out, elapsed) = sleeping("5", &clock);
    assert!(timed_out);
    assert!(elapsed < millis(3000), "{elapsed:?}");
}

#[test]
fn overlapping_holds_count_the_stretch_once() {
    let clock = Clock::default();
    let first = clock.hold();
    thread::sleep(millis(100));
    let second = clock.hold();
    thread::sleep(millis(300));
    drop(first);
    thread::sleep(millis(300));
    drop(second);
    let started = Instant::now();
    let (outcome, _) = run_clocked("sleep 1.5", Path::new("."), Some(LIMIT), &[], &clock);
    assert!(outcome.timed_out);
    assert!(
        started.elapsed() < millis(1400),
        "{:?}: the held stretch was counted twice",
        started.elapsed()
    );
}

#[test]
fn a_command_held_forever_is_not_killed_while_the_hold_lasts() {
    let clock = Clock::default();
    thread::scope(|scope| {
        let hold = clock.hold();
        scope.spawn(move || {
            thread::sleep(millis(900));
            drop(hold);
        });
        let (timed_out, _) = sleeping("0.7", &clock);
        assert!(!timed_out);
    });
}
