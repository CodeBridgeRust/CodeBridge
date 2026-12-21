# Диагностики `rust-generator`

**Версия документа:** 1.3
**Статус:** утверждён к реализации в MVP `0.1.0` (учтены правки tech review v1.2)
**Аудитория:** команда `rust-generator`, интеграторы `code-bridge`, разработчики смежных парсеров/генераторов.
**Источники истины:** `TechnicalSpecification.md` §6.2, §9, §9.1, §9.2, §10.4, §11; `c-parser/docs/api.md` §3.6, §4.2, §4.5, §4.6, §7; `c-parser/src/error.rs`.
**Связанные документы:** `docs/architecture.md`, `docs/codegen-map.md`, `docs/ast-compatibility.md`, `docs/generator-api.md`.

**История изменений:**
- **v1.3** — правки по итогам tech review v1.2:
  1. §2.1: `skip_serializing_if = "Option::is_none"` применён ко **всем** опциональным полям `Diagnostic` (`span`, `node_kind`, `hint`, `source`); примеры §4.4, §9.1, §9.4 приведены в соответствие (опускают пустые ключи).
  2. §11 п.9: добавлена сноска о префиксе `u8` (C23) — тест выполняется только при C23-совместимом `c-parser`; иначе матрица ограничена `'`, `L`, `u`, `U` (C11).
  3. §4.1 `E_UNKNOWN_NODE_KIND`: добавлена фраза о надёжной детекции интегратором через `err.to_string().contains("unknown_kind:")` / парсинг `details` до post-MVP `UnsupportedConstruct`.
- **v1.2** — правки по итогам tech review v1.1:
  1. §4.4: уточнён `node_kind` для pass-through — `Some("ErrorNode")` при обходе AST, `None` при глобальном pass-through из `ast.errors[]` без контекста узла.
  2. §2.1 / §7: поле `source` **опускается** при `None` (через `#[serde(skip_serializing_if = "Option::is_none")]`); исправлена формулировка о сериализации.
  3. §4.1 `E_UNKNOWN_NODE_KIND`: уточнён симптом — это отказ поддержки (feature support), а не schema validation; добавлено пояснение, что в MVP он транслируется в `GenerateError::SchemaValidation` с маркером `details` (отдельный вариант `UnsupportedConstruct` зарезервирован на post-MVP, см. §2.3).
  4. §4.4: явно зафиксирован pass-through `Warning`/`Note` без изменения severity независимо от `fail_on_error`.
- **v1.1** — правки по итогам tech review v1.0:
  1. `Severity` расширен вариантом `Note` — полный паритет с `c-parser`.
  2. Удалён анти-паттерн «префикс `W_` = категория»: `W_KEYWORD_RENAMED` → `I_KEYWORD_RENAMED`, `W_ANON_TYPE_GENERATED` → `I_ANON_TYPE_GENERATED`.
  3. В `Diagnostic` добавлено поле `source: Option<String>` для трассировки происхождения (мульти-парсерность).
  4. `E_C_PARSER_ERROR`/`W_C_PARSER_ERROR` переименованы в `E_UPSTREAM_PARSER_ERROR`; per-node диагностики из `ast.errors[]` используют pass-through оригинального `code` с `source: Some("c-parser")`.
  5. `GenerationStatus::Error` исключён из `Ok`-ветки MVP; enum сокращён до `Success | Partial`. Все фатальные ошибки — через `Err(GenerateError)`.
  6. Уточнено поведение `E_INVALID_UTF8` (FFI-only), `W_STRING_LITERAL_LOSSY_UTF8` (hint об безвозвратности), `W_PREPROCESSOR_DIRECTIVE_FALLBACK` (hint с оригинальной директивой), exit-кодов CLI (`--fail-on-warning` + `W_UNSUPPORTED_CONSTRUCT`/`W_UNKNOWN_NODE_KIND` per §10.4).
- **v1.0** — первая утверждённая версия.

---

## 1. Назначение

Документ фиксирует **контракт диагностической подсистемы** `rust-generator`:

- Rust-типы `Diagnostic`, `Severity`, `GenerationStatus`, `GenerateError` и их инварианты.
- Полный каталог стабильных кодов (`E_*`, `W_*`, `I_*`) с причиной срабатывания и способом устранения/обхода.
- Правило pass-through диагностик upstream-парсера (N×M-совместимость).
- Разделение поведения **библиотечного API** и **CLI**.
- Соответствие кодов exit-кодам CLI и JSON-полям FFI.
- Правила эволюции кодов и требования к тестам.

Коды — **публичный контракт**. Изменение текста сообщения допустимо; переименование кода или смена его `Severity` — breaking change (major bump).

---

## 2. Rust-типы

### 2.1. `Diagnostic`, `Severity`

```rust
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: String,
    pub message: String,
    /// Байтовый диапазон в исходном C-файле. `None` для top-level/infra-
    /// диагностик (`E_INTERNAL_PANIC`, `I_RUSTFMT_UNAVAILABLE`, FFI-ошибки).
    /// При сериализации в JSON **опускается** при `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<Span>,
    /// `Some(NodeKind as string)` для per-node диагностик; `None` иначе.
    /// Для pass-through, извлечённых при обходе `ErrorNode`, — `Some("ErrorNode")`
    /// (см. §4.4). При сериализации в JSON **опускается** при `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_kind: Option<String>,
    /// Опциональная подсказка интегратору; не парсится автоматикой.
    /// При сериализации в JSON **опускается** при `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// Источник диагностики. `None` — генератор (self); `Some("c-parser")` —
    /// pass-through из upstream; `Some("rust-generator-lowering")` и т.п. —
    /// внутренние подсистемы генератора (для будущей гранулярности).
    /// При сериализации в JSON **опускается** при `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity { Error, Warning, Note, Info }
```

Инварианты:
- `code` — стабильный machine-readable идентификатор из каталога §4; исключение — pass-through коды upstream-парсеров (см. §4.4).
- `message` — короткое человекочитаемое описание (EN в MVP). Локализация — вне scope.
- `span` — `Some` для всего, что привязано к узлу AST; `None` для top-level/infra-ошибок.
- `node_kind` — `Some(NodeKind as string)` для per-node диагностик; `None` иначе. Для pass-through, извлечённых при обходе `ErrorNode`, — `Some("ErrorNode")` (см. §4.4).
- `hint` — опциональная подсказка интегратору.
- `source` — `None` для диагностик, порождённых самим генератором (`rust-generator`); `Some("c-parser")` для pass-through из `ast.errors[]`. При будущей интеграции с `cpp-parser`/`python-parser` значение — `"cpp-parser"`/`"python-parser"`.
- `Note` — семантически «замечание к сведению», ниже `Warning`; **никогда** не влияет на `GenerationStatus` и exit-код CLI, но попадает в JSON-выдачу и stderr при `--log-level` ≥ `note`.

`Diagnostic` — **не** `std::error::Error`. Это data-transfer-object для FFI и JSON-сериализации.

**Сериализация опциональных полей (единая политика, v1.3).** Все опциональные поля (`span`, `node_kind`, `hint`, `source`) при `None` **опускаются** в JSON (не сериализуются как явный `null`); при десериализации отсутствие ключа даёт `None` (`serde(default)`). Это:
- идиоматично для Rust (`skip_serializing_if` — стандарт для DTO);
- экономит трафик на FFI (диагностики с типичными `None`/`Some` короче);
- совместимо с JSON Schema (ключи не входят в `required`).

**Единая политика обязательна:** нельзя оставлять `null` для `span`/`node_kind`/`hint` при опускании `source` — это нарушит консистентность JSON-контракта и усложнит потребителя. Примеры §4.4, §9.1, §9.2, §9.4 приведены в соответствие.

**Сериализация `Severity`.** `serde(rename_all = "lowercase")` даёт `"error" | "warning" | "note" | "info"` — идентично `c-parser::Severity` (см. `c-parser/src/error.rs`).

### 2.2. `GenerationStatus` (MVP-скоуп)

```rust
pub enum GenerationStatus {
    Success,  // нет Warning и Error (Note/Info допустимы); все узлы поддержаны
    Partial,  // есть хотя бы один Warning; код сгенерирован (возможно, с TODO)
}
```

> **Отклонение от ТЗ §6.2 (утверждено tech review v1.0/v1.1).** Вариант `GenerationStatus::Error` **не входит** в MVP. Все фатальные ошибки на входе и на этапе lowering идут через `Err(GenerateError)` (см. §2.3). `Status::Error` резервируется для post-MVP (`minimal unsafe` strict semantic checks, будущий `strict_mode` с внутренними error-диагностиками). Обоснование: в MVP pipeline либо доходит до эмиттера и производит `Ok(Success|Partial)`, либо прерывается с `Err` — промежуточного состояния «сгенерирован, но невалиден» не существует. Это упрощает контракт для интегратора: `Ok` ⇔ `code` пригоден к использованию; `Err` ⇔ `code` отсутствует.

Правила классификации:

| Условие | Status |
|---|---|
| В `diagnostics` нет `Warning` и нет `Error` (допускаются `Info`/`Note`) | `Success` |
| В `diagnostics` есть хотя бы один `Warning` и нет `Error` | `Partial` |
| В `diagnostics` есть `Error` | `Err(GenerateError)` (см. §2.3) |

### 2.3. `GenerateError`

`GenerateError` возвращается, когда **валидный `GenerateResult` получить невозможно**: pipeline не дошёл до эмиттера либо нарушен обязательный контракт входа.

```rust
#[derive(Debug, Clone)]
pub enum GenerateError {
    UnsupportedAstVersion { found: String },
    UnsupportedLanguage { found: String },
    SchemaValidation { details: String },
    Deserialization { details: String },
    InternalPanic { message: String },
    AstErrorsFatal { count: usize },
    IoError { message: String },
    /// Зарезервирован на post-MVP. В MVP `E_UNKNOWN_NODE_KIND` при
    /// `--allow-unsupported = false` транслируется в `SchemaValidation`
    /// с маркером `details` (см. §4.1).
    // UnsupportedConstruct { kind: String },
}
```

Соответствие кодам:

| `GenerateError` вариант | Код в `Err`-пути |
|---|---|
| `UnsupportedAstVersion` | `E_UNSUPPORTED_AST_VERSION` |
| `UnsupportedLanguage` | `E_UNSUPPORTED_LANGUAGE` |
| `SchemaValidation` | `E_SCHEMA_VALIDATION` **или** `E_UNKNOWN_NODE_KIND` (см. §4.1) |
| `Deserialization` | `E_DESERIALIZATION` |
| `InternalPanic` | `E_INTERNAL_PANIC` |
| `AstErrorsFatal` | `E_UPSTREAM_PARSER_ERROR` (агрегат) |
| `IoError` | `E_IO` (резерв; вне MVP-скоупа эмиттера) |

`GenerateError` **не** содержит `Vec<Diagnostic>`. Для случая `AstErrorsFatal` исходные записи upstream доступны вызывающей стороне напрямую через `ParseResult::errors()` (см. `c-parser/docs/api.md` §3.3). Прочие `GenerateError` фатальны до стадии per-node диагностик и потому диагностик не возвращают.

**Разделение `E_SCHEMA_VALIDATION` vs `E_UNKNOWN_NODE_KIND`.** `GenerateError::SchemaValidation` — транспортный контейнер для обоих случаев в MVP. Различение — по коду диагностики в `Err`-пути (`E_SCHEMA_VALIDATION` — структурная ошибка `jsonschema`/`serde`/согласованности `(kind, data.type)`; `E_UNKNOWN_NODE_KIND` — семантический отказ поддержки `kind` при `--allow-unsupported = false`). На FFI-границе обе ошибки дают `{"status":"error", "diagnostics": [{code: <E_*>, ...}]}`. На post-MVP `GenerateError::UnsupportedConstruct` будет выделен отдельно, чтобы интегратор различал их по типу.

---

## 3. Классификация кодов

- `E_*` — Error. Возвращается через `Err(GenerateError)`.
- `W_*` — Warning. Присутствует в `Ok(GenerateResult { status: Partial })`.
- `I_*` — Info. Не влияет на `GenerationStatus`; `Note` — тоже (см. §2.1).

**Префикс всегда соответствует `Severity`.** Соответствие один-к-одному:

| Префикс | `Severity` |
|---|---|
| `E_` | `Error` |
| `W_` | `Warning` |
| `I_` | `Info` |
| `N_` (резерв, не используется в MVP) | `Note` |

Отдельного префикса для `Note` в MVP нет: диагностики с `Severity::Note` из `c-parser` проходят pass-through с оригинальным кодом (см. §4.4).

**Каталог закрыт, за исключением pass-through кодов upstream-парсеров** (§4.4). Любой новый self-code обязан быть в §4 и покрыт тестом.

---

## 4. Каталог кодов

### 4.1. Errors (`E_*`)

#### `E_UNSUPPORTED_AST_VERSION` — Error
- **Причина:** `ast.version` имеет major != 1 (например, `"2.0"`).
- **Симптом:** `validate` возвращает `supported: false`; `generate` — `Err(GenerateError::UnsupportedAstVersion)`.
- **Устранение:** использовать `rust-generator` совместимой major-версии; либо даунгрейд AST через `code-bridge`.

#### `E_UNSUPPORTED_LANGUAGE` — Error
- **Причина:** `ast.language ∉ supported_sources()`. Для MVP — любой `language != "c"`.
- **Симптом:** `generate` — `Err(GenerateError::UnsupportedLanguage)`.
- **Устранение:** выбрать генератор, поддерживающий source language; проверить `describe().supported_sources`.

#### `E_SCHEMA_VALIDATION` — Error
- **Причина:** JSON не соответствует `docs/ast-schema.json`; рассинхрон `(kind, data.type)` (§5.5 ТЗ); `span.end > source_length`; `children`/`root` с несуществующими индексами; `ErrorNode.data.error_index` вне диапазона.
- **Симптом:** `validate`/`generate` — `Err(GenerateError::SchemaValidation)`, детали в `details`.
- **Устранение:** прогнать `rust-generator-cli validate` на входном JSON; проверить провайдера AST (`c-parser` v1.0). Часто помогает повторный `c-parser-cli parse`.

#### `E_UNKNOWN_NODE_KIND` — Error
- **Причина:** `kind`, отсутствующий в `$defs.NodeKind` схемы 1.0, при `--allow-unsupported = false`. Семантически это **отказ поддержки** (feature support), а не структурная ошибка схемы: JSON формально может проходить `jsonschema`-валидацию (при мягкой схеме с `additionalProperties`), но генератор не умеет обрабатывать узел.
- **Симптом:** `Err(GenerateError::SchemaValidation)` с указанием `kind` в `details`; маркер `details` содержит префикс `unknown_kind:` — это валидация против *поддерживаемого подмножества* схемы, а не только синтаксиса JSON. На post-MVP будет выделен `GenerateError::UnsupportedConstruct` (см. §2.3); до тех пор интеграторы различают случаи по коду диагностики в `Err`-пути.
- **Детекция интегратором (v1.3).** Пока в MVP отсутствует отдельный `GenerateError::UnsupportedConstruct`, интегратор (`code-bridge`) может надёжно отличить этот случай от прочих `E_SCHEMA_VALIDATION` двумя способами:
  1. **Строковая проверка:** `err.to_string().contains("unknown_kind:")` — самое простое, но чувствительно к косметике текста.
  2. **Парсинг `details`:** `details` имеет формат `<category>: <payload>`; `category == "unknown_kind"` — семантический отказ поддержки, иное — структурная ошибка схемы/десериализации.
  Рекомендуется вариант 2 (парсинг `details` по первому `:`); он стабилен к изменению текста `message`. В post-MVP детекция заменится на `matches!(err, GenerateError::UnsupportedConstruct { .. })`.
- **Устранение:** либо включить `--allow-unsupported` (переходит в `W_UNKNOWN_NODE_KIND` + partial), либо обновить генератор / использовать совместимую версию AST.

#### `E_DESERIALIZATION` — Error
- **Причина:** внутренняя ошибка `serde_json::from_*` (недостижимая для валидной схемы, но возможная при рассинхроне `RawNode`/`NodeData`).
- **Симптом:** `Err(GenerateError::Deserialization)`, детали — сообщение `serde`.
- **Устранение:** файлить баг с входным JSON; временный обход — `validate` upstream.

#### `E_INTERNAL_PANIC` — Error
- **Причина:** panic перехвачен `catch_unwind` на FFI-границе (§11.2 ТЗ). На Rust-API не возникает.
- **Симптом:** FFI-функция возвращает JSON `{"status":"error","code":null,"diagnostics":[{"severity":"error","code":"E_INTERNAL_PANIC","message":"..."}]}`. Процесс-хост **не** падает.
- **Устранение:** файлить баг с input JSON + backtrace (`RUST_BACKTRACE=1`); обход — откатиться на предыдущую версию.

#### `E_UPSTREAM_PARSER_ERROR` — Error (агрегат)
- **Причина:** `ast.errors[]` содержит хотя бы одну запись с `severity: "error"` при `behavior.ast_errors_fail_on_error = true`.
- **Симптом:** `Err(GenerateError::AstErrorsFatal { count })`. Код `E_UPSTREAM_PARSER_ERROR` фигурирует в `code` только как агрегат (в `Err`-пути); per-node диагностики не порождаются.
- **Устранение:** исправить исходный C-файл; либо отключить `ast_errors_fail_on_error` (тогда записи пройдут как pass-through Warning-severity с оригинальным кодом — см. §4.4).

> **Отличие от pass-through.** Имя `UPSTREAM_PARSER` (а не `C_PARSER`) выбрано для N×M-совместимости: при появлении `cpp-parser`/`python-parser` агрегатный код остаётся тем же, меняется только `source: Some("cpp-parser")`/`Some("python-parser")` в pass-through диагностиках.

#### `E_INVALID_ARGUMENT` / `E_INVALID_UTF8` / `E_INVALID_CONFIG` — Error (FFI-only)
- **Причина:** `ast_json_ptr == null` при `len > 0` (→ `E_INVALID_ARGUMENT`); `ast_json` не валиден как UTF-8 (→ `E_INVALID_UTF8`); `config_json` не парсится как `GeneratorConfig` (→ `E_INVALID_CONFIG`).
- **Симптом:** FFI возвращает JSON со `status: "error"` и соответствующим `code`.
- **Ограничение:** в Rust-API эти коды **не возникают**. `E_INVALID_UTF8` гарантированно отсутствует в Rust-пути, т.к. `&str` уже UTF-8, а `serde_json` валидирует UTF-8 внутри JSON-строк. Код `E_INVALID_UTF8` существует только для FFI, где на входе сырые `*const u8` + `len` до вызова `serde_json::from_slice`. `E_INVALID_CONFIG` на Rust-API транслируется в `Err(GenerateError::Deserialization)`.
- **Устранение:** проверять указатели и длины на стороне вызывающего; валидировать `config_json` по схеме TOML/JSON.

### 4.2. Warnings (`W_*`)

#### `W_UNKNOWN_NODE_KIND` — Warning
- **Причина:** `kind` отсутствует в схеме 1.0, при `--allow-unsupported`.
- **Симптом:** `GenerationStatus::Partial`; `// TODO: unsupported <kind>` в точке узла.
- **Устранение:** файлить feature request; временно — обход через ручной патч после генерации.

