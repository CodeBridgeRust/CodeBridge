# rust-generator

Rust code generator: transforms C AST JSON into Rust source code.

## Quick start

```rust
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
```

Full working example: `examples/embed_into_rust.rs`.

## Architecture

- `rust-generator` — library crate with the public API (`create_generator`, `GeneratorPlugin`, config types, error types).
- `rust-generator-cli` — CLI binary (`rust-generator`) that reads AST JSON from stdin and writes Rust to stdout.
- `rust-generator-ffi` — C-compatible FFI bindings for embedding via dynamic loading.

See `docs/generator-api.md` for the full API contract and `docs/ast-compatibility.md` for the N×M compatibility model.

## Documentation

- `docs/codegen-map.md` — AST → Rust mapping contract (single source of truth).
- `docs/architecture.md` — pipeline, IR, emitter, N×M model.
- `docs/diagnostics.md` — diagnostic code catalogue and policies.
- `docs/benchmarks.md` — pipeline benchmarks and the ≤ 200 мс/МБ release goal.
- `RELEASE_CHECKLIST.md` — release readiness (ТЗ §20, 29 items).
- `.github/workflows/ci.yml` — fmt/clippy/test, coverage gate (≥ 80%), benchmarks.

## License

Licensed under the GNU General Public License v3.0 only — see [LICENSE](LICENSE).
SPDX: `GPL-3.0-only`.
