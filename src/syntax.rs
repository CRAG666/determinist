use std::cmp::Reverse;
use std::collections::BTreeSet;

use tree_sitter::{Node, Parser, Tree};

use crate::mutate::Mutant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Rust,
    Python,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Site {
    pub line: usize,
    pub original: String,
    pub changed: String,
    pub start: usize,
    pub end: usize,
    pub replacement: String,
    pub scope: Option<(usize, usize)>,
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

// Kinds whose inside the compiler evaluates, or reads token by token: nothing there can wait for run time.
const FIXED: &[&str] = &[
    "const_item",
    "static_item",
    "const_block",
    "const_parameter",
    "enum_variant",
    "attribute_item",
    "inner_attribute_item",
    "macro_invocation",
    "macro_definition",
    "array_type",
    "type_arguments",
    "closure_parameters",
    "extern_modifier",
];

const BLOCKS: &[&str] = &[
    "block",
    "unsafe_block",
    "async_block",
    "const_block",
    "gen_block",
    "try_block",
    "if_expression",
    "match_expression",
    "loop_expression",
    "while_expression",
    "for_expression",
];

const NESTING: usize = 3;

struct Switch<'a> {
    number: u32,
    site: &'a Site,
    start: usize,
    end: usize,
}

pub fn mutants(language: Language, text: &str, wanted: Option<&BTreeSet<usize>>) -> Vec<Mutant> {
    sites(language, text, wanted)
        .into_iter()
        .map(|site| Mutant {
            line: site.line,
            text: seeded(text, &site),
            original: site.original,
            changed: site.changed,
        })
        .collect()
}

fn parsed(language: Language, text: &str) -> Option<Tree> {
    let grammar: tree_sitter::Language = match language {
        Language::Rust => tree_sitter_rust::LANGUAGE.into(),
        Language::Python => tree_sitter_python::LANGUAGE.into(),
    };
    let mut parser = Parser::new();
    parser.set_language(&grammar).ok()?;
    parser.parse(text, None)
}

/// The first line the grammar cannot read, if any.
pub fn broken(language: Language, text: &str) -> Option<usize> {
    let tree = parsed(language, text)?;
    let mut node = tree.root_node();
    if !node.has_error() {
        return None;
    }
    while let Some(child) = (0..node.child_count())
        .filter_map(|index| node.child(index))
        .find(|child| child.has_error() || child.is_missing())
    {
        node = child;
    }
    Some(node.start_position().row + 1)
}

pub fn sites(language: Language, text: &str, wanted: Option<&BTreeSet<usize>>) -> Vec<Site> {
    let Some(tree) = parsed(language, text) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    visit(
        tree.root_node(),
        text,
        language == Language::Python,
        &mut found,
    );
    found.sort_by_key(|site| site.start);
    found.retain(|site| wanted.is_none_or(|lines| lines.contains(&site.line)));
    found
}

pub fn seeded(text: &str, site: &Site) -> String {
    format!(
        "{}{}{}",
        &text[..site.start],
        site.replacement,
        &text[site.end..]
    )
}

pub fn switched(text: &str, numbered: &[(u32, &Site)]) -> (String, Vec<u32>) {
    let mut switches: Vec<Switch> = numbered
        .iter()
        .filter_map(|&(number, site)| {
            site.scope.map(|(start, end)| Switch {
                number,
                site,
                start,
                end,
            })
        })
        .collect();
    switches.sort_by_key(|switch| (switch.start, Reverse(switch.end)));
    let mut around: Vec<usize> = Vec::new();
    switches.retain(|switch| {
        around.retain(|end| switch.start < *end);
        let shallow = around.len() < NESTING;
        if shallow {
            around.push(switch.end);
        }
        shallow
    });
    let kept: BTreeSet<u32> = switches.iter().map(|switch| switch.number).collect();
    let numbers = numbered
        .iter()
        .map(|(number, _)| *number)
        .filter(|number| kept.contains(number))
        .collect();
    (rendered(text, (0, text.len()), &switches, None), numbers)
}