#### `W_UNSUPPORTED_CONSTRUCT` — Warning
- **Причина:** `kind` известен схеме, но не поддержан lowering-веткой `mapping/sources/c` (VLA, bitfield, designated initializer, variadic definition).
- **Симптом:** `Partial`; `// TODO: unsupported <kind>`; `codegen-map.md` содержит запись `unsupported MVP`.
- **Устранение:** рефакторинг исходного C; либо ручной патч сгенерированного кода.

#### `W_SEMANTIC_LOSS_SIGNED_OVERFLOW` — Warning
- **Причина:** знаковая арифметика, где C-UB (overflow) и Rust-panic (`debug-assertions`) / wrap (`release`) расходятся семантически. Эмиттер не может гарантировать эквивалент без смены `overflow_strategy`.
- **Симптом:** `Partial`; комментарий у соответствующего выражения в выходном коде.
- **Устранение:** переключить `behavior.overflow_strategy` на `Wrapping` (эмулирует C) или `Checked` (эмулирует UB-trap, задокументировано); либо переписать C-код с явными проверками.

#### `W_STRING_LITERAL_LOSSY_UTF8` — Warning
- **Причина:** материализованная строка содержит `�` (U+FFFD) — результат `String::from_utf8_lossy` в `c-parser` (`docs/api.md` §5.5). Генератор **обязан** предупредить: сгенерированный `c"..."` содержит искажённые байты.
- **Симптом:** `Partial`; обычно без сопутствующего `I_STRING_ESCAPE_CONVERTED` (U+FFFD — валидный Unicode, escape-конверсия не срабатывает).
- **`hint` (обязательно):** `"Source byte pattern irreversibly replaced with U+FFFD during c-parser materialization; generated literal does not preserve original bytes."`
- **Устранение:** перевести исходник C в UTF-8; либо использовать `b"..."`-путь (вне MVP, см. §13.4 ТЗ — запрещён до появления отдельного флага `--allow-binary-strings`). Оба варианта — файл feature request / RFC.

