# Интеграция `rust-generator` с `code-bridge`

**Версия документа:** 1.1  
**Статус:** Утверждён  
**Связанные документы:** ТЗ `rust-generator` v1.1, `docs/generator-api.md` v1.0, `docs/ast-schema.json` v1.0, `docs/integration-with-code-bridge.md` `c-parser` v1.1, `docs/ast-compatibility.md` `rust-generator` v1.0

**История изменений:**
- v1.1 — учтены обязательные правки по итогам код-ревью: (1) §3.3 — наивный парсинг SemVer заменён на крейт `semver`, добавлена сноска о недопустимости лексикографического сравнения; (2) §4.2 — расширен блок `SAFETY` для `transmute` при загрузке FFI-символов; (3) §3.7 — явно зафиксировано, что при `generate_to_writer` поля `diagnostics`/`metadata`/`status` заполняются в полном объёме, пустым остаётся только `code`; (4) §4.7 — уточнено, что невалидный `config_json`/`ast_json` на FFI-границе не приводит к панике/`null`, а возвращает валидный JSON с `E_INVALID_CONFIG`/`E_INVALID_UTF8`.
- v1.0 — первая утверждённая версия. Документ зеркален `docs/integration-with-code-bridge.md` `c-parser` v1.1, но описывает интеграцию со стороны **потребителя** AST, а не источника.

---

## 1. Введение

Настоящий документ описывает порядок интеграции генератора Rust-кода (`rust-generator`) в центральный модуль транспиляции `code-bridge`. Документ охватывает два сценария: статическую линковку (рекомендуемый способ) и динамическую загрузку через FFI-слой. Также описаны правила матчинга парсеров и генераторов (N×M), контракт версионирования JSON-схемы AST и обработка статусов генерации.

**Область применения:** документ предназначен для разработчиков `code-bridge`, выполняющих подключение генератора, и для специалистов по сопровождению, обеспечивающих совместимость версий.

**Границы контракта:** `code-bridge` не должен зависеть от внутренних типов `rust-generator` (IR, `NodeData`, `NodeKind`, `IrType`, `SourceLowering`). Единственными точками связывания являются:
- публичный трейт `GeneratorPlugin` (при статической линковке);
- JSON-схема AST v1.0 как **вход** и структурированный `GenerateResult` / JSON-результат (при любом способе интеграции);
- FFI-функции, работающие исключительно с JSON-строками и байтовыми буферами (при динамической загрузке).

**Роль в N×M-модели:** `rust-generator` — один из M генераторов. Он декларирует `target_language: "rust"` и `supported_sources: [{language: "c", min_ast_version: "1.0", max_ast_version: None}]`. `code-bridge` матчит его с парсерами, чьи AST-декларации пересекаются с этой декларацией. Детали — в ТЗ `rust-generator` §2.3, §7.1, §12.

---

## 2. Способы интеграции

| Способ | Механизм | Рекомендация |
|--------|----------|--------------|
| Статическая линковка | Cargo-зависимость, прямой вызов Rust-API через `GeneratorPlugin` | **Основной**. Обеспечивает максимальную производительность, типобезопасность и прямой доступ к `supported_sources()` для матчинга. |
| Динамическая загрузка (FFI) | `cdylib`, загрузка через `libloading`/`dlopen`, обмен только JSON-строками | Опциональный. Применяется при необходимости изоляции, использования из не-Rust языков или замены генератора без пересборки `code-bridge`. |

Оба способа используют единый JSON-контракт AST (вход) и единый формат `GenerateResult` (выход), что гарантирует идентичность результатов при одинаковом входе и конфигурации.

---

## 3. Сценарий 1: Статическая линковка

### 3.1. Добавление зависимости

В `Cargo.toml` проекта `code-bridge` добавьте зависимость от крейта `rust-generator`:

```toml
[dependencies]
rust-generator = { git = "https://github.com/your-org/rust-generator", tag = "v0.1.0" }
```

Рекомендуется фиксировать точный тег версии, соответствующей требуемой версии JSON-схемы и MSRV (см. раздел 6 и §20 ТЗ `rust-generator`).

### 3.2. Регистрация генератора в реестре плагинов

`code-bridge` должен реализовать реестр генераторов, принимающий объекты, реализующие трейт `GeneratorPlugin`. Пример регистрации:

```rust
use rust_generator::{create_generator, GeneratorConfig, GeneratorPlugin};

// Создание генератора с конфигурацией по умолчанию.
let config = GeneratorConfig::default();
let generator: Box<dyn GeneratorPlugin> = create_generator(config);

// Регистрация в реестре code-bridge.
registry.register_generator(generator);
```

Если `code-bridge` поддерживает несколько генераторов, рекомендуется хранить их в `HashMap<&'static str, Vec<Box<dyn GeneratorPlugin>>>`, используя `generator.target_language()` в качестве ключа (`"rust"` для данного крейта). Для одного target_language может быть несколько генераторов (разные реализации, разные версии); выбор — по пересечению `supported_sources()` с декларацией парсера.

### 3.3. Матчинг через `supported_sources()`

**Ключевая обязанность `code-bridge`:** до вызова `generate` выполнить матчинг парсера и генератора по пересечению деклараций. Это единственный способ обеспечить N×M-совместимость без жёсткой связи между парсерами и генераторами.

