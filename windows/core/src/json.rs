//! 작은 JSON(외부 크레이트 없이). 응답은 느슨하게 읽는다: 모르는 필드는 무시하고, 형식이 다르면 `None`.
//! C#판(System.Text.Json)과 같게 끝에 붙은 쉼표와 주석(`//`, `/* */`)을 허용하고, 앞의 UTF-8 BOM은 건너뛴다.

use std::fmt::Write as _;
use std::ops::Index;

/// 너무 깊게 겹친 입력으로 스택이 넘치지 않게 막는 깊이.
const MAX_DEPTH: usize = 128;

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    /// 소수점·지수 없이 쓰였고 `i64`에 들어가는 정수
    Int(i64),
    Float(f64),
    String(String),
    Array(Vec<Json>),
    /// 쓴 순서를 지킨다(설정 파일을 늘 같은 순서로 쓰려고). 같은 키가 여럿이면 뒤의 것을 쓴다.
    Object(Vec<(String, Json)>),
}

static NULL: Json = Json::Null;

impl Json {
    /// UTF-8 JSON 한 개. 깨졌으면 `None`.
    pub fn parse(data: &[u8]) -> Option<Json> {
        let data = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
        let mut parser = Parser { data, pos: 0, depth: 0 };
        let value = parser.value()?;
        parser.skip_space()?;
        (parser.pos == data.len()).then_some(value)
    }

    pub fn parse_str(text: &str) -> Option<Json> {
        Json::parse(text.as_bytes())
    }

    /// 맨 바깥이 객체일 때만(C#판 `Json.Object`).
    pub fn parse_object(data: &[u8]) -> Option<Json> {
        Json::parse(data).filter(Json::is_object)
    }

    /// 객체를 만든다.
    pub fn object<K: Into<String>>(members: impl IntoIterator<Item = (K, Json)>) -> Json {
        Json::Object(members.into_iter().map(|(key, value)| (key.into(), value)).collect())
    }

    pub fn is_object(&self) -> bool {
        matches!(self, Json::Object(_))
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Json::Null)
    }

    /// 객체의 값. 객체가 아니거나 키가 없으면 `None`(값이 `null`이면 `Some(Null)`).
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(members) => members.iter().rev().find(|(name, _)| name == key).map(|(_, value)| value),
            _ => None,
        }
    }

    /// 키가 있는지(값이 `null`이어도 참).
    pub fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// 객체를 따라 내려간 값. 중간에 객체가 아니면 `Null`. 예: `root.path(&["paidTier", "name"])`
    pub fn path(&self, keys: &[&str]) -> &Json {
        keys.iter().fold(self, |node, key| &node[key])
    }

    pub fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Array(items) => Some(items),
            _ => None,
        }
    }

    /// 배열 안의 객체들(배열이 아니면 비어 있다).
    pub fn objects(&self) -> impl Iterator<Item = &Json> {
        self.as_array().unwrap_or(&[]).iter().filter(|item| item.is_object())
    }

    /// 숫자, 또는 숫자로 읽히는 문자열(앞뒤 공백 허용). 비유한 값(`1e999`, `"inf"`)은 받지 않는다.
    pub fn f64(&self) -> Option<f64> {
        match self {
            Json::Int(value) => Some(*value as f64),
            Json::Float(value) if value.is_finite() => Some(*value),
            Json::String(text) => text.trim().parse::<f64>().ok().filter(|value| value.is_finite()),
            _ => None,
        }
    }

    /// 정수로 딱 떨어지는 숫자(문자열은 받지 않는다).
    pub fn i64(&self) -> Option<i64> {
        match self {
            Json::Int(value) => Some(*value),
            Json::Float(value) if value.is_finite() && value.fract() == 0.0 && value.abs() < 9e15 => Some(*value as i64),
            _ => None,
        }
    }

    pub fn str(&self) -> Option<&str> {
        match self {
            Json::String(text) => Some(text),
            _ => None,
        }
    }

    pub fn bool(&self) -> Option<bool> {
        match self {
            Json::Bool(value) => Some(*value),
            _ => None,
        }
    }

    /// 한 줄로 쓴다.
    pub fn to_compact(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, None, 0);
        out
    }

    /// 두 칸 들여쓰기(System.Text.Json의 WriteIndented와 같은 모양).
    pub fn to_pretty(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, Some(2), 0);
        out
    }

    fn write(&self, out: &mut String, indent: Option<usize>, level: usize) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
            Json::Int(value) => {
                let _ = write!(out, "{value}");
            }
            Json::Float(value) if value.is_finite() => {
                let _ = write!(out, "{value}");
            }
            Json::Float(_) => out.push_str("null"),
            Json::String(text) => write_string(out, text),
            Json::Array(items) => {
                if items.is_empty() {
                    out.push_str("[]");
                    return;
                }
                out.push('[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    new_line(out, indent, level + 1);
                    item.write(out, indent, level + 1);
                }
                new_line(out, indent, level);
                out.push(']');
            }
            Json::Object(members) => {
                if members.is_empty() {
                    out.push_str("{}");
                    return;
                }
                out.push('{');
                for (index, (key, value)) in members.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    new_line(out, indent, level + 1);
                    write_string(out, key);
                    out.push(':');
                    if indent.is_some() {
                        out.push(' ');
                    }
                    value.write(out, indent, level + 1);
                }
                new_line(out, indent, level);
                out.push('}');
            }
        }
    }
}