> **Инвариант.** `W_STRING_LITERAL_LOSSY_UTF8` — единственный warning, гарантирующий **потерю данных** в выходе. CI интегратора должен трещать на нём.

#### `W_UNSUPPORTED_CHAR_LITERAL` — Warning
- **Причина:** `CharLiteral.value` содержит `�` (U+FFFD) или длину в байтах > 1 для narrow (без wide-префикса). См. §13.5 ТЗ.
- **Симптом:** `Partial`; в выходе — заглушка **по типу префикса** (`0 as c_int` / `0 as u32` / `0 as u16`) + `/* TODO: invalid char literal */`.
- **Устранение:** переписать литерал в исходнике C; либо заменить заглушку вручную (значение теряется безвозвратно в lossy-пути).

#### `W_PREPROCESSOR_DIRECTIVE_FALLBACK` — Warning
- **Причина:** `Preprocessor*` не удалось транслировать безопасно (неразвёрнутый макрос, непарные кавычки, `<>` вне `include!`-семантики). См. §13.16 ТЗ v1.1.
- **Симптом:** `Partial`; `// TODO: cannot translate #<directive> <argument>` в выходном коде.
- **`hint` (обязательно):** содержит оригинальную директиву и причину, например: `"Failed to translate '#include HEADER_MACRO': unresolved macro in include argument."`. Возможные причины: `unresolved_macro`, `unbalanced_quotes`, `unsupported_include_form`, `non_encodable_argument`.
- **Устранение:** препроцессировать исходник `gcc -E`/`clang -E` до подачи в `c-parser` (рекомендуемый режим `Preprocessed`); либо заменить директиву вручную.

#### `W_VARIADIC_DEFINITION_UNSUPPORTED` — Warning
- **Причина:** полное определение variadic-функции (`FunctionDefinition` с `...` в параметрах).
- **Симптом:** `Partial`; `// TODO: variadic definition not supported` на месте функции; объявление в `extern "C"` генерируется корректно.
- **Устранение:** оставить только объявление (opaque), определение вынести в отдельный C-модуль или портировать вручную.

### 4.3. Info (`I_*`)

#### `I_MINOR_VERSION_MISMATCH` — Info
- **Причина:** `ast.version` — `1.x`, где `x > 0`, схема `1.0` известна. Мажорно-совместимый минорно-новый вход.
- **Симптом:** не влияет на `GenerationStatus`; неизвестные поля игнорируются.
- **Устранение:** обновить `rust-generator` до версии с поддержкой `1.x`.

#### `I_STRING_ESCAPE_CONVERTED` — Info
- **Причина:** C-escape, невалидный в Rust (`\a`, `\v`, `\?`), конвертирован (`\a` → `\u{07}`, `\v` → `\u{0B}`, `\?` → `?`).
- **Симптом:** эквивалентный байт в `c"..."`; поведение не меняется.
- **Устранение:** не требуется.

#### `I_STRING_CONTEXT_ASSUMED` — Info
- **Причина:** lowering не смог определить `StringContext` (Pointer / Array / CStr / Unknown) и выбрал `CStr` (`c"..."` без `.as_ptr()`).
- **Симптом:** сгенерированный код может не совпасть по типу с C-семантикой; интегратор проверяет компиляцию.
- **Устранение:** уточнить C-код (явное приведение / присваивание в pointer- или array-контекст), чтобы lowering выбрал корректную ветку. См. §14.1 ТЗ.

#### `I_RESTRICT_IGNORED` — Info
- **Причина:** `restrict` в C-деклараторе; в Rust аналога нет (используется `&mut`/`&` семантика).
- **Симптом:** `restrict` не отражён; aliasing-инварианты — ответственность вызывающего.
- **Устранение:** не требуется.

#### `I_SWITCH_FALLTHROUGH_TRANSLATED` — Info
- **Причина:** `switch` с fallthrough; lowering выбрал `if/else`-цепочку вместо `match` (§13.12 ТЗ).
- **Симптом:** сгенерированный код семантически эквивалентен, но менее идиоматичен.
- **Устранение:** переписать `switch` в C без fallthrough — lowering выберет `match`.

