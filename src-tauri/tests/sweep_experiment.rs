//! Опросник: прогоняет все `*.c` из каталога (путь в `EXPERIMENT_DIR`)
//! через нативную цепочку C -> Rust и печатает сводку: парсинг,
//! генерация, код rustc. Не падает на отдельных файлах — собирает
//! отчёт, чтобы видеть, какие входы «доезжают» целиком.

use codebridge_lib::generators::rust_gen::RustGen;
use codebridge_lib::libraries;
use codebridge_lib::parsers::c_native::CNativeParser;

#[test]
fn sweep_experiment_dir() {
    let dir = match std::env::var("EXPERIMENT_DIR") {
        Ok(d) => d,
        Err(_) => {
            eprintln!("EXPERIMENT_DIR не задан — пропуск");
            return;
        }
    };

    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .expect("каталог")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().map_or(false, |x| x == "c"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "в {} нет .c файлов", dir);

    let mut ok = 0;
    let mut partial = 0;
    let mut failed = 0;

    for path in &files {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let src = std::fs::read_to_string(path).expect("чтение");

        let parsed = match CNativeParser::parse(&src) {
            Ok(p) => p,
            Err(e) => {
                println!("[FAIL ] {name}: парсинг — {e}");
                failed += 1;
                continue;
            }
        };

        let gen = match RustGen::generate(&parsed.ast_json) {
            Ok(g) => g,
            Err(e) => {
                println!("[FAIL ] {name}: генерация — {e}");
                failed += 1;
                continue;
            }
        };

        let bridged = libraries::bridge(&gen.code, &parsed.includes);

        // Компиляция результата rustc'ом (с обёрткой main).
        let dir2 = tempfile::tempdir().expect("tempdir");
        let src_path = dir2.path().join("main.rs");
        let bin = dir2.path().join("main");
        let has_main = bridged.code.contains("fn main(");
        let wrapped = if has_main {
            format!(
                "mod generated {{\n{}\n}}\n\nfn main() {{\n    unsafe {{\n        generated::main();\n    }}\n}}\n",
                bridged.code
            )
        } else {
            format!("mod generated {{\n{}\n}}\n", bridged.code)
        };
        std::fs::write(&src_path, wrapped).expect("запись");
        let mut rustc_cmd = std::process::Command::new("rustc");
        rustc_cmd.args(["--edition", "2021"]);
        if !has_main {
            // Библиотечный вход (нет `main`) — компилируем как lib.
            rustc_cmd.arg("--crate-type").arg("lib");
        }
        rustc_cmd.args(["-o", bin.to_str().unwrap(), src_path.to_str().unwrap()]);
        let rustc = rustc_cmd.output();

        let status = match rustc {
            Ok(out) if out.status.success() => {
                if !has_main {
                    ok += 1;
                    "rustc ok (lib, без main)".to_string()
                } else {
                    // Прогон, чтобы увидеть паники/timeouts.
                    let run = std::process::Command::new(&bin).output();
                    match run {
                        Ok(r) => {
                            let tail: String = String::from_utf8_lossy(&r.stdout)
                                .lines()
                                .take(2)
                                .collect::<Vec<_>>()
                                .join(" | ");
                            if r.status.success() {
                                ok += 1;
                                format!("rustc ok, stdout: {tail}")
                            } else {
                                partial += 1;
                                format!("rustc ok, run rc={:?}", r.status.code())
                            }
                        }
                        Err(e) => {
                            partial += 1;
                            format!("rustc ok, run err: {e}")
                        }
                    }
                }
            }
            Ok(out) => {
                partial += 1;
                let err = String::from_utf8_lossy(&out.stderr);
                let first = err.lines().find(|l| l.starts_with("error"));
                format!("rustc: {}", first.unwrap_or("unknown").trim())
            }
            Err(e) => {
                partial += 1;
                format!("rustc spawn: {e}")
            }
        };

        let flag = if status.starts_with("rustc ok") {
            "OK   "
        } else {
            "FAIL "
        };
        if !status.starts_with("rustc ok") {
            failed += 1;
        }
        println!("[{flag}] {name}: {status} (diags: {})", gen.diagnostics.len());
    }

    println!(
        "\nИТОГ: {} ok / {} partial / {} fail из {}",
        ok,
        partial,
        failed,
        files.len()
    );
}