# Release Checklist — `rust-generator` `0.1.0`

Критерии готовности релиза — все 29 пунктов ТЗ `rust-generator` v1.1 §20.
Статус проставлен по итогам task 7.5 (compile-тесты, бенчмарки, coverage, CI).

Легенда: `[x]` — выполнено и проверено; ссылка — на тест/документ/файл,
подтверждающий пункт.

---

## Пункты ТЗ §20

- [x] **1.** Принимается AST JSON `1.x` с `language: "c"`.
      — `input/parse_and_validate`; тесты `tests/schema_validation.rs` (36),
      `version`/`language` вне диапазона → `UnsupportedAstVersion` /
      `UnsupportedLanguage` (`tests/generator_plugin.rs`).
- [x] **2.** jsonschema-валидация работает.
      — `src/input/schema.rs` (embedded `ast-schema.json` v1.0,
      `validate_schema`); скомпилированный validator кэшируется
      (`OnceLock`, task 7.5); тесты `tests/schema_validation.rs`.
- [x] **3.** Двухэтапная десериализация `kind`/`data.type` работает для всех
      сокращений; прямого `serde(tag = "kind")` нет.
      — `src/ast/deser.rs`, `src/ast/node_kind.rs` (discriminator map);
      `tests/deserialization_traps.rs` (27 тестов).
- [x] **4.** `null` и отсутствие ключа для опциональных полей → `None`.
      — `src/ast/deser.rs` (`opt_string`/`opt_bool`);
      `tests/deserialization_traps.rs::null_is_*`, `missing_*`.
- [x] **5.** `#[serde(default)]` для обязательных примитивов/строк — «худые»
      JSON-ы десериализуются без `missing field`.
      — `tests/deserialization_traps.rs` (trap-фикстуры).
- [x] **6.** `PreprocessorDirective.argument: String` — корректно, включая `""`.
      — `src/ast/node_data.rs`; `tests/deserialization_traps.rs::preprocessor_no_argument`,
      `preprocessor_argument_empty`.
- [x] **7.** `ErrorNode` резолвинг через `ast.errors[error_index]`; children не
      понижаются; out-of-range → `E_SCHEMA_VALIDATION`.
      — `src/mapping/sources/c/error_node.rs`; `tests/c_error_node.rs` (4),
      `tests/deserialization_traps.rs::error_index_out_of_range`,
      `error_node_children_skipped`.
- [x] **8.** Эвристика прототипов реализована.
      — `src/mapping/sources/c/items.rs` (нет `CompoundStatement` →
      `IrItem::ExternFnDecl`); `tests/compile_generated.rs::prototype_compiles`;
      `docs/codegen-map.md` §3.2.
- [x] **9.** `W_STRING_LITERAL_LOSSY_UTF8` выдаётся при ``; `b"..."` не генерируется.
      — `src/mapping/sources/c/literal.rs`; `tests/char_literal_lossy.rs` (8),
      snapshot `str_lossy`.
- [x] **10.** Контекстная типизация `c"..."`: `.as_ptr()` для указателей,
      `*b"..."` для массивов, `c"..."` для `CStr`; compile-тесты проходят.
      — `docs/codegen-map.md` §3.12; `tests/c_expr_lowering.rs` (контексты),
      `tests/compile_generated.rs::byte_array_lit` (`*b"hello\0"`, не
      `c"hello"`), snapshots `mock_parser_compat__typedef_and_string_array`.
- [x] **11.** `CharLiteral` с `` или длиной > 1 → `W_UNSUPPORTED_CHAR_LITERAL` +
      заглушка по типу префикса (`0 as c_int` / `0 as u32` / `0 as u16`).
      — `src/mapping/sources/c/literal.rs`; `tests/char_literal_lossy.rs`;
      `tests/compile_generated.rs::lossy_char_literal_stub_types` (все 4
      префикса компилируются под `-D warnings`).
- [x] **12.** `children`/`root` — 0-based индексы; при opaque `NodeId` —
      `HashMap` маппинг.
      — `src/input/index.rs` (`build_node_index` → `HashMap<NodeId, usize>`),
      `src/input/validation.rs::validate_child_indices`.
- [x] **13.** Экранирование `argument` препроцессора перед `include!`/`concat!`;
      fallback при макросах.
      — `src/util/escape.rs` (property-тесты `proptest`),
      `src/mapping/sources/c/preprocessor.rs` (`is_safe_include_arg`);
      snapshot `include_angle_fallback` — `<>`-заголовок → TODO-комментарий,
      не `include!(concat!(env!("OUT_DIR"), …))`.
- [x] **14.** CLI генерирует Rust из AST JSON.
      — `crates/rust-generator-cli`; `tests/cli_e2e.rs` (28 тестов:
      generate/validate/describe, exit-коды, конфиги).
- [x] **15.** Библиотечный API реализует `GeneratorPlugin` с корректным
      `supported_sources()`.
      — `src/lib.rs` (`create_generator` → `Box<dyn GeneratorPlugin>`,
      `SourceSupport { c, 1.0, None }`); `tests/generator_plugin.rs` (16).
- [x] **16.** FFI panic safety: `catch_unwind` во всех FFI-функциях; паника →
      `E_INTERNAL_PANIC`; процесс-хост не падает.
      — `crates/rust-generator-ffi/src/lib.rs` (`ffi_wrap_json` +
      `catch_unwind`); `tests/ffi_panic_safety.rs` (9).
- [x] **17.** FFI возвращает JSON-only результат; `generate`/`validate`/
      `describe`/`free_string` работают.
      — `crates/rust-generator-ffi/src/lib.rs` (`#[no_mangle]` surface);
      `tests/ffi_panic_safety.rs`.
