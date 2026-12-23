use std::path::Path;
use std::time::Duration;

use crate::exec;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Example {
    pub line: usize,
    pub command: String,
    pub output: String,
    pub code: i32,
}

const OPEN: &str = "```example";
const SAMPLE: &str = "```sample";
const CLOSE: &str = "```";
const LIMIT: usize = 200;

/// What the code must do once the task is done.
pub fn parse(task: &str) -> Vec<Example> {
    blocks(task, OPEN)
}

/// What the tools around the code really do today: it must hold before any work starts.
pub fn samples(task: &str) -> Vec<Example> {
    blocks(task, SAMPLE)
}

fn blocks(task: &str, open: &str) -> Vec<Example> {
    let mut examples = Vec::new();
    let mut current: Option<Example> = None;
    let mut inside = false;
    for (index, text) in task.lines().enumerate() {
        let line = index + 1;
        if !inside {
            inside = text == open;
            continue;
        }
        if text == CLOSE {
            inside = false;
            examples.extend(current.take());
        } else if let Some(command) = text.strip_prefix("$ ") {
            examples.extend(current.take());
            current = Some(Example {
                line,
                command: command.into(),
                output: String::new(),
                code: 0,
            });
        } else if let Some(code) = exit_code(text) {
            if let Some(example) = current.take() {
                examples.push(Example { code, ..example });
            }
        } else if let Some(example) = current.as_mut() {
            example.output.push_str(text);
            example.output.push('\n');
        }
    }
    examples
}

fn exit_code(text: &str) -> Option<i32> {
    text.strip_prefix("[exit ")?.strip_suffix(']')?.parse().ok()
}

pub fn contradictions(examples: &[Example]) -> Vec<String> {
    let mut found = Vec::new();
    for (later_index, later) in examples.iter().enumerate() {
        for earlier in &examples[..later_index] {
            if earlier.command == later.command
                && (earlier.output != later.output || earlier.code != later.code)
            {
                found.push(format!(
                    "the examples at lines {} and {} give different results for `{}`",
                    earlier.line, later.line, later.command
                ));
            }
        }
    }
    found
}

pub fn failures(root: &Path, examples: &[Example], limit: Duration) -> Vec<String> {
    let mut found = Vec::new();
    for example in examples {
        let (outcome, code) = exec::run_coded(&example.command, root, Some(limit), &[]);
        let line = example.line;
        let command = &example.command;
        if outcome.timed_out {
            found.push(format!("line {line}: `{command}` did not finish"));
        } else if code.unwrap_or(-1) != example.code {
            found.push(format!(
                "line {line}: `{command}` exited with {}, the contract says {}",
                code.unwrap_or(-1),
                example.code
            ));
        } else if outcome.output != example.output {
            found.push(format!(
                "line {line}: `{command}` printed `{}`, the contract says `{}`",
                shown(&outcome.output),
                shown(&example.output)
            ));
        }
    }
    found
}

fn shown(text: &str) -> String {
    text.replace('\n', "\\n").chars().take(LIMIT).collect()
}
