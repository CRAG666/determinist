use det::state::{Phase, State};
use det::store::{Record, log, read, update};
use serde_json::{Value, json};
use std::io::ErrorKind;
use std::path::Path;

fn record(phase: Phase) -> Record {
    Record {
        state: State {
            phase,
            budget: 3,
            allowance: 2,
            disputed: false,
        },
        tests_digest: "tests-0".to_string(),
        spec_digest: None,
        dispute: None,
        disputed_digest: None,
        approved: Vec::new(),
    }
}

fn state_path(root: &Path) -> std::path::PathBuf {
    root.join(".det").join("state.json")
}

fn log_lines(root: &Path) -> Vec<Value> {
    let text = std::fs::read_to_string(root.join(".det").join("log.jsonl")).unwrap();
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn read_without_file_is_none() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(read(dir.path()).unwrap(), None);
}

#[test]
fn every_field_round_trips_through_update_and_read() {
    let dir = tempfile::tempdir().unwrap();
    let written = Record {
        state: State {
            phase: Phase::Green,
            budget: 1,
            allowance: 0,
            disputed: true,
        },
        tests_digest: "t".to_string(),
        spec_digest: Some("s".to_string()),
        dispute: Some("d".to_string()),
        disputed_digest: Some("dd".to_string()),
        approved: vec!["a".to_string(), "b".to_string()],
    };
    let expected = written.clone();
    let (returned, ()) = update(
        dir.path(),
        || record(Phase::Spec),
        |stored| *stored = written,
    )
    .unwrap();
    assert_eq!(returned, expected);
    assert_eq!(read(dir.path()).unwrap(), Some(expected));
}

#[test]
fn update_returns_what_change_returned() {
    let dir = tempfile::tempdir().unwrap();
    let (saved, answer) = update(
        dir.path(),
        || record(Phase::Red),
        |stored| {
            stored.approved.push("x".to_string());
            42
        },
    )
    .unwrap();
    assert_eq!(answer, 42);
    assert_eq!(saved.approved, vec!["x".to_string()]);
}

#[test]
fn initial_is_used_only_when_there_is_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut calls = 0;
    update(
        dir.path(),
        || {
            calls += 1;
            record(Phase::Spec)
        },
        |_| (),
    )
    .unwrap();
    update(
        dir.path(),
        || {
            calls += 1;
            record(Phase::Spec)
        },
        |_| (),
    )
    .unwrap();
    assert_eq!(calls, 1);
    assert_eq!(read(dir.path()).unwrap().unwrap().state.phase, Phase::Spec);
}

#[test]
fn initial_record_is_changed_before_it_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let (saved, ()) = update(
        dir.path(),
        || record(Phase::Spec),
        |stored| stored.state.phase = Phase::Red,
    )
    .unwrap();
    assert_eq!(saved.state.phase, Phase::Red);
    assert_eq!(read(dir.path()).unwrap().unwrap().state.phase, Phase::Red);
}

#[test]
fn state_file_has_exactly_the_contract_keys() {
    let dir = tempfile::tempdir().unwrap();
    update(dir.path(), || record(Phase::Red), |_| ()).unwrap();
    let text = std::fs::read_to_string(state_path(dir.path())).unwrap();
    let value: Value = serde_json::from_str(&text).unwrap();
    let expected = json!({
        "phase": "red",
        "budget": 3,
        "allowance": 2,
        "disputed": false,
        "tests_digest": "tests-0",
        "spec_digest": null,
        "dispute": null,
        "disputed_digest": null,
        "approved": [],
    });
    assert_eq!(value, expected);
}

#[test]
fn invalid_json_is_invalid_data() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".det")).unwrap();
    std::fs::write(state_path(dir.path()), "{ not json").unwrap();
    let err = read(dir.path()).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidData);
}

#[test]
fn json_of_the_wrong_shape_is_invalid_data() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".det")).unwrap();
    std::fs::write(state_path(dir.path()), "[]").unwrap();
    let err = read(dir.path()).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidData);
}

#[test]
fn concurrent_updates_lose_no_approved_entry() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let threads = 16;
    let handles: Vec<_> = (0..threads)
        .map(|index| {
            let root = root.clone();
            std::thread::spawn(move || {
                update(
                    &root,
                    || record(Phase::Red),
                    |stored| stored.approved.push(format!("entry-{index}")),
                )
                .unwrap();
            })
        })
        .collect();
    for handle in handles {
        handle.join().unwrap();
    }
    let saved = read(&root).unwrap().unwrap();
    let mut approved = saved.approved.clone();
    approved.sort();
    let mut expected: Vec<String> = (0..threads).map(|index| format!("entry-{index}")).collect();
    expected.sort();
    assert_eq!(approved, expected);
}

#[test]
fn log_appends_lines_in_order_with_phase_first() {
    let dir = tempfile::tempdir().unwrap();
    log(dir.path(), Phase::Spec, json!({"event": "first", "n": 1})).unwrap();
    log(dir.path(), Phase::Refactor, json!({"event": "second"})).unwrap();

    let text = std::fs::read_to_string(dir.path().join(".det").join("log.jsonl")).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with(r#"{"phase":"spec""#), "{}", lines[0]);
    assert!(
        lines[1].starts_with(r#"{"phase":"refactor""#),
        "{}",
        lines[1]
    );

    let parsed = log_lines(dir.path());
    assert_eq!(
        parsed[0],
        json!({"phase": "spec", "event": "first", "n": 1})
    );
    assert_eq!(parsed[1], json!({"phase": "refactor", "event": "second"}));
}

#[test]
fn log_creates_the_det_directory() {
    let dir = tempfile::tempdir().unwrap();
    log(dir.path(), Phase::Red, json!({})).unwrap();
    assert!(dir.path().join(".det").join("log.jsonl").is_file());
}

#[test]
fn log_rejects_non_object_events_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    for event in [
        json!([1, 2]),
        json!("text"),
        json!(7),
        json!(null),
        json!(true),
    ] {
        let err = log(dir.path(), Phase::Green, event.clone()).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidInput, "{event}");
    }
    assert!(!dir.path().join(".det").join("log.jsonl").exists());
}

#[test]
fn rejected_event_does_not_touch_existing_log_lines() {
    let dir = tempfile::tempdir().unwrap();
    log(dir.path(), Phase::Red, json!({"event": "kept"})).unwrap();
    assert!(log(dir.path(), Phase::Red, json!([])).is_err());
    let parsed = log_lines(dir.path());
    assert_eq!(parsed, vec![json!({"phase": "red", "event": "kept"})]);
}

#[test]
fn log_with_empty_event_writes_only_the_phase() {
    let dir = tempfile::tempdir().unwrap();
    log(dir.path(), Phase::Red, json!({})).unwrap();
    assert_eq!(log_lines(dir.path()), vec![json!({"phase": "red"})]);
}

#[test]
fn update_takes_the_lock_on_the_file_named_lock() {
    let dir = tempfile::tempdir().unwrap();
    update(dir.path(), || record(Phase::Red), |_| ()).unwrap();
    assert!(dir.path().join(".det").join("lock").is_file());
    assert!(!dir.path().join(".det").join("lock_").exists());
}
