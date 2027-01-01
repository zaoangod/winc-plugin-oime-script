use crate::{
    Json,
    text::{Role, Token},
};
use std::sync::LazyLock;

#[derive(Clone, Copy, PartialEq)]
pub enum Comma {
    Preserve,
    Always,
    Multiline,
    Never,
}

#[derive(Clone, Copy)]
pub struct Container {
    pub wrap: bool,
    pub comma: Comma,
    space: bool,
    empty_space: bool,
}

pub struct Style {
    pub indent: String,
    pub tab: usize,
    pub map: Container,
    pub list: Container,
    pub max_blanks: usize,
    pub align_equals: bool,
    pub align_colons: bool,
    pub align_fields: bool,
    pub across_comments: bool,
    pub align_comments: bool,
    pub space_after_comment_marker: bool,
    equals: bool,
    operators: bool,
    after_colon: bool,
    before_comma: bool,
    after_comma: bool,
    before_comment: bool,
}

// 清单是设置类型、默认值和上下限的唯一来源。热更新传递整份设置快照。
static MANIFEST: LazyLock<Json> = LazyLock::new(|| {
    Json::parse(include_str!("../plugins/oime-script/plugin.json")).expect("plugin.json")
});
fn integer(value: &Json) -> Option<i32> {
    let Json::Number(s) = value else { return None };
    let n = s.parse::<f64>().ok()?;
    (n == n as i32 as f64).then_some(n as i32)
}

impl Style {
    pub fn new(settings: &Json, options: &Json) -> Self {
        let get = |key: &str| {
            let spec = MANIFEST["contributes"]["settings"]
                .array()
                .iter()
                .find(|s| s["key"].text() == Some(key))
                .expect("missing setting");
            let v = &settings[key];
            let valid = match spec["type"].text() {
                Some("number") => integer(v).is_some_and(|n| {
                    n >= integer(&spec["min"]).unwrap() && n <= integer(&spec["max"]).unwrap()
                }),
                Some("choice") => spec["options"].array().contains(v),
                _ => matches!(v, Json::Bool(_)),
            };
            if valid { v } else { &spec["default"] }
        };
        let yes = |key: &str| *get(key) == Json::Bool(true);
        let policy = |add: &str, option: &str| {
            if yes("preserveTrailingCommas") {
                Comma::Preserve
            } else if !yes(add) {
                Comma::Never
            } else {
                match get(option).text() {
                    Some("always") => Comma::Always,
                    Some("multiline") => Comma::Multiline,
                    Some("never") => Comma::Never,
                    _ => Comma::Preserve,
                }
            }
        };
        let tab = options["tabSize"].number().unwrap_or(4).clamp(1, 256);
        let spaces = match get("indentStyle").text() {
            Some("spaces") => true,
            Some("tabs") => false,
            _ => options["insertSpaces"] != Json::Bool(false),
        };
        let size = integer(get("indentSize")).unwrap() as usize;
        let indent = if spaces {
            " ".repeat(if size == 0 { tab } else { size })
        } else {
            "\t".to_owned()
        };
        Self {
            tab,
            indent,
            align_equals: yes("alignEquals"),
            align_colons: yes("alignMapColons"),
            operators: yes("spaceAroundOperators"),
            after_colon: yes("spaceAfterColon"),
            map: Container {
                wrap: yes("wrapObjects"),
                comma: policy("addObjectTrailingComma", "objectTrailingComma"),
                space: yes("spaceInsideObjects"),
                empty_space: yes("spaceInsideEmptyObjects"),
            },
            list: Container {
                wrap: yes("wrapArrays"),
                comma: policy("addArrayTrailingComma", "arrayTrailingComma"),
                space: yes("spaceInsideArrays"),
                empty_space: yes("spaceInsideEmptyArrays"),
            },
            max_blanks: usize::try_from(integer(get("maxBlankLines")).unwrap())
                .unwrap_or(usize::MAX),
            align_fields: yes("alignArrayObjectFields"),
            across_comments: yes("alignAcrossComments"),
            align_comments: yes("alignComments"),
            equals: yes("spaceAroundEquals"),
            before_comma: yes("spaceBeforeComma"),
            after_comma: yes("spaceAfterComma"),
            before_comment: yes("spaceBeforeComment"),
            space_after_comment_marker: yes("spaceAfterCommentMarker"),
        }
    }

    pub fn space(&self, a: Token<'_>, b: Token<'_>) -> bool {
        if b.text.starts_with('#') {
            return self.before_comment;
        }
        match (a.text, b.text) {
            (_, ",") => self.before_comma,
            // 数字和字段访问的点连写时，引擎会将点读作小数点。
            (number, ".") if number.as_bytes()[0].is_ascii_digit() => true,
            (_, ";" | "." | ")") | ("." | "(", _) => false,
            ("{", "}") => a.role == Role::Map && self.map.empty_space,
            ("[", "]") => self.list.empty_space,
            ("{", _) => a.role == Role::Block || self.map.space,
            (_, "}") => b.role == Role::Block || self.map.space,
            ("[", _) => a.role == Role::List && self.list.space,
            (_, "]") => b.role == Role::List && self.list.space,
            (",", _) => self.after_comma,
            (";", _) => true,
            ("in", _) | (_, "in") | ("return", _) => true,
            ("=" | "+=" | "-=" | "*=" | "/=" | "%=", _)
            | (_, "=" | "+=" | "-=" | "*=" | "/=" | "%=") => self.equals,
            (".." | "..=", _) | (_, ".." | "..=") => false,
            _ if a.role == Role::FieldColon => self.after_colon,
            _ if b.role == Role::FieldColon || a.role == Role::Prefix => false,
            _ if a.role == Role::Operator || b.role == Role::Operator => self.operators,
            (_, "(") => matches!(a.text, "if" | "while" | "for"),
            (_, "[") => b.role != Role::Index,
            _ => true,
        }
    }
}