#### `I_GOTO_TRANSLATED_STATE_MACHINE` — Info
- **Причина:** `goto` транслирован в state machine (§13.13 ТЗ).
- **Симптом:** сгенерированный код содержит `loop { match state { ... } }`; сложные `goto` могут привести к `Partial` через `W_UNSUPPORTED_CONSTRUCT`.
- **Устранение:** переписать C без `goto` (часто — в структурированные `break`/`continue`/функции).

#### `I_KEYWORD_RENAMED` — Info *(ранее `W_KEYWORD_RENAMED`)*
- **Причина:** C-идентификатор совпал с Rust-keyword; применён suffix `naming.keyword_suffix` (default `_`).
- **Симптом:** в коде — `match_`, `type_` и т.д. Выход консистентен.
- **Устранение:** не требуется; при интеграции — обновить вызовы на новое имя (или выключить `naming.preserve_c_names`, но это изменит всё пространство имён).

#### `I_ANON_TYPE_GENERATED` — Info *(ранее `W_ANON_TYPE_GENERATED`)*
- **Причина:** anonymous `struct`/`union`/`enum` получил сгенерированное имя (`__anon_struct_1`).
- **Симптом:** сгенерированный код компилируется; имя детерминировано.
- **Устранение:** не требуется, но для стабильности имён между прогонами — дать явное имя в C.

#### `I_RUSTFMT_UNAVAILABLE` — Info
- **Причина:** `formatting.run_rustfmt = true`, но `rustfmt` не найден в `PATH`.
- **Симптом:** выходной код не отформатирован; `generate` не падает.
- **Устранение:** установить `rustfmt` или выставить `run_rustfmt = false`.

#### `I_DIAGNOSTICS_TRUNCATED` — Info (резерв)
- **Причина:** число диагностик превысило `diagnostics.max_diagnostics` (default 1000). Добавляется **последней** записью.
- **Симптом:** `diagnostics.len() == max_diagnostics + 1` (последняя — терминальная); прочие записи отброшены.
- **Устранение:** увеличить `max_diagnostics`; либо устранить массовый источник warning-ов (например, `--allow-unsupported` на сильно гетерогенном входе).
- **Реализация:** этап 21 плана (§19 ТЗ). До реализации — `max_diagnostics` не обрезает, но код зарезервирован.

### 4.4. Pass-through диагностики upstream-парсеров

**Правило.** Записи из `ast.errors[]` (тип `c_parser::ParseError`, см. `c-parser/src/error.rs`) не агрегируются в один `W_UPSTREAM_PARSER_ERROR`, а **пробрасываются по одной**:

| Поле `Diagnostic` | Значение |
|---|---|
| `severity` | Маппинг `c_parser::Severity` → `rust-generator::Severity` (паритет 1:1, см. §4.5) |
| `code` | **Оригинальный** код из `c-parser` (например, `"E_SYNTAX_EXPECTED_SEMICOLON"`). Pass-through. |
| `message` | Оригинальное сообщение |
| `span` | Оригинальный `span` |
| `node_kind` | См. ниже — `None` или `Some("ErrorNode")` в зависимости от контекста извлечения |
| `hint` | `None` (либо уточнение от генератора при `fail_on_error = false` и downgrade — см. ниже); при `None` поле **опускается** в JSON (§2.1) |
| `source` | `Some("c-parser")` |

**`node_kind` для pass-through (уточнение v1.2).** Поле зависит от контекста извлечения:

- **Глобальный pass-through из массива `ast.errors[]`** (без привязки к узлу; например, диагностики, извлечённые в `input/` при валидации) → `node_kind: None` (**поле опускается** в JSON).
- **Pass-through при обходе AST**: `c-parser` материализует синтаксические ошибки как узел `NodeKind::ErrorNode` с `data.error_index` (см. `c-parser/docs/api.md` §4.6). Если генератор эмитит диагностику, **наткнувшись** на `ErrorNode` в AST, он обладает пространственным контекстом — поле `node_kind` **должно** быть `Some("ErrorNode")` для сохранения контекста в выходном JSON. Это позволяет интегратору локализовать ошибку до конкретного узла без повторного обхода.

Правило по `span`: для pass-through из `ErrorNode` `span` берётся из `node.span` (охватывает проблемный фрагмент в AST); для глобального pass-through — из `ast.errors[i].span` (обычно совпадает с `ErrorNode.span`, но при отсутствии `ErrorNode`-обёртки — единственный доступный источник).

**Правило понижения severity.** Если `ast_errors_fail_on_error = false` и upstream вернул запись с `severity: Error`, то per-node диагностика понижается до `Severity::Warning`, в `hint` добавляется `"Upstream severity was 'error'; downgraded due to ast_errors_fail_on_error=false."`. Это гарантирует, что `Ok(GenerateResult { status: Partial })` не содержит `Error`-диагностик (см. §2.2). При `fail_on_error = true` — `Err(GenerateError::AstErrorsFatal)` (§4.1 `E_UPSTREAM_PARSER_ERROR`).

**Pass-through `Warning` и `Note` без изменения severity (уточнение v1.2).** Записи из `ast.errors[]` с исходным `severity: "warning"` или `severity: "note"` пробрасываются **без изменения уровня серьезности**, независимо от значения `ast_errors_fail_on_error`. Флаг влияет только на `Error`-записи (downgrade до `Warning` при `false`; `Err` при `true`). `Note`-записи, как и `Info`, не влияют на `GenerationStatus`.

**Ограничение каталога.** Pass-through коды **не входят** в §4.1–4.3 и не подчиняются контракту стабильности §10: они принадлежат upstream-парсеру и меняются с его версией. Потребители должны фильтровать по `source != None` для отделения upstream-диагностик от self-диагностик генератора.

**Пример JSON-выдачи (три upstream-диагностики: `Error` понижена, `Warning`/`Note` — без изменений).** Поля с `None` опущены (§2.1, v1.3):