Декларации сторон:

| Сторона | Метод | Что возвращает |
|---|---|---|
| Парсер (`ParserPlugin` из `c-parser`) | `language()` | `"c"` |
| Парсер | версия AST | `"1.0"` (или `"1.x"`) |
| Генератор (`GeneratorPlugin`) | `target_language()` | `"rust"` |
| Генератор | `supported_sources()` | `&[SourceSupport { language, min_ast_version, max_ast_version }]` |

**Алгоритм матчинга (production, на `semver`):**

Ручной парсинг через `split('.')` и сравнение кортежей `(p_maj, p_min)` неприменим в production-коде: он даёт неверный результат на версиях вида `1.10` vs `1.2` (лексикографическое и кортежное сравнение работают неверно для минорных номеров > 9). В `code-bridge` **обязательно** использовать крейт `semver`:

```rust
use semver::{Version, VersionReq};
use rust_generator::SourceSupport;

/// Проверка, что AST-версия парсера входит в диапазон поддержки.
fn ast_version_in_range(ast_version: &str, support: &SourceSupport) -> bool {
    let Ok(parsed_version) = Version::parse(ast_version) else { return false; };

    // Формируем требование: >= min_ast_version
    // Если max_ast_version есть, добавляем <= max_ast_version
    let mut req_str = format!(">= {}", support.min_ast_version);
    if let Some(max) = support.max_ast_version {
        req_str.push_str(&format!(", <= {}", max));
    }

    let Ok(req) = VersionReq::parse(&req_str) else { return false; };
    req.matches(&parsed_version)
}

/// Выбор генератора для пары (парсер, target_language).
fn pick_generator<'a>(
    generators: &'a [Box<dyn GeneratorPlugin>],
    parser_language: &str,
    parser_ast_version: &str,
    target_language: &str,
) -> Option<&'a Box<dyn GeneratorPlugin>> {
    generators.iter().find(|g| {
        g.target_language() == target_language
            && g.supported_sources().iter().any(|s| {
                s.language == parser_language
                    && ast_version_in_range(parser_ast_version, s)
            })
    })
}
```

> **Примечание (обязательно к соблюдению).** Для реализации матчинга версий в `code-bridge` **настоятельно рекомендуется** использовать крейт `semver` во избежание ошибок лексикографического/кортежного сравнения. Пример выше — эталонный; он покрывает случаи `1.2` vs `1.10`, `1.0` vs `1.0.0`, prerelease-суффиксы (последние в MVP не используются, но `semver` обрабатывает их корректно).

**Требования к матчингу:**

1. Мажорное расхождение версий AST (парсер `2.x`, генератор поддерживает `1.x`) — **reject на уровне `code-bridge`** с диагностикой `E_UNSUPPORTED_AST_VERSION`, без вызова `generate`.
2. Минорное расхождение (парсер `1.1`, генератор `min: "1.0"`) — допустимо, `generate` вызывается. Генератор обязан игнорировать неизвестные поля и emit'ить `I_MINOR_VERSION_MISMATCH` (см. §5.1 и §9.1 ТЗ `rust-generator`).
3. Если несколько генераторов подходят под `(parser_language, ast_version, target_language)` — `code-bridge` выбирает по приоритету (например, по наибольшей `max_ast_version` или по явной конфигурации). MVP: ровно один кандидат.
4. `generate` **повторно** проверяет `language ∈ supported_sources()` (defense-in-depth, §12.4 ТЗ). `code-bridge` не должен полагаться только на свою проверку.

### 3.4. Вызов генерации

Типовой сценарий обработки одного AST JSON:

```rust
use rust_generator::{GenerateInput, GeneratorConfig, GeneratorPlugin, GenerationStatus};
use anyhow::{anyhow, Result};

fn transpile_ast(
    generator: &dyn GeneratorPlugin,
    ast_json: &str,
    config: GeneratorConfig,
) -> Result<String> {
    // 1. Вызов генерации.
    let input = GenerateInput {
        ast_json,
        config: config.clone(),
    };
    let result = generator.generate(input)?; // Err(GenerateError) — только fatal incompatibility.

    // 2. Обработка статуса — см. §3.5.
    match result.status {
        GenerationStatus::Success => {
            // Полный успех: код пригоден, диагностик нет (или только Info).
        }
        GenerationStatus::Partial => {
            // Код сгенерирован, но есть warning-и/unsupported-узлы.
            // НЕ считать это ошибкой интеграции: код валиден, diagnostics — для UI/логов.
            for d in &result.diagnostics {
                eprintln!(
                    "[{}] {}: {}{}",
                    severity_str(&d.severity),
                    d.code,
                    d.message,
                    d.span.map(|s| format!(" ({}..{})", s.start, s.end)).unwrap_or_default(),
                );
            }
        }
        GenerationStatus::Error => {
            // Fatal: код не сгенерирован.
            let msg = result
                .diagnostics
                .iter()
                .find(|d| matches!(d.severity, Severity::Error))
                .map(|d| format!("{}: {}", d.code, d.message))
                .unwrap_or_else(|| "unknown generation error".into());
            return Err(anyhow!("generation failed: {msg}"));
        }
    }

    // 3. Метаданные — сохраняем для трассировки/телеметрии.
    tracing::info!(
        generator = %result.metadata.generator,
        version = %result.metadata.version,
        source_language = %result.metadata.source_language,
        ast_version = %result.metadata.ast_version,
        partial = result.metadata.partial,
        "generation completed"
    );

    // 4. Возврат кода (при Success и Partial — код пригоден для компиляции
    //    в согласованном подмножестве; при Partial могут быть TODO-комментарии).
    Ok(result.code)
}
```

