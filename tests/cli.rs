use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    process::{Command, Output},
};

use oime_script::{Engine, ErrorKind, Limit, Location};

fn invoke(command: &str, path: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oime-script"))
        .env_remove("OIME_SCRIPT_COLUMN_UNIT")
        .arg(command)
        .arg(path)
        .output()
        .unwrap()
}

fn with_script(label: &str, source: &[u8], test: impl FnOnce(&Path)) {
    let name = format!("oime-script {} {label}.ime", std::process::id());
    let path = std::env::temp_dir().join(name);
    File::create_new(&path).unwrap().write_all(source).unwrap();
    test(&path);
    fs::remove_file(path).unwrap();
}

#[test]
fn run_format_example_and_print_return_value() {
    let output = invoke("run", Path::new("plugins/oime-script/examples/format.ime"));
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, "通过\n".as_bytes());
    assert!(output.stderr.is_empty());
}

#[test]
fn run_with_published_standard_library() {
    let source = r#"import list;
import map;
import math;
import string as text;
return {林: 85, 陈: 52}
    |> map.filter($, (name, score) => math.clamp(score, 0, 100) >= 60)
    |> map.key_list($)
    |> list.join($, ',')
    |> text.trim($);"#;
    with_script("标准库", source.as_bytes(), |path| {
        let output = invoke("run", path);
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, "林\n".as_bytes());
    });
}

#[test]
fn reject_coalescing_assignment_to_fields_and_indices() {
    for target in ["user.name", "items[0]"] {
        let source = format!("\n  {target} ??= 1;");
        with_script("赋值目标", source.as_bytes(), |path| {
            let check = invoke("check", path);
            assert_eq!(check.status.code(), Some(1));
            let error = String::from_utf8(check.stderr).unwrap();
            assert!(error.starts_with(&format!("{}:2:3: ", path.display())));
            assert!(error.contains("??="));
        });
    }
}

#[test]
fn report_read_only_builtin_at_runtime() {
    with_script("只读全局函数", b"length = 1;", |path| {
        assert!(invoke("check", path).status.success());
        let run = invoke("run", path);
        assert_eq!(run.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&run.stderr).contains("read-only global variable 'length'")
        );
    });
}

#[test]
fn resolve_unknown_module_only_on_run() {
    with_script("未知模块", b"import missing_module;", |path| {
        assert!(invoke("check", path).status.success());
        let output = invoke("run", path);
        assert_eq!(output.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("unknown module 'missing_module'")
        );
    });
}

#[test]
fn check_without_execution_and_keep_runtime_trace_on_run() {
    let source = "fn fail() { return 1 / 0; }\nreturn fail();";
    with_script("运行", source.as_bytes(), |path| {
        let check = invoke("check", path);
        assert!(check.status.success(), "{check:?}");
        assert!(check.stdout.is_empty() && check.stderr.is_empty());

        let engine = Engine::new();
        let program = engine
            .compile_with_name(source, path.to_str().unwrap())
            .unwrap();
        let error = engine.run(&program).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Runtime);
        assert_eq!(error.trace[0].location.line, 2);
        let run = invoke("run", path);
        assert_eq!(run.status.code(), Some(1));
        assert_eq!(run.stderr, format!("{error}\n").as_bytes());
    });
}

#[test]
fn report_syntax_error_with_path_and_unicode_column() {
    let source = "行 = 1;\n变量 = @;";
    let error = Engine::new().compile(source).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Syntax);
    assert_eq!(error.location, Location { line: 2, column: 6 });
    with_script("语法 #1", source.as_bytes(), |path| {
        for command in ["check", "run"] {
            let output = invoke(command, path);
            assert_eq!(output.status.code(), Some(1));
            assert!(output.stdout.is_empty());
            let diagnostic = format!("{}:2:6: {}\n", path.display(), error.message);
            assert_eq!(output.stderr, diagnostic.as_bytes());
        }
    });
}

#[test]
fn report_utf8_byte_column_for_winc() {
    let source = "行 = 1;\r\n变量 = @;";
    with_script("Winc 列号", source.as_bytes(), |path| {
        for command in ["check", "run"] {
            let output = Command::new(env!("CARGO_BIN_EXE_oime-script"))
                .env("OIME_SCRIPT_COLUMN_UNIT", "byte")
                .arg(command)
                .arg(path)
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(1));
            let diagnostic = format!("{}:2:10: unexpected character '@'\n", path.display());
            assert_eq!(output.stderr, diagnostic.as_bytes());
        }
    });
}

#[test]
fn enforce_source_limit_at_file_boundary() {
    let limit = Limit::default().max_source_byte;
    let source = "#".repeat(limit + 1);
    with_script("limit", &source.as_bytes()[..limit], |path| {
        assert!(invoke("check", path).status.success());
    });
    let error = Engine::new().compile(&source).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Limit);
    with_script("overflow", source.as_bytes(), |path| {
        let output = invoke("check", path);
        assert_eq!(output.status.code(), Some(1));
        let diagnostic = format!("{}:1:1: {}\n", path.display(), error.message);
        assert_eq!(output.stderr, diagnostic.as_bytes());
    });
}
