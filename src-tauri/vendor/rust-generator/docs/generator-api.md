# API-контракт крейта `rust-generator` для интеграции в `code-bridge`

**Версия документа:** 1.1
**Статус:** Утверждён (согласован с ТЗ `rust-generator` v1.1, `docs/ast-schema.json` v1.0, `docs/api.md` `c-parser` v1.2)
**Аудитория:** разработчик `code-bridge` (и иных потребителей), которому нужно писать интеграционный код, **не заглядывая в исходники `rust-generator`**.
**Связанные документы:** ТЗ `rust-generator` v1.1, `docs/api.md` `c-parser` v1.2, `docs/ast-schema.json`, `docs/architecture.md` `rust-generator`, `docs/codegen-map.md`, `docs/ast-compatibility.md`, `examples/embed_into_rust.rs`.

**История изменений:**
- v1.1 — финальная полировка после кросс-ревью техлида: (1) §3.2 — убран «C11/Preprocessed-совместимый» комментарий в `impl Default for GeneratorConfig` (генератор не знает о диалектах C); (2) §3.6 + §5.3 — добавлен явный вариант `GenerateError::AstErrorsFailed(String)` и однозначно зафиксирован возвращаемый тип при `ast_errors_fail_on_error = true`; (3) §8.3 — добавлено примечание, что `serialize_result`/`serialize_error` — внутренние хелперы крейта, а не часть публичного API; (4) §7.2 — добавлено примечание о зависимости от `semver` и допустимой упрощённой лексикографической проверке мажорной версии.
- v1.0 — первая утверждённая версия. Структурно зеркалит `docs/api.md` `c-parser` v1.2; заменяет `ParserPlugin`/`ParseInput`/`ParseResult` на `GeneratorPlugin`/`GenerateInput`/`GenerateResult`; вводит `SourceSupport` как ключевой N×M-контракт; FFI-раздел построен по §11 ТЗ и §8 `api.md` `c-parser`, с акцентом на `catch_unwind` и парность `into_raw`/`from_raw`; добавлен раздел о приоритете конфигурации `CLI > env > TOML > defaults`.

---

## 1. Назначение и область применения

Крейт `rust-generator` предоставляет:

- Публичный Rust-API (`create_generator`, трейт `GeneratorPlugin`, `generate`, `generate_to_writer`, `validate_ast_json`, `describe`).
- Гарантированный JSON-контракт на выходе (`GenerateResult` сериализуется в JSON-строку на FFI-границе).
- Декларацию совместимости `SourceSupport` — механизм N×M-матчинга в `code-bridge` (см. §3.4).
- Опциональный FFI-слой (только JSON-строки и байтовые буферы через границу; `catch_unwind` на каждой функции).

**Границы контракта.** Всё, что **не** входит в контракт (внутренний IR в `mapping/ir/`, структуры `mapping/sources/<lang>/`, детали эмиттера, `Diagnostics`-сборщик, `SymbolAdapter`), **не должно** использоваться `code-bridge` в качестве типа-зависимости. Единственная точка связывания — крейт `rust-generator` (статическая линковка) или его JSON-выход (динамическая загрузка / FFI).

**Ключевое архитектурное отличие от `c-parser`.** `c-parser` — источник данных, `rust-generator` — их потребитель. `ParserPlugin` отвечает на вопрос «что я умею разбирать», `GeneratorPlugin` — «что я умею принимать и во что превращаю». Отсюда:

- `GeneratorPlugin::supported_sources() -> &[SourceSupport]` — декларация совместимости с парсерами.
- `GeneratorPlugin::target_language() -> &'static str` — целевой язык.
- `code-bridge` матчит `(parser.language(), parser.ast_version())` с `(gen.supported_sources())` **до** вызова `generate` (defense-in-depth: `generate` повторно проверяет).

**MVP-скоуп:** `language: "c"`, AST `1.x`, target `"rust"`. `supported_sources()` возвращает ровно один элемент. Архитектура (`mapping/sources/<lang>/` + общий IR + общий emitter) готова к добавлению `cpp`/`python` без пересмотра ключевых решений.

---

## 2. Быстрый старт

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
    // `result.code` — самодостаточный Rust-исходник (String).
    // `result.diagnostics` — структурированные диагностики (не смешаны с кодом).
    Ok(result.code)
}
```

Полный рабочий пример — `examples/embed_into_rust.rs` (см. §8).

---

## 3. Основные типы

Все типы ниже экспортируются из корня крейта: `pub use rust_generator::*`. Обязательные трейты: `Send + Sync` у генератора; `Serialize`/`Deserialize` у публичных типов (`GeneratorConfig`, `GenerateResult`, `Diagnostic`, `SourceSupport`, `AstInfo`).

### 3.1. `GenerateInput<'a>`

```rust
pub struct GenerateInput<'a> {
    /// AST JSON. Должен быть валидным UTF-8 (String). Байты принимает только FFI.
    /// Не владеет буфером.
    pub ast_json: &'a str,
    /// Конфигурация генератора (см. §3.2).
    pub config: GeneratorConfig,
}
```

**Инварианты.**

- `ast_json` живёт всё время вызова `generate`/`generate_to_writer`.
- `GenerateInput` **не владеет** буфером; клонирование `GeneratorConfig` дешёвое (`Clone`), но вызов `generate` берёт конфиг по значению.
- `ast_json` **не обязан** быть валидным JSON — синтаксическая/схемная ошибка превращается в `Err(GenerateError)` или в `Ok(GenerateResult { status: Error, .. })` в зависимости от `config.behavior.ast_errors_fail_on_error` (см. §3.3, §3.6, §5.3).
- **Невалидный UTF-8 невозможен** через `&str`-границу: компилятор Rust гарантирует. Через FFI — проверяется явно (`std::str::from_utf8`, см. §8).

### 3.2. `GeneratorConfig`

```rust
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GeneratorConfig {
    pub target: RustTargetConfig,
    pub behavior: GenerationBehavior,
    pub diagnostics: DiagnosticConfig,
    pub formatting: FormattingConfig,
    pub naming: NamingConfig,
    // default {} — явная карта `#include <header>` → кусок сгенерированного Rust
    pub include_map: std::collections::BTreeMap<String, IncludeTarget>,
}