**Важно:** `code` в `GenerateResult` — самодостаточный исходник Rust. Он пригоден для компиляции в согласованном подмножестве C (см. §17 ТЗ `rust-generator`); при `Partial` в нём могут присутствовать `// TODO: unsupported <kind>` (default `unsupported_policy = TodoComment`).

### 3.5. Обработка `GenerationStatus`

| Статус | Когда выставляется | Действие `code-bridge` |
|---|---|---|
| `Success` | Нет `error`-диагностик; все узлы поддержаны. | Передать `code` следующему этапу (сохранение, компиляция, отображение). Логировать `Info`-диагностики. |
| `Partial` | Есть `warning`-диагностики или unsupported-узлы; код сгенерирован. | **Не считать ошибкой.** Передать `code` следующему этапу. Показать диагностики в UI/логах. Учесть `metadata.partial = true`. |
| `Error` | Fatal incompatibility (`E_UNSUPPORTED_AST_VERSION`, `E_UNSUPPORTED_LANGUAGE`, `E_SCHEMA_VALIDATION`, `E_INTERNAL_PANIC`, `E_C_PARSER_ERROR` при `ast_errors_fail_on_error = true` и т.п.). | Прервать обработку. Передать диагностики в систему логирования/UI. `code` в `Error` — `null`/пустой. |

**Критично для MVP:** `Partial` — это нормальный режим работы для неполного подмножества C. `code-bridge` **не должен** интерпретировать наличие `warning` как отказ от дальнейшей обработки, если не включён явный флаг `--fail-on-warning` (см. §9.2 и §10 ТЗ). Политика MVP: `code-bridge` передаёт `Partial`-результат downstream, оставляя решение о сборке/использовании кода downstream-системе (compile gate, CI и т.д.).

**Рекомендуемая интеграция с UI:** в дереве диагностик `code-bridge` каждая `Diagnostic` из `result.diagnostics` отображается с:
- `severity` (Error/Warning/Info),
- `code` (`W_UNSUPPORTED_CONSTRUCT`, `W_STRING_LITERAL_LOSSY_UTF8`, `I_MINOR_VERSION_MISMATCH`, …),
- `message`,
- `span` (если есть — подсветка исходного файла),
- `node_kind` (для контекста),
- `hint` (если есть).

### 3.6. Обработка ошибок

- **`Err(GenerateError)`** возвращается только при fatal incompatibility: несовместимая версия AST, неподдерживаемый `language`, схема-валидация, panic (если обёрнут). В этом случае `code-bridge` должен прервать обработку и передать ошибку в систему логирования.
- **`Ok(GenerateResult { status: Error, .. })`** — семантически эквивалентно `Err`: `generate` вернула структурированный результат с `error`-диагностиками. Различие — `Err` не содержит `GenerationMetadata` и `diagnostics`-полного списка. Рекомендуется в `code-bridge` обрабатывать оба варианта одинаково.
- **`Ok(GenerateResult { status: Partial, .. })`** — не ошибка. См. §3.5.

### 3.7. Streaming writer

Для больших AST рекомендуется использовать `generate_to_writer`, который не требует O(N) дополнительной памяти на выходной код (см. §7 и §15 ТЗ `rust-generator`):

```rust
use std::fs::File;
use std::io::BufWriter;

fn transpile_to_file(
    generator: &dyn GeneratorPlugin,
    ast_json: &str,
    config: GeneratorConfig,
    path: &str,
) -> Result<()> {
    let mut writer = BufWriter::new(File::create(path)?);
    let result = generator.generate_to_writer(
        GenerateInput { ast_json, config },
        &mut writer,
    )?;
    // Статус и диагностики обрабатываются так же, как в §3.5.
    // Содержимое уже записано в `writer`; `result.code` может быть пустым.
    Ok(())
}
```

**Важно:** При использовании `generate_to_writer` поле `result.code` в возвращаемом `GenerateResult` будет пустой строкой (`""`), так как поток байтов уже направлен в `writer`. Однако поля `result.diagnostics`, `result.metadata` и `result.status` заполняются и валидируются в полном объёме. Обработка статусов (§3.5) применяется идентично; в частности, `Partial` **не является** ошибкой, а `Error` требует прерывания обработки — даже если `result.code == ""` по причине streaming-режима.

**Требование к времени жизни:** `writer` должен жить до завершения вызова. Генератор не сохраняет ссылку на writer после возврата.

### 3.8. Инкрементальный режим

`rust-generator` v0.1.0 **не поддерживает** инкрементальную генерацию (в отличие от `c-parser`, у которого есть `IncrementalSession`). Это сознательное решение MVP: инкрементальность на стороне генератора требует стабильных идентификаторов IR между вызовами и не входит в scope. `code-bridge` при необходимости пересобирает AST через `c-parser` и вызывает `generate` заново.

