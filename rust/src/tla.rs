use serde_json::{Map, Value, json};

pub fn parse_state(text: &str) -> Result<Value, String> {
    let mut p = Parser { s: text, i: 0 };
    let mut out = Map::new();
    p.eat("/\\");
    loop {
        p.eat_ws();
        let name = p.word().ok_or_else(|| p.err("a name"))?;
        p.eat_ws();
        p.expect("=")?;
        out.insert(name.to_string(), p.value()?);
        p.eat_ws();
        if !p.eat("/\\") {
            break;
        }
    }
    if !p.rest().is_empty() {
        return Err(p.err("'/\\' or end of input"));
    }
    Ok(Value::Object(out))
}

pub fn canonical(value: &Value) -> String {
    match value {
        Value::Array(items) => format!(
            "[{}]",
            items.iter().map(canonical).collect::<Vec<_>>().join(",")
        ),
        Value::Object(o) if o.len() == 1 && o.contains_key("#tup") => canonical(&o["#tup"]),
        Value::Object(o) if o.len() == 1 && o.contains_key("#bigint") => {
            o["#bigint"].as_str().unwrap_or_default().to_string()
        }
        Value::Object(o) if o.len() == 1 && (o.contains_key("#set") || o.contains_key("#map")) => {
            let key = if o.contains_key("#set") {
                "#set"
            } else {
                "#map"
            };
            let mut parts: Vec<String> = o[key]
                .as_array()
                .into_iter()
                .flatten()
                .map(canonical)
                .collect();
            parts.sort();
            format!("{{\"{key}\":[{}]}}", parts.join(","))
        }
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys
                .iter()
                .map(|k| format!("{}:{}", json!(k), canonical(&o[*k])))
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        other => other.to_string(),
    }
}

struct Parser<'a> {
    s: &'a str,
    i: usize,
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.s[self.i..]
    }

    fn eat_ws(&mut self) {
        self.i += self.rest().len() - self.rest().trim_start().len();
    }

    fn eat(&mut self, token: &str) -> bool {
        let hit = self.rest().starts_with(token);
        if hit {
            self.i += token.len();
        }
        hit
    }

    fn expect(&mut self, token: &str) -> Result<(), String> {
        if self.eat(token) {
            Ok(())
        } else {
            Err(self.err(&format!("'{token}'")))
        }
    }

    fn err(&self, expected: &str) -> String {
        let found: String = self.rest().chars().take(12).collect();
        let found = if found.is_empty() {
            "end of input".into()
        } else {
            format!("{found:?}")
        };
        format!("expected {expected}, found {found}")
    }

    fn word(&mut self) -> Option<&'a str> {
        let r = self.rest();
        let n = r
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(r.len());
        self.i += n;
        (n > 0).then(|| &r[..n])
    }

    fn int(&mut self) -> Option<i64> {
        let r = self.rest();
        let body = r.strip_prefix('-').unwrap_or(r);
        let digits = body.len() - body.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if digits == 0 {
            return None;
        }
        let len = r.len() - body.len() + digits;
        self.i += len;
        r[..len].parse().ok()
    }

    fn list(&mut self, close: &str) -> Result<Vec<Value>, String> {
        let mut out = Vec::new();
        self.eat_ws();
        while !self.eat(close) {
            if !out.is_empty() {
                self.expect(",")?;
            }
            out.push(self.value()?);
            self.eat_ws();
        }
        Ok(out)
    }

    fn value(&mut self) -> Result<Value, String> {
        self.eat_ws();
        let r = self.rest();
        match r.chars().next() {
            Some('{') => {
                self.i += 1;
                Ok(json!({"#set": self.list("}")?}))
            }
            Some('<') if r.starts_with("<<") => {
                self.i += 2;
                Ok(Value::Array(self.list(">>")?))
            }
            Some('[') => {
                self.i += 1;
                let mut map = Map::new();
                loop {
                    self.eat_ws();
                    let name = self.word().ok_or_else(|| self.err("a field name"))?;
                    self.eat_ws();
                    self.expect("|->")?;
                    map.insert(name.to_string(), self.value()?);
                    self.eat_ws();
                    if self.eat("]") {
                        return Ok(Value::Object(map));
                    }
                    self.expect(",")?;
                }
            }
            Some('(') => {
                self.i += 1;
                let mut pairs = Vec::new();
                loop {
                    let key = self.value()?;
                    self.eat_ws();
                    self.expect(":>")?;
                    pairs.push(json!([key, self.value()?]));
                    self.eat_ws();
                    if self.eat(")") {
                        return Ok(json!({"#map": pairs}));
                    }
                    self.expect("@@")?;
                }
            }
            Some('"') => {
                self.i += 1;
                let mut out = String::new();
                loop {
                    let c = self
                        .rest()
                        .chars()
                        .next()
                        .ok_or_else(|| self.err("a closing '\"'"))?;
                    self.i += c.len_utf8();
                    match c {
                        '"' => return Ok(Value::String(out)),
                        '\\' => {
                            let e = self
                                .rest()
                                .chars()
                                .next()
                                .ok_or_else(|| self.err("an escape"))?;
                            self.i += e.len_utf8();
                            out.push(e);
                        }
                        c => out.push(c),
                    }
                }
            }
            Some(c) if c == '-' || c.is_ascii_digit() => {
                let n = self.int().ok_or_else(|| self.err("an integer"))?;
                if self.eat("..") {
                    let m = self.int().ok_or_else(|| self.err("an integer"))?;
                    Ok(json!({"#set": (n..=m).collect::<Vec<i64>>()}))
                } else {
                    Ok(json!(n))
                }
            }
            Some(c) if c.is_alphabetic() => Ok(match self.word().unwrap_or_default() {
                "TRUE" => json!(true),
                "FALSE" => json!(false),
                w => json!(w),
            }),
            _ => Err(self.err("a value")),
        }
    }
}
