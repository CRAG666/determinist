use serde_json::{Map, Value, json};

pub fn parse_state(text: &str) -> Result<Value, String> {
    let mut parser = Parser { text, position: 0 };
    let mut fields = Map::new();
    parser.eat("/\\");
    loop {
        parser.eat_ws();
        let name = parser.word().ok_or_else(|| parser.err("a name"))?;
        parser.eat_ws();
        parser.expect("=")?;
        fields.insert(name.to_string(), parser.value()?);
        parser.eat_ws();
        if !parser.eat("/\\") {
            break;
        }
    }
    if !parser.rest().is_empty() {
        return Err(parser.err("'/\\' or end of input"));
    }
    Ok(Value::Object(fields))
}

pub fn canonical(value: &Value) -> String {
    match value {
        Value::Array(items) => format!(
            "[{}]",
            items.iter().map(canonical).collect::<Vec<_>>().join(",")
        ),
        Value::Object(object) if object.len() == 1 && object.contains_key("#tup") => {
            canonical(&object["#tup"])
        }
        Value::Object(object) if object.len() == 1 && object.contains_key("#bigint") => {
            object["#bigint"].as_str().unwrap_or_default().to_string()
        }
        Value::Object(object)
            if object.len() == 1
                && (object.contains_key("#set") || object.contains_key("#map")) =>
        {
            let key = if object.contains_key("#set") {
                "#set"
            } else {
                "#map"
            };
            let mut parts: Vec<String> = object[key]
                .as_array()
                .into_iter()
                .flatten()
                .map(canonical)
                .collect();
            parts.sort();
            format!("{{\"{key}\":[{}]}}", parts.join(","))
        }
        Value::Object(object) => {
            let mut keys: Vec<&String> = object.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys
                .iter()
                .map(|key| format!("{}:{}", json!(key), canonical(&object[*key])))
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        other => other.to_string(),
    }
}

struct Parser<'a> {
    text: &'a str,
    position: usize,
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.position..]
    }

    fn eat_ws(&mut self) {
        self.position += self.rest().len() - self.rest().trim_start().len();
    }

    fn eat(&mut self, token: &str) -> bool {
        let hit = self.rest().starts_with(token);
        if hit {
            self.position += token.len();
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
        let remaining = self.rest();
        let length = remaining
            .find(|character: char| !(character.is_alphanumeric() || character == '_'))
            .unwrap_or(remaining.len());
        self.position += length;
        (length > 0).then(|| &remaining[..length])
    }

    fn int(&mut self) -> Option<i64> {
        let remaining = self.rest();
        let body = remaining.strip_prefix('-').unwrap_or(remaining);
        let digits = body.len()
            - body
                .trim_start_matches(|character: char| character.is_ascii_digit())
                .len();
        if digits == 0 {
            return None;
        }
        let length = remaining.len() - body.len() + digits;
        self.position += length;
        remaining[..length].parse().ok()
    }

    fn list(&mut self, close: &str) -> Result<Vec<Value>, String> {
        let mut values = Vec::new();
        self.eat_ws();
        while !self.eat(close) {
            if !values.is_empty() {
                self.expect(",")?;
            }
            values.push(self.value()?);
            self.eat_ws();
        }
        Ok(values)
    }

    fn value(&mut self) -> Result<Value, String> {
        self.eat_ws();
        let remaining = self.rest();
        match remaining.chars().next() {
            Some('{') => {
                self.position += 1;
                Ok(json!({"#set": self.list("}")?}))
            }
            Some('<') if remaining.starts_with("<<") => {
                self.position += 2;
                Ok(Value::Array(self.list(">>")?))
            }
            Some('[') => {
                self.position += 1;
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
                self.position += 1;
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
                self.position += 1;
                let mut string = String::new();
                loop {
                    let character = self
                        .rest()
                        .chars()
                        .next()
                        .ok_or_else(|| self.err("a closing '\"'"))?;
                    self.position += character.len_utf8();
                    match character {
                        '"' => return Ok(Value::String(string)),
                        '\\' => {
                            let escaped = self
                                .rest()
                                .chars()
                                .next()
                                .ok_or_else(|| self.err("an escape"))?;
                            self.position += escaped.len_utf8();
                            string.push(escaped);
                        }
                        character => string.push(character),
                    }
                }
            }
            Some(character) if character == '-' || character.is_ascii_digit() => {
                let start = self.int().ok_or_else(|| self.err("an integer"))?;
                if self.eat("..") {
                    let end = self.int().ok_or_else(|| self.err("an integer"))?;
                    Ok(json!({"#set": (start..=end).collect::<Vec<i64>>()}))
                } else {
                    Ok(json!(start))
                }
            }
            Some(character) if character.is_alphabetic() => {
                Ok(match self.word().unwrap_or_default() {
                    "TRUE" => json!(true),
                    "FALSE" => json!(false),
                    word => json!(word),
                })
            }
            _ => Err(self.err("a value")),
        }
    }
}