---

## 4. Сценарий 2: Динамическая загрузка (FFI)

### 4.1. Сборка `rust-generator-ffi`

Крейт `rust-generator-ffi` собирается как `cdylib`:

```bash
cargo build --release -p rust-generator-ffi
```

В результате создаётся:
- Linux: `librust_generator_ffi.so`
- macOS: `librust_generator_ffi.dylib`
- Windows: `rust_generator_ffi.dll`

Библиотека экспортирует четыре функции (см. §11.1 ТЗ `rust-generator`):

```c
char* rust_generator_generate(
    const uint8_t* ast_json_ptr, size_t ast_json_len,
    const uint8_t* config_json_ptr, size_t config_json_len
);

char* rust_generator_validate(
    const uint8_t* ast_json_ptr, size_t ast_json_len
);

char* rust_generator_describe(
    const uint8_t* config_json_ptr, size_t config_json_len
);

void rust_generator_free_string(char* ptr);
```

Все возвращаемые строки — валидный JSON (см. §11.3 ТЗ). Освобождение — **только** через `rust_generator_free_string`. Внутри каждой функции — `catch_unwind`; паника превращается в JSON с `E_INTERNAL_PANIC` и **не пересекает** границу `extern "C"` (иначе — UB и abort процесса-хоста, см. §11.2 ТЗ).

### 4.2. Загрузка библиотеки и вызов `describe`

**Критично:** перед первым вызовом `generate` `code-bridge` обязан вызвать `rust_generator_describe`, чтобы получить метаданные для матчинга (`target_language`, `supported_sources`, `supported_kinds`, `limitations`). Это единственный источник информации о поддерживаемых source languages и AST-версиях в FFI-режиме.

```rust
use libloading::{Library, Symbol};
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use anyhow::{anyhow, Result};

type CGenerateFn = unsafe extern "C" fn(*const u8, usize, *const u8, usize) -> *mut c_char;
type CValidateFn = unsafe extern "C" fn(*const u8, usize) -> *mut c_char;
type CDescribeFn = unsafe extern "C" fn(*const u8, usize) -> *mut c_char;
type CFreeFn = unsafe extern "C" fn(*mut c_char);

struct GeneratorFfi {
    _lib: Library, // держим библиотеку живой
    generate: Symbol<'static, CGenerateFn>,
    validate: Symbol<'static, CValidateFn>,
    describe: Symbol<'static, CDescribeFn>,
    free_string: Symbol<'static, CFreeFn>,
}

impl GeneratorFfi {
    fn load(path: &str) -> Result<Self> {
        unsafe {
            let lib = Library::new(path)?;

            // SAFETY: Мы сохраняем экземпляр `Library` в поле `_lib` структуры
            // `GeneratorFfi`. Это гарантирует, что библиотека не будет выгружена
            // из памяти (`dlclose`) до тех пор, пока живёт экземпляр
            // `GeneratorFfi`. Следовательно, указатели на символы, полученные
            // через `lib.get`, остаются валидными на протяжении всего времени
            // жизни `GeneratorFfi`. Мы явно приводим время жизни к `'static`,
            // чтобы связать его с временем жизни самой структуры (а не
            // локальной переменной `lib`), и храним `lib` рядом с символами
            // в одном объекте. Это стандартный паттерн `libloading`; порядок
            // полей в структуре не важен для `Drop`, так как `_lib` не
            // уничтожается до `Symbol`-полей (Rust drop order — в порядке
            // объявления; при необходимости можно использовать
            // `ManuallyDrop` или `Option<Library>`, но для нашего случая
            // достаточно объявить `_lib` первым).
            let generate = std::mem::transmute::<Symbol<CGenerateFn>, Symbol<'static, CGenerateFn>>(
                lib.get(b"rust_generator_generate\0")?,
            );
            let validate = std::mem::transmute::<Symbol<CValidateFn>, Symbol<'static, CValidateFn>>(
                lib.get(b"rust_generator_validate\0")?,
            );
            let describe = std::mem::transmute::<Symbol<CDescribeFn>, Symbol<'static, CDescribeFn>>(
                lib.get(b"rust_generator_describe\0")?,
            );
            let free_string = std::mem::transmute::<Symbol<CFreeFn>, Symbol<'static, CFreeFn>>(
                lib.get(b"rust_generator_free_string\0")?,
            );

            Ok(Self { _lib: lib, generate, validate, describe, free_string })
        }
    }
}

