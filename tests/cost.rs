use std::fmt::Debug;
use std::fs;
use std::path::Path;

use det::cost::{Totals, line, spent, totals};
use det::state::Phase;
use serde_json::{Value, json};
use tempfile::tempdir;

fn assert_traits<T: Clone + Debug + Default + PartialEq>() {}

fn write_log(root: &Path, text: &str) {
    fs::create_dir_all(root.join(".det")).unwrap();
    fs::write(root.join(".det/log.jsonl"), text).unwrap();
}

fn last_line(root: &Path) -> Value {
    let text = fs::read_to_string(root.join(".det/log.jsonl")).unwrap();
    serde_json::from_str(text.lines().last().unwrap()).unwrap()
}

#[test]
fn totals_has_the_derived_traits() {
    assert_traits::<Totals>();
}

#[test]
fn spent_appends_an_orchestrator_line() {
    let dir = tempdir().unwrap();
    spent(dir.path(), Phase::Red, 12, 0.5, "plan").unwrap();
    assert_eq!(
        last_line(dir.path()),
        json!({"phase": "red", "orchestrator": "plan", "output_tokens": 12, "cost_usd": 0.5})
    );
}

#[test]
fn totals_add_sessions_and_orchestrator_lines_and_skip_the_rest() {
    let dir = tempdir().unwrap();
    write_log(
        dir.path(),
        concat!(
            "{\"phase\":\"green\",\"session\":\"s1\",\"output_tokens\":100,\"cost_usd\":0.25}\n",
            "{\"phase\":\"green\",\"session\":\"s2\",\"output_tokens\":50,\"cost_usd\":0.125}\n",
            "{\"phase\":\"green\",\"session\":\"s3\",\"output_tokens\":5}\n",
            "{\"phase\":\"red\",\"orchestrator\":\"plan\",\"output_tokens\":7,\"cost_usd\":0.5}\n",
            "{\"phase\":\"red\",\"orchestrator\":\"check\",\"output_tokens\":3,\"cost_usd\":0.25}\n",
            "{\"phase\":\"red\",\"output_tokens\":999,\"cost_usd\":9.0}\n",
            "not json\n",
            "42\n",
            "[1,2]\n",
        ),
    );
    assert_eq!(
        totals(dir.path()),
        Totals {
            sessions: 3,
            worker_tokens: 155,
            worker_usd: 0.375,
            orchestrator_tokens: 10,
            orchestrator_usd: 0.75,
        }
    );
}

#[test]
fn a_line_without_output_tokens_adds_no_tokens() {
    let dir = tempdir().unwrap();
    write_log(
        dir.path(),
        concat!(
            "{\"phase\":\"green\",\"session\":\"s1\",\"cost_usd\":0.25}\n",
            "{\"phase\":\"red\",\"orchestrator\":\"plan\",\"cost_usd\":0.5}\n",
        ),
    );
    assert_eq!(
        totals(dir.path()),
        Totals {
            sessions: 1,
            worker_tokens: 0,
            worker_usd: 0.25,
            orchestrator_tokens: 0,
            orchestrator_usd: 0.5,
        }
    );
}

#[test]
fn missing_log_gives_zero_totals() {
    let dir = tempdir().unwrap();
    assert_eq!(totals(dir.path()), Totals::default());
}

#[test]
fn line_shows_both_amounts_to_four_decimals() {
    let amounts = Totals {
        sessions: 3,
        worker_tokens: 1234,
        worker_usd: 1.5,
        orchestrator_tokens: 56,
        orchestrator_usd: 0.03,
    };
    assert_eq!(
        line(&amounts),
        "[det] cost: 3 sessions, 1234 worker tokens, $1.5000; orchestrator 56 tokens, $0.0300; total $1.5300"
    );
}

#[test]
fn line_of_zero_totals_is_all_zeros() {
    assert_eq!(
        line(&Totals::default()),
        "[det] cost: 0 sessions, 0 worker tokens, $0.0000; orchestrator 0 tokens, $0.0000; total $0.0000"
    );
}
