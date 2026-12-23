use std::collections::BTreeSet;

use regex::Regex;
use similar::{ChangeTag, TextDiff};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rules {
    Code,
    Spec,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mutant {
    pub line: usize,
    pub original: String,
    pub changed: String,
    pub text: String,
}

const CODE_OPS: &[(&str, &str)] = &[
    (" >= ", " > "),
    (" <= ", " < "),
    (" > ", " >= "),
    (" < ", " <= "),
    (" == ", " != "),
    (" != ", " == "),
    (" + ", " - "),
    (" - ", " + "),
    (" and ", " or "),
    (" or ", " and "),
    (" && ", " || "),
    (" || ", " && "),
    (" not ", " "),
];

const SPEC_OPS: &[(&str, &str)] = &[
    (" >= ", " > "),
    (" <= ", " < "),
    (" > ", " >= "),
    (" < ", " <= "),
    (" = ", " # "),
    (" # ", " = "),
    (" + ", " - "),
    (" - ", " + "),
    (" \\in ", " \\notin "),
    (" \\notin ", " \\in "),
];

type Pairs = &'static [(&'static str, &'static str)];

const JUNCTIONS: Pairs = &[(" /\\ ", " \\/ "), (" \\/ ", " /\\ ")];

const COMMENT_STARTS: &[&str] = &[
    "#",
    "//",
    "--",
    "*",
    "/*",
    "\\*",
    "(*",
    "@doc",
    "@moduledoc",
];

pub fn mutants(
    suffix: &str,
    text: &str,
    rules: Rules,
    wanted: Option<&BTreeSet<usize>>,
) -> Vec<Mutant> {
    let markers = markers(suffix);
    let atom = Regex::new(r":[a-z_][A-Za-z0-9_]*").unwrap();
    let pieces: Vec<&str> = text.split_inclusive('\n').collect();
    let skip = skipped(&pieces);
    let initial = initial_values(&pieces, rules);
    let mut found = Vec::new();
    for (index, &piece) in pieces.iter().enumerate() {
        let line = index + 1;
        if skip[index] || wanted.is_some_and(|wanted_lines| !wanted_lines.contains(&line)) {
            continue;
        }
        let body = piece.strip_suffix('\n').unwrap_or(piece);
        for (start, end, with) in edits(body, rules, markers, &atom, !initial[index]) {
            found.push(Mutant {
                line,
                original: body[start..end].trim().to_string(),
                changed: with.trim().to_string(),
                text: splice(&pieces, index, start, end, &with),
            });
        }
    }
    found
}

pub fn new_lines(original: Option<&str>, text: &str) -> BTreeSet<usize> {
    TextDiff::from_lines(original.unwrap_or(""), text)
        .iter_all_changes()
        .filter(|change| change.tag() == ChangeTag::Insert)
        .filter_map(|change| change.new_index().map(|index| index + 1))
        .collect()
}

fn markers(suffix: &str) -> &'static [&'static str] {
    match suffix {
        ".py" | ".ex" | ".exs" | ".rb" | ".sh" | ".pl" | ".r" | ".jl" | ".yml" | ".toml" => &["#"],
        ".php" => &["#", "//"],
        ".js" | ".jsx" | ".ts" | ".tsx" | ".go" | ".rs" | ".c" | ".h" | ".cc" | ".cpp" | ".hpp"
        | ".java" | ".cs" | ".dart" | ".kt" | ".swift" | ".scala" | ".zig" => &["//"],
        ".sql" | ".lua" | ".hs" | ".elm" => &["--"],
        ".tla" => &["\\*"],
        _ => &["#", "//", "--", "\\*"],
    }
}

/// The lines of a spec's `Init`. No invariant can tell one starting number from
/// another, so the numbers there are not changed: count down from a constant instead.
fn initial_values(pieces: &[&str], rules: Rules) -> Vec<bool> {
    let mut inside = false;
    pieces
        .iter()
        .map(|piece| {
            if piece.starts_with("Init ==") {
                inside = rules == Rules::Spec;
            } else if !piece.starts_with([' ', '\t']) {
                inside = false;
            }
            inside
        })
        .collect()
}

fn skipped(pieces: &[&str]) -> Vec<bool> {
    let mut open: Option<&'static str> = None;
    let mut flags = Vec::with_capacity(pieces.len());
    for &piece in pieces {
        let mut skip = false;
        match open {
            Some(quote) => {
                skip = true;
                if piece.matches(quote).count() % 2 == 1 {
                    open = None;
                }
            }
            None => {
                for quote in ["\"\"\"", "'''"] {
                    let count = piece.matches(quote).count();
                    if count > 0 {
                        skip = true;
                        if count % 2 == 1 {
                            open = Some(quote);
                        }
                        break;
                    }
                }
            }
        }
        let first = piece.trim_start();
        flags.push(
            skip || COMMENT_STARTS
                .iter()
                .any(|comment_start| first.starts_with(comment_start)),
        );
    }
    flags
}

struct Classes {
    code: Vec<bool>,
    strings: Vec<(usize, Option<usize>)>,
}

fn classify(body: &str, markers: &[&str]) -> Classes {
    let bytes = body.as_bytes();
    let mut code = vec![false; bytes.len()];
    let mut strings = Vec::new();
    let mut position = 0;
    while position < bytes.len() {
        if (position == 0 || bytes[position - 1].is_ascii_whitespace())
            && markers
                .iter()
                .any(|marker| bytes[position..].starts_with(marker.as_bytes()))
        {
            break;
        }
        if bytes[position] == b'"' || bytes[position] == b'\'' {
            let close = (position + 1..bytes.len()).find(|&close_position| {
                bytes[close_position] == bytes[position] && bytes[close_position - 1] != b'\\'
            });
            strings.push((position, close));
            position = close.map_or(bytes.len(), |close_position| close_position + 1);
            continue;
        }
        code[position] = true;
        position += 1;
    }
    Classes { code, strings }
}

fn edits(
    body: &str,
    rules: Rules,
    markers: &[&str],
    atom: &Regex,
    numbers: bool,
) -> Vec<(usize, usize, String)> {
    let classes = classify(body, markers);
    let bytes = body.as_bytes();
    let (ops, junctions): (Pairs, Pairs) = match rules {
        Rules::Code => (CODE_OPS, &[]),
        Rules::Spec => (SPEC_OPS, JUNCTIONS),
    };
    let mut replacements = Vec::new();
    for &(from, to) in ops {
        for (start, found) in body.match_indices(from) {
            if classes.code[start] {
                replacements.push((start, start + found.len(), to.to_string()));
            }
        }
    }
    for &(from, to) in junctions {
        for (start, found) in body.match_indices(from) {
            if classes.code[start] && start > 0 && !bytes[start - 1].is_ascii_whitespace() {
                replacements.push((start, start + found.len(), to.to_string()));
            }
        }
    }
    let mut position = 0;
    while position < bytes.len() {
        if !bytes[position].is_ascii_digit() {
            position += 1;
            continue;
        }
        let start = position;
        while position < bytes.len() && bytes[position].is_ascii_digit() {
            position += 1;
        }
        let before = start > 0
            && (bytes[start - 1].is_ascii_alphanumeric() || b"_./&".contains(&bytes[start - 1]));
        let after = position < bytes.len()
            && (bytes[position].is_ascii_alphanumeric() || b"_.".contains(&bytes[position]));
        if numbers && classes.code[start] && !before && !after {
            replacements.push((start, position, increment(&body[start..position])));
        }
    }
    if rules == Rules::Code {
        for found in atom.find_iter(body) {
            let start = found.start();
            let before = start > 0
                && (bytes[start - 1].is_ascii_alphanumeric() || b"_:&".contains(&bytes[start - 1]));
            if classes.code[start] && !before {
                replacements.push((start, found.end(), format!("{}_", found.as_str())));
            }
        }
        for &(quote, close) in &classes.strings {
            let Some(close_position) = close else {
                continue;
            };
            let inner = &body[quote + 1..close_position];
            if !inner.chars().any(|character| {
                character.is_whitespace() || matches!(character, '"' | '\'' | '\\')
            }) {
                replacements.push((
                    quote,
                    close_position + 1,
                    format!(
                        "{}_{}",
                        &body[quote..close_position],
                        &body[close_position..close_position + 1]
                    ),
                ));
            }
        }
    }
    replacements
}

fn increment(digits: &str) -> String {
    let mut digit_bytes: Vec<u8> = digits.bytes().collect();
    let mut position = digit_bytes.len();
    loop {
        if position == 0 {
            digit_bytes.insert(0, b'1');
            break;
        }
        position -= 1;
        if digit_bytes[position] == b'9' {
            digit_bytes[position] = b'0';
        } else {
            digit_bytes[position] += 1;
            break;
        }
    }
    digit_bytes.into_iter().map(char::from).collect()
}

fn splice(pieces: &[&str], index: usize, start: usize, end: usize, with: &str) -> String {
    let piece = pieces[index];
    let body = piece.strip_suffix('\n').unwrap_or(piece);
    let eol = &piece[body.len()..];
    let mut text: String = pieces[..index].concat();
    text += &body[..start];
    text += with;
    text += &body[end..];
    text += eol;
    text + &pieces[index + 1..].concat()
}
