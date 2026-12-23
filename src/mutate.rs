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
    let mut found = Vec::new();
    for (idx, &piece) in pieces.iter().enumerate() {
        let line = idx + 1;
        if skip[idx] || wanted.is_some_and(|w| !w.contains(&line)) {
            continue;
        }
        let body = piece.strip_suffix('\n').unwrap_or(piece);
        for (start, end, with) in edits(body, rules, markers, &atom) {
            found.push(Mutant {
                line,
                original: body[start..end].trim().to_string(),
                changed: with.trim().to_string(),
                text: splice(&pieces, idx, start, end, &with),
            });
        }
    }
    found
}

pub fn new_lines(original: Option<&str>, text: &str) -> BTreeSet<usize> {
    TextDiff::from_lines(original.unwrap_or(""), text)
        .iter_all_changes()
        .filter(|c| c.tag() == ChangeTag::Insert)
        .filter_map(|c| c.new_index().map(|i| i + 1))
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

fn skipped(pieces: &[&str]) -> Vec<bool> {
    let mut open: Option<&'static str> = None;
    let mut out = Vec::with_capacity(pieces.len());
    for &piece in pieces {
        let mut skip = false;
        match open {
            Some(q) => {
                skip = true;
                if piece.matches(q).count() % 2 == 1 {
                    open = None;
                }
            }
            None => {
                for q in ["\"\"\"", "'''"] {
                    let n = piece.matches(q).count();
                    if n > 0 {
                        skip = true;
                        if n % 2 == 1 {
                            open = Some(q);
                        }
                        break;
                    }
                }
            }
        }
        let first = piece.trim_start();
        out.push(skip || COMMENT_STARTS.iter().any(|m| first.starts_with(m)));
    }
    out
}

struct Classes {
    code: Vec<bool>,
    strings: Vec<(usize, Option<usize>)>,
}

fn classify(body: &str, markers: &[&str]) -> Classes {
    let b = body.as_bytes();
    let mut code = vec![false; b.len()];
    let mut strings = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if (i == 0 || b[i - 1].is_ascii_whitespace())
            && markers.iter().any(|m| b[i..].starts_with(m.as_bytes()))
        {
            break;
        }
        if b[i] == b'"' || b[i] == b'\'' {
            let close = (i + 1..b.len()).find(|&j| b[j] == b[i] && b[j - 1] != b'\\');
            strings.push((i, close));
            i = close.map_or(b.len(), |j| j + 1);
            continue;
        }
        code[i] = true;
        i += 1;
    }
    Classes { code, strings }
}

fn edits(body: &str, rules: Rules, markers: &[&str], atom: &Regex) -> Vec<(usize, usize, String)> {
    let classes = classify(body, markers);
    let b = body.as_bytes();
    let (ops, junctions): (Pairs, Pairs) = match rules {
        Rules::Code => (CODE_OPS, &[]),
        Rules::Spec => (SPEC_OPS, JUNCTIONS),
    };
    let mut out = Vec::new();
    for &(from, to) in ops {
        for (s, m) in body.match_indices(from) {
            if classes.code[s] {
                out.push((s, s + m.len(), to.to_string()));
            }
        }
    }
    for &(from, to) in junctions {
        for (s, m) in body.match_indices(from) {
            if classes.code[s] && s > 0 && !b[s - 1].is_ascii_whitespace() {
                out.push((s, s + m.len(), to.to_string()));
            }
        }
    }
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let s = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        let before = s > 0 && (b[s - 1].is_ascii_alphanumeric() || b"_./&".contains(&b[s - 1]));
        let after = i < b.len() && (b[i].is_ascii_alphanumeric() || b"_.".contains(&b[i]));
        if classes.code[s] && !before && !after {
            out.push((s, i, increment(&body[s..i])));
        }
    }
    if rules == Rules::Code {
        for m in atom.find_iter(body) {
            let s = m.start();
            let before = s > 0 && (b[s - 1].is_ascii_alphanumeric() || b"_:&".contains(&b[s - 1]));
            if classes.code[s] && !before {
                out.push((s, m.end(), format!("{}_", m.as_str())));
            }
        }
        for &(q, close) in &classes.strings {
            let Some(c) = close else { continue };
            let inner = &body[q + 1..c];
            if !inner
                .chars()
                .any(|ch| ch.is_whitespace() || matches!(ch, '"' | '\'' | '\\'))
            {
                out.push((q, c + 1, format!("{}_{}", &body[q..c], &body[c..c + 1])));
            }
        }
    }
    out
}

fn increment(digits: &str) -> String {
    let mut d: Vec<u8> = digits.bytes().collect();
    let mut i = d.len();
    loop {
        if i == 0 {
            d.insert(0, b'1');
            break;
        }
        i -= 1;
        if d[i] == b'9' {
            d[i] = b'0';
        } else {
            d[i] += 1;
            break;
        }
    }
    d.into_iter().map(char::from).collect()
}

fn splice(pieces: &[&str], idx: usize, start: usize, end: usize, with: &str) -> String {
    let piece = pieces[idx];
    let body = piece.strip_suffix('\n').unwrap_or(piece);
    let eol = &piece[body.len()..];
    let mut text: String = pieces[..idx].concat();
    text += &body[..start];
    text += with;
    text += &body[end..];
    text += eol;
    text + &pieces[idx + 1..].concat()
}
