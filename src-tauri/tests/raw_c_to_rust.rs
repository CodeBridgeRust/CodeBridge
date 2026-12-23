//! Интеграционный тест нативной цепочки C -> Rust:
//! парсер (c-parser) → генератор (rust-generator) → библиотечный мост
//! (libraries::bridge) → компиляция получившегося Rust кода rustc'ом
//! и сравнениеstdout с ожидаемым выводом C-программы.

use codebridge_lib::generators::rust_gen::RustGen;
use codebridge_lib::libraries;
use codebridge_lib::parsers::c_native::CNativeParser;

const DEMO: &str = r#"
#include <stdio.h>
#include <math.h>

int sum(int a, int b) {
    return a + b;
}

int main(void) {
    int x = sum(2, 3);
    printf("sum = %d\n", x);
    printf("sqrt = %f\n", sqrt(2.0));
    char name[] = "world";
    printf("hello %s\n", name);
    if (x > 4) {
        puts("big");
    } else {
        puts("small");
    }
    for (int i = 0; i < 3; i++) {
        printf("i=%d\n", i);
    }
    int *p = (int *) malloc(4 * sizeof(int));
    p[0] = 42;
    free(p);
    return 0;
}
"#;

const EXPECTED_STDOUT: &str = "sum = 5\nsqrt = 1.414214\nhello world\nbig\ni=0\ni=1\ni=2\n";

#[test]
fn full_pipeline_demo() {
    let parsed = CNativeParser::parse(DEMO).expect("парсинг");
    assert!(
        parsed.errors.is_empty(),
        "ошибки парсинга: {:?}",
        parsed.errors
    );
    assert_eq!(parsed.includes, vec!["stdio.h".to_string(), "math.h".to_string()]);

    let gen = RustGen::generate(&parsed.ast_json).expect("генерация");
    let bridged = libraries::bridge(&gen.code, &parsed.includes);

    println!("--- libraries ---\n{:?}", bridged.report);
    println!("--- rust ---\n{}", bridged.code);

    // Компиляция и запуск сгенерированного Rust-кода.
    // Сгенерированный `main` — `extern "C" fn main() -> i32`, что не
    // совпадает с rustc-entry-point'ом, поэтому код goes в модуль, а
    // настоящую точку входа объявляет обёртка.
    let dir = tempfile::tempdir().expect("tempdir");
    let src = dir.path().join("main.rs");
    let bin = dir.path().join("main");
    let wrapped = format!(
        "mod generated {{\n{}\n}}\n\nfn main() {{\n    unsafe {{\n        generated::main();\n    }}\n}}\n",
        bridged.code
    );
    std::fs::write(&src, wrapped).expect("запись");

    let rustc = std::process::Command::new("rustc")
        .args([
            "--edition",
            "2021",
            "-o",
            bin.to_str().unwrap(),
            src.to_str().unwrap(),
        ])
        .output()
        .expect("запуск rustc");
    assert!(
        rustc.status.success(),
        "rustc упал:\n{}\n{}\nкод:\n{}",
        String::from_utf8_lossy(&rustc.stderr),
        "",
        bridged.code
    );

    let run = std::process::Command::new(&bin).output().expect("запуск бинарника");
    assert!(run.status.success(), "бинарник упал: {:?}", run.status);

    let stdout = String::from_utf8_lossy(&run.stdout).to_string();
    assert_eq!(
        stdout, EXPECTED_STDOUT,
        "\nожидалось:\n{:?}\nполучено:\n{:?}",
        EXPECTED_STDOUT, stdout
    );
}