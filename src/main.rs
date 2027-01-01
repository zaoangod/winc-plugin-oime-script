#![forbid(unsafe_code)]

#[macro_use]
mod json;
mod align;
mod format;
mod layout;
mod server;
mod style;
mod text;
mod width;

use json::Json;
use std::{env, fs::File, io::Read, path::Path, process::ExitCode};

use oime_script::{Engine, Error};

const USAGE: &str = "Usage: oime-script <check|run> <file.ime> | oime-script winc";

fn main() -> ExitCode {
    let argument_list: Vec<_> = env::args_os().skip(1).collect();
    let result = match argument_list.as_slice() {
        [flag] if flag == "--help" || flag == "-h" => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        [mode] if mode == "winc" => server::serve().map_err(|error| error.to_string()),
        [command, path] if command == "check" || command == "run" => {
            execute(Path::new(path), command == "run")
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn execute(path: &Path, run: bool) -> Result<(), String> {
    let engine = Engine::new();
    let limit = engine.limit().max_source_byte;
    let name = path.to_string_lossy();
    // 多读一个字节判断是否超限，避免在编译前将过大的文件整个读入内存。
    let mut source = Vec::new();
    File::open(path)
        .and_then(|file| file.take(limit as u64 + 1).read_to_end(&mut source))
        .map_err(|error| format!("{name}:1:1: {error}"))?;
    if source.len() > limit {
        return Err(format!("{name}:1:1: source byte limit exceeded"));
    }
    let source = str::from_utf8(&source).map_err(|error| format!("{name}:1:1: {error}"))?;
    // Winc 以 UTF-8 字节定位问题，直接使用命令行时保留引擎的 Unicode 字符列号。
    let diagnostic = |mut error: Error| {
        if env::var("OIME_SCRIPT_COLUMN_UNIT").as_deref() == Ok("byte")
            && let Some(line) = source.split('\n').nth(error.location.line - 1)
        {
            let line = line.strip_suffix('\r').unwrap_or(line);
            error.location.column =
                text::byte_column(line, error.location.column - 1).unwrap_or(line.len()) + 1;
        }
        error.to_string()
    };
    let program = engine
        .compile_with_name(source, name.as_ref())
        .map_err(diagnostic)?;
    if run {
        let module = engine.run(&program).map_err(diagnostic)?;
        println!("{}", module.value());
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/formatter/mod.rs"]
mod formatter;
