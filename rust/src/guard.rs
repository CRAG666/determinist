use crate::files::Kind;
use crate::state::{Phase, State};

#[derive(Clone, Debug)]
pub struct Edit<'a> {
    pub kind: Option<Kind>,
    pub name: &'a str,
    pub state: State,
    pub lines_after: u64,
    pub step_lines: u64,
}

pub fn kinds(phase: Phase) -> &'static str {
    match phase {
        Phase::Spec => "spec",
        Phase::Red => "tests",
        Phase::Green => "src",
        Phase::Refactor => "src or tests",
    }
}

pub fn denial(edit: &Edit) -> Option<String> {
    let name = edit.name;
    let phase = edit.state.phase;
    let kind = match edit.kind {
        None => {
            return Some(format!(
                "{name} matches no glob in det.toml and cannot be edited: a person lists it under spec, tests, src or free"
            ));
        }
        Some(Kind::Free) => return None,
        Some(Kind::Rules) => return Some("det rules cannot be edited".to_string()),
        Some(kind) => kind,
    };
    let allowed = match phase {
        Phase::Spec => Kind::Spec,
        Phase::Red => Kind::Tests,
        Phase::Green | Phase::Refactor => Kind::Src,
    };
    let refactor_ok = phase == Phase::Refactor && kind == Kind::Tests;
    if kind != allowed && !refactor_ok {
        let kind_name = match kind {
            Kind::Spec => "spec",
            Kind::Tests => "tests",
            _ => "src",
        };
        let hint = if phase == Phase::Green && kind == Kind::Tests {
            ". If the test is wrong, run `det dispute \"<test>: <why>\"`"
        } else {
            ""
        };
        return Some(format!(
            "{} phase: only {} can be edited, and {name} is {kind_name}{hint}",
            phase.name(),
            kinds(phase)
        ));
    }
    if edit.state.budget == 0 {
        return Some("attempt budget spent: stop trying changes. Record the cause with `det hypothesis \"...\"` or stop and report".to_string());
    }
    if phase == Phase::Green && edit.lines_after > edit.step_lines {
        return Some(format!(
            "this edit would bring the phase to {} changed lines of code and the limit is {}: make the checks pass with a smaller change",
            edit.lines_after, edit.step_lines
        ));
    }
    None
}

pub fn proposed(
    current: &str,
    content: Option<&str>,
    old: Option<&str>,
    new: Option<&str>,
    replace_all: bool,
) -> String {
    if let Some(content) = content {
        return content.to_string();
    }
    let old = old.unwrap_or("");
    let new = new.unwrap_or("");
    if replace_all {
        current.replace(old, new)
    } else {
        current.replacen(old, new, 1)
    }
}
