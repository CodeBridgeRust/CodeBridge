//! Отладочная утилита: `DUMP_OUT=<файл> cargo test --test dump_codegen`
//! пишет сгенерированный Rust для `DUMP_SRC=<input.c>`.

use codebridge_lib::generators::rust_gen::RustGen;
use codebridge_lib::libraries;
use codebridge_lib::parsers::c_native::CNativeParser;

#[test]
fn dump_codegen() {
    let src_path = match std::env::var("DUMP_SRC") {
        Ok(p) => p,
        Err(_) => {
            eprintln!("DUMP_SRC не задан — пропуск");
            return;
        }
    };
    let out_path = std::env::var("DUMP_OUT").unwrap_or_else(|_| {
        "/tmp/.private/fishman/opencode/dump_out.rs".to_string()
    });
    let src = std::fs::read_to_string(src_path).expect("чтение");
    let parsed = CNativeParser::parse(&src).expect("парсинг");
    let gen = RustGen::generate(&parsed.ast_json).expect("генерация");
    let bridged = libraries::bridge(&gen.code, &parsed.includes);
    std::fs::write(&out_path, &bridged.code).expect("запись");
    eprintln!("diags: {:?}", gen.diagnostics);
}