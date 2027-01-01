//! 仅在选区内配对成功后才提交容器的换行和尾逗号。
use crate::{
    style::{Comma, Container, Style},
    text::{Role, Token, tokens},
};

struct Change(usize, usize, &'static str);
struct Frame {
    open_end: usize,
    style: Container,
    active: bool,
    multiline: bool,
    changes: Vec<Change>,
}

impl Frame {
    fn boundary(
        &mut self,
        text: &str,
        start: usize,
        comma: Option<Token>,
        end: usize,
        closing: bool,
    ) {
        if !self.active || closing && start == self.open_end {
            return;
        }
        let newline = text[start..end].contains('\n');
        if closing {
            self.multiline |= self.style.wrap || text[self.open_end..end].contains('\n');
        }
        let keep = if closing {
            match self.style.comma {
                Comma::Always => true,
                Comma::Never => false,
                Comma::Preserve => comma.is_some(),
                Comma::Multiline => self.multiline,
            }
        } else {
            comma.is_some()
        };
        // 分隔符可能位于行尾注释的下一行。分行时把它移到注释前。
        let separate = comma.is_some_and(|c| text[start..c.start].contains('\n'));
        let move_comma = self.style.wrap && separate;
        if keep && (comma.is_none() || move_comma) {
            self.changes.push(Change(start, start, ","));
        }
        if let Some(c) = comma
            && (!keep || move_comma)
        {
            let (mut a, mut b) = (c.start, c.end);
            if separate
                && let Some((tail, _)) = text[b..end].split_once('\n')
                && tail.trim_matches([' ', '\t']).is_empty()
            {
                a = start + text[start..a].rfind('\n').unwrap() + 1;
                b += tail.len() + 1;
            }
            self.changes.push(Change(a, b, ""));
        }
        if self.style.wrap && !newline {
            self.changes.push(Change(end, end, "\n"))
        }
    }
}

pub fn layout(text: &str, left: usize, suffix: usize, style: &Style) -> String {
    let mut stack: Vec<Frame> = vec![];
    let mut changes = vec![];
    let mut previous_end = 0;
    let mut comma = None;
    for token in tokens(text) {
        if token.end > text.len() - suffix {
            break;
        }
        if token.text.starts_with('#') {
            continue;
        }
        if token.text == "," {
            comma = Some(token);
            continue;
        }
        let closing = matches!(token.text, "}" | "]" | ")");
        if let Some(frame) = stack.last_mut() {
            if closing || comma.is_some() || previous_end == frame.open_end {
                frame.boundary(text, previous_end, comma, token.start, closing);
            }
            if closing {
                let done = stack.pop().unwrap();
                changes.extend(done.changes);
                if let Some(parent) = stack.last_mut() {
                    parent.multiline |= done.multiline
                }
            }
        }
        if matches!(token.text, "{" | "[" | "(") {
            stack.push(Frame {
                open_end: token.end,
                active: token.start >= left && matches!(token.role, Role::Map | Role::List),
                style: if token.role == Role::Map {
                    style.map
                } else {
                    style.list
                },
                multiline: false,
                changes: vec![],
            })
        }
        previous_end = token.end;
        comma = None;
    }
    // 同一位置插入逗号和换行时必须保持插入顺序。
    changes.sort_by_key(|item| item.0);
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;
    for Change(a, b, replacement) in changes {
        out.push_str(&text[cursor..a]);
        out.push_str(replacement);
        cursor = b;
    }
    out.push_str(&text[cursor..]);
    out
}
