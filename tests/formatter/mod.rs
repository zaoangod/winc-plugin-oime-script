use crate::{Json, format, text};
use oime_script::Engine;

fn render(source: &str, setting: &str, params: &str) -> String {
    let setting = Json::parse(setting).unwrap();
    let params = Json::parse(params).unwrap();
    let mut result = source.to_owned();
    for edit in format::format(source, &params, &setting).unwrap() {
        text::replace(&mut result, &edit).unwrap();
    }
    if params["range"] == Json::Null {
        assert!(
            format::format(&result, &params, &setting)
                .unwrap()
                .is_empty(),
            "not idempotent: {result}"
        );
    }
    result
}

#[test]
fn preserve_expression_semantics_and_string_spelling() {
    let source = r#"fn score(a,b){return a*-b;}
数据=[{x:score(1,-2),s:'a\'#,{字}'},{x:3,s:"\u{1F680}"}];
return 数据[0].x>0?数据[1].x:-1;"#;
    let result = render(source, "{}", "{}");
    assert_eq!(
        result,
        r#"fn score(a, b) { return a * -b; }
数据 = [{x: score(1, -2), s: 'a\'#,{字}'}, {x: 3, s: "\u{1F680}"}];
return 数据[0].x > 0 ? 数据[1].x : -1;"#
    );
    let engine = Engine::new();
    assert_eq!(engine.eval(&result).unwrap(), engine.eval(source).unwrap());
}

#[test]
fn format_export_map_arrow_and_two_variable_loop() {
    let source = "export threshold=60;
wrap=(value)=>({item:value});
total=0;
for (i,score in [85,52,60]){
if(score>=threshold){total+=wrap(i).item;}
}
return total
in 1..=3;";
    let result = render(source, "{}", "{}");
    assert_eq!(
        result,
        "export threshold = 60;
wrap = (value) => ({item: value});
total = 0;
for (i, score in [85, 52, 60]) {
    if (score >= threshold) { total += wrap(i).item; }
}
return total
    in 1..=3;"
    );
    assert_eq!(Engine::new().eval(&result).unwrap().to_string(), "true");
}

