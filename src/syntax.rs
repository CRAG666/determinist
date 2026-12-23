use std::collections::BTreeSet;

use tree_sitter::{Node, Parser};

use crate::mutate::Mutant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Rust,
    Python,
}

pub fn language(suffix: &str) -> Option<Language> {
    match suffix {
        ".rs" => Some(Language::Rust),
        ".py" => Some(Language::Python),
        _ => None,
    }
}

const OPERATORS: &[(&str, &str)] = &[
    (">=", ">"),
    ("<=", "<"),
    (">", ">="),
    ("<", "<="),
    ("==", "!="),
    ("!=", "=="),
    ("+", "-"),
    ("-", "+"),
    ("&&", "||"),
    ("||", "&&"),
    ("and", "or"),
    ("or", "and"),
];

const OPERATOR_PARENTS: &[&str] = &[
    "binary_expression",
    "binary_operator",
    "boolean_operator",
    "comparison_operator",
];

struct Edit {
    start: usize,
    end: usize,
    row: usize,
    changed: String,
}

pub fn mutants(language: Language, text: &str, wanted: Option<&BTreeSet<usize>>) -> Vec<Mutant> {
    let grammar: tree_sitter::Language = match language {
        Language::Rust => tree_sitter_rust::LANGUAGE.into(),
        Language::Python => tree_sitter_python::LANGUAGE.into(),
    };
    let mut parser = Parser::new();
    if parser.set_language(&grammar).is_err() {
        return Vec::new();
    }
    let Some(tree) = parser.parse(text, None) else {
        return Vec::new();
    };
    let mut edits = Vec::new();
    visit(tree.root_node(), text, &mut edits);
    edits.sort_by_key(|edit| edit.start);
    edits
        .into_iter()
        .filter(|edit| wanted.is_none_or(|lines| lines.contains(&(edit.row + 1))))
        .map(|edit| Mutant {
            line: edit.row + 1,
            original: text[edit.start..edit.end].to_string(),
            text: format!(
                "{}{}{}",
                &text[..edit.start],
                edit.changed,
                &text[edit.end..]
            ),
            changed: edit.changed,
        })
        .collect()
}

fn source<'a>(node: Node, text: &'a str) -> &'a str {
    &text[node.start_byte()..node.end_byte()]
}

fn edit(node: Node, start: usize, end: usize, changed: &str) -> Edit {
    Edit {
        start,
        end,
        row: node.start_position().row,
        changed: changed.to_string(),
    }
}

fn visit(node: Node, text: &str, edits: &mut Vec<Edit>) {
    inspect(node, text, edits);
    for index in 0..node.child_count() {
        if let Some(child) = node.child(index) {
            visit(child, text, edits);
        }
    }
}

fn inspect(node: Node, text: &str, edits: &mut Vec<Edit>) {
    let kind = node.kind();
    if OPERATOR_PARENTS.contains(&kind) {
        for index in 0..node.child_count() {
            let Some(child) = node.child(index) else {
                continue;
            };
            if child.is_named() {
                continue;
            }
            if let Some((_, changed)) = OPERATORS.iter().find(|(from, _)| *from == child.kind()) {
                edits.push(edit(child, child.start_byte(), child.end_byte(), changed));
            }
        }
    }
    if matches!(kind, "boolean_literal" | "true" | "false") && node.is_named() {
        let flipped = match source(node, text) {
            "true" => Some("false"),
            "false" => Some("true"),
            "True" => Some("False"),
            "False" => Some("True"),
            _ => None,
        };
        if let Some(changed) = flipped {
            edits.push(edit(node, node.start_byte(), node.end_byte(), changed));
        }
    }
    if matches!(kind, "integer_literal" | "integer") {
        let literal = source(node, text);
        let digits_end = literal
            .find(|character: char| !(character.is_ascii_digit() || character == '_'))
            .unwrap_or(literal.len());
        let (digits, suffix) = literal.split_at(digits_end);
        let digits: String = digits
            .chars()
            .filter(|character| *character != '_')
            .collect();
        let radix = suffix.starts_with(['x', 'X', 'b', 'B', 'o', 'O']);
        if let Ok(value) = digits.parse::<u128>()
            && !radix
        {
            let changed = format!("{}{suffix}", value + 1);
            edits.push(edit(node, node.start_byte(), node.end_byte(), &changed));
        }
    }
    if matches!(kind, "string_literal" | "string") {
        let literal = source(node, text);
        if let Some(open) = literal.find(['"', '\'']) {
            let rest = &literal[open..];
            let delimiter = if rest.starts_with("\"\"\"") || rest.starts_with("'''") {
                &rest[..3]
            } else {
                &rest[..1]
            };
            let width = delimiter.len();
            if let Some(inner) = literal.get(open + width..literal.len() - width)
                && literal.ends_with(delimiter)
            {
                let inner_start = node.start_byte() + open + width;
                let inner_end = node.end_byte() - width;
                let plain = !inner.contains(char::is_whitespace);
                if !inner.is_empty() && plain {
                    let changed = format!("{inner}_");
                    edits.push(edit(node, inner_start, inner_end, &changed));
                }
            }
        }
    }
    if kind == "unary_expression" {
        for index in 0..node.child_count() {
            if let Some(bang) = node.child(index).filter(|child| child.kind() == "!") {
                edits.push(edit(bang, bang.start_byte(), bang.end_byte(), ""));
            }
        }
    }
    if kind == "not_operator"
        && let Some(operand) = node.child(node.child_count().saturating_sub(1))
    {
        edits.push(edit(node, node.start_byte(), operand.start_byte(), ""));
    }
    if kind == "call_expression"
        && let Some(function) = node.child_by_field_name("function")
    {
        if function.kind() == "identifier" && source(function, text) == "Some" {
            edits.push(edit(node, node.start_byte(), node.end_byte(), "None"));
        }
        if function.kind() == "field_expression"
            && let Some(field) = function.child_by_field_name("field")
        {
            let swapped = match source(field, text) {
                "min" => Some("max"),
                "max" => Some("min"),
                _ => None,
            };
            if let Some(swapped) = swapped {
                edits.push(edit(field, field.start_byte(), field.end_byte(), swapped));
            }
        }
    }
}
