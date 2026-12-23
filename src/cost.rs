use std::fs;
use std::io;
use std::path::Path;

use serde_json::{Value, json};

use crate::state::Phase;
use crate::store::log;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Totals {
    pub sessions: u64,
    pub worker_tokens: u64,
    pub worker_usd: f64,
    pub orchestrator_tokens: u64,
    pub orchestrator_usd: f64,
}

pub fn spent(root: &Path, phase: Phase, tokens: u64, usd: f64, note: &str) -> io::Result<()> {
    log(
        root,
        phase,
        json!({"orchestrator": note, "output_tokens": tokens, "cost_usd": usd}),
    )
}

pub fn totals(root: &Path) -> Totals {
    let mut totals = Totals::default();
    let Ok(text) = fs::read_to_string(root.join(".det").join("log.jsonl")) else {
        return totals;
    };
    for line in text.lines() {
        let Ok(Value::Object(map)) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let tokens = map
            .get("output_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let usd = map.get("cost_usd").and_then(Value::as_f64).unwrap_or(0.0);
        if map.contains_key("session") {
            totals.sessions += 1;
            totals.worker_tokens += tokens;
            totals.worker_usd += usd;
        } else if map.contains_key("orchestrator") {
            totals.orchestrator_tokens += tokens;
            totals.orchestrator_usd += usd;
        }
    }
    totals
}

pub fn line(totals: &Totals) -> String {
    format!(
        "[det] cost: {} sessions, {} worker tokens, ${:.4}; orchestrator {} tokens, ${:.4}; total ${:.4}",
        totals.sessions,
        totals.worker_tokens,
        totals.worker_usd,
        totals.orchestrator_tokens,
        totals.orchestrator_usd,
        totals.worker_usd + totals.orchestrator_usd,
    )
}