fn rendered(
    text: &str,
    (from, until): (usize, usize),
    switches: &[Switch],
    seed: Option<&Site>,
) -> String {
    let mut pieces: Vec<(usize, usize, String)> = seed
        .iter()
        .map(|site| (site.start, site.end, site.replacement.clone()))
        .collect();
    let mut rest = switches;
    while let Some((outer, tail)) = rest.split_first() {
        let inside = tail
            .iter()
            .take_while(|switch| switch.start < outer.end)
            .count();
        let (inner, after) = tail.split_at(inside);
        rest = after;
        if seed.is_none_or(|site| outer.end <= site.start || site.end <= outer.start) {
            let scope = (outer.start, outer.end);
            pieces.push((
                outer.start,
                outer.end,
                format!(
                    "(if ::std::env::var(\"DET_BUG\").is_ok_and(|bug| bug == \"{}\") {{ {} }} else {{ {} }})",
                    outer.number,
                    rendered(text, scope, inner, Some(outer.site)),
                    rendered(text, scope, inner, None)
                ),
            ));
        }
    }
    pieces.sort_by_key(|piece| piece.0);
    let mut output = String::new();
    let mut cursor = from;
    for (start, end, replacement) in pieces {
        output.push_str(&text[cursor..start]);
        output.push_str(&replacement);
        cursor = end;
    }
    output.push_str(&text[cursor..until]);
    output
}

fn source<'a>(node: Node, text: &'a str) -> &'a str {
    &text[node.start_byte()..node.end_byte()]
}

fn children(node: Node) -> impl Iterator<Item = Node> {
    (0..node.child_count()).filter_map(move |index| node.child(index))
}

fn site(
    node: Node,
    start: usize,
    end: usize,
    changed: &str,
    text: &str,
    scope: Option<Node>,
) -> Site {
    Site {
        line: node.start_position().row + 1,
        original: text[start..end].to_string(),
        changed: changed.to_string(),
        start,
        end,
        replacement: changed.to_string(),
        scope: scope.map(|whole| (whole.start_byte(), whole.end_byte())),
    }
}

fn visit(node: Node, text: &str, fixed: bool, found: &mut Vec<Site>) {
    inspect(node, text, fixed, found);
    for index in 0..node.child_count() {
        if let Some(child) = node.child(index) {
            let field = node.field_name_for_child(index);
            visit(child, text, fixed || fixes(node, child, field), found);
        }
    }
}

// Fixed as well: a pattern but not its match guard, an array length, a tuple field number, a `const fn`.
fn fixes(parent: Node, child: Node, field: Option<&str>) -> bool {
    let kind = child.kind();
    FIXED.contains(&kind)
        || matches!(field, Some("length" | "field"))
        || field == Some("pattern") && kind != "match_pattern"
        || parent.kind() == "match_pattern" && field != Some("condition")
        || kind == "function_item"
            && children(child)
                .filter(|modifiers| modifiers.kind() == "function_modifiers")
                .flat_map(children)
                .any(|modifier| modifier.kind() == "const")
}

// At the start of a block, what opens with a block is a whole statement: `{ unsafe { x } == 0 }` does not parse.
fn opens_block(scope: Node, text: &str) -> bool {
    let mut first = scope;
    loop {
        let kind = first.kind();
        if BLOCKS.contains(&kind)
            || kind == "macro_invocation" && source(first, text).ends_with('}')
        {
            return true;
        }
        let Some(child) = first.child(0) else {
            return false;
        };
        first = child;
    }
}

// A `&`, written or implied by a method call, gives a constant value a static lifetime; an `if` in its place gives a temporary.
fn promoted(scope: Node, text: &str) -> bool {
    let mut composite = scope.kind() == "call_expression";
    let mut inner = scope;
    while let Some(outer) = inner.parent() {
        match outer.kind() {
            "reference_expression" => return true,
            "parenthesized_expression"
            | "unary_expression"
            | "binary_expression"
            | "type_cast_expression"
            | "range_expression"
            | "call_expression" => {}
            "array_expression"
            | "tuple_expression"
            | "struct_expression"
            | "field_initializer_list"
            | "field_initializer" => composite = true,
            "arguments" if constructs(outer, text) => composite = true,
            "field_expression" | "index_expression" => {
                return composite && outer.child(0) == Some(inner);
            }
            _ => return false,
        }
        inner = outer;
    }
    false
}

fn constructs(arguments: Node, text: &str) -> bool {
    arguments
        .parent()
        .and_then(|call| call.child_by_field_name("function"))
        .is_some_and(|function| {
            matches!(function.kind(), "identifier" | "scoped_identifier")
                && source(function, text)
                    .rsplit(':')
                    .next()
                    .is_some_and(|name| name.starts_with(char::is_uppercase))
        })
}