/// Вызов rust_generator_describe и разбор метаданных.
fn describe(ffi: &GeneratorFfi, config_json: &str) -> Result<serde_json::Value> {
    let cfg = CString::new(config_json)?;
    let cfg_bytes = cfg.as_bytes();
    unsafe {
        let out_ptr = (ffi.describe)(cfg_bytes.as_ptr(), cfg_bytes.len());
        if out_ptr.is_null() {
            return Err(anyhow!("rust_generator_describe returned null"));
        }
        let json = CStr::from_ptr(out_ptr).to_str()?.to_owned();
        (ffi.free_string)(out_ptr); // ОБЯЗАТЕЛЬНОЕ освобождение.
        Ok(serde_json::from_str(&json)?)
    }
}
```

**Пример результата `describe`** (см. §11.3 ТЗ):

```json
{
  "status": "ok",
  "generator": "rust-generator",
  "version": "0.1.0",
  "target_language": "rust",
  "supported_sources": [{ "language": "c", "min_ast_version": "1.0", "max_ast_version": null }],
  "supported_kinds": ["TranslationUnit", "FunctionDefinition", "..."],
  "limitations": ["goto → state machine (best-effort)", "variadic definitions unsupported"]
}
```

**Использование `describe` для матчинга:** `code-bridge` извлекает `target_language` и `supported_sources` из результата `describe` и применяет тот же алгоритм матчинга, что в §3.3, но с данными из JSON вместо вызова Rust-методов. Результат матчинга кешируется на время жизни загруженной библиотеки.

### 4.3. Вызов `generate`

После успешного матчинга — вызов `generate`:

```rust
fn generate(ffi: &GeneratorFfi, ast_json: &str, config_json: &str) -> Result<String> {
    let ast_bytes = ast_json.as_bytes();
    let cfg = CString::new(config_json)?;
    let cfg_bytes = cfg.as_bytes();
    unsafe {
        let out_ptr = (ffi.generate)(
            ast_bytes.as_ptr(), ast_bytes.len(),
            cfg_bytes.as_ptr(), cfg_bytes.len(),
        );
        if out_ptr.is_null() {
            return Err(anyhow!("rust_generator_generate returned null"));
        }
        let json = CStr::from_ptr(out_ptr).to_str()?.to_owned();
        (ffi.free_string)(out_ptr); // ОБЯЗАТЕЛЬНО.
        Ok(json)
    }
}
```

**Результат** — JSON одного из трёх видов (Success/Partial/Error, см. §11.3 ТЗ). `code-bridge` парсит его в `serde_json::Value` (или в собственный `FfiGenerateResult`) и обрабатывает `status` так же, как `GenerationStatus` в §3.5:

| `status` в JSON | Действие |
|---|---|
| `"ok"` | Успех. Извлечь `code`, `metadata`, `diagnostics`. |
| `"partial"` | Не ошибка. Извлечь `code`, `diagnostics`, `metadata.partial = true`. |
| `"error"` | Ошибка. Извлечь `diagnostics`, передать в логи/UI. `code` — `null`. |

**Важно:** в FFI-режиме `code-bridge` **не имеет** типизированного доступа к `GenerationStatus`; он работает с строковым полем `status`. Соответствие: `"ok"` ↔ `Success`, `"partial"` ↔ `Partial`, `"error"` ↔ `Error`. Любое иное значение — `E_INTERNAL_PANIC`/`E_DESERIALIZATION` на стороне `code-bridge`; трактовать как `Error`.

### 4.4. Управление памятью на границе FFI

Функции `rust_generator_*` внутри крейта создают `CString` и передают владение вызывающей стороне через `CString::into_raw`. Функция `rust_generator_free_string` выполняет обратное преобразование:

```rust
#[no_mangle]
pub unsafe extern "C" fn rust_generator_free_string(ptr: *mut c_char) {
    if ptr.is_null() { return; }
    unsafe {
        // Восстанавливаем CString и позволяем ему освободиться (drop).
        drop(CString::from_raw(ptr));
    }
}
```

**Критически важно:**
- Освобождать память необходимо **только** через `rust_generator_free_string`. Использование `free()`, `delete` или иных средств освобождения приведёт к UB, так как память выделена аллокатором Rust (см. §11.2 ТЗ).
- Парность `into_raw` / `from_raw` гарантирует возврат памяти тому же аллокатору.
- Все сложные типы (`GenerateResult`, `Vec<Diagnostic>`, `Ir`, `AstJson`) остаются внутри библиотеки; через границу передаётся только `char*` с JSON-строкой.

### 4.5. Panic safety

**Требование ТЗ (§11.2):** все FFI-функции обёрнуты в `std::panic::catch_unwind`. При перехвате паники возвращается валидный JSON:

```json
{
  "status": "error",
  "code": null,
  "diagnostics": [
    {
      "severity": "error",
      "code": "E_INTERNAL_PANIC",
      "message": "internal panic in rust-generator: <panic message>"
    }
  ],
  "metadata": {}
}
```

**Обязанность `code-bridge`:**
1. Всегда проверять, что возвращённый указатель не `null`.
2. Парсить JSON и проверять `status`. `"error"` с `code == "E_INTERNAL_PANIC"` — сигнал о баге в `rust-generator`; логировать с полным `message`, **не** пытаться продолжить обработку.
3. Не вызывать `generate` повторно с теми же аргументами в надежде на успех — паника детерминирована при данном входе (если не зависит от гонок; в MVP — детерминирована).

### 4.6. Пример на C

```c
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <dlfcn.h>
#include <stdint.h>

typedef char* (*generate_t)(const uint8_t*, size_t, const uint8_t*, size_t);
typedef char* (*describe_t)(const uint8_t*, size_t);
typedef void  (*free_t)(char*);

