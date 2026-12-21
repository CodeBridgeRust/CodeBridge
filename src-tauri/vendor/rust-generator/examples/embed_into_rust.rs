//! Full working example: embed `rust-generator` into a Rust project.
//!
//! This example demonstrates the public API:
//! 1. Create a generator with default configuration.
//! 2. Pass AST JSON and config to `generate()`.
//! 3. Inspect the result (status, code, diagnostics, metadata).

use rust_generator::{
    create_generator, GenerateInput, GeneratorConfig, GeneratorPlugin,
};

fn generate_rust(ast_json: &str) -> Result<String, Box<dyn std::error::Error>> {
    let generator: Box<dyn GeneratorPlugin> =
        create_generator(GeneratorConfig::default());

    let result = generator.generate(GenerateInput {
        ast_json,
        config: GeneratorConfig::default(),
    })?;

    // `result.status` ∈ {Success, Partial, Error}.
    // `result.code` — self-contained Rust source code (String).
    // `result.diagnostics` — structured diagnostics (not mixed with code).
    Ok(result.code)
}

fn main() {
    // Minimal valid AST JSON (a single empty struct declaration).
    let ast_json = r#"{
        "version": "1.0",
        "language": "c",
        "root": 0,
        "nodes": [
            {
                "kind": "struct_declaration",
                "data": {
                    "name": "Point",
                    "fields": []
                }
            }
        ],
        "errors": []
    }"#;

    match generate_rust(ast_json) {
        Ok(code) => {
            println!("{}", code);
        }
        Err(e) => {
            eprintln!("Generation failed: {e}");
            std::process::exit(1);
        }
    }
}
