//! 布局只调整完整容器。间距和缩进使用全文的词法上下文，选区外的字节保持不变。
use crate::{
    Json,
    align::{self, Line},
    layout,
    style::Style,
    text::{Role, Token, byte_range, tokens},
};
use oime_script::Engine;
use std::ops::Range;

fn comment_parts(text: &str) -> Option<(&str, &str)> {
    let rest = text.trim_start_matches('#');
    let prefix = &text[..text.len() - rest.len()];
    (!prefix.is_empty()).then(|| (prefix, rest.trim_start()))
}

fn line_text<'a>(
    line: &str,
    span: Range<usize>,
    base: usize,
    row: impl Iterator<Item = Token<'a>>,
    style: &Style,
) -> String {
    let mut out = String::new();
    let mut cursor = 0;
    let mut prev = None;
    for token in row {
        let start = token.start - base;
        // 不在选区与相邻标记的交界处凭空加空格。
        let boundary =
            start == cursor && (start == span.end || prev.is_some() && cursor == span.start);
        if cursor < span.start || start > span.end || boundary {
            out.push_str(&line[cursor..start]);
        } else if let Some(p) = prev {
            if style.space(p, token) {
                out.push(' ')
            }
        } else {
            let continuation =
                token.role == Role::Operator || matches!(token.text, "." | ".." | "..=");
            out.push_str(&style.indent.repeat(token.depth + usize::from(continuation)));
        }
        if style.space_after_comment_marker
            && start >= span.start
            && token.end - base <= span.end
            && let Some((prefix, body)) = comment_parts(token.text)
        {
            out.push_str(prefix);
            if !body.is_empty() {
                out.push(' ');
                out.push_str(body);
            }
        } else {
            out.push_str(token.text);
        }
        prev = Some(token);
        cursor = token.end - base;
    }
    if cursor < span.start || span.end < line.len() {
        out.push_str(&line[cursor..]);
    }
    out.truncate(out.len() - (line.len() - span.end));
    out.drain(..span.start);
    out
}

fn render(source: &str, span: Range<usize>, style: &Style, limit: usize) -> Result<String, String> {
    let suffix = source.len() - span.end;
    let layout = layout::layout(source, span.start, suffix, style);
    let end = layout.len() - suffix;
    let mut iter = tokens(&layout).peekable();
    let mut base = 0;
    let mut rows = vec![];
    let mut blanks = 0;
    let mut size = 0;
    for line in layout.split('\n') {
        let stop = base + line.len();
        if base > end {
            break;
        }
        let first = iter.peek().filter(|t| t.start < stop).copied();
        let row = std::iter::from_fn(|| iter.next_if(|t| t.start < stop));
        if stop < span.start {
            row.for_each(drop);
        } else {
            let left = span.start.saturating_sub(base);
            let right = end.min(stop) - base;
            let full = left == 0 && right == line.len();
            // 选区末尾的换行不算一行空白。
            if full && first.is_none() && base != end {
                blanks += 1;
            } else {
                blanks = 0;
            }
            if blanks <= style.max_blanks {
                let text = line_text(line, left..right, base, row, style);
                size += text.len() + usize::from(!rows.is_empty());
                if size > limit {
                    return Err("Formatted script exceeds source byte limit".into());
                }
                rows.push(Line {
                    text,
                    level: first.filter(|_| full).map(|t| t.depth),
                    parent: first.and_then(|t| t.parent),
                });
            }
        }
        base = stop + 1;
    }
    align::align(&mut rows, style);
    Ok(rows
        .into_iter()
        .map(|line| line.text)
        .collect::<Vec<_>>()
        .join("\n"))
}

pub fn format(source: &str, params: &Json, settings: &Json) -> Result<Vec<Json>, String> {
    let engine = Engine::new();
    let check = |text: &str| engine.compile(text).map(|_| ()).map_err(|e| e.to_string());
    check(source)?;
    let range = &params["range"];
    let span = if *range == Json::Null {
        0..source.len()
    } else {
        byte_range(source, range)?
    };
    if span.is_empty() {
        return Ok(vec![]);
    }
    let style = Style::new(settings, &params["options"]);
    let text = render(source, span.clone(), &style, engine.limit().max_source_byte)?;
    if text == source[span.clone()] {
        return Ok(vec![]);
    }
    let mut result = source.to_owned();
    result.replace_range(span.clone(), &text);
    check(&result)?;
    // 允许调整尾逗号和已启用的注释间距，仍逐字核对注释前缀、正文和字符串。
    if !content(source, &style).eq(content(&result, &style)) {
        return Err("Formatting changed script content".into());
    }
    let point = |offset: usize| {
        let (row, line) = source[..offset].split('\n').enumerate().last().unwrap();
        obj! {"line":row+1,"column":line.chars().count()+1}
    };
    Ok(vec![
        obj! {"start":point(span.start),"end":point(span.end),"text":text},
    ])
}

fn content<'a>(source: &'a str, style: &Style) -> impl Iterator<Item = (&'a str, &'a str)> {
    tokens(source).filter(|t| t.text != ",").map(|t| {
        if style.space_after_comment_marker
            && let Some(parts) = comment_parts(t.text)
        {
            parts
        } else {
            ("", t.text)
        }
    })
}