int main(void) {
    void* handle = dlopen("librust_generator_ffi.so", RTLD_LAZY);
    if (!handle) { fprintf(stderr, "dlopen: %s\n", dlerror()); return 1; }

    describe_t describe = (describe_t)dlsym(handle, "rust_generator_describe");
    generate_t generate = (generate_t)dlsym(handle, "rust_generator_generate");
    free_t     free_str = (free_t)dlsym(handle, "rust_generator_free_string");
    if (!describe || !generate || !free_str) { fprintf(stderr, "dlsym failed\n"); return 1; }

    // 1. describe — для матчинга.
    const char* cfg = "{}";
    char* meta = describe((const uint8_t*)cfg, strlen(cfg));
    if (!meta) { fprintf(stderr, "describe failed\n"); return 1; }
    printf("metadata: %s\n", meta);
    free_str(meta);

    // 2. generate — после успешного матчинга.
    const char* ast = /* AST JSON от c-parser */;
    char* result = generate(
        (const uint8_t*)ast, strlen(ast),
        (const uint8_t*)cfg, strlen(cfg)
    );
    if (result) {
        printf("%s\n", result);
        free_str(result); // ОБЯЗАТЕЛЬНО: освобождение через API генератора.
    } else {
        fprintf(stderr, "generate failed\n");
    }

    dlclose(handle);
    return 0;
}
```

### 4.7. Безопасность и ограничения

- FFI-граница спроектирована исключительно для обмена JSON-строками и байтовыми буферами. Не пытайтесь передавать через неё `GeneratorConfig`, `GenerateResult`, `Diagnostic` или внутренние типы `rust-generator` — это нарушит ABI-стабильность.
- Всегда проверяйте `null` и освобождайте через `rust_generator_free_string`.
- Время жизни входного буфера `ast_json_ptr` / `config_json_ptr` должно покрывать вызов `generate`/`validate`/`describe`; функция не сохраняет указатель после возврата.
- `config_json` в `describe` и `generate` **парсится и применяется** (в отличие от `c-parser` FFI, где `config_json` в v1.0 игнорируется). Передавайте `"{}"` для конфигурации по умолчанию.
- **Невалидный `config_json` или `ast_json` (при валидных не-null указателях) не приводит к панике или возврату `null`.** Функция перехватывает ошибку парсинга и возвращает валидный JSON-ответ со статусом `"error"` и кодом `E_INVALID_CONFIG` или `E_INVALID_UTF8` (см. §24.7 ТЗ). `null` возвращается только в исключительных случаях (например, внутренний сбой аллокации `CString`, что в MVP не ожидается). `code-bridge` обязан парсить возвращённый JSON и обрабатывать `status == "error"` так же, как в §4.3.
- Для сборки `rust-generator-ffi` используйте ту же версию Rust и тот же аллокатор, что и для `code-bridge`, во избежание несовместимости (рекомендуется системный аллокатор).
- Не вызывайте `generate` до `describe` при первом использовании: без метаданных матчинг невозможен, и вы рискуете вызвать генератор с AST неподдерживаемого языка/версии (получите `E_UNSUPPORTED_LANGUAGE`/`E_UNSUPPORTED_AST_VERSION`).

---

## 5. Конфигурация

### 5.1. Приоритет настроек

При запуске `code-bridge` применяется следующий приоритет (от высшего к низшему, см. §8 ТЗ `rust-generator`):

1. **Аргументы командной строки (CLI)** — явно переданные флаги.
2. **Переменные окружения** — `RUST_GENERATOR_*` (см. §5.2).
3. **Файл конфигурации TOML** — путь задаётся через `RUST_GENERATOR_CONFIG` или аргумент `--config`.
4. **Значения по умолчанию** — определённые в `GeneratorConfig::default()`.

`code-bridge` должен реализовать слияние конфигураций в указанном порядке. Для статической линковки настройки транслируются в `GeneratorConfig`; для FFI — в JSON-строку `config_json` (сериализованный `GeneratorConfig`).

### 5.2. Переменные окружения

| Переменная | Назначение | Допустимые значения |
|------------|------------|---------------------|
| `RUST_GENERATOR_LOG` | Уровень логирования | `error`, `warn`, `info`, `debug`, `trace` |
| `RUST_GENERATOR_CONFIG` | Путь к файлу конфигурации TOML | Путь к файлу |

Примечание: имена переменных отличаются от `C_PARSER_*` намеренно — это разные плагины. `code-bridge` при слиянии конфигураций должен использовать префикс, соответствующий плагину.

### 5.3. Файл конфигурации TOML

См. §8 ТЗ `rust-generator`. Пример:

```toml
[target]
edition = "2021"
profile = "posix64"

[behavior]
allow_unsupported = false
unsupported_policy = "todo_comment"
embed_diagnostics_as_comments = false
unsafe_strategy = "strict"
overflow_strategy = "rust_default"
visibility = "pub"
ast_errors_fail_on_error = false
preprocessor_translation = true

[diagnostics]
fail_on_warning = false
max_diagnostics = 1000

[formatting]
run_rustfmt = false
indent_width = 4
max_width = 100

[naming]
preserve_c_names = true
keyword_suffix = "_"
```

### 5.4. Применение в `code-bridge`

Пример функции, собирающей `GeneratorConfig` с учётом приоритетов (аналогично §5.4 парсерного документа):

```rust
use rust_generator::{
    GeneratorConfig, RustEdition, TargetProfile,
    UnsupportedPolicy, UnsafeStrategy, OverflowStrategy, Visibility,
};

