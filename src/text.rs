//! 内部切片按 UTF-8 字节计，Winc 行列从 1 开始，列按 Unicode 标量计。
use crate::Json;
use std::ops::Range;

pub fn normalize(text: &str) -> String {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.to_owned()
    }
}

const OUTSIDE: &str = "Position outside document";

fn position(pos: &Json) -> Result<(usize, usize), &'static str> {
    let index = |key: &str| {
        pos[key]
            .number()
            .and_then(|n| n.checked_sub(1))
            .ok_or(OUTSIDE)
    };
    Ok((index("line")?, index("column")?))
}

pub fn byte_column(line: &str, col: usize) -> Result<usize, &'static str> {
    line.char_indices()
        .map(|(i, _)| i)
        .chain([line.len()])
        .nth(col)
        .ok_or(OUTSIDE)
}

pub fn byte_range(text: &str, edit: &Json) -> Result<Range<usize>, &'static str> {
    let (first, left) = position(&edit["start"])?;
    let (last, right) = position(&edit["end"])?;
    if (last, right) < (first, left) {
        return Err("Inverted range");
    }
    // 一次扫描定位两个端点，找到修改区间后就停止扫描。
    let mut base = 0;
    let mut start = 0;
    for (row, line) in text.split('\n').enumerate() {
        if row == first {
            start = base + byte_column(line, left)?;
        }
        if row == last {
            return Ok(start..base + byte_column(line, right)?);
        }
        base += line.len() + 1;
    }
    Err(OUTSIDE)
}

pub fn replace(text: &mut String, edit: &Json) -> Result<(), &'static str> {
    let span = byte_range(text, edit)?;
    let replacement = normalize(edit["text"].text().ok_or("Missing text")?);
    text.replace_range(span, &replacement);
    Ok(())
}

// 引擎先编译整篇文档，下面只切分原文，不重新编码字符串和数字。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Plain,
    Prefix,
    Assignment,
    Operator,
    FieldColon,
    Block,
    Map,
    List,
    Index,
}
#[derive(Clone, Copy, Debug)]
pub struct Token<'a> {
    pub text: &'a str,
    pub start: usize,
    pub end: usize,
    pub role: Role,
    pub depth: usize,
    pub parent: Option<Role>,
}

fn scan(input: &str) -> usize {
    let bytes = input.as_bytes();
    match bytes[0] {
        b'#' => input.find('\n').unwrap_or(input.len()),
        quote @ (b'\'' | b'"') => {
            let mut i = 1;
            while i < bytes.len() {
                let c = bytes[i];
                i += 1;
                if c == quote {
                    break;
                }
                if c == b'\\' {
                    i += 1;
                }
            }
            i.min(bytes.len())
        }
        b'0'..=b'9' => {
            let mut n = bytes.iter().take_while(|c| c.is_ascii_digit()).count();
            if bytes.get(n) == Some(&b'.') && bytes.get(n + 1).is_some_and(u8::is_ascii_digit) {
                n += 1 + bytes[n + 1..]
                    .iter()
                    .take_while(|c| c.is_ascii_digit())
                    .count();
            }
            n
        }
        b'a'..=b'z' | b'A'..=b'Z' | b'_' | 128..=255 => bytes
            .iter()
            .take_while(|&&c| c.is_ascii_alphanumeric() || c == b'_' || c >= 128)
            .count(),
        _ if matches!(input.get(..3), Some("..=" | "??=")) => 3,
        _ if matches!(
            input.get(..2),
            Some(
                ".." | "=="
                    | "!="
                    | "<="
                    | ">="
                    | "+="
                    | "-="
                    | "*="
                    | "/="
                    | "%="
                    | "&&"
                    | "||"
                    | "??"
                    | "=>"
                    | "|>"
            )
        ) =>
        {
            2
        }
        _ => 1,
    }
}

fn operand_end(s: &str) -> bool {
    matches!(s, ")" | "]" | "}" | "$")
        || (!matches!(s, "return" | "in" | "if" | "for" | "while" | "else")
            && s.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '\'' | '"')))
}

pub fn tokens(input: &str) -> impl Iterator<Item = Token<'_>> {
    let mut offset = 0;
    let mut stack = Vec::new();
    let (mut prior, mut prev) = ("", "");
    std::iter::from_fn(move || {
        use Role::*;
        let tail = input[offset..].trim_start_matches([' ', '\t', '\n']);
        if tail.is_empty() {
            return None;
        }
        let start = input.len() - tail.len();
        let text = &tail[..scan(tail)];
        offset = start + text.len();
        let role = match text {
            "{" if matches!(prev, ")" | "else" | "=>") => Block,
            "{" => Map,
            "[" if operand_end(prev) => Index,
            "[" => List,
            ")" | "}" | "]" => stack.pop().unwrap_or(Plain),
            ":" if stack.last() == Some(&Map) && matches!(prior, "{" | ",") => FieldColon,
            "!" => Prefix,
            "-" if !operand_end(prev) => Prefix,
            "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "??=" => Assignment,
            "+" | "-" | "*" | "/" | "%" | "==" | "!=" | "<" | "<=" | ">" | ">=" | "&&" | "||"
            | "in" | "??" | "=>" | "|>" | "?" | ":" => Operator,
            _ => Plain,
        };
        let token = Token {
            text,
            start,
            end: offset,
            role,
            depth: stack.len(),
            parent: stack.last().copied(),
        };
        if matches!(text, "(" | "{" | "[") {
            stack.push(role);
        }
        if !text.starts_with('#') {
            (prior, prev) = (prev, text);
        }
        Some(token)
    })
}