#[test]
fn separate_coalescing_assignment_from_expression_spacing() {
    let source = "值=null;\n值??=null??-2;\n值??=1/0;\nreturn 值;";
    let formatted = render(source, "{}", "{}");
    assert_eq!(
        formatted,
        "值 = null;\n值 ??= null ?? -2;\n值 ??= 1 / 0;\nreturn 值;"
    );
    assert_eq!(Engine::new().eval(&formatted).unwrap().to_string(), "-2");
    assert_eq!(
        render(source, r#"{"spaceAroundEquals":false}"#, "{}"),
        "值=null;\n值??=null ?? -2;\n值??=1 / 0;\nreturn 值;"
    );
    assert_eq!(
        render(source, r#"{"spaceAroundOperators":false}"#, "{}"),
        "值 = null;\n值 ??= null??-2;\n值 ??= 1/0;\nreturn 值;"
    );
}

#[test]
fn align_compound_assignments_only_inside_the_selection() {
    let source = "a=null;\n阈值=null;\na??=60;\na+=1;\nreturn a;";
    let range = r#"{"range":{"start":{"line":2,"column":1},"end":{"line":5,"column":1}}}"#;
    assert_eq!(
        render(source, r#"{"alignEquals":true}"#, range),
        "a=null;\n阈值 = null;\na  ??= 60;\na   += 1;\nreturn a;"
    );
}

#[test]
fn keep_field_access_separate_from_numeric_literals() {
    assert_eq!(
        render("return [1  .x,2.5 . y,1..3];", "{}", "{}"),
        "return [1 .x, 2.5 .y, 1..3];"
    );
}

#[test]
fn respect_editor_indent_and_override_with_tab_or_space() {
    let source = "if(true){\nx=1;\n}";
    let options = r#"{"options":{"tabSize":2,"insertSpaces":true}}"#;
    assert_eq!(render(source, "{}", options), "if (true) {\n  x = 1;\n}");
    assert_eq!(
        render(source, r#"{"indentStyle":"tabs","indentSize":6}"#, options),
        "if (true) {\n\tx = 1;\n}"
    );
    assert_eq!(
        render(
            source,
            r#"{"indentStyle":"spaces","indentSize":3}"#,
            r#"{"options":{"insertSpaces":false}}"#
        ),
        "if (true) {\n   x = 1;\n}"
    );
}

#[test]
fn wrap_literal_but_leave_index_call_and_block_intact() {
    let source = "f=(a,b)=>{return [a,b][0];};\nreturn {x:f(1,2),y:[]};";
    let setting =
        r#"{"wrapArrays":true,"wrapObjects":true,"indentSize":2,"preserveTrailingCommas":false}"#;
    assert_eq!(
        render(source, setting, "{}"),
        "f = (a, b) => { return [\n    a,\n    b,\n  ][0]; };\nreturn {\n  x: f(1, 2),\n  y: [],\n};"
    );
}

#[test]
fn choose_trailing_comma_per_container_and_keep_comment() {
    let source = "x=[1,2,];\nreturn {x:x};";
    assert_eq!(
        render(source, r#"{"arrayTrailingComma":"never"}"#, "{}"),
        "x = [1, 2,];\nreturn {x: x};"
    );
    assert_eq!(
        render(
            source,
            r#"{"preserveTrailingCommas":false,"addArrayTrailingComma":false,"objectTrailingComma":"always"}"#,
            "{}"
        ),
        "x = [1, 2];\nreturn {x: x,};"
    );
    assert_eq!(
        render(
            "return [1 # x\n];",
            r#"{"preserveTrailingCommas":false}"#,
            "{}"
        ),
        "return [1, # x\n];"
    );
}

#[test]
fn normalize_only_the_gap_after_a_comment_marker() {
    let source = "#测试注释\n#    测试注释\n#\t 已有  空格 #原文\n#\n#   \nreturn '#原文'; #  说明";
    for settings in ["{}", r#"{"spaceAfterCommentMarker":false}"#] {
        assert_eq!(render(source, settings, "{}"), source);
    }
    assert_eq!(
        render(source, r#"{"spaceAfterCommentMarker":true}"#, "{}"),
        "# 测试注释\n# 测试注释\n# 已有  空格 #原文\n#\n#\nreturn '#原文'; # 说明"
    );
}

#[test]
fn keep_consecutive_comment_markers_and_separators_intact() {
    let settings = r#"{"spaceAfterCommentMarker":true}"#;
    let source = "##这是测试\n## 这是测试\n###\t  这是  测试 #原文\n########\n##\n# # 分开的标记";
    assert_eq!(render(source, "{}", "{}"), source);
    assert_eq!(
        render(source, settings, "{}"),
        "## 这是测试\n## 这是测试\n### 这是  测试 #原文\n########\n##\n# # 分开的标记"
    );
    assert_eq!(
        render("return '##原文';##   说明", settings, "{}"),
        "return '##原文'; ## 说明"
    );
}

#[test]
fn normalize_repeated_markers_only_for_fully_selected_comments() {
    let source = "##甲\n###乙\n##丙";
    let range = r#"{"range":{"start":{"line":1,"column":2},"end":{"line":3,"column":3}}}"#;
    assert_eq!(
        render(source, r#"{"spaceAfterCommentMarker":true}"#, range),
        "##甲\n### 乙\n##丙"
    );
}

#[test]
fn comment_body_spacing_is_independent_of_alignment_and_code_spacing() {
    let source = "x=1;#甲\nlong=2;#   乙";
    assert_eq!(
        render(source, r#"{"spaceAfterCommentMarker":true}"#, "{}"),
        "x = 1;    # 甲\nlong = 2; # 乙"
    );
    assert_eq!(
        render(
            source,
            r#"{"spaceAfterCommentMarker":true,"spaceBeforeComment":false,"alignComments":false}"#,
            "{}"
        ),
        "x = 1;# 甲\nlong = 2;# 乙"
    );
}

#[test]
fn normalize_only_fully_selected_comments() {
    let source = "中文=1;#   甲\n#乙\n#    丙";
    let range = r#"{"range":{"start":{"line":1,"column":7},"end":{"line":3,"column":4}}}"#;
    assert_eq!(
        render(source, r#"{"spaceAfterCommentMarker":true}"#, range),
        "中文=1;#   甲\n# 乙\n#    丙"
    );
    let comment = r#"{"range":{"start":{"line":1,"column":6},"end":{"line":1,"column":11}}}"#;
    assert_eq!(
        render(source, r#"{"spaceAfterCommentMarker":true}"#, comment),
        "中文=1;# 甲\n#乙\n#    丙"
    );
}

#[test]
fn align_assignment_map_and_comment_by_display_width() {
    let setting = r#"{"alignEquals":true,"alignMapColons":true,"maxBlankLines":1}"#;
    let result = render(
        "x=1;#one\n中文=22;#two\n\n\nreturn {\nx:x,\n中文:中文\n};\n",
        setting,
        "{}",
    );
    assert_eq!(
        result,
        "x    = 1;  #one\n中文 = 22; #two\n\nreturn {\n    x   : x,\n    中文: 中文\n};\n"
    );
}

#[test]
fn align_list_field_across_comments_and_ignore_nested_commas() {
    let source = "return [\n{x:f(1,2),y:1},\n# separator\n{x:0,y:2}\n];";
    assert!(render(source, "{}", "{}").contains("{x: 0,       y: 2}"));
    assert!(render(source, r#"{"alignAcrossComments":false}"#, "{}").contains("{x: 0, y: 2}"));
}

#[test]
fn restrict_layout_to_complete_literals_in_unicode_selection() {
    let setting = r#"{"wrapArrays":true,"indentSize":2}"#;
    let range = r#"{"range":{"start":{"line":1,"column":5},"end":{"line":1,"column":10}}}"#;
    assert_eq!(
        render("中文= [1,2];  x=3;", setting, range),
        "中文= [\n  1,\n  2\n];  x=3;"
    );
    let partial = r#"{"range":{"start":{"line":1,"column":6},"end":{"line":1,"column":9}}}"#;
    assert_eq!(
        render("中文= [1,2];  x=3;", setting, partial),
        "中文= [1, 2];  x=3;"
    );
}

fn example(section: &str) -> &'static str {
    let readme = include_str!("../../plugins/oime-script/README.md");
    let (_, section) = readme.split_once(section).unwrap();
    let (_, script) = section.split_once("```ime\n").unwrap();
    script.split_once("```").unwrap().0
}

#[test]
fn keep_pipeline_and_range_tokens_and_handle_invalid_settings() {
    let example = example("## 试运行");
    assert_eq!(Engine::new().eval(example).unwrap().to_string(), "2");
    assert_eq!(
        render(
            example,
            r#"{"indentSize":-1,"indentStyle":"bad","spaceAroundEquals":42}"#,
            "{}"
        ),
        example
    );
    assert_eq!(
        render(
            "return 1..=3|>length($);",
            r#"{"spaceAroundOperators":false}"#,
            "{}"
        ),
        "return 1..=3|>length($);"
    );
}
#[test]
fn reject_invalid_script_and_invalid_range_without_executing() {
    assert!(format::format("x=@;", &Json::Null, &Json::Null).is_err());
    let params =
        Json::parse(r#"{"range":{"start":{"line":1,"column":0},"end":{"line":1,"column":2}}}"#)
            .unwrap();
    assert!(format::format("x=1;", &params, &Json::Null).is_err());
    assert_eq!(render("return 1/0;", "{}", "{}"), "return 1 / 0;");
}

#[test]
fn preserve_selection_edges_and_ignore_punctuation_in_comment() {
    let source = "if(true){\n中文=1;# [a,b] = {x:y}\nreturn 中文;\n}";
    let range = r#"{"range":{"start":{"line":2,"column":1},"end":{"line":3,"column":1}}}"#;
    let options = r#"{"indentSize":2,"wrapObjects":true,"wrapArrays":true,"maxBlankLines":0}"#;
    assert_eq!(
        render(source, options, range),
        "if(true){\n  中文 = 1; # [a,b] = {x:y}\nreturn 中文;\n}"
    );
}

#[test]
fn format_documentation_example() {
    let source = include_str!("../../plugins/oime-script/examples/format.ime");
    let target = example("### 示例");
    let settings = r#"{"wrapArrays":true,"indentSize":2,"preserveTrailingCommas":false}"#;
    assert_eq!(render(source, settings, "{}"), target);
    assert_eq!(
        Engine::new().eval(target).unwrap(),
        Engine::new().eval(source).unwrap()
    );
}