fn build_generator_config(
    cli_edition: Option<RustEdition>,
    cli_profile: Option<TargetProfile>,
    cli_allow_unsupported: Option<bool>,
    cli_fail_on_warning: Option<bool>,
) -> GeneratorConfig {
    let mut config = GeneratorConfig::default();

    // 1. Файл TOML (если задан).
    if let Ok(path) = std::env::var("RUST_GENERATOR_CONFIG") {
        if let Ok(toml_str) = std::fs::read_to_string(path) {
            // ... парсинг TOML и обновление config ...
        }
    }

    // 2. Переменные окружения (перекрывают TOML).
    if let Ok(val) = std::env::var("RUST_GENERATOR_EDITION") {
        if let Some(e) = parse_edition(&val) { config.target.edition = e; }
    }
    // ... аналогично для других переменных ...

    // 3. CLI-аргументы (наивысший приоритет).
    if let Some(e) = cli_edition { config.target.edition = e; }
    if let Some(p) = cli_profile { config.target.profile = p; }
    if let Some(a) = cli_allow_unsupported { config.behavior.allow_unsupported = a; }
    if let Some(f) = cli_fail_on_warning { config.diagnostics.fail_on_warning = f; }

    config
}
```

### 5.5. Конфигурация в FFI

В FFI-режиме `config_json` **парсится и применяется** (в отличие от `c-parser` FFI v1.0, где `config_json` зарезервирован). Рекомендуется передавать сериализованный `GeneratorConfig`:

```json
{
  "target": { "edition": "2021", "profile": "posix64" },
  "behavior": {
    "allow_unsupported": false,
    "unsupported_policy": "todo_comment",
    "ast_errors_fail_on_error": false
  },
  "diagnostics": { "fail_on_warning": false, "max_diagnostics": 1000 }
}
```

`code-bridge` может формировать эту строку из тех же источников, что и для статической линковки. Невалидный `config_json` → `E_INVALID_CONFIG` в JSON-результате (см. §11.2 и §24.7 ТЗ). Пустой `config_json` (`""`) трактуется как `GeneratorConfig::default()`.

---

## 6. Контракт версионирования JSON-схемы

### 6.1. Поле `version`

Корневой объект JSON AST содержит поле `version` (строка). Текущая версия схемы — `"1.0"`. Поле обязательно и не может отсутствовать. `rust-generator` проверяет его в `input/`-валидации (см. §5.1 ТЗ).

### 6.2. Правила совместимости (со стороны потребителя)

- **Мажорная версия** (первое число) определяет несовместимые изменения. При несовпадении мажорной версии `rust-generator` **обязан** отказаться от обработки JSON и вернуть `E_UNSUPPORTED_AST_VERSION` (см. §5.1, §9.1 ТЗ). `code-bridge` должен **не** вызывать `generate`, если знает о мажорном расхождении (см. §3.3); но `generate` повторно проверяет версию (defense-in-depth).
- **Минорная версия** (второе число) — добавление новых необязательных полей, новых значений `kind`/`data.type` или расширение допустимых значений. `rust-generator`, рассчитанный на `1.x`, должен корректно обрабатывать JSON версии `1.y` (y ≥ x), игнорируя неизвестные поля, и emit'ить `I_MINOR_VERSION_MISMATCH` (Info, не ошибка). См. §5.1 ТЗ.
- **Патч-версия** — исправления документации или схемы без изменения структуры данных.

### 6.3. Валидация

`rust-generator` обязан проверять версию перед десериализацией (см. §5.1, §6 ТЗ). `code-bridge` **также** обязан проверять версию до вызова `generate`, чтобы не тратить ресурсы на заведомо несовместимый вход. Пример:

```rust
use serde::Deserialize;

#[derive(Deserialize)]
struct AstVersion {
    version: String,
    language: String,
}