```json
{
  "status": "partial",
  "code": "/* ... */",
  "diagnostics": [
    { "severity": "warning", "code": "E_SYNTAX_EXPECTED_SEMICOLON",
      "message": "expected ';' after expression",
      "span": {"start": 42, "end": 43}, "node_kind": "ErrorNode",
      "hint": "Upstream severity was 'error'; downgraded due to ast_errors_fail_on_error=false.",
      "source": "c-parser" },
    { "severity": "warning", "code": "W_PP_UNKNOWN_DIRECTIVE",
      "message": "unknown preprocessor directive '#warning'",
      "span": {"start": 120, "end": 128},
      "source": "c-parser" },
    { "severity": "note", "code": "N_STYLE_C99_INLINE",
      "message": "inline keyword is C99; consider __inline for C89",
      "span": {"start": 200, "end": 206}, "node_kind": "TypeSpecifier",
      "source": "c-parser" }
  ],
  "metadata": { "generator": "rust-generator", "version": "0.1.0", "partial": true }
}
```

> Первая запись (`E_SYNTAX_*`) понижена до `Warning` (было `Error`), `node_kind: Some("ErrorNode")` — извлечена при обходе. Вторая (`W_PP_*`) — `Warning` без изменений, `node_kind` опущен (было `None`) — извлечена глобально из `ast.errors[]`. Третья (`N_STYLE_*`) — `Note` без изменений. Во второй и третьей записях поле `hint` опущено (было `None`).

### 4.5. Паритет `Severity` с `c-parser`

`c_parser::Severity` (`c-parser/src/error.rs`) и `rust_generator::Severity` совпадают по вариантам и по JSON-представлению (`serde(rename_all = "lowercase")`):

| Вариант | JSON | Влияние на `GenerationStatus` в `rust-generator` |
|---|---|---|
| `Error` | `"error"` | `Err(GenerateError)` (не per-node) |
| `Warning` | `"warning"` | `Partial` |
| `Note` | `"note"` | нет |
| `Info` | `"info"` | нет |

Полный паритет позволяет pass-through без потери гранулярности (см. §4.4).

---

## 5. Поведение: библиотека vs CLI

### 5.1. Библиотека (`GeneratorPlugin::generate`, `generate_to_writer`)

**Контракт MVP:**

1. **Fatal-ошибки входа** (`E_UNSUPPORTED_AST_VERSION`, `E_UNSUPPORTED_LANGUAGE`, `E_SCHEMA_VALIDATION`, `E_UNKNOWN_NODE_KIND` при `--allow-unsupported = false`, `E_DESERIALIZATION`, `E_UPSTREAM_PARSER_ERROR` при `fail_on_error = true`) → `Err(GenerateError)`.
2. **`W_*` присутствуют** → `Ok(GenerateResult { status: Partial, code, diagnostics })`. Код сгенерирован с TODO-комментариями согласно `behavior.unsupported_policy`.
3. **Ни `Warning`, ни `Error`** → `Ok(GenerateResult { status: Success, code, diagnostics })`. `diagnostics` может содержать `Info`/`Note`/pass-through `Note`.
4. `diagnostics.max_diagnostics` ограничивает длину `Vec<Diagnostic>`; при превышении — обрезка + терминальный `I_DIAGNOSTICS_TRUNCATED` (см. §8). `max_diagnostics = 0` — без ограничения.
5. `diagnostics.fail_on_warning = true` **не влияет** на библиотечный `Result` — только на CLI exit-код (§5.2). Библиотека всегда возвращает `Ok`, если pipeline завершился.
6. `GenerationStatus::Error` **не производится** в MVP. Резерв на post-MVP (см. §2.2).

### 5.2. CLI (`rust-generator-cli generate`)

CLI конвертирует `Result` в exit-код:

| Условие | Exit |
|---|---|
| `Ok(Success)` | `0` |
| `Ok(Partial)` без `--fail-on-warning`, **и** без `W_UNSUPPORTED_CONSTRUCT`/`W_UNKNOWN_NODE_KIND` | `0` |
| `Ok(Partial)` с `W_UNSUPPORTED_CONSTRUCT` или `W_UNKNOWN_NODE_KIND` (независимо от `--fail-on-warning`; per §10.4 ТЗ) | `4` |
| `Ok(Partial)` с прочими `W_*` **и** `--fail-on-warning` | `4` |
| `Err(UnsupportedAstVersion / UnsupportedLanguage / SchemaValidation / Deserialization / AstErrorsFatal)` | `3` |
| `Err(InternalPanic / IoError)` | `1` |
| Ошибка разбора аргументов | `2` |

`--diagnostics-output <FILE>` пишет JSON-сериализованный `Vec<Diagnostic>`. `--log-level` влияет только на stderr, не на exit-код.

> **Сноска.** Exit code `4` возвращается при наличии `W_*`-диагностик, если передан `--fail-on-warning`. Дополнительно (per §10.4 ТЗ) exit `4` возвращается без `--fail-on-warning` при наличии `W_UNSUPPORTED_CONSTRUCT` / `W_UNKNOWN_NODE_KIND` — это семантически «неподдерживаемые конструкции». Интегратор должен обрабатывать оба триггера одинаково (retry с `--allow-unsupported`, ручной патч, либо фикс исходника).

---

## 6. Exit-коды CLI (сводка)

| Code | Значение | Типичные триггеры |
|---|---|---|
| `0` | Успех | `Success`; `Partial` без `W_UNSUPPORTED_CONSTRUCT`/`W_UNKNOWN_NODE_KIND`, без `--fail-on-warning` |
| `1` | Фатальная ошибка | `E_INTERNAL_PANIC`, I/O при записи `-o` |
| `2` | Ошибка аргументов | некорректный `--edition`, неизвестный флаг, отсутствующий `<ast.json>` |
| `3` | AST несовместим | `E_UNSUPPORTED_AST_VERSION`, `E_UNSUPPORTED_LANGUAGE`, `E_SCHEMA_VALIDATION`, `E_UNKNOWN_NODE_KIND` (без `--allow-unsupported`), `E_DESERIALIZATION`, `E_UPSTREAM_PARSER_ERROR` (при `fail_on_error`) |
| `4` | Неподдерживаемые конструкции / `--fail-on-warning` | `W_UNSUPPORTED_CONSTRUCT`, `W_UNKNOWN_NODE_KIND`; любой `W_*` при `--fail-on-warning` |

**Правило.** Exit `3` — «вход структурно непригоден или несовместим». Exit `4` — «вход валиден, но выход неполный/неподдерживаемый». Exit `1` — «сломалось в самом генераторе». Exit `2` — «неверный вызов».

---

## 7. JSON-представление (FFI)

FFI-граница возвращает JSON (§11.3 ТЗ). Правила маппинга:

