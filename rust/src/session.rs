use std::path::PathBuf;

use serde_json::Value;

use crate::state::Phase;

pub struct Brief<'a> {
    pub task: &'a str,
    pub det: &'a str,
    pub attempts: u32,
    pub phase: Phase,
    pub spec: &'a [String],
    pub tests: &'a [String],
    pub src: &'a [String],
    pub lines: u32,
    pub covered_by_spec: bool,
    pub report: &'a [String],
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Usage {
    pub turns: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cache_read_input_tokens: Option<u64>,
    pub cache_creation_input_tokens: Option<u64>,
    pub cost_usd: Option<f64>,
}

pub fn quote(s: &str) -> String {
    if !s.is_empty()
        && s.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'_' | b'@' | b'%' | b'+' | b'=' | b':' | b',' | b'.' | b'/' | b'-'
                )
        })
    {
        return s.to_string();
    }
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

pub fn sandboxed(command: &str, read_only: &[PathBuf]) -> String {
    let binds: String = read_only
        .iter()
        .map(|p| {
            let q = quote(&p.to_string_lossy());
            format!("--ro-bind {q} {q} ")
        })
        .collect();
    format!(
        "bwrap --dev-bind / / {binds}--die-with-parent sh -c {}",
        quote(command)
    )
}

pub fn offline(command: &str) -> String {
    format!(
        "bwrap --dev-bind / / --unshare-net --die-with-parent sh -c {}",
        quote(command)
    )
}

fn add<T: std::ops::Add<Output = T>>(slot: &mut Option<T>, value: Option<T>) {
    if let Some(v) = value {
        *slot = Some(match slot.take() {
            Some(s) => s + v,
            None => v,
        });
    }
}

pub fn usage(output: &str) -> Usage {
    let mut u = Usage::default();
    for line in output.lines() {
        if !line.starts_with('{') {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        match v["type"].as_str() {
            Some("turn_end") => {
                let m = &v["message"]["usage"];
                add(&mut u.turns, Some(1));
                add(&mut u.output_tokens, m["output"].as_u64());
                add(&mut u.cache_read_input_tokens, m["cacheRead"].as_u64());
                add(&mut u.cache_creation_input_tokens, m["cacheWrite"].as_u64());
                add(&mut u.cost_usd, m["cost"]["total"].as_f64());
            }
            Some("step_finish") => {
                let p = &v["part"];
                add(&mut u.turns, Some(1));
                add(&mut u.output_tokens, p["tokens"]["output"].as_u64());
                add(
                    &mut u.cache_read_input_tokens,
                    p["tokens"]["cache"]["read"].as_u64(),
                );
                add(
                    &mut u.cache_creation_input_tokens,
                    p["tokens"]["cache"]["write"].as_u64(),
                );
                add(&mut u.cost_usd, p["cost"].as_f64());
            }
            _ => {
                let m = &v["usage"];
                add(&mut u.turns, v["num_turns"].as_u64());
                add(&mut u.output_tokens, m["output_tokens"].as_u64());
                add(
                    &mut u.cache_read_input_tokens,
                    m["cache_read_input_tokens"].as_u64(),
                );
                add(
                    &mut u.cache_creation_input_tokens,
                    m["cache_creation_input_tokens"].as_u64(),
                );
                add(&mut u.cost_usd, v["total_cost_usd"].as_f64());
            }
        }
    }
    u.cost_usd = u.cost_usd.map(|c| (c * 10000.0).round() / 10000.0);
    u
}

fn list(items: &[String], and: bool) -> String {
    match items.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) if and => format!("{} and {last}", rest.join(", ")),
        Some(_) => items.join(", "),
    }
}

pub fn prompt(b: &Brief) -> String {
    let head = format!(
        "Work in this directory on the task described in {}. A program runs the work in phases and verifies each one, so do only what this phase asks and then stop. `{} test` tells you whether the phase is complete. The checks may fail {} times before your edits are blocked, so read a failure before you change anything. Do not explain or summarise your work.",
        b.task, b.det, b.attempts
    );
    let phase = match b.phase {
        Phase::Spec => format!(
            "Phase spec: make the specification pass its check. You may edit only: {}.",
            list(b.spec, false)
        ),
        Phase::Red => {
            let mut s = format!(
                "Phase red: if the task requires behaviour that no test covers yet, add tests for it, with its boundary cases, in a new test file. You may edit only: {}. If every required behaviour is already tested, change nothing.",
                list(b.tests, false)
            );
            if b.covered_by_spec {
                s.push_str(" The spec conformance check already verifies every transition of the specification, so do not test those again.");
            }
            s
        }
        Phase::Green => format!(
            "Phase green: make the failing checks pass with the smallest change. You may edit only: {}. Change at most {} lines of code in total, counting every edit: a larger change is rejected. If a test cannot be satisfied because it is wrong – it contradicts the task or the specification – do not work around it and do not break the code to please it: run `{} dispute \"<test name>: <why>\"` and stop.",
            list(b.src, false),
            b.lines,
            b.det
        ),
        Phase::Refactor => {
            let parts: Vec<String> = [b.src, b.tests]
                .into_iter()
                .filter(|l| !l.is_empty())
                .map(|l| list(l, false))
                .collect();
            format!(
                "Phase refactor: make the failing checks pass without changing behaviour. You may edit: {}.",
                parts.join(" and ")
            )
        }
    };
    let mut s = format!("{head}\n\n{phase}\n\nOutput of the checks:");
    for line in b.report {
        s.push('\n');
        s.push_str(line);
    }
    s
}