fn check_ast_compatibility(json: &str, expected_language: &str) -> Result<()> {
    let v: AstVersion = serde_json::from_str(json)?;
    let major = v.version.split('.').next().unwrap_or("");
    if major != "1" {
        return Err(anyhow!(
            "unsupported AST schema version: {} (expected 1.x)",
            v.version
        ));
    }
    if v.language != expected_language {
        return Err(anyhow!(
            "language mismatch: AST has `{}`, generator expects `{}`",
            v.language, expected_language
        ));
    }
    Ok(())
}
```

Дополнительно рекомендуется в CI `code-bridge` прогонять валидацию сгенерированного `c-parser` JSON по `docs/ast-schema.json` (draft 2020-12) — это ловит рассинхрон версий на раннем этапе.

### 6.4. Процедура обновления

1. При выпуске новой мажорной версии схемы (например, 2.0) `rust-generator` должен быть обновлён для поддержки новой версии; `code-bridge` — для матчинга. Старые версии парсера/генератора могут оставаться доступными, но требуют явного выбора.
2. При выпуске минорной версии (1.1) `rust-generator` может продолжать использовать существующий код; новые поля будут игнорироваться при десериализации, если они не обязательны. `I_MINOR_VERSION_MISMATCH` — Info, не блокирует.
3. Схема `docs/ast-schema.json` версии 1.0 является неизменной. Любые изменения, нарушающие обратную совместимость, требуют выпуска версии 2.0.

---

## 7. Чеклист интеграции

1. **Добавить зависимость** `rust-generator` (статическая линковка) или собрать `rust-generator-ffi` (динамическая).
2. **Сконфигурировать `GeneratorConfig`** с учётом приоритетов (CLI > Env > TOML > defaults).
3. **Зарегистрировать генератор** в реестре плагинов `code-bridge` через `create_generator(config)`.
4. **Реализовать матчинг через `supported_sources()`**: до вызова `generate` проверить, что `parser.language() ∈ supported_sources()[].language` и версия AST попадает в `[min_ast_version, max_ast_version]`. Мажорное расхождение — reject. **Использовать крейт `semver`** для сравнения версий (см. §3.3), не `split('.')`.
5. **Проверить `language`**: убедиться, что поле `language` в AST JSON совпадает с ожидаемым (`"c"` для MVP). При несовпадении — `E_UNSUPPORTED_LANGUAGE`, `generate` не вызывать.
6. **Вызывать `generate(GenerateInput { ast_json, config })`** или `generate_to_writer`. Не забыть, что `generate` повторно проверяет `language` (defense-in-depth).
7. **Обработать `GenerationStatus::Success`**: код пригоден, передать downstream.
8. **Обработать `GenerationStatus::Partial`**: **не считать ошибкой**. Код сгенерирован, но содержит warnings/unsupported-узлы; передать `code` downstream, диагностики — в UI/логи. Учесть `metadata.partial = true`.
9. **Обработать `GenerationStatus::Error`**: прервать обработку, передать диагностики в систему логирования/UI.
10. **Проверять версию AST** (`"1.x"`) до вызова `generate`; при мажорном расхождении — reject без вызова.
11. **Протестировать вход с `ErrorNode`**: AST JSON с `ErrorNode` (от `c-parser`) должен обрабатываться без паники; `children` `ErrorNode` не понижаются; диагностика из `ast.errors[error_index]` попадает в `result.diagnostics`.
12. **Проверить десериализацию `null` в опциональных полях**: `"is_macro": null`, `"suffix": null`, `"encoding": null`, `"value": null` (в `Enumerator`) — должны трактоваться как `None`, не вызывать `E_DESERIALIZATION`.
13. **Протестировать lossy UTF-8**: строка с `` (U+FFFD) в `StringLiteral.value` → `W_STRING_LITERAL_LOSSY_UTF8` в `result.diagnostics`; `b"..."` не генерируется.
14. **Протестировать `CharLiteral` с lossy**: `'<U+FFFD>'` → `W_UNSUPPORTED_CHAR_LITERAL` + заглушка `0 as c_int` (narrow), `0 as u32` (L/U), `0 as u16` (u).
15. **Протестировать эвристику прототипов**: `FunctionDefinition` без `CompoundStatement` → `extern "C" { fn ...; }` в выходе.
16. **Для FFI**: вызывать `rust_generator_describe` **до** первого `generate`; использовать `supported_sources` из результата для матчинга.
17. **Для FFI**: проверить парность `rust_generator_generate` / `rust_generator_free_string`, отсутствие утечек (valgrind/ASan).
18. **Для FFI**: проверить panic safety — подать вход, вызывающий панику, убедиться в `E_INTERNAL_PANIC` в JSON и в том, что процесс-хост не падает.
19. **Для FFI**: проверить, что невалидный `config_json`/`ast_json` при валидных указателях возвращает JSON со `status: "error"` и кодом `E_INVALID_CONFIG`/`E_INVALID_UTF8`, а не `null` и не панику.
20. **Для streaming**: проверить `generate_to_writer` на большом AST; убедиться, что память не растёт O(N) на выходной код, а `diagnostics`/`metadata`/`status` заполняются в полном объёме (пустым остаётся только `code`).
21. **Детерминизм**: одинаковый AST JSON + конфигурация → идентичный `code` (с точностью до `rustfmt`, если включён).

---

## 8. Ссылки

- `docs/generator-api.md` `rust-generator` — описание `GeneratorPlugin`, `SourceSupport`, `GeneratorConfig`.
- `docs/ast-compatibility.md` `rust-generator` — кросс-модульный контракт, ловушки `c-parser` v1.0, forward path.
- `docs/codegen-map.md` `rust-generator` — таблица маппинга C AST → Rust, эвристики, контекстная типизация.
- `docs/diagnostics.md` `rust-generator` — коды, severity, поведение, `E_INTERNAL_PANIC`.
- `docs/architecture.md` `rust-generator` — pipeline, двухэтапная десериализация, `mapping/sources`, IR, emitter.
- `docs/ast-schema.json` — нормативная JSON-схема AST v1.0.
- `docs/integration-with-code-bridge.md` `c-parser` v1.1 — зеркальный документ со стороны источника AST.
- ТЗ `rust-generator` v1.1, §7, §8, §9, §11, §12 — исходные требования к API, конфигурации, FFI и интеграции.
- ТЗ `c-parser` v2.2, §7 — требования к API и FFI парсера.
- `semver` crate — https://docs.rs/semver — обязателен для матчинга версий в `code-bridge`.