// Under `as`, and as the lowest value of a signed type under its minus, a literal takes its type from where it stands.
fn positioned(literal: Node, value: u128) -> bool {
    let lowest =
        value.is_power_of_two() && matches!(value.trailing_zeros(), 7 | 15 | 31 | 63 | 127);
    let mut inner = literal;
    while let Some(outer) = inner.parent() {
        match outer.kind() {
            "type_cast_expression" => return true,
            "unary_expression" if lowest => return true,
            "unary_expression" | "parenthesized_expression" => inner = outer,
            _ => return false,
        }
    }
    false
}

// A temporary that is borrowed dies at the end of the `if` block, before the value that may hold the borrow is used.
fn lends(node: Node) -> bool {
    let borrowed = match node.kind() {
        "closure_expression" => return false,
        "reference_expression" | "field_expression" | "match_expression" => {
            node.child_by_field_name("value")
        }
        _ => None,
    };
    borrowed.is_some_and(|value| !settled(value)) || children(node).any(lends)
}

fn settled(node: Node) -> bool {
    let kind = node.kind();
    match kind {
        "identifier" | "self" | "scoped_identifier" => true,
        "field_expression" | "index_expression" | "parenthesized_expression" => {
            node.named_child(0).is_some_and(settled)
        }
        "unary_expression" => {
            node.child(0).is_some_and(|sign| sign.kind() == "*")
                && node.named_child(0).is_some_and(settled)
        }
        _ => kind.ends_with("_literal"),
    }
}

fn inspect(node: Node, text: &str, fixed: bool, found: &mut Vec<Site>) {
    let kind = node.kind();
    let whole = || (!fixed && !promoted(node, text)).then_some(node);
    if OPERATOR_PARENTS.contains(&kind) {
        // `name + "more"` and `name + &more` join strings, which have no `-`.
        let joined = node.child_by_field_name("right").is_some_and(|right| {
            matches!(
                right.kind(),
                "reference_expression" | "string_literal" | "raw_string_literal"
            )
        });
        let statement = opens_block(node, text);
        for child in children(node) {
            if child.is_named() {
                continue;
            }
            if let Some((_, changed)) = OPERATORS.iter().find(|(from, _)| *from == child.kind()) {
                let scope = whole().filter(|_| !(statement || joined && child.kind() == "+"));
                found.push(site(
                    child,
                    child.start_byte(),
                    child.end_byte(),
                    changed,
                    text,
                    scope,
                ));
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
            found.push(site(
                node,
                node.start_byte(),
                node.end_byte(),
                changed,
                text,
                whole(),
            ));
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
            let scope = whole().filter(|_| !positioned(node, value));
            found.push(site(
                node,
                node.start_byte(),
                node.end_byte(),
                &changed,
                text,
                scope,
            ));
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
                    let scope = whole().filter(|_| !literal.starts_with('b'));
                    found.push(site(node, inner_start, inner_end, &changed, text, scope));
                }
            }
        }
    }
    if kind == "unary_expression" {
        for bang in children(node).filter(|child| child.kind() == "!") {
            found.push(site(
                bang,
                bang.start_byte(),
                bang.end_byte(),
                "",
                text,
                whole(),
            ));
        }
    }
    if kind == "not_operator"
        && let Some(operand) = node.child(node.child_count().saturating_sub(1))
    {
        found.push(site(
            node,
            node.start_byte(),
            operand.start_byte(),
            "",
            text,
            None,
        ));
    }
    if kind == "call_expression"
        && let Some(function) = node.child_by_field_name("function")
    {
        let arguments = node.child_by_field_name("arguments");
        if function.kind() == "identifier" && source(function, text) == "Some" {
            let scope = whole().filter(|_| !arguments.is_some_and(lends));
            found.push(site(
                node,
                node.start_byte(),
                node.end_byte(),
                "None",
                text,
                scope,
            ));
        }
        if function.kind() == "field_expression"
            && let Some(field) = function.child_by_field_name("field")
        {
            let swapped = match source(field, text) {
                "min" => Some("max"),
                "max" => Some("min"),
                "is_some" => Some("is_none"),
                "is_none" => Some("is_some"),
                "is_ok" => Some("is_err"),
                "is_err" => Some("is_ok"),
                _ => None,
            };
            if let Some(swapped) = swapped {
                let lending = children(function).chain(arguments).any(lends);
                let scope = (!fixed && !lending).then_some(node);
                found.push(site(
                    field,
                    field.start_byte(),
                    field.end_byte(),
                    swapped,
                    text,
                    scope,
                ));
            }
        }
    }
}