- `Ok(Success)` → `{"status":"ok", "code": "...", "diagnostics": [...], "metadata": {...}}`.
- `Ok(Partial)` → `{"status":"partial", "code": "...", "diagnostics": [...], "metadata": {"partial": true, ...}}`.
- `Err(GenerateError)` → `{"status":"error", "code": null, "diagnostics": [{code: <E_*>, severity: "error", message}], "metadata": {}}`.
- `E_INTERNAL_PANIC` (FFI-обёртка) → `{"status":"error", "code": null, "diagnostics": [{"code":"E_INTERNAL_PANIC", "severity":"error", "message"}]}`.

Сериализация `Severity` — lowercase (`"error" | "warning" | "note" | "info"`), идентично `c-parser`. **Все опциональные поля `Diagnostic` (`span`, `node_kind`, `hint`, `source`) опускаются при `None`** (§2.1); при десериализации отсутствие ключа даёт `None`. Это единая политика: в `diagnostics` присутствуют только ключи со значениями `Some`; отсутствие `source` ⇔ self-диагностика; отсутствие `node_kind` ⇔ глобальная/infra-диагностика.

---

## 8. Конфигурация диагностик

```rust
pub struct DiagnosticConfig {
    pub fail_on_warning: bool,   // default false; влияет только на CLI
    pub max_diagnostics: usize,  // default 1000; 0 = unlimited
}
```

- При достижении `max_diagnostics` дальнейшие диагностики **отбрасываются**; добавляется одна терминальная:
  ```
  { code: "I_DIAGNOSTICS_TRUNCATED", severity: "info",
    message: "diagnostics truncated at 1000; increase diagnostics.max_diagnostics to see more" }
  ```
  (опциональные поля, включая `source`, опущены.)
  Реализация и тест — этап 21 плана (§19 ТЗ).
- `fail_on_warning` влияет на exit-код CLI (§5.2), но **не** на библиотечный `Result`.
- `embed_diagnostics_as_comments` (`behavior`) — при `true` диагностики дублируются как `// <severity> <code>: <message>` в выходном коде, привязанные к `span` ближайшего узла. Default `false`.

---

## 9. Примеры

### 9.1. Успех с одним Info

```json
{
  "status": "ok",
  "code": "pub unsafe extern \"C\" fn main() -> core::ffi::c_int { 0 }",
  "diagnostics": [
    { "severity": "info", "code": "I_RESTRICT_IGNORED",
      "message": "restrict qualifier ignored",
      "span": {"start": 120, "end": 127}, "node_kind": "TypeSpecifier" }
  ],
  "metadata": { "generator": "rust-generator", "version": "0.1.0", "partial": false }
}
```

`GenerationStatus::Success`, CLI exit `0`. Поля `hint` и `source` опущены (были `None`).

### 9.2. Partial с генератор-специфичным warning

```json
{
  "status": "partial",
  "code": "/* ... */ const S: *const c_char = c\"\\u{FFFD}hello\".as_ptr();",
  "diagnostics": [
    { "severity": "warning", "code": "W_STRING_LITERAL_LOSSY_UTF8",
      "message": "string literal contains U+FFFD (lossy UTF-8 materialization)",
      "span": {"start": 240, "end": 250},
      "node_kind": "StringLiteral",
      "hint": "Source byte pattern irreversibly replaced with U+FFFD during c-parser materialization; generated literal does not preserve original bytes." }
  ],
  "metadata": { "generator": "rust-generator", "version": "0.1.0", "partial": true }
}
```

CLI exit `0` без `--fail-on-warning`; exit `4` с `--fail-on-warning`. Поле `source` опущено (self-диагностика).

### 9.3. Pass-through upstream-диагностики (Error downgraded + Warning/Note без изменений)

См. §4.4 — пример JSON с тремя pass-through диагностиками (`source: "c-parser"`, первая понижена, вторая и третья — без изменений severity).

### 9.4. Fatal на входе — Rust API и FFI

**Rust API:**

```rust
match generator.generate(input) {
    Err(GenerateError::UnsupportedAstVersion { found }) => {
        eprintln!("AST version {found} is not supported by rust-generator 0.1.0");
    }
    Err(GenerateError::AstErrorsFatal { count }) => {
        eprintln!("upstream c-parser reported {count} fatal error(s); see ParseResult::errors()");
    }
    Ok(result) => { /* ... */ }
}
```

**FFI:**

```json
{
  "status": "error",
  "code": null,
  "diagnostics": [
    { "severity": "error", "code": "E_UNSUPPORTED_AST_VERSION",
      "message": "AST version 2.0 is not supported" }
  ],
  "metadata": {}
}
```

CLI exit `3`. Поля `span`, `node_kind`, `hint`, `source` опущены (были `None`).

---

## 10. Контракт стабильности кодов

1. Код из §4 — **публичный контракт**. Переименование = breaking change; допускается только в major bump.
2. Смена `Severity` для существующего кода = breaking change.
3. Изменение текста `message` — non-breaking, допускается в minor/patch.
4. Добавление новых кодов — minor. Обязательное требование: запись в этом документе + тест, воспроизводящий код.
5. Удаление кода — только major bump + запись в `CHANGELOG.md` с указанием замены.
6. Резервные коды (`E_INVALID_ARGUMENT`, `E_INVALID_UTF8`, `E_INVALID_CONFIG`, `E_IO`, `I_DIAGNOSTICS_TRUNCATED`) — стабильны с момента первой реализации.
7. `E_INTERNAL_PANIC` — никогда не удаляется и не понижается в severity: последняя линия обороны FFI.
8. **Pass-through коды upstream-парсеров (§4.4) не входят в контракт стабильности §10.** Они принадлежат upstream (`c-parser`/`cpp-parser`/...) и меняются с его версией. Потребитель фильтрует по `source != None`.
9. Префикс кода (`E_`/`W_`/`I_`) всегда соответствует `Severity` (§3). Legacy-исключений нет.
10. **Сериализация опциональных полей `Diagnostic`.** Все опциональные поля (`span`, `node_kind`, `hint`, `source`) сериализуются с `skip_serializing_if = "Option::is_none"`; при `None` ключ **опускается** (не сериализуется как явный `null`). Изменение этой политики (например, принудительный `null` для какого-либо поля) — breaking change для JSON-потребителей.

---

## 11. Тестирование диагностик

Обязательные тесты (см. §16 ТЗ):