impl Index<&str> for Json {
    type Output = Json;

    /// 없는 키는 `Null`(C#판 `JsonNode["key"]`처럼 이어서 읽을 수 있게).
    fn index(&self, key: &str) -> &Json {
        self.get(key).unwrap_or(&NULL)
    }
}

impl From<&str> for Json {
    fn from(value: &str) -> Json {
        Json::String(value.to_owned())
    }
}

impl From<String> for Json {
    fn from(value: String) -> Json {
        Json::String(value)
    }
}

impl From<bool> for Json {
    fn from(value: bool) -> Json {
        Json::Bool(value)
    }
}

impl From<i64> for Json {
    fn from(value: i64) -> Json {
        Json::Int(value)
    }
}

impl From<i32> for Json {
    fn from(value: i32) -> Json {
        Json::Int(value.into())
    }
}

impl From<f64> for Json {
    fn from(value: f64) -> Json {
        Json::Float(value)
    }
}

impl<T: Into<Json>> From<Option<T>> for Json {
    fn from(value: Option<T>) -> Json {
        value.map_or(Json::Null, Into::into)
    }
}

impl<T: Into<Json>> From<Vec<T>> for Json {
    fn from(values: Vec<T>) -> Json {
        Json::Array(values.into_iter().map(Into::into).collect())
    }
}

fn new_line(out: &mut String, indent: Option<usize>, level: usize) {
    if let Some(width) = indent {
        out.push('\n');
        out.extend(std::iter::repeat_n(' ', width * level));
    }
}

fn write_string(out: &mut String, text: &str) {
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            control if (control as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", control as u32);
            }
            other => out.push(other),
        }
    }
    out.push('"');
}

