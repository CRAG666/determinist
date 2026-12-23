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
    pub behaviour: Option<&'a str>,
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

pub fn quote(text: &str) -> String {
    if !text.is_empty()
        && text.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b'_' | b'@' | b'%' | b'+' | b'=' | b':' | b',' | b'.' | b'/' | b'-'
                )
        })
    {
        return text.to_string();
    }
    format!("'{}'", text.replace('\'', "'\"'\"'"))
}

pub fn sandboxed(command: &str, read_only: &[PathBuf]) -> String {
    let binds: String = read_only
        .iter()
        .map(|path| {
            let quoted = quote(&path.to_string_lossy());
            format!("--ro-bind {quoted} {quoted} ")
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
    if let Some(value) = value {
        *slot = Some(match slot.take() {
            Some(current) => current + value,
            None => value,
        });
    }
}

pub fn usage(output: &str) -> Usage {
    let mut totals = Usage::default();
    for line in output.lines() {
        if !line.starts_with('{') {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        match value["type"].as_str() {
            Some("turn_end") => {
                let metrics = &value["message"]["usage"];
                add(&mut totals.turns, Some(1));
                add(&mut totals.output_tokens, metrics["output"].as_u64());
                add(
                    &mut totals.cache_read_input_tokens,
                    metrics["cacheRead"].as_u64(),
                );
                add(
                    &mut totals.cache_creation_input_tokens,
                    metrics["cacheWrite"].as_u64(),
                );
                add(&mut totals.cost_usd, metrics["cost"]["total"].as_f64());
            }
            Some("step_finish") => {
                let part = &value["part"];
                add(&mut totals.turns, Some(1));
                add(&mut totals.output_tokens, part["tokens"]["output"].as_u64());
                add(
                    &mut totals.cache_read_input_tokens,
                    part["tokens"]["cache"]["read"].as_u64(),
                );
                add(
                    &mut totals.cache_creation_input_tokens,
                    part["tokens"]["cache"]["write"].as_u64(),
                );
                add(&mut totals.cost_usd, part["cost"].as_f64());
            }
            _ => {
                let metrics = &value["usage"];
                add(&mut totals.turns, value["num_turns"].as_u64());
                add(&mut totals.output_tokens, metrics["output_tokens"].as_u64());
                add(
                    &mut totals.cache_read_input_tokens,
                    metrics["cache_read_input_tokens"].as_u64(),
                );
                add(
                    &mut totals.cache_creation_input_tokens,
                    metrics["cache_creation_input_tokens"].as_u64(),
                );
                add(&mut totals.cost_usd, value["total_cost_usd"].as_f64());
            }
        }
    }
    totals.cost_usd = totals
        .cost_usd
        .map(|cost| (cost * 10000.0).round() / 10000.0);
    totals
}

fn list(items: &[String], and: bool) -> String {
    match items.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) if and => format!("{} and {last}", rest.join(", ")),
        Some(_) => items.join(", "),
    }
}

pub fn prompt(brief: &Brief) -> String {
    let head = format!(
        "Work in this directory on the task described in {}. A program runs the work in phases and verifies each one, so do only what this phase asks and then stop. `{} test` tells you whether the phase is complete. The checks may fail {} times before your edits are blocked, so read a failure before you change anything. Do not explain or summarise your work.",
        brief.task, brief.det, brief.attempts
    );
    let phase = match brief.phase {
        Phase::Spec => format!(
            "Phase spec: make the specification pass its check. You may edit only: {}.",
            list(brief.spec, false)
        ),
        Phase::Red => {
            let mut text = format!(
                "Phase red: if the task requires behaviour that no test covers yet, add tests for it, with its boundary cases, in a new test file. You may edit only: {}. If every required behaviour is already tested, change nothing.",
                list(brief.tests, false)
            );
            if let Some(number) = brief.behaviour {
                text.push_str(&format!(
                    " The task numbers its behaviours. Each number needs a test whose name starts with it in lowercase, such as `{}_refuses_an_empty_name`, and red is complete when every number has one.",
                    number.to_lowercase()
                ));
            }
            text.push_str(" Every literal the code must return or depend on needs a test that pins it. Do not change a test file that is already accepted: add a new one.");
            if brief.covered_by_spec {
                text.push_str(" The spec conformance check already verifies every transition of the specification, so do not test those again.");
            }
            text
        }
        Phase::Green => format!(
            "Phase green: make the failing checks pass with the smallest change. You may edit only: {}. Change at most {} lines of code in total, counting every edit: a larger change is rejected. If a test cannot be satisfied because it is wrong – it contradicts the task or the specification – do not work around it and do not break the code to please it: run `{} dispute \"<test name>: <why>\"` and stop. Code accepted in an earlier cycle is part of the contract: a test that contradicts it is wrong.",
            list(brief.src, false),
            brief.lines,
            brief.det
        ),
        Phase::Refactor => {
            let parts: Vec<String> = [brief.src, brief.tests]
                .into_iter()
                .filter(|names| !names.is_empty())
                .map(|names| list(names, false))
                .collect();
            format!(
                "Phase refactor: make the failing checks pass without changing behaviour. You may edit: {}. For a seeded bug that survives, add the test that tells the difference, or remove the code if nothing requires it. If the contract requires the code and no test can tell the difference, run `{} object \"<file>:<line> <why>\"` and go on with the rest.",
                parts.join(" and "),
                brief.det
            )
        }
    };
    let mut text = format!("{head}\n\n{phase}\n\nOutput of the checks:");
    for line in brief.report {
        text.push('\n');
        text.push_str(line);
    }
    text
}