1. **Per-code smoke.** Для каждого кода из §4 — фикстура, воспроизводящая код; snapshot `Diagnostic` (`insta`). Минимум — один positive и один negative на код.
2. **Severity mapping.** `E_*` → `Severity::Error`; `W_*` → `Severity::Warning`; `I_*` → `Severity::Info`. Отдельный тест: `I_KEYWORD_RENAMED`/`I_ANON_TYPE_GENERATED` — `Info` (регрессионная защита от возврата к `W_`-префиксу).
3. **`GenerationStatus` derivation.** Таблица §2.2 — параметризованный тест (3 сценария × 2: с `fail_on_error` и без).
4. **CLI exit-коды.** Таблица §5.2/§6 — параметризованный e2e-тест (`assert_cmd`) на каждый код. Включая `Ok(Partial)` с `W_UNSUPPORTED_CONSTRUCT` без `--fail-on-warning` → `4`.
5. **`max_diagnostics`.** Тест на 1500 warning-ов: `len(diagnostics) == 1000`, последний — `I_DIAGNOSTICS_TRUNCATED`.
6. **FFI panic safety.** `tests/ffi_panic_safety.rs`: вход, гарантированно паникующий в эмиттере (через `#[cfg(test)]`-хук), → `E_INTERNAL_PANIC` в JSON; процесс-хост не падает.
7. **`W_STRING_LITERAL_LOSSY_UTF8`.** Вход с `\u{FFFD}` в `StringLiteral` → warning + отсутствие `b"..."` в выходе + `hint` содержит фразу про безвозвратность.
8. **`W_SEMANTIC_LOSS_SIGNED_OVERFLOW`.** Вход `int x = a + b;` с signed `a`, `b` → warning на `BinaryExpr` + `codegen-map`-snapshot.
9. **`W_UNSUPPORTED_CHAR_LITERAL`.** Префиксы `'`, `L`, `u`, `U`, `u8` + `\u{FFFD}` → соответствующий тип заглушки (`c_int`, `u32`, `u16`, `u32`, `u8`). **Обязательное предварительное условие:** `c-parser` v1.0 кодирует префикс в `CharLiteral.encoding: Option<TextSlice>` (`docs/api.md` §4.2). Тест валиден только при наличии этого поля во входной фикстуре. Если `encoding` окажется `None` для всех литералов — тест на различение префиксов **не запускается**, вместо него — `W_UNSUPPORTED_CHAR_LITERAL` с дефолтным типом заглушки `c_int` и запись в `docs/ast-compatibility.md` как известное ограничение `c-parser` v1.0.
   - **Сноска по `u8` (v1.3).** Префикс `u8` для символьных литералов — нововведение **C23**. Если `c-parser` v1.0 собран с `ParserConfig::dialect = C11/C17` (default), он может не распознать `u8` как префикс и либо трактовать его как `u`-префикс с последующим `8`, либо выдать синтаксическую ошибку — это сломает предусловие теста. **Тест на `u8` выполняется только если `c-parser` v1.0 собран с поддержкой C23.** В противном случае матрица теста ограничена префиксами `'`, `L`, `u`, `U` (C11); для `u8` — отдельный `#[ignore]`-тест с фикстурой под C23-совместимый `c-parser` (переносится в `tests/c23_char_literals.rs` с feature-gate).
10. **`W_PREPROCESSOR_DIRECTIVE_FALLBACK`.** `#include HEADER_MACRO` → fallback с `hint`, содержащим оригинальную директиву; `#include "x.h"` → success без warning; `#include <stdio.h>` → fallback (`include!(concat!(…))` в MVP запрещён, `codegen-map.md` §3.9) либо `include!("…")` только при явной `include_map`.
11. **Pass-through (§4.4).**
    - JSON с `ast.errors = [{code: "E_SYNTAX_EXPECTED_SEMICOLON", severity: "error"}, {code: "W_PP_UNKNOWN_DIRECTIVE", severity: "warning"}, {code: "N_STYLE_C99_INLINE", severity: "note"}]` + `ast_errors_fail_on_error = false` → `Ok(Partial)` с тремя `Diagnostic`, у всех `source: Some("c-parser")`, у первой — понижение до `Warning` + `hint`, у второй и третьей — severity без изменений.
    - Тот же вход + `fail_on_error = true` → `Err(GenerateError::AstErrorsFatal { count: 1 })` (только `Error`-запись триггерит).
    - Паритет `Severity::Note`: JSON с `severity: "note"` → pass-through с `Note` в `Diagnostic`, `GenerationStatus::Success`.
12. **`node_kind` для pass-through.** Отдельный тест на два сценария: (а) диагностика извлечена из `ast.errors[]` глобально → `node_kind == None` и ключ **отсутствует** в JSON; (б) диагностика извлечена при обходе `ErrorNode` → `node_kind == Some("ErrorNode")`, `span` совпадает с `node.span`.
13. **Поле `source`.** Для всех self-диагностик ключ `source` **отсутствует** в JSON (сериализация опускает при `None`); для всех pass-through — присутствует со значением `"c-parser"`. Регрессионный snapshot-тест. Round-trip: `serde_json::from_str(serde_json::to_string(&diagnostic))` даёт тот же `Diagnostic` при `source: None` (через `serde(default)`).
14. **Единая политика сериализации `Option` (v1.3).** Тест, проверяющий, что для `Diagnostic { span: None, node_kind: None, hint: None, source: None }` JSON **не содержит** ни одного из этих ключей; для `Diagnostic { span: Some(..), node_kind: None, hint: Some(..), source: Some("c-parser") }` — содержит только `span`, `hint`, `source`. Регрессионная защита от появления `null` в каком-либо поле.
15. **Отсутствие `Status::Error` в MVP.** Тест: вход, порождающий только warning-и, → `status: "partial"`; вход, порождающий fatal, → `Err`. `status: "error"` в JSON-выдаче **не должно** встречаться (grep по фикстурам + schema-тест).
16. **`E_UNKNOWN_NODE_KIND` — детекция интегратором (v1.3).** Тест на `details`-формат: `err.to_string().contains("unknown_kind:")` — true; `details.split(':').next() == Some("unknown_kind")` — true. При `--allow-unsupported` тот же вход → `Ok(Partial)` с `W_UNKNOWN_NODE_KIND`.

Покрытие каталога тестами — обязательное условие coverage gate ≥ 80% для `diagnostics/` (§16.9 ТЗ).
