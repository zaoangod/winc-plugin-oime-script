//! Winc 消息与清单共用的 JSON 编解码。保留请求 ID 的原始数字表示。
use std::{collections::BTreeMap, fmt::Write, ops::Index};

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(String),
    Str(String),
    Array(Vec<Json>),
    Object(BTreeMap<String, Json>),
}

macro_rules! obj {
    ($($key:literal : $value:expr),* $(,)?) => {
        $crate::json::Json::Object(std::collections::BTreeMap::from([
            $(($key.to_owned(), $crate::json::Json::from($value))),*
        ]))
    };
}

impl From<&str> for Json {
    fn from(s: &str) -> Self {
        Self::Str(s.to_owned())
    }
}
impl From<String> for Json {
    fn from(s: String) -> Self {
        Self::Str(s)
    }
}
impl From<usize> for Json {
    fn from(v: usize) -> Self {
        Self::Number(v.to_string())
    }
}
impl From<i32> for Json {
    fn from(v: i32) -> Self {
        Self::Number(v.to_string())
    }
}
impl From<Vec<Json>> for Json {
    fn from(v: Vec<Json>) -> Self {
        Self::Array(v)
    }
}

impl Index<&str> for Json {
    type Output = Self;
    fn index(&self, key: &str) -> &Self {
        if let Self::Object(map) = self {
            map.get(key).unwrap_or(&Self::Null)
        } else {
            &Self::Null
        }
    }
}

impl Json {
    pub fn text(&self) -> Option<&str> {
        if let Self::Str(s) = self {
            Some(s)
        } else {
            None
        }
    }
    pub fn array(&self) -> &[Self] {
        if let Self::Array(v) = self { v } else { &[] }
    }
    pub fn number(&self) -> Option<usize> {
        if let Self::Number(n) = self {
            n.parse().ok()
        } else {
            None
        }
    }
    pub fn parse(input: &str) -> Result<Self, &'static str> {
        let mut parser = Parser(input);
        let value = parser.value(0).ok_or("Invalid JSON")?;
        if !parser.0.trim().is_empty() {
            return Err("Trailing JSON input");
        }
        Ok(value)
    }
    pub fn encode(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }
    fn write(&self, out: &mut String) {
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Self::Number(n) => out.push_str(n),
            Self::Str(s) => quoted(s, out),
            Self::Array(values) => {
                out.push('[');
                for (i, value) in values.iter().enumerate() {
                    if i != 0 {
                        out.push(',')
                    }
                    value.write(out);
                }
                out.push(']');
            }
            Self::Object(map) => {
                out.push('{');
                for (i, (key, value)) in map.iter().enumerate() {
                    if i != 0 {
                        out.push(',')
                    }
                    quoted(key, out);
                    out.push(':');
                    value.write(out);
                }
                out.push('}');
            }
        }
    }
}

fn quoted(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\0'..='\x1f' => write!(out, "\\u{:04x}", c as u32).unwrap(),
            _ => out.push(c),
        }
    }
    out.push('"');
}

struct Parser<'a>(&'a str);
impl Parser<'_> {
    fn take(&mut self, prefix: &str) -> bool {
        if let Some(rest) = self.0.strip_prefix(prefix) {
            self.0 = rest;
            true
        } else {
            false
        }
    }
    fn space(&mut self) {
        self.0 = self.0.trim_start_matches([' ', '\n', '\t', '\r']);
    }
    fn value(&mut self, depth: u8) -> Option<Json> {
        if depth >= 96 {
            return None;
        }
        self.space();
        if self.take("{") {
            let mut map = BTreeMap::new();
            self.space();
            while !self.take("}") {
                if !map.is_empty() {
                    self.take(",").then_some(())?;
                    self.space();
                }
                let key = self.string()?;
                self.space();
                self.take(":").then_some(())?;
                map.insert(key, self.value(depth + 1)?);
                self.space();
            }
            Some(Json::Object(map))
        } else if self.take("[") {
            let mut values = vec![];
            self.space();
            while !self.take("]") {
                if !values.is_empty() {
                    self.take(",").then_some(())?;
                }
                values.push(self.value(depth + 1)?);
                self.space();
            }
            Some(Json::Array(values))
        } else if self.take("null") {
            Some(Json::Null)
        } else if self.take("false") {
            Some(Json::Bool(false))
        } else if self.take("true") {
            Some(Json::Bool(true))
        } else if self.0.starts_with('"') {
            self.string().map(Json::Str)
        } else {
            let start = self.0;
            self.take("-");
            if !self.take("0") {
                self.digits()?
            }
            if self.take(".") {
                self.digits()?
            }
            if self.take("e") || self.take("E") {
                if !self.take("+") {
                    self.take("-");
                }
                self.digits()?;
            }
            Some(Json::Number(start[..start.len() - self.0.len()].to_owned()))
        }
    }
    fn digits(&mut self) -> Option<()> {
        let n = self.0.bytes().take_while(u8::is_ascii_digit).count();
        self.0 = &self.0[n..];
        (n > 0).then_some(())
    }
    fn hex(&mut self) -> Option<u16> {
        let s = self.0.get(..4)?;
        if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        self.0 = &self.0[4..];
        u16::from_str_radix(s, 16).ok()
    }
    fn string(&mut self) -> Option<String> {
        self.take("\"").then_some(())?;
        let mut out = String::new();
        loop {
            let n = self
                .0
                .bytes()
                .position(|b| b == b'"' || b == b'\\' || b < 32)?;
            out.push_str(&self.0[..n]);
            self.0 = &self.0[n..];
            if self.take("\"") {
                return Some(out);
            }
            self.take("\\").then_some(())?;
            let escaped = self.0.chars().next()?;
            self.0 = &self.0[escaped.len_utf8()..];
            out.push(match escaped {
                '"' | '\\' | '/' => escaped,
                't' => '\t',
                'b' => '\x08',
                'f' => '\x0c',
                'n' => '\n',
                'r' => '\r',
                'u' => {
                    let hi = self.hex()?;
                    if (0xd800..=0xdbff).contains(&hi) {
                        self.take("\\u").then_some(())?;
                        char::decode_utf16([hi, self.hex()?]).next()?.ok()?
                    } else {
                        char::from_u32(hi.into())?
                    }
                }
                _ => return None,
            });
        }
    }
}

#[test]
fn round_trip() {
    let v = Json::parse(r#"{"字":"\ud83d\ude00\u0000\"\\\n","n":[-2e+10,null,true,0.5]}"#).unwrap();
    assert_eq!(v["字"].text(), Some("😀\0\"\\\n"));
    assert_eq!(Json::parse(&v.encode()).unwrap(), v);
    for invalid in [
        r#""\ud800""#,
        r#""\ud800\u0061""#,
        "01",
        "[0,]",
        "-",
        "1.",
        "1e",
        r#"{"x":}"#,
    ] {
        assert!(Json::parse(invalid).is_err());
    }
}
