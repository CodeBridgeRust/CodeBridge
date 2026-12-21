# Бенчмарки `rust-generator`

**Версия документа:** 1.0 (task 7.5)
**Применимо к:** `rust-generator` `0.1.0`
**Цель релиза:** ≤ 200 мс на 1 МБ входного AST JSON (полный pipeline, `total`).
**Связанные документы:** ТЗ §20.26; `docs/architecture.md` (pipeline-стадии).

---

## 1. Что измеряется

`crates/rust-generator/benches/pipeline.rs` (criterion, `harness = false`)
измеряет пять стадий pipeline на детерминированном синтетическом AST:

| Бенчмарк        | Стадия pipeline                                                              | Точка входа в API                                  |
|-----------------|------------------------------------------------------------------------------|----------------------------------------------------|
| `json_parse`    | stage 1 — сырой parse JSON в `serde_json::Value`                             | `serde_json::from_str`                             |
| `deserialization`| `input/` — schema-валидация + двухэтапная десериализация + domain-проверки  | `input::parse_and_validate`                        |
| `lowering`      | `mapping/sources/c` — `ParsedAst → IrModule`                                 | `select_lowering("c").lower(…)`                    |
| `emission`      | `emitter/` — `IrModule → Rust source`                                        | `emitter::emit_module`                             |
| `total`         | весь прогон `GeneratorPlugin::generate` (все стадии + сборка результата)     | `create_generator(…).generate(…)`                  |

Замечание по именам: публичный API не экспонирует отдельную точку «только
десериализация» (`ast::deser` приватен), поэтому бенчмарк `deserialization`
измеряет целиком модуль `input/` — schema-валидацию, двухэтапную
десериализацию `kind`/`data.type` и domain-проверки (spans / child indices /
error indices). Это доминирующая стадия pipeline и единственный способ
измерить её извне crate-а.

## 2. Фикстура

Синтетический C AST, собираемый в самом бенчмарке (`build_large_ast`):

- **9 780 узлов**, **1 255 209 байт (≈ 1.197 МБ)** JSON;
- 40 функций × 60 binary-expression statements (`1 + 2` over
  `IntegerLiteral`/`BinaryExpr`/`ExpressionStatement`);
- плюс `struct S` (3 поля), `enum E` (4 enumerator-а) и file-scope
  `static int COUNTER = 0;` — для разнообразия item-lowering;
- все span-ы `{0, 0}`, `source_length` заведомо больше — span-валидатор
  (`start ≤ end ≤ source_length`) проходит детерминированно;
- фикстура **валидна**: `parse_and_validate` и `generate` не возвращают ошибок,
  генерируемый код — Ordinary Rust (benches не компилируют вывод; это задача
  compile-тестов `tests/compile_generated.rs`).

Бенчмарк паникует, если фикстура меньше 1 МБ — цель «на 1 МБ» теряет смысл.

## 3. Методология

- criterion 0.5, дефолтная конфигурация (warm-up 3 s, measurement 5 s,
  100 samples); отчёты — `target/criterion/` (HTML + JSON);
- запуск: `cargo bench -p rust-generator`;
- в CI (`.github/workflows/ci.yml`, job `benches`) бенчмарки запускаются
  **без порога** (ТЗ §20.26), отчёты публикуются артефактом
  `criterion-reports`;
- окружение замера: AMD Ryzen 5 5625U (12 cores), x86_64 Linux,
  rustc 1.99.1, cargo 1.99.1. CI-runner-ы GitHub-hosted имеют другую
  производительность — абсолютные значения на разных машинах не
  сравнимы, сравнение «до/после» корректно только на одной машине.

## 4. Результаты (замер task 7.5)

Медианы criterion; «на МБ» = время / 1.197 МБ:

| Бенчмарк        | Время (median)       | На 1 МБ      | Доля `total` |
|-----------------|----------------------|--------------|--------------|
| `json_parse`    | 29.2 мс [28.6; 29.9] | 24.4 мс/МБ   | ~13 %        |
| `deserialization`| 199.1 мс [193.5; 205.2] | 166.3 мс/МБ | ~91 %      |
| `lowering`      | 5.53 мс [5.42; 5.64] | 4.6 мс/МБ    | ~2.5 %       |
| `emission`      | 0.815 мс [0.810; 0.820] | 0.68 мс/МБ | ~0.4 %     |
| **`total`**     | **218.0 мс [215.9; 220.3]** | **182.1 мс/МБ** | 100 %  |

### Цель ≤ 200 мс/МБ — достигнута

`total` = **182.1 мс/МБ** < 200 мс/МБ.

## 5. Оптимизация, выполненная в task 7.5

До оптимизации `validate_schema` (crates/rust-generator/src/input/schema.rs)
**компилировал JSON-schema заново на каждый вызов**
(`Validator::new` на embedded `ast-schema.json`). На AST ≥ 1 МБ это
доминировало в стадии `input/`:

| Показатель        | До       | После    |
|-------------------|----------|----------|
| `deserialization` | 265.6 мс | 199.1 мс |
| `total`           | 267.0 мс | 218.0 мс |
| `total` на 1 МБ   | 223 мс/МБ| **182 мс/МБ** |

Изменение: скомпилированный `Validator` кэшируется в
`static COMPILED_VALIDATOR: OnceLock<Validator>` (schema — compile-time
константа; `Validator: Send + Sync`). Публичный API
`schema_validator()`/`validate_schema()` не изменён; поведение валидации
идентично (все 36 тестов `schema_validation.rs` проходят без правок).

## 6. Анализ остаточных затрат

- **`deserialization` (~91 % времени)** — основной вклад: schema-валидация
  `jsonschema` 0.20 на ~9 780 узлов + полный parse JSON в `Value` +
  типизированный parse в `Node` + domain-проверки. Дальнейший запас —
  однократный parse JSON (пять повторных `from_str` в
  `parse_and_validate`: `extract_raw_ast_info`, `validate_schema`, `Node`,
  `extract_source_length`, `extract_root`) и/или замена `jsonschema` на
  специализированный валидатор. Обе меры — вне scope MVP-релиза; цель
  200 мс/МБ уже выполнена.
- **`json_parse`** — чистый `serde_json`; 24 мс/МБ — норма для simdjson-
  класса библиотек без SIMD-ускорения.
- **`lowering` / `emission`** — пренебрежимо малы (< 3 % суммарно);
  эмиттер стримит в `Vec<u8>` без аллокаций на узел.

## 7. Как воспроизвести

```bash
cargo bench -p rust-generator                      # все пять бенчмарков
cargo bench -p rust-generator -- pipeline/total    # один бенчмарк
open target/criterion/pipeline/total/report/index.html   # HTML-отчёт
```

CI-артефакт `criterion-reports` содержит тот же `target/criterion/`.