/// `<>`-форма include транслируется в `include!("…")` только при наличии
/// записи в `include_map`; иначе — TODO-комментарий +
/// `W_PREPROCESSOR_DIRECTIVE_FALLBACK` (`codegen-map.md` §3.9). Слепое
/// `include!(concat!(env!("OUT_DIR"), "/…"))` в MVP запрещено.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum IncludeTarget {
    Local { path: String }, // путь относительный сгенерированного файла
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RustTargetConfig {
    pub edition: RustEdition,
    pub profile: TargetProfile,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RustEdition { Edition2021, Edition2024 }

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum TargetProfile {
    Posix64,
    Windows64,
    Custom(CustomProfile),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CustomProfile {
    pub int_bits: u8,
    pub long_bits: u8,
    pub pointer_bits: u8,
    pub char_signed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GenerationBehavior {
    pub allow_unsupported: bool,              // default false
    pub unsupported_policy: UnsupportedPolicy,
    pub embed_diagnostics_as_comments: bool,  // default false
    pub unsafe_strategy: UnsafeStrategy,      // default Strict
    pub overflow_strategy: OverflowStrategy,  // default RustDefault
    pub visibility: Visibility,               // default Pub
    pub ast_errors_fail_on_error: bool,       // default false
    pub preprocessor_translation: bool,       // default true
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnsupportedPolicy { TodoComment, CompileError, Skip }

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnsafeStrategy { Strict, Minimal }

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverflowStrategy { RustDefault, Wrapping, Checked }

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visibility { Pub, Crate, Private }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DiagnosticConfig {
    pub fail_on_warning: bool,     // default false
    pub max_diagnostics: usize,    // default 1000; 0 = unlimited
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FormattingConfig {
    pub run_rustfmt: bool,         // default false
    pub indent_width: usize,       // default 4
    pub max_width: usize,          // default 100
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NamingConfig {
    pub preserve_c_names: bool,    // default true
    pub keyword_suffix: String,    // default "_"
}

impl Default for GeneratorConfig {
    /* Дефолты, гарантирующие максимальную совместимость со стандартным
       выходом c-parser v1.x. Генератор не оперирует понятиями диалектов C
       или режимов препроцессинга — это зона ответственности парсера. */
}
```

**Дефолты (MVP).** `edition = Edition2021`, `profile = Posix64`, `allow_unsupported = false`, `unsupported_policy = TodoComment`, `unsafe_strategy = Strict`, `overflow_strategy = RustDefault`, `visibility = Pub`, `ast_errors_fail_on_error = false`, `preprocessor_translation = true`, `include_map = {}`, `diagnostics.fail_on_warning = false`, `max_diagnostics = 1000`, `formatting.run_rustfmt = false`, `indent_width = 4`, `max_width = 100`, `naming.preserve_c_names = true`, `keyword_suffix = "_"`.

**Сериялизация/десериализация.** `GeneratorConfig` сериализуется в JSON для FFI (`config_json`). Поля опциональны: `#[serde(default)]` на каждом поле позволяет «худым» конфигам (`{}`) десериализоваться в дефолтный набор. `#[serde(deny_unknown_fields)]` **не** ставится — forward-compatibility с будущими опциями.

**Приоритет применения.** См. §6.

### 3.3. `GenerateResult`, `GenerationStatus`, `GenerationMetadata`

```rust
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GenerateResult {
    pub status: GenerationStatus,
    pub code: String,
    pub diagnostics: Vec<Diagnostic>,
    pub metadata: GenerationMetadata,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GenerationStatus { Success, Partial, Error }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GenerationMetadata {
    pub generator: String,          // "rust-generator"
    pub version: String,            // "0.1.0"
    pub target_language: String,    // "rust"
    pub source_language: String,    // "c"
    pub ast_version: String,        // "1.0"
    pub node_count: usize,
    pub partial: bool,
}
```

**Семантика `GenerationStatus`:**

| Status | Условие |
|---|---|
| `Success` | Нет `error`-диагностик; все узлы поддержаны. |
| `Partial` | Есть `warning`-диагностики или unsupported-узлы; код сгенерирован. |
| `Error` | Fatal incompatibility (несовместимая версия AST, `language ∉ supported_sources()`, `E_SCHEMA_VALIDATION`, `E_INTERNAL_PANIC`). `status = Error` **не** возвращается для случая `ast_errors_fail_on_error = true` — см. §5.3. |

`GenerateResult::code` при `status = Error` — `""` (или `// <diagnostics>` при `embed_diagnostics_as_comments = true`). При `status = Partial` — код с `// TODO: unsupported <kind>` (или `<error>`, в зависимости от `unsupported_policy`).

### 3.4. `SourceSupport` — ключевой N×M-контракт

```rust
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SourceSupport {
    /// Совпадает с полем `language` в JSON AST (поле, декларируемое
    /// ParserPlugin::language()). Для MVP — "c".
    pub language: &'static str,

    /// Минимальная версия AST (semver-like строка).
    pub min_ast_version: &'static str,

    /// Максимальная версия AST; `None` = открыт сверху.
    pub max_ast_version: Option<&'static str>,
}
```

**Правила семантики `SourceSupport`.**

1. Один `SourceSupport` = один source language. Генератор может объявить несколько — по одному на каждый поддерживаемый источник (`c`, `cpp`, `python`, …).
2. `language` — точное строковое совпадение с `language` в JSON AST (не case-insensitive, не prefix-match).
3. Диапазон версий `[min_ast_version, max_ast_version]` — **включительный** с обеих сторон.
   - `max_ast_version = Some(v)` → верхняя граница **включительна**.
   - `max_ast_version = None` → версии не ограничены сверху; **но** `code-bridge` вправе применить свою политику (`E_UNSUPPORTED_AST_VERSION` для мажорных скачков).
4. `code-bridge` использует `supported_sources()` **до** вызова `generate` (см. §7).
5. `generate` **повторно** проверяет `language ∈ supported_sources()` (defense-in-depth). Это спасает от ошибок в `code-bridge` и от прямого вызова библиотеки в обход матчинга.
6. **MVP:** ровно один элемент — `SourceSupport { language: "c", min_ast_version: "1.0", max_ast_version: None }`.
7. **Future:** добавление `SourceSupport { language: "cpp", min_ast_version: "1.0", max_ast_version: None }` не требует изменений в `code-bridge` и `emitter/`; реализуется через новый модуль `mapping/sources/cpp/`.

**Пример реализации в `RustGenerator`:**

```rust
impl GeneratorPlugin for RustGenerator {
    fn target_language(&self) -> &'static str { "rust" }

    fn supported_sources(&self) -> &[SourceSupport] {
        &[SourceSupport {
            language: "c",
            min_ast_version: "1.0",
            max_ast_version: None,
        }]
    }
    // ...
}
```

**Сравнение с `ParserPlugin::language()` из `c-parser`.** У парсера `language()` — *single-valued* декларация «что я разбираю». У генератора `supported_sources()` — *set-valued* декларация «что я принимаю». Это и есть формальный N×M-контракт. Парсер не обязан знать о существовании генераторов; генератор не обязан знать о существовании парсеров. Оба декларируют совместимость, `code-bridge` матчит.

**Что НЕ декларируется в `SourceSupport` (MVP).** `kinds_handled: Vec<String>` — открытый вопрос ТЗ §22 п.12. В MVP не реализовано: неполная поддержка `kind` выражается через `W_UNSUPPORTED_CONSTRUCT` + partial, а не через отказ в матчинге. Если/когда `code-bridge` потребует — добавится как `Option<Vec<&'static str>>` без breaking change (через `#[serde(default)]`).

### 3.5. `GeneratorPlugin`

```rust
pub trait GeneratorPlugin: Send + Sync {
    /// Возвращает `"rust"` для этого крейта. Поле `target_language` в FFI-ответе.
    fn target_language(&self) -> &'static str;

    /// Декларация N×M-совместимости (см. §3.4). Для MVP — ровно один элемент.
    fn supported_sources(&self) -> &[SourceSupport];

    /// Полная генерация. Возвращает `Err` только при фатальных ошибках
    /// (несовместимая версия AST, `language ∉ supported_sources()`,
    /// `E_SCHEMA_VALIDATION`, `E_INTERNAL_PANIC`, `AstErrorsFailed` при
    /// `ast_errors_fail_on_error = true`). Все синтаксические проблемы
    /// исходного C и unsupported-узлы попадают в
    /// `GenerateResult::diagnostics`.
    fn generate(&self, input: GenerateInput<'_>) -> Result<GenerateResult, GenerateError>;

    /// Streaming-вариант. Тот же результат, но `code` пишется в `writer`
    /// по мере эмиссии; `code` в `GenerateResult` — пустая строка.
    /// Удобно для больших AST: O(1) дополнительной памяти на эмиссию.
    fn generate_to_writer(
        &self,
        input: GenerateInput<'_>,
        writer: &mut dyn std::io::Write,
    ) -> Result<GenerateResult, GenerateError>;
}

/// Фабрика. Возвращает `Box<dyn GeneratorPlugin>` — ровно тот объект,
/// который регистрируется в `code-bridge` (см. §7).
pub fn create_generator(config: GeneratorConfig) -> Box<dyn GeneratorPlugin>;

/// Удобная свободная функция (обёртка над фабрикой с дефолтным конфигом).
pub fn generate(input: GenerateInput<'_>) -> Result<GenerateResult, GenerateError>;

/// Валидация AST JSON без генерации. Возвращает сводку или ошибку.
pub fn validate_ast_json(json: &str) -> Result<AstInfo, ValidationError>;

/// Метаданные о генераторе. Без парсинга AST.
pub fn describe(config: &GeneratorConfig) -> DescribeInfo;
```

**Регистрация в `code-bridge`:**

```rust
registry.register_generator(create_generator(GeneratorConfig::default()));
```

**Замечания по реализации `generate` (скрыты от потребителя).**

- Внутри `GeneratorPlugin` инкапсулирован `mapping/sources/<lang>/` и `emitter/`. Потребитель о них не знает.
- `generate` идемпотентен и `Send + Sync`: один экземпляр может вызываться из нескольких потоков одновременно (никакого общего мутабельного состояния).
- `generate_to_writer` и `generate` используют один и тот же пайплайн; различие — только в `Sink` (String vs `io::Write`).

### 3.6. `Diagnostic`, `Severity`, `Diagnostics`, `GenerateError`, `ValidationError`, `AstInfo`, `DescribeInfo`

```rust
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: String,
    pub message: String,
    pub span: Option<Span>,           // из исходного AST (опционально)
    pub node_kind: Option<String>,    // "FunctionDefinition", ...
    pub hint: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity { Error, Warning, Info }

#[derive(Debug)]
pub enum GenerateError {
    UnsupportedAstVersion { found: String, supported: Vec<SourceSupport> },
    UnsupportedLanguage { found: String, supported: Vec<SourceSupport> },
    SchemaValidation(String),
    Deserialization(String),
    /// Триггерится, если `ast_errors_fail_on_error = true` и `ast.errors` не пуст.
    /// Сообщение содержит краткую сводку (число и коды первых N записей);
    /// полный массив диагностик доступен через `validate_ast_json`.
    AstErrorsFailed(String),
    Internal(String),
}

#[derive(Debug)]
pub enum ValidationError {
    InvalidJson(String),
    SchemaMismatch(String),
    KindDataMismatch { node_index: usize, kind: String, data_type: String },
    ChildIndexOutOfRange { node_index: usize, child: u32 },
    ErrorIndexOutOfRange { node_index: usize, error_index: u32, errors_len: usize },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AstInfo {
    pub version: String,
    pub language: String,
    pub source_length: usize,
    pub node_count: usize,
    pub root: u32,
    pub error_count: usize,
    pub kind_counts: std::collections::BTreeMap<String, usize>,
    pub unknown_kinds: Vec<String>,
    pub supported: bool,   // language ∈ supported_sources() && version ∈ range
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DescribeInfo {
    pub generator: String,                 // "rust-generator"
    pub version: String,                   // "0.1.0"
    pub target_language: String,           // "rust"
    pub supported_sources: Vec<SourceSupport>,
    pub supported_kinds: Vec<String>,      // из codegen-map (embed include_str!)
    pub limitations: Vec<String>,          // ограничения MVP
}
```

**Разделение «fatal» vs «non-fatal».**

| Слой | Куда |
|---|---|
| Fatal incompatibility (AST version, language, schema) | `Err(GenerateError)` |
| `ast_errors_fail_on_error = true` + непустой `ast.errors` | `Err(GenerateError::AstErrorsFailed)` |
| Синтаксические ошибки исходного C (`ast.errors[]`), политика «продолжать» | `GenerateResult::diagnostics` (code: `W_C_PARSER_*` / `E_C_PARSER_*`) |
| Unsupported `kind` | `GenerateResult::diagnostics` (`W_UNSUPPORTED_CONSTRUCT` / `W_UNKNOWN_NODE_KIND` / `E_UNKNOWN_NODE_KIND`) + partial output |
| Прочие warning | `GenerateResult::diagnostics` |
| Panic на FFI-границе | JSON-ответ `E_INTERNAL_PANIC` (см. §8) |

**Каталог кодов диагностик** — `docs/diagnostics.md` (открытые коды перечислены в ТЗ §9.1). `Diagnostic.code` стабилен; потребители вправе матчить по `severity + code`.

---

## 4. Обработка входного AST JSON

`rust-generator` принимает JSON, произведённый `c-parser` (`docs/ast-schema.json` v1.0). Все реальные особенности схемы обрабатываются явно; ниже — то, что **потребитель обязан знать**, чтобы правильно интерпретировать поведение.

### 4.1. Двухэтапная десериализация `kind`/`data.type`

**Ключевое отличие от `ParserPlugin`.** У `c-parser` в `ParserPlugin` поле `kind` и `data.type` асимметричны (`FunctionDefinition` ↔ `FunctionDef`, и т.д., см. `api.md` §4.2 `c-parser`). `rust-generator` **обязан** обрабатывать это корректно. Внутри используется двухэтапная десериализация:

1. **Stage 1.** JSON → `RawNode { kind: String, span, children, data: Option<serde_json::Value> }`.
2. **Stage 2.** `kind` → `NodeKind` (внешний enum), `data.type` → `NodeData` (внутренний enum с сокращениями).

Прямое `#[serde(tag = "kind")]` **запрещено** (ТЗ §5.5, §40).

**Полная таблица сокращений** — в ТЗ §5.5 и `docs/api.md` `c-parser` §4.2. Краткая выдержка:

| `kind` | `data.type` |
|---|---|
| `FunctionDefinition` | `FunctionDef` |
| `VariableDeclaration` | `VariableDecl` |
| `ParameterDeclaration` | `ParameterDecl` |
| `TypedefDeclaration` | `TypedefDecl` |
| `StructDeclaration` | `StructDef` |
| `UnionDeclaration` | `UnionDef` |
| `EnumDeclaration` | `EnumDef` |
| `Preprocessor*` | `PreprocessorDirective` |
| остальные с payload | совпадает |
| структурные `kind` | `data: null` |

**Проверка согласованности `(kind, data)`.** После десериализации `input/` валидатор проверяет пары. При рассинхроне — `E_SCHEMA_VALIDATION` / `ValidationError::KindDataMismatch`.

### 4.2. Толерантность `null` / отсутствия ключа

Все опциональные поля (`suffix`, `encoding`, `is_macro`, `Enumerator.value`, `StructDef.name`, `UnionDef.name`, `EnumDef.name`) десериализуются через `#[serde(default, deserialize_with = "deser::opt_string")]` / `deser::opt_bool`. Оба «пустых» варианта (`null` и отсутствие ключа) → `None`. Сторона `code-bridge` не обязана проверять наличие ключа в `is_macro`: она должна трактовать отсутствие ключа и `null` одинаково (см. `api.md` §4.5 `c-parser`).

**«Худые» JSON-ы.** Обязательные примитивные поля (`name`, `op`, `value`, `directive`, `argument`, `storage_class`, `prefix`, `is_variadic`, `error_index`) объявлены с `#[serde(default)]`. Это позволяет `c-parser`-выходам, опускающим ключ со значением по умолчанию, десериализоваться без `missing field` (ТЗ §5.5, §5.6). `PreprocessorDirective.argument` — `String` (не `Option`), всегда присутствует, `""` для директив без аргументов; `null` → `E_DESERIALIZATION` (ТЗ §13.16).

### 4.3. 0-based индексы `children`/`root` и `HashMap<NodeId, usize>`

`children` и `root` — **0-based индексы** в плоском JSON-массиве `nodes`. `c-parser` v1.0 гарантирует это, но `rust-generator` **не полагается** на совпадение `NodeId` с индексом (ТЗ §5.1, §48): после десериализации `RawNode` строится `HashMap<u32, usize>` (`NodeId → array_index`), и все последующие обращения в `mapping/`, `emitter/`, валидации идут через него. Это защищает от будущих парсеров с opaque `NodeId` (поколения арены, interning и т.п.).

### 4.4. `ErrorNode` — резолвинг и запрет lowering children

**Резолвинг.** `ErrorNode.data.error_index` — индекс в **корневом** массиве `errors[]`. Генератор:

1. Читает `node.data.error_index`.
2. Lookup `ast.errors[error_index]`.
3. Мапит в `Diagnostic` (`W_C_PARSER_*` / `E_C_PARSER_*`).
4. Валидирует `error_index < ast.errors.len()` — иначе `ValidationError::ErrorIndexOutOfRange` → `E_SCHEMA_VALIDATION`.

**Запрет lowering children (критично).** Согласно `c-parser`, `children` узла `ErrorNode` содержат узлы, построенные до точки синхронизации ошибки, но в **несогласованном** состоянии. Рекурсивный обход приводит к каскадным ошибкам и мусору в выходе. `rust-generator`:

1. Извлекает диагностику из `ast.errors[error_index]`.
2. Выдаёт её.
3. Опционально вставляет `// ERROR: <message>` в код.
4. **Пропускает** обход `children` этого узла.

Тест `error_node_children_not_lowered` — в `tests/deserialization_traps.rs` (ТЗ §16.6).

### 4.5. Эвристика прототипов функций

Схема v1.0 **не содержит** `FunctionDeclaration` (ТЗ §5.4). Зафиксирована эвристика:

> Если узел `kind: "FunctionDefinition"` не имеет среди `children` узла `kind: "CompoundStatement"`, то `rust-generator` трактует его как **прототип** и генерирует `extern "C" { fn ...; }`.

Проверка — в `mapping/sources/c/items.rs::lower_function`. Прототип → `IrItem::ExternFnDecl`; полное определение → `IrItem::IrFn`. Тест `prototype_heuristic` в `tests/` падает при появлении `FunctionDeclaration` в схеме (защита от молчаливого перехода). Эвристика зафиксирована в `docs/codegen-map.md` и `docs/ast-compatibility.md`.

### 4.6. `CharLiteral` с lossy-`U+FFFD` — заглушка по префиксу

Если `CharLiteral.value` после материализации содержит `` (U+FFFD) **или** имеет длину > 1 байт для narrow char (без wide-префикса), генератор:

1. Выдаёт `W_UNSUPPORTED_CHAR_LITERAL`.
2. Генерирует **заглушку с типом, соответствующим префиксу**:
   - narrow (`'a'`, `u8'a'`) → `0 as c_int`;
   - wide `L`/`U` → `0 as u32`;
   - wide `u` → `0 as u16`.
3. Добавляет `/* TODO: invalid char literal */`.
4. **Не** пытается слепо приводить `b'\u{FFFD}'` к `c_int` (синтаксически некорректно).

Тест `tests/compile_generated.rs::lossy_char_literal_stub_types` (ТЗ §16.4) проверяет тип заглушки в strict-режиме `rustc --deny warnings`.

### 4.7. `PreprocessorDirective` — экранирование и fallback

**Контракт `argument`.** Всегда `String`; `""` для директив без аргументов; `null` → `E_DESERIALIZATION`.

**Экранирование.** Перед подстановкой `argument` в `include!("...")` / `concat!(env!("OUT_DIR"), "/...")` строка **обязана** быть Rust-экранирована (`\` → `\\`, `"` → `\"`, control → `\u{...}`). См. `docs/codegen-map.md`.

**Fallback при макросах (v1.1, критично).** Если `argument` содержит неразвёрнутый макрос (`#include HEADER_MACRO`), множественные несвязанные кавычки, непарные `<>` или иные символы, делающие его невалидным для `include!`/`concat!`, генератор:

1. `W_PREPROCESSOR_DIRECTIVE_FALLBACK` с указанием причины.
2. `// TODO: cannot translate #include <argument>` в коде.
3. **Не** пытается «угадать» раскрытие макроса — это ответственность препроцессора, а не генератора.

### 4.8. Lossy-UTF-8

`c-parser` материализует строки через `String::from_utf8_lossy` (см. `api.md` §5.5). `rust-generator` принимает уже lossy-строки. При обнаружении `` (U+FFFD) в строковом литерале:

- `W_STRING_LITERAL_LOSSY_UTF8`;
- **`b"..."` запрещён** — искажает бинарные данные;
- контекстно-типизированный `c"..."` (MSRV 1.77) — `.as_ptr()` для указателей, `*b"...\0"` для массивов, `c"..."` для `CStr`-контекста (ТЗ §13.4, §46).

---

## 5. Совместимость версий и политика `errors[]`

### 5.1. Версии AST

- `version` — `1.x`. При минорном расхождении (`"1.1"` при ожидании `"1.0"`) — `I_MINOR_VERSION_MISMATCH` (Info), генерация продолжается.
- При мажорном расхождении (`"2.0"`) — `Err(GenerateError::UnsupportedAstVersion)`.
- Неизвестные поля JSON **игнорируются** (политика B из ТЗ §0 п.1); `#[serde(deny_unknown_fields)]` **не** ставится.

### 5.2. `language` и версии

- `language ∈ supported_sources()` — иначе `Err(GenerateError::UnsupportedLanguage)`.
- Пересечение `[min_ast_version, max_ast_version]` с `version` — иначе `Err(GenerateError::UnsupportedAstVersion)`.

### 5.3. Политика `ast.errors[]`

По умолчанию (`behavior.ast_errors_fail_on_error = false`):

- продолжать;
- каждая запись `errors[]` мапится в `Diagnostic` (`W_C_PARSER_*` или `E_C_PARSER_*`);
- partial output для разобранных узлов;
- возвращается `Ok(GenerateResult { status: Success | Partial, .. })`.

При `behavior.ast_errors_fail_on_error = true` и **непустом** `ast.errors` — возвращается **`Err(GenerateError::AstErrorsFailed(msg))`**. Это однозначный контракт: `status = Error` в `GenerateResult` **не** используется для этого сценария; для структурных сбоев (невалидный JSON, сбой парсинга конфига, несовместимая версия) используются отдельные варианты `GenerateError`. На FFI-границе `Err(GenerateError::AstErrorsFailed)` сериализуется в `{"status":"error", "code": null, "diagnostics":[{...}], "metadata":{}}` (см. §8.4).

При `behavior.ast_errors_fail_on_error = true` и **пустом** `ast.errors` — возвращается `Ok(GenerateResult { status: Success | Partial, .. })` как обычно.

---

## 6. Конфигурация: структура и приоритет

### 6.1. Слои конфигурации

| Слой | Источник | Кто применяет |
|---|---|---|
| CLI | флаги `rust-generator-cli` | CLI-крейт; для библиотеки — через `GeneratorConfig` |
| env | `RUST_GENERATOR_*` | библиотека (при явном вызове `GeneratorConfig::from_env`), CLI |
| TOML | `--config <FILE>` | CLI; библиотека — через `serde` (`toml`-feature, опционально) |
| defaults | `impl Default for GeneratorConfig` | библиотека |

**Приоритет: `CLI > env > TOML > defaults`.** Более высокий слой переопределяет более низкий **по-полям** (merge, не replace). Пример: `--edition 2024` из CLI переопределяет `edition = "2021"` из TOML, но `target.profile` из TOML остаётся, если не задан во флаге/env.

### 6.2. Env-переменные (MVP)

| Переменная | Поле | Допустимые значения |
|---|---|---|
| `RUST_GENERATOR_EDITION` | `target.edition` | `2021`, `2024` |
| `RUST_GENERATOR_PROFILE` | `target.profile` | `posix64`, `windows64` |
| `RUST_GENERATOR_ALLOW_UNSUPPORTED` | `behavior.allow_unsupported` | `0`/`1` |
| `RUST_GENERATOR_UNSAFE_STRATEGY` | `behavior.unsafe_strategy` | `strict`, `minimal` |
| `RUST_GENERATOR_OVERFLOW_STRATEGY` | `behavior.overflow_strategy` | `rust_default`, `wrapping`, `checked` |
| `RUST_GENERATOR_FAIL_ON_WARNING` | `diagnostics.fail_on_warning` | `0`/`1` |
| `RUST_GENERATOR_RUSTFMT` | `formatting.run_rustfmt` | `0`/`1` |
| `RUST_GENERATOR_LOG_LEVEL` | (CLI-only) | `error`, `warn`, `info`, `debug`, `trace` |

Невалидное значение env-переменной → `W_CONFIG_INVALID_ENV` (Warning в CLI) + откат к следующему слою. Парсинг env — best-effort; библиотека по умолчанию env **не читает** (детерминизм, тестируемость); CLI читает.

### 6.3. TOML

Пример — в ТЗ §8. Схема TOML 1:1 соответствует `GeneratorConfig`. `toml`-парсер подключается как `rust-generator/toml` feature (по умолчанию **не** включён; CLI включает). Неизвестные ключи в TOML → `W_CONFIG_UNKNOWN_KEY` (Warning) и игнорируются.

### 6.4. `describe`

`rust-generator-cli describe --json` возвращает `DescribeInfo` (см. §3.6): `target_language`, `supported_sources`, `supported_kinds`, `limitations`. `code-bridge` может использовать `describe` для pre-flight-матчинга без парсинга AST.

---

## 7. Интеграция в `code-bridge` (N×M-модель)

### 7.1. Роль `code-bridge`

`code-bridge` — оркестратор N×M:

- N парсеров (реализуют `ParserPlugin`, декларируют `language()` + AST versions);
- M генераторов (реализуют `GeneratorPlugin`, декларируют `target_language()` + `supported_sources()`);
- матчинг — по `language ∈ supported_sources` и пересечению версий.

### 7.2. Псевдокод матчинга (эталон для `code-bridge`)

```rust
fn pick_generator<'a>(
    parsers: &[Box<dyn ParserPlugin>],
    generators: &'a [Box<dyn GeneratorPlugin>],
    target_language: &str,
    parser_index: usize,
    ast_version: &str,
) -> Option<&'a Box<dyn GeneratorPlugin>> {
    let parser = &parsers[parser_index];
    generators.iter().find(|g| {
        g.target_language() == target_language
            && g.supported_sources().iter().any(|s| {
                s.language == parser.language()
                    && ast_version_in_range(ast_version, s)
            })
    })
}

fn ast_version_in_range(v: &str, s: &SourceSupport) -> bool {
    // semver-like сравнение; upper bound включителен.
    let v = semver::Version::parse(v).ok()?;
    let lo = semver::Version::parse(s.min_ast_version).ok()?;
    if v < lo { return false; }
    match s.max_ast_version {
        Some(hi) => v <= semver::Version::parse(hi).unwrap(),
        None => true,
    }
}
```

> *Примечание для `code-bridge`:* для реализации `ast_version_in_range` рекомендуется использовать крейт `semver`. Если зависимость нежелательна, допустима упрощённая лексикографическая проверка мажорной версии (первый компонент до `.`), так как политика совместимости (ТЗ §0 п.1) жёстко блокирует любые мажорные изменения (`2.x`). В этом случае `ast_version_in_range` проверяет: `major(v) == major(s.min_ast_version)` и `major(v) <= major(s.max_ast_version.unwrap_or(major(v)))`. Минорные/патч-компоненты при упрощённой проверке игнорируются (политика `1.x` разрешает любые `1.y.z`).

### 7.3. Статическая линковка (рекомендуется)

```toml
[dependencies]
rust-generator = { git = "https://…/rust-generator", tag = "v0.1.0" }
c-parser       = { git = "https://…/c-parser",       tag = "v1.0.0" }
```

```rust
use c_parser::{create_parser, ParserConfig};
use rust_generator::{create_generator, GeneratorConfig};

registry.register_parser(create_parser(ParserConfig::default()));
registry.register_generator(create_generator(GeneratorConfig::default()));
```

`code-bridge` **не** зависит от внутренних типов `c-parser` или `rust-generator` — только от публичных трейтов и `SourceSupport`.

### 7.4. Динамическая загрузка

- `rust-generator-ffi` собирается как `cdylib`;
- `code-bridge` загружает через `libloading`;
- `rust_generator_describe` даёт `DescribeInfo` для матчинга;
- `rust_generator_generate` принимает `ast_json` и `config_json`, возвращает JSON;
- `rust_generator_free_string` освобождает память.

---

## 8. FFI-слой

### 8.1. Surface

```rust
#[no_mangle]
pub extern "C" fn rust_generator_generate(
    ast_json_ptr: *const u8, ast_json_len: usize,
    config_json_ptr: *const u8, config_json_len: usize,
) -> *mut std::ffi::c_char;

#[no_mangle]
pub extern "C" fn rust_generator_validate(
    ast_json_ptr: *const u8, ast_json_len: usize,
) -> *mut std::ffi::c_char;

#[no_mangle]
pub extern "C" fn rust_generator_describe(
    config_json_ptr: *const u8, config_json_len: usize,
) -> *mut std::ffi::c_char;

#[no_mangle]
pub extern "C" fn rust_generator_free_string(ptr: *mut std::ffi::c_char);
```

### 8.2. Требования к границе

- **Только JSON-строки и байтовые буферы** пересекают ABI. `String`, `Vec`, struct/enum — **не** пересекают.
- Все строки, возвращаемые `rust_generator_generate`/`_validate`/`_describe`, освобождаются **только** `rust_generator_free_string`. Смешивать с `free()`/`delete` **нельзя** — это UB (разные аллокаторы).
- Внутри: `CString::into_raw` (отдача), `CString::from_raw` (освобождение).
- Null-указатели проверяются: `ast_json_ptr.is_null() && ast_json_len != 0` → `E_INVALID_ARGUMENT`; `config_json_ptr.is_null() && config_json_len != 0` → `E_INVALID_ARGUMENT`. Нулевая длина допустима только для `config_json` (означает «дефолты»); пустой `ast_json` при `len > 0` — ошибка `E_INVALID_ARGUMENT`.
- `config_json` парсится и **применяется** к `GeneratorConfig` (§6.3 ТЗ: политика B). Невалидный JSON → `E_INVALID_CONFIG`.
- Невалидный UTF-8 в `ast_json`/`config_json` → `E_INVALID_UTF8` (проверяется через `std::str::from_utf8`).
- Результат — **машиночитаемый JSON** (см. §8.4).

### 8.3. Panic safety (критично)

Все FFI-функции **обязаны** оборачивать внутреннюю логику в `std::panic::catch_unwind`. Любая паника, пересекающая границу `extern "C"`, — **UB** в Rust, приводящее к abort процесса-хоста (ТЗ §11.2, §47). При перехвате паники функция возвращает валидный JSON:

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

**Эталонный каркас `ffi_wrap_json`:**

```rust
fn ffi_wrap_json<F>(f: F) -> *mut std::ffi::c_char
where
    F: FnOnce() -> String + std::panic::UnwindSafe,
{
    let json = match std::panic::catch_unwind(f) {
        Ok(s) => s,
        Err(payload) => {
            let msg = payload
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "unknown panic".to_string());
            format!(
                r#"{{"status":"error","code":null,"diagnostics":[{{"severity":"error","code":"E_INTERNAL_PANIC","message":{}}}],"metadata":{{}}}}"#,
                serde_json::to_string(&format!(
                    "internal panic in rust-generator: {msg}"
                ))
                .unwrap()
            )
        }
    };
    CString::new(json).unwrap_or_default().into_raw()
}
```

**Эталонная `rust_generator_generate`:**

```rust
#[no_mangle]
pub extern "C" fn rust_generator_generate(
    ast_json_ptr: *const u8, ast_json_len: usize,
    config_json_ptr: *const u8, config_json_len: usize,
) -> *mut std::ffi::c_char {
    ffi_wrap_json(|| {
        if ast_json_ptr.is_null() && ast_json_len != 0 {
            return serialize_error_json("E_INVALID_ARGUMENT", "ast_json_ptr is null");
        }
        if config_json_ptr.is_null() && config_json_len != 0 {
            return serialize_error_json("E_INVALID_ARGUMENT", "config_json_ptr is null");
        }
        // `from_raw_parts` требует non-null и выровненный указатель; при len == 0
        // допускается любой non-null. Для null-ptr — early error (см. выше).
        let ast = if ast_json_len == 0 {
            &[][..]
        } else {
            unsafe { std::slice::from_raw_parts(ast_json_ptr, ast_json_len) }
        };
        let cfg = if config_json_len == 0 {
            &[][..]
        } else {
            unsafe { std::slice::from_raw_parts(config_json_ptr, config_json_len) }
        };
        let ast_str = match std::str::from_utf8(ast) {
            Ok(s) => s,
            Err(e) => return serialize_error_json("E_INVALID_UTF8", &e.to_string()),
        };
        let cfg_obj: GeneratorConfig = if cfg.is_empty() {
            GeneratorConfig::default()
        } else {
            match serde_json::from_slice(cfg) {
                Ok(c) => c,
                Err(e) => return serialize_error_json("E_INVALID_CONFIG", &e.to_string()),
            }
        };
        match rust_generator::generate(GenerateInput {
            ast_json: ast_str,
            config: cfg_obj,
        }) {
            Ok(result) => serialize_result(result),
            Err(e) => serialize_error(e),
        }
    })
}

#[no_mangle]
pub extern "C" fn rust_generator_free_string(ptr: *mut std::ffi::c_char) {
    if ptr.is_null() { return; }
    // Парность: строка получена через `CString::into_raw` в `ffi_wrap_json`.
    unsafe { drop(CString::from_raw(ptr)); }
}
```

> *Примечание:* `serialize_result` и `serialize_error` — **внутренние хелперы крейта** `rust-generator-ffi`, не часть публичного API. Их задача — преобразовать Rust-типы (`GenerateResult`, `GenerateError`) в валидную JSON-строку для FFI-границы. Они не экспортируются наружу и не должны использоваться в интеграционном коде `code-bridge`; потребитель работает исключительно с байтовыми буферами и `rust_generator_free_string`.

**Правила памяти (резюме).**

1. Любая ненулевая строка, возвращённая `_generate`/`_validate`/`_describe`, должна быть освобождена **ровно один раз** через `rust_generator_free_string`.
2. `rust_generator_free_string(null)` — no-op (безопасно).
3. Двойное освобождение — UB.
4. `code-bridge` **не** освобождает входные буферы (`ast_json_ptr`, `config_json_ptr`) — ими владеет вызывающая сторона (C/C++); Rust читает их только в течение вызова.
5. Rust-аллокатор (`CString::into_raw`) и Rust-деаллокатор (`CString::from_raw`) должны пароваться; смешивание с `malloc`/`free`/`delete` — UB.

### 8.4. Формат JSON-ответов FFI

**Успех:**

```json
{
  "status": "ok",
  "code": "fn main() {}",
  "diagnostics": [],
  "metadata": {
    "generator": "rust-generator",
    "version": "0.1.0",
    "target_language": "rust",
    "source_language": "c",
    "ast_version": "1.0",
    "node_count": 42,
    "partial": false
  }
}
```

**Partial:**

```json
{
  "status": "partial",
  "code": "// TODO: unsupported GotoStatement\n",
  "diagnostics": [
    {
      "severity": "warning",
      "code": "W_UNSUPPORTED_CONSTRUCT",
      "message": "goto statement translated to state machine",
      "span": { "start": 120, "end": 140 },
      "node_kind": "GotoStatement",
      "hint": "Review generated loop/match state machine."
    }
  ],
  "metadata": { "generator": "rust-generator", "version": "0.1.0", "partial": true }
}
```

**Ошибка:**

```json
{
  "status": "error",
  "code": null,
  "diagnostics": [
    {
      "severity": "error",
      "code": "E_UNSUPPORTED_AST_VERSION",
      "message": "AST version 2.0 is not supported"
    }
  ],
  "metadata": {}
}
```

**`AstErrorsFailed` на FFI-границе** (при `ast_errors_fail_on_error = true`):

```json
{
  "status": "error",
  "code": null,
  "diagnostics": [
    {
      "severity": "error",
      "code": "E_C_PARSER_ERROR",
      "message": "ast_errors_fail_on_error=true; c-parser reported 3 error(s) in errors[]"
    }
  ],
  "metadata": {}
}
```

**`rust_generator_validate`:**

```json
{
  "status": "ok",
  "ast_info": {
    "version": "1.0",
    "language": "c",
    "source_length": 1024,
    "node_count": 42,
    "root": 0,
    "error_count": 0,
    "kind_counts": { "TranslationUnit": 1, "FunctionDefinition": 1 },
    "unknown_kinds": [],
    "supported": true
  },
  "diagnostics": []
}
```

**`rust_generator_describe`:**

```json
{
  "status": "ok",
  "generator": "rust-generator",
  "version": "0.1.0",
  "target_language": "rust",
  "supported_sources": [
    { "language": "c", "min_ast_version": "1.0", "max_ast_version": null }
  ],
  "supported_kinds": ["TranslationUnit", "FunctionDefinition", "..."],
  "limitations": [
    "goto → state machine (best-effort)",
    "variadic definitions unsupported"
  ]
}
```

### 8.5. Пример на C

```c
#include <stdint.h>
#include <string.h>

extern char* rust_generator_generate(
    const uint8_t*, size_t, const uint8_t*, size_t);
extern void rust_generator_free_string(char*);

int main(void) {
    const char* ast = /* ... */;
    const char* cfg = "{\"target\":{\"profile\":\"posix64\"}}";
    char* out = rust_generator_generate(
        (const uint8_t*)ast, strlen(ast),
        (const uint8_t*)cfg, strlen(cfg));
    if (out) {
        /* использовать out как JSON-строку */
        rust_generator_free_string(out);   /* ОБЯЗАТЕЛЬНО */
    }
    return 0;
}
```

---

## 9. Чеклист для разработчика `code-bridge`

1. **Добавить зависимость** `rust-generator` в `Cargo.toml` (статическая линковка) **или** собрать `rust-generator-ffi` как `cdylib` и загрузить через `libloading` (динамическая).
2. **Сконфигурировать `GeneratorConfig`**: `target.edition` (по умолчанию `2021`), `target.profile` (`posix64` — рекомендуется для первого внедрения), `behavior.unsafe_strategy = Strict`, `behavior.ast_errors_fail_on_error = false`.
3. **Реализовать регистрацию** в реестре генераторов через `create_generator(config)`.
4. **Реализовать матчинг** по `supported_sources()` (см. §7.2); использовать `describe` для pre-flight. При упрощённой проверке версий — учесть примечание в §7.2 о `semver` vs лексикографической проверке.
5. **Вызывать `generate(GenerateInput { ast_json, config })`**; при `Ok` — брать `result.code`, `result.diagnostics`, `result.metadata`.
6. **Обрабатывать `result.diagnostics`** отдельно от кода (если `embed_diagnostics_as_comments = false`).
7. **Проверить `status`**: `Success` / `Partial` / `Error` — разная обработка в `code-bridge`. Помнить: `Error` **не** приходит для `ast_errors_fail_on_error = true` — этот сценарий возвращает `Err(GenerateError::AstErrorsFailed)` (см. §5.3).
8. **Проверить non-UTF-8 источник** (на стороне `c-parser`): `ast_to_json` не паникует; в Rust-коде появятся `` — `W_STRING_LITERAL_LOSSY_UTF8`.
9. **Проверить `ErrorNode`**: сгенерировать заведомо битый C-вход, убедиться, что `errors` непуст, `ErrorNode.data.error_index` валиден, `children` `ErrorNode` **не** понижены, JSON собирается.
10. **Проверить опциональные поля с `null`**: подать JSON с `"suffix": null`, `"encoding": null`, `"value": null`, `"is_macro": null` — десериализация без ошибок.
11. **Проверить `CharLiteral` с lossy-`U+FFFD`**: `W_UNSUPPORTED_CHAR_LITERAL` + заглушка **по типу префикса** (`c_int` / `u32` / `u16`), compile-тест проходит.
12. **Проверить `PreprocessorDirective.argument`**: `""` → `include!` без аргументов; макрос → `W_PREPROCESSOR_DIRECTIVE_FALLBACK` + TODO; `null` → `E_DESERIALIZATION`.
13. **Проверить контекстную типизацию `c"..."`**: `char *s = "..."` → `.as_ptr()`; `char s[] = "..."` → `*b"...\0"`; `fputs("...")` → `c"...".as_ptr()`; compile-тесты проходят.
14. **Проверить FFI panic safety**: подать вход, вызывающий панику, → `E_INTERNAL_PANIC`, процесс-хост не падает (`tests/ffi_panic_safety.rs`).
15. **Проверить парность памяти FFI**: `rust_generator_generate` / `rust_generator_free_string`; valgrind/ASan на стороне C-вызывающего.
16. **Проверить контракт совместимости**: `version` JSON (`"1.0"`) должен совпадать с ожиданием; при мажорном расхождении — `E_UNSUPPORTED_AST_VERSION`.
17. **Проверить N×M-готовность**: `mock_parser_compat` (синтетические AST JSON, не от `c-parser`) проходит; `docs/ast-compatibility.md` актуален.

---

## 10. Ссылки

- `docs/ast-schema.json` — нормативная JSON-схема AST v1.0 (единый протокол N×M).
- `docs/architecture.md` `rust-generator` — pipeline, двухэтапная десериализация, `mapping/sources/<lang>`, IR, emitter.
- `docs/codegen-map.md` — таблица `kind → Rust`, эвристика прототипов, контекстная типизация `c"..."`, заглушки `CharLiteral`, препроцессор.
- `docs/ast-compatibility.md` — кросс-модульный контракт, ловушки `c-parser` v1.0, forward path.
- `docs/diagnostics.md` — коды, severity, поведение, `E_INTERNAL_PANIC`, `E_C_PARSER_ERROR`.
- `docs/generator-api.md` — `GeneratorPlugin`, `SourceSupport`, конфигурация.
- `docs/integration-with-code-bridge.md` — N×M-модель, статическая/динамическая линковка.
- `examples/embed_into_rust.rs` — рабочий пример из §2.
- `tests/schema_validation.rs`, `tests/deserialization_traps.rs`, `tests/ffi_panic_safety.rs`, `tests/cli_e2e.rs`, `tests/compile_generated.rs`, `tests/mock_parser_compat.rs` — эталоны тестов.
- `docs/api.md` `c-parser` v1.2 — источник формы контракта для AST (kind/data.type, TextSlice, lossy-UTF-8).
- ТЗ `rust-generator` v1.1, §11 (FFI), §13 (mapping), §6 (конфигурация), §12 (N×M).