- [x] **18.** Поддерживается подмножество C согласно ТЗ §17.
      — `docs/codegen-map.md` §1 (61 kind: ~44 support / ~16 partial /
      ~1 unsupported); покрывается `tests/c_*_lowering.rs`.
- [x] **19.** Неподдерживаемые конструкции не вызывают panic; создаются
      diagnostics.
      — `src/mapping/sources/c/unsupported.rs` (политика
      `behavior.unsupported_policy`); `tests/diagnostics_unsupported.rs` (10).
- [x] **20.** Snapshot-тесты покрывают основные конструкции.
      — `insta` 1.49; `tests/snapshots/` (7 моков) + snapshot-ассерты в
      `tests/c_*_lowering.rs`, `tests/mock_parser_compat.rs`.
- [x] **21.** E2E: C source → `c-parser` AST JSON → `rust-generator` → Rust
      source.
      — `tests/fixtures/e2e/sample.c` → `c-parser-cli parse` →
      `rust-generator-cli generate` → `sample.expected.rs`; прогон в
      `tests/cli_e2e.rs` (компиляция вывода под `-D warnings`).
- [x] **22.** Mock-parser compatibility test проходит.
      — `tests/mock_parser_compat.rs` (7 фикстур + snapshots);
      `docs/ast-compatibility.md` §8.2.
- [x] **23.** Compile-тесты (`rustc --deny warnings`) проходят, включая
      контекстную типизацию строк и заглушки `CharLiteral`.
      — `tests/compile_generated.rs`: **13 тестов**, все 6 обязательных
      фикстур `docs/codegen-map.md` §4.1 (byte array, union access,
      switch fallthrough, `sizeof` fn-type, macro invocation,
      `#include <stdio.h>` fallback) + goto state machine (forward/backward),
      switch match, char stubs, fnptr cast, prototype, ErrorNode, preprocessor.
      Компиляция: `rustc --edition 2021 -D warnings --crate-type lib
      --emit=metadata`.
- [x] **24.** `cargo test`, `cargo clippy`, `cargo fmt` проходят в CI.
      — `.github/workflows/ci.yml` job `check`
      (`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets
      -- -D warnings`, `cargo test --workspace`). Локально: весь workspace
      зелёный (319 тестов + doc-тесты), clippy (0 warnings) и fmt чистые
      (предсуществующие warnings вычищены в task 7.5).
- [x] **25.** Покрытие тестами ≥ 80% для `input/`, `ast/`, `mapping/`,
      `emitter/`, `diagnostics/`.
      — blocking gate: `.github/workflows/ci.yml` job `coverage`
      (cargo-tarpaulin + `scripts/coverage_gate.py --threshold 80`);
      локальный прогон: см. таблицу ниже.
- [x] **26.** Бенчмарки запускаются в CI без порога; отчёты публикуются.
      — `.github/workflows/ci.yml` job `benches` (`cargo bench -p rust-generator`,
      артефакт `criterion-reports` = `target/criterion/`); 5 бенчмарков
      (`json_parse`, `deserialization`, `lowering`, `emission`, `total`) на
      фикстуре ≥ 1 МБ; методология и результаты — `docs/benchmarks.md`.
      Цель ≤ 200 мс/МБ достигнута: `total` ≈ 182 мс/МБ.
- [x] **27.** `docs/codegen-map.md` актуален.
      — v1.2 (история изменений в шапке); §4.1 compile-фикстуры полностью
      покрыты `tests/compile_generated.rs` (task 7.5).
- [x] **28.** `docs/ast-compatibility.md` документирует кросс-модульный
      контракт, ловушки `c-parser` v1.0 и forward path.
      — документ существует, разделы: контракт N×M, ловушки v1.0 (§8),
      mock-parser compatibility (§8.2).
- [x] **29.** `mapping/sources/mod.rs` + `mapping/sources/c/` структурированы
      так, что добавление `mapping/sources/cpp/` не требует изменения
      `emitter/` или `ir/`.
      — `SourceLowering` trait + реестр `select_lowering(language)`;
      `emitter/` и `mapping/ir/` не знают о source-языках
      (страж: `tests/no_source_language_in_emitter.rs`, 2 теста).

---

## Coverage (пункт 25) — локальный прогон task 7.5

`cargo tarpaulin -p rust-generator --engine ptrace --out Lcov` +
`python3 scripts/coverage_gate.py target/coverage/lcov.info --threshold 80`:

| Модуль        | Строк | Покрыто | Coverage | Gate (≥ 80%) |
|---------------|-------|---------|----------|--------------|
| `input/`      | 151   | 138     | 91.39 %  | PASS |
| `ast/`        | 91    | 86      | 94.51 %  | PASS |
| `mapping/`    | 1691  | 1416    | 83.74 %  | PASS |
| `emitter/`    | 611   | 507     | 82.98 %  | PASS |
| `diagnostics/`| 27    | 23      | 85.19 %  | PASS |
| **overall**   | 6098  | 5352    | **87.77 %** | — |

Gate блокирующий в CI (job `coverage`): `scripts/coverage_gate.py`
возвращает ненулевой код, если хоть один из пяти модулей ниже порога.
Покрытие поднимали тесты task 7.5: `tests/emitter_paths.rs` (30 тестов,
прямой IR) и `tests/lowering_paths.rs` (28 фикстур, ветки lowering).

---

## Релиз

- [x] Версия workspace `0.1.0` (`Cargo.toml [workspace.package]`).
- [ ] Tag `v0.1.0` — **создаётся вручную** после мержа:
      `git tag -a v0.1.0 -m "rust-generator 0.1.0" && git push origin v0.1.0`.