struct Parser<'a> {
    data: &'a [u8],
    pos: usize,
    depth: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.data.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.pos += 1;
        Some(byte)
    }

    /// 공백과 주석을 건너뛴다. 닫히지 않은 주석이면 `None`.
    fn skip_space(&mut self) -> Option<()> {
        loop {
            match self.peek() {
                Some(b' ' | b'\t' | b'\n' | b'\r') => self.pos += 1,
                Some(b'/') => match self.data.get(self.pos + 1) {
                    Some(b'/') => {
                        let rest = &self.data[self.pos..];
                        self.pos += rest.iter().position(|&byte| byte == b'\n').unwrap_or(rest.len());
                    }
                    Some(b'*') => {
                        let rest = &self.data[self.pos + 2..];
                        let end = rest.windows(2).position(|pair| pair == b"*/")?;
                        self.pos += 2 + end + 2;
                    }
                    _ => return Some(()),
                },
                _ => return Some(()),
            }
        }
    }

    fn value(&mut self) -> Option<Json> {
        self.skip_space()?;
        match self.peek()? {
            b'{' => self.object(),
            b'[' => self.array(),
            b'"' => self.string().map(Json::String),
            b't' => self.literal(b"true", Json::Bool(true)),
            b'f' => self.literal(b"false", Json::Bool(false)),
            b'n' => self.literal(b"null", Json::Null),
            b'-' | b'0'..=b'9' => self.number(),
            _ => None,
        }
    }

    fn literal(&mut self, word: &[u8], value: Json) -> Option<Json> {
        if self.data[self.pos..].starts_with(word) {
            self.pos += word.len();
            Some(value)
        } else {
            None
        }
    }

    fn enter(&mut self) -> Option<()> {
        self.depth += 1;
        (self.depth <= MAX_DEPTH).then_some(())
    }

    fn object(&mut self) -> Option<Json> {
        self.enter()?;
        self.pos += 1;
        let mut members = Vec::new();
        loop {
            self.skip_space()?;
            match self.peek()? {
                // 빈 객체, 또는 끝에 붙은 쉼표 뒤
                b'}' => {
                    self.pos += 1;
                    break;
                }
                b'"' => {}
                _ => return None,
            }
            let key = self.string()?;
            self.skip_space()?;
            if self.next()? != b':' {
                return None;
            }
            let value = self.value()?;
            members.push((key, value));
            self.skip_space()?;
            match self.next()? {
                b',' => continue,
                b'}' => break,
                _ => return None,
            }
        }
        self.depth -= 1;
        Some(Json::Object(members))
    }

    fn array(&mut self) -> Option<Json> {
        self.enter()?;
        self.pos += 1;
        let mut items = Vec::new();
        loop {
            self.skip_space()?;
            if self.peek()? == b']' {
                self.pos += 1;
                break;
            }
            items.push(self.value()?);
            self.skip_space()?;
            match self.next()? {
                b',' => continue,
                b']' => break,
                _ => return None,
            }
        }
        self.depth -= 1;
        Some(Json::Array(items))
    }

    fn string(&mut self) -> Option<String> {
        self.pos += 1;
        let mut bytes = Vec::new();
        loop {
            let byte = self.next()?;
            match byte {
                b'"' => break,
                b'\\' => {
                    let escaped = match self.next()? {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => self.unicode_escape()?,
                        _ => return None,
                    };
                    let mut buffer = [0; 4];
                    bytes.extend_from_slice(escaped.encode_utf8(&mut buffer).as_bytes());
                }
                0..=0x1F => return None,
                other => bytes.push(other),
            }
        }
        String::from_utf8(bytes).ok()
    }

    /// `\uXXXX`(서로게이트 쌍이면 다음 `\uXXXX`까지). 짝이 없는 서로게이트는 U+FFFD로 바꾼다.
    fn unicode_escape(&mut self) -> Option<char> {
        let high = self.hex4()?;
        if (0xD800..0xDC00).contains(&high) {
            if self.data[self.pos..].starts_with(b"\\u") {
                let save = self.pos;
                self.pos += 2;
                let low = self.hex4()?;
                if (0xDC00..0xE000).contains(&low) {
                    let code = 0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00);
                    return char::from_u32(code);
                }
                self.pos = save;
            }
            return Some('\u{FFFD}');
        }
        Some(char::from_u32(high).unwrap_or('\u{FFFD}'))
    }

    fn hex4(&mut self) -> Option<u32> {
        let digits = self.data.get(self.pos..self.pos + 4)?;
        let text = std::str::from_utf8(digits).ok()?;
        if !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        self.pos += 4;
        u32::from_str_radix(text, 16).ok()
    }

    /// `-?(0|[1-9]\d*)(\.\d+)?([eE][+-]?\d+)?`
    fn number(&mut self) -> Option<Json> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.next()? {
            b'0' => {}
            b'1'..=b'9' => self.digits(),
            _ => return None,
        }
        let mut integral = true;
        if self.peek() == Some(b'.') {
            integral = false;
            self.pos += 1;
            if !self.peek()?.is_ascii_digit() {
                return None;
            }
            self.digits();
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            integral = false;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !self.peek()?.is_ascii_digit() {
                return None;
            }
            self.digits();
        }
        let text = std::str::from_utf8(&self.data[start..self.pos]).ok()?;
        if integral {
            if let Ok(value) = text.parse::<i64>() {
                return Some(Json::Int(value));
            }
        }
        text.parse::<f64>().ok().filter(|value| value.is_finite()).map(Json::Float)
    }

    fn digits(&mut self) {
        while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            self.pos += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_values_leniently() {
        let root = Json::parse_object(
            br#"{"a": 1, "b": [1.5, "x", null, true], "c": {"d": "2.5"}, // comment
            "e": 12345678901234567, /* block */ "f": -0.5e2,}"#,
        )
        .unwrap();
        assert_eq!(root["a"].i64(), Some(1));
        assert_eq!(root["b"].as_array().unwrap().len(), 4);
        assert_eq!(root.path(&["c", "d"]).f64(), Some(2.5), "숫자 문자열");
        assert_eq!(root.path(&["c", "d"]).i64(), None, "문자열은 정수로 읽지 않음");
        assert_eq!(root["e"].i64(), Some(12_345_678_901_234_567));
        assert_eq!(root["f"].f64(), Some(-50.0));
        assert_eq!(root["f"].i64(), Some(-50), "정수로 떨어지는 소수");
        assert!(root["missing"].is_null());
        assert!(root.path(&["a", "b"]).is_null(), "객체가 아니면 Null");
        assert_eq!(root["b"].objects().count(), 0);
    }

    #[test]
    fn rejects_broken_input() {
        for text in ["", "{", "{\"a\":}", "[1,,2]", "{,}", "01", "1.", "\"a\nb\"", "{} x", "/* open", "tru"] {
            assert_eq!(Json::parse_str(text), None, "{text}");
        }
        assert_eq!(Json::parse_object(b"[1]"), None, "객체가 아님");
        let deep = "[".repeat(200) + &"]".repeat(200);
        assert_eq!(Json::parse_str(&deep), None, "너무 깊음");
    }

    #[test]
    fn rejects_non_finite_numbers() {
        assert_eq!(Json::parse_str("1e999"), None, "오버플로된 지수");
        assert_eq!(Json::parse_str(r#"{"a": "inf"}"#).unwrap()["a"].f64(), None, "문자열 inf");
        assert_eq!(Json::parse_str(r#"{"a": "NaN"}"#).unwrap()["a"].f64(), None, "문자열 NaN");
    }

    #[test]
    fn strings_and_escapes() {
        let value = Json::parse(b"\xEF\xBB\xBF\"\\uC548\\uB155 \\ud83d\\ude00 \\ud800x \\\"q\\\" \\/\"").unwrap();
        assert_eq!(value.str(), Some("안녕 😀 \u{FFFD}x \"q\" /"));
        let text = "줄\n바꿈 \"따옴표\" \\ \u{1}";
        let round = Json::parse_str(&Json::from(text).to_compact()).unwrap();
        assert_eq!(round.str(), Some(text));
    }

    #[test]
    fn duplicate_keys_use_the_last() {
        let root = Json::parse_str(r#"{"a": 1, "a": 2}"#).unwrap();
        assert_eq!(root["a"].i64(), Some(2));
    }

    #[test]
    fn writes_like_system_text_json() {
        let value = Json::object([
            ("name", Json::from("x")),
            ("list", Json::from(vec![1, 2])),
            ("empty", Json::Array(vec![])),
            ("inner", Json::object([("ok", Json::from(true))])),
            ("half", Json::from(0.5)),
            ("nan", Json::from(f64::NAN)),
        ]);
        assert_eq!(
            value.to_compact(),
            r#"{"name":"x","list":[1,2],"empty":[],"inner":{"ok":true},"half":0.5,"nan":null}"#
        );
        assert_eq!(
            value.to_pretty(),
            "{\n  \"name\": \"x\",\n  \"list\": [\n    1,\n    2\n  ],\n  \"empty\": [],\n  \"inner\": {\n    \"ok\": true\n  },\n  \"half\": 0.5,\n  \"nan\": null\n}"
        );
    }
}
