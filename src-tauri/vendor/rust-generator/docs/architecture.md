# Документ архитектуры модуля `rust-generator`

**Версия документа:** 1.2  
**Статус:** Архитектурное описание для реализации  
**Связанные документы:** ТЗ на `rust-generator` v1.1, архитектура `c-parser` v1.1, `docs/ast-schema.json` v1.0, `docs/api.md` `c-parser` v1.2

**История изменений:**
- **v1.2** — учтены минорные (cosmetic) рекомендации ревью v1.1: (1) в §7.4 зафиксирован осознанный выбор `U8 → 0 as u8` (Rust-идиоматично) с обоснованием в комментарии к коду; (2) в §5.5 явно указано, что `tests/fixtures/with_bom.c` с байтами `EF BB BF` — материальный артефакт, а не только концепция; (3) обновлены Приложения A и C для отражения фикстуры с BOM.
- **v1.1** — учтены замечания перекрёстного ревью к v1.0: (1) добавлен §1.3 «Гарантии со стороны `c-parser`»; (2) расширен §5.5 допущением о нормализации BOM и абсолютных `span`; (3) явно зафиксирован механизм типизированных заглушек `CharLiteral` в §6.1 и §7.4; (4) добавлен §7.5 об обязательном экранировании `PreprocessorDirective.argument` и fallback для макросов; (5) обновлён Приложение A; (6) добавлено Приложение C — Code Review checklist.
- **v1.0** — первая версия.

---

## 1. Назначение и место `rust-generator` в экосистеме `code-bridge`

`rust-generator` — самостоятельный Cargo-workspace и библиотечный крейт, реализующий генератор исходного кода Rust по JSON AST, соответствующему `docs/ast-schema.json` v1.0. Модуль является первым представителем семейства генераторов для `code-bridge` — центрального связующего модуля системы транспиляции.

В отличие от `c-parser`, который является «источником» AST, `rust-generator` является «приёмником» AST. Это зеркальное отражение архитектуры парсера, но с принципиально иным набором ключевых решений:

- **N×M-матрица совместимости.** Любой парсер × любой совместимый генератор работает через единый JSON-контракт.
- **Source-specific lowering.** Логика понижения AST в Rust изолирована в `mapping/sources/<lang>/`; для C — `mapping/sources/c/`.
- **Общий тонкий IR.** Между source-specific lowering и emitter находится Rust-ориентированный IR, не зависящий от исходного языка.
- **Source-agnostic emitter.** Эмиттер Rust ничего не знает о том, из какого языка пришёл AST. Это ключевое разделение ответственности, обеспечивающее расширяемость до `cpp-parser`, `python-parser` и др.

`code-bridge` не должен зависеть от внутренних типов `rust-generator` — `AstJson`, `Node`, `Ir`, `GeneratorConfig`. Контракт интеграции ограничен:

1. публичным трейтом `GeneratorPlugin` при статической линковке;
2. JSON-схемой AST v1.0 при обмене через JSON;
3. опциональным FFI-слоем `rust-generator-ffi`, где граница обмена — исключительно JSON-строки.

### 1.1. Контекстная диаграмма

```mermaid
flowchart TB
    CB["code-bridge\n(центральный модуль транспиляции)"]
    PARSERS["Парсеры: c-parser,\ncpp-parser, python-parser"]
    GEN["rust-generator\n(библиотечный крейт)"]
    FFI["rust-generator-ffi\n(опциональный cdylib, JSON-only)"]
    CLI["rust-generator-cli\n(автономный CLI)"]
    JSON["AST JSON v1.0\n(ast-schema.json)"]
    RUST["Rust source"]

    PARSERS -->|"AST JSON"| CB
    CB -->|"статическая линковка:\nGeneratorPlugin"| GEN
    CB -->|"опционально:\nдинамическая загрузка"| FFI
    FFI --> GEN
    CLI --> GEN
    CB -->|"AST JSON"| GEN
    GEN --> RUST
```

### 1.2. Границы ответственности

Модуль выполняет только понижение AST в Rust-код и эмиссию. В зону ответственности не входят:

- разработка `code-bridge`;
- изменения `c-parser` или любого парсера;
- UI;
- адаптеры stdlib/POSIX/WinAPI/CUDA (только трейт `SymbolAdapter`, без реализаций в MVP);
- межфайловый анализ;
- обязательный «толстый» IR;
- полноценный C-препроцессор;
- семантический анализ C уровня промышленного компилятора;
- полный `minimal unsafe`-режим (только `strict` в MVP);
- поддержка парсеров, отличных от `c-parser`, в MVP;
- компиляция сгенерированного Rust в рамках самого генератора (compile-тесты выполняются в CI, не в runtime).

### 1.3. Гарантии со стороны `c-parser`

Генератор полагается на следующие гарантии парсера и **не выполняет** их повторную проверку (за исключением defense-in-depth там, где это явно указано):

| Гарантия | Кто отвечает | Что делает генератор |
|---|---|---|
| UTF-8 BOM поглощён лексером; `span.start` первого токена = `0`, `source_length` — длина нормализованного буфера | `c-parser` §5.2 | Принимает `span` как абсолютные байтовые смещения; не корректирует BOM; полагается на согласованность `span.end <= source_length` (проверяется в `input/` как defense-in-depth) |
| `children[]` и `root` — 0-based индексы в `nodes[]` (для v1.0); для future-парсеров с opaque `NodeId` — маппинг на стороне генератора | `c-parser` v1.0 / схема | Строит `HashMap<NodeId, usize>` в `input/`; далее доступ только через него |
| `typedef-name` vs `identifier` разрешён парсером; `kind` `TypedefDeclaration` присутствует | `c-parser` §5.1 | Не переразрешает `typedef`; использует `kind` как есть |
| Строковые значения материализованы через `String::from_utf8_lossy`; невалидные байты заменены на `\u{FFFD}` | `c-parser` §5.2 | Трактует `\u{FFFD}` как маркер lossy-конверсии и выдаёт `W_STRING_LITERAL_LOSSY_UTF8`/`W_UNSUPPORTED_CHAR_LITERAL` |
| `ErrorNode.data.error_index` валиден и ссылается на `errors[error_index]` | `c-parser` §5.3 | Проверяет `error_index < errors.len()` в `input/`; при нарушении — `E_SCHEMA_VALIDATION` |
| `PreprocessorDirective.argument` — всегда `String`, `""` для директив без аргументов, никогда `null` | `c-parser` §5.3 | Десериализует как `String`; `null` → `E_DESERIALIZATION` |
| Согласованность `(kind, data.type)` | `c-parser` / схема | Проверяет в `input/` (defense-in-depth); при рассинхроне — `E_SCHEMA_VALIDATION` |

Гарантии зафиксированы в `docs/ast-compatibility.md` и проверяются mock-parser compatibility test. При эволюции `c-parser` (например, введении generation-счётчиков в `NodeId`) генератор не должен требовать переписывания `mapping/` или `emitter/` — только `input/`.

---

## 2. Ключевые архитектурные принципы

1. **N×M-матрица через единый JSON-контракт.** Схема `docs/ast-schema.json` — единственный формальный контракт между парсерами и генераторами. Совместимость определяется пересечением деклараций `ParserPlugin::language()` и `GeneratorPlugin::supported_sources()`. `code-bridge` матчит их по языку и версии AST.

2. **Разделение lowering и emission.** Source-specific lowering (`mapping/sources/<lang>/`) понижает AST в Rust-ориентированный IR. Emitter (`emitter/`) превращает IR в текст и **не знает** об исходном языке, `kind`, `data.type`, span-ах AST. Это ключевое решение обеспечивает расширяемость: добавление `mapping/sources/cpp/` не требует изменений в `emitter/` или `ir/`.

3. **Тонкий Rust-ориентированный IR.** IR — это не AST и не C-специфичная модель. Это минимальный набор Rust-конструкций (`IrItem`, `IrFn`, `IrType`, `IrStmt`, `IrExpr`), достаточный для генерации кода. IR не содержит `kind`, `data.type`, `span` AST; диагностические span-ы переносятся в IR как метаданные (`IrNodeMeta`) для диагностик.

4. **Двухэтапная десериализация AST.** Схема `c-parser` v1.0 имеет асимметричный `kind` vs `data.type` (`FunctionDefinition` → `FunctionDef`, и т.д.). Прямое использование `#[serde(tag = "kind")]` запрещено. Stage 1: JSON → `RawNode { kind: String, data: Option<Value> }`. Stage 2: `kind` → `NodeKind`, `data.type` → `NodeData` с учётом сокращений.

5. **Толерантность к «худым» JSON.** Все опциональные поля (`suffix`, `encoding`, `is_macro`, `Enumerator.value`, `StructDef.name`) десериализуются через `#[serde(default, deserialize_with)]`, что гарантирует `None` и при `null`, и при отсутствии ключа. Обязательные примитивы/строки объявляются с `#[serde(default)]`, чтобы «худые» JSON-ы без ключа десериализовались без `missing field`.

6. **Нормализация индексов `children`/`root`.** Значения в `children` и `root` — 0-based индексы в `nodes[]`. При использовании opaque `NodeId` (future) строится `HashMap<NodeId, usize>` на этапе `input/`. Код в `mapping/` и `emitter/` обращается к узлам только через этот маппинг.

7. **Panic safety на FFI.** Все FFI-функции обёрнуты в `std::panic::catch_unwind`. Паника не пересекает границу `extern "C"` (UB). При перехвате возвращается валидный JSON с `E_INTERNAL_PANIC`.

8. **Детерминизм.** Одинаковый AST JSON + одинаковая конфигурация → одинаковый Rust-код. Никаких `HashMap`-итераций в порядке вывода; только `Vec` и `BTreeMap` там, где нужна сортировка.

9. **Безопасность памяти и потокобезопасность.** Генератор реализует `Send + Sync`; независимые экземпляры могут работать параллельно.

10. **Схема AST версионируется.** Мажорное расхождение — `E_UNSUPPORTED_AST_VERSION`; минорное — `I_MINOR_VERSION_MISMATCH` с продолжением.

11. **Типизированные заглушки вместо «молчаливой» деградации.** Для случаев, где C-семантика невыразима (lossy `CharLiteral`, аргумент препроцессора с неразвёрнутым макросом), lowering обязан сгенерировать заглушку с **корректным Rust-типом**, соответствующим контексту (`c_int`/`u32`/`u16`/`u8` для `CharLiteral`; `// TODO` + диагностика для препроцессора). Универсальный `0` или невалидный byte literal запрещены — они дают ошибки компиляции или UB.

---

## 3. Диаграмма потоков данных (Pipeline)

```mermaid
flowchart LR
    J["AST JSON v1.x\n(&str)"]
    SV["jsonschema validation\n(draft 2020-12)"]
    D1["Stage 1: JSON → RawNode\n{ kind: String, span, children, data: Option<Value> }"]
    D2["Stage 2: kind → NodeKind\ndata.type → NodeData\n(сокращения)"]
    IDX["Index normalization\nHashMap<NodeId, usize>"]
    CHK["Compatibility check\nlanguage ∈ supported_sources()\nversion ∈ [min, max]"]
    LOW["Source-specific lowering\nmapping/sources/c/"]
    IR["Thin Rust-oriented IR\nIrModule { items: Vec<IrItem> }"]
    EMIT["Emitter (source-agnostic)\nIr → Rust text"]
    DIAG["Diagnostics collector\nE_*, W_*, I_*"]
    FMT["Optional rustfmt"]
    RES["GenerateResult\n{ status, code, diagnostics, metadata }"]

    J --> SV
    SV --> D1
    D1 --> D2
    D2 --> IDX
    IDX --> CHK
    CHK --> LOW
    LOW --> IR
    IR --> EMIT
    LOW --> DIAG
    EMIT --> DIAG
    EMIT --> FMT
    FMT --> RES
    DIAG --> RES
```

Поток данных устроен следующим образом:

1. **AST JSON (`&str`).** Входной буфер JSON, соответствующий `docs/ast-schema.json` v1.x. Владелец — вызывающая сторона; генератор не копирует строку без необходимости.
2. **jsonschema validation.** Валидация по `docs/ast-schema.json` (draft 2020-12) через `jsonschema` crate. Проверяются структура, `version`, `language`, ссылочная целостность, `span.start <= span.end <= source_length`, `ErrorNode.data.error_index < errors.len()`, согласованность `(kind, data.type)`.
3. **Stage 1 — `RawNode`.** `serde_json::from_str::<AstRaw>` даёт сырые узлы с `kind: String` и `data: Option<Value>`. На этом этапе не выполняется маппинг в `NodeKind`/`NodeData`.
4. **Stage 2 — маппинг.** `kind` → `NodeKind` (внешний enum без serde tag), `data.type` → `NodeData` (внутренний enum с `#[serde(tag = "type")]` и `rename` для сокращений). При неизвестном `kind` — `W_UNKNOWN_NODE_KIND` (если `--allow-unsupported`) или `E_UNKNOWN_NODE_KIND`.
5. **Index normalization.** Строится `HashMap<NodeId, usize>` для маппинга opaque `NodeId` в индексы массива `nodes[]`. Для `c-parser` v1.0 маппинг тождественный, но код не зашивает это предположение.
6. **Compatibility check.** `language` должен входить в `supported_sources()`; версия AST — в `[min_ast_version, max_ast_version]`. При несовпадении — `E_UNSUPPORTED_LANGUAGE`/`E_UNSUPPORTED_AST_VERSION`.
7. **Source-specific lowering.** `mapping/sources/c/` понижает AST в `IrModule`. Здесь живут все C-специфичные эвристики (прототипы, `typedef`, `c"..."`-контексты, `goto` → state machine, `switch` → `match`/`if-else`, типизированные заглушки `CharLiteral`, экранирование `PreprocessorDirective.argument`).
8. **Thin IR.** `IrModule { items: Vec<IrItem> }` — Rust-ориентированный, не содержит `kind`/`data.type`/`span` AST. Содержит метаданные для диагностик.
9. **Emitter.** Source-agnostic. Принимает `IrModule` и генерирует Rust-текст с учётом конфигурации (`indent_width`, `max_width`, `visibility`, `unsafe_strategy`). Не содержит `match` по `kind` или `language`.
10. **Diagnostics.** Собираются на этапах валидации, lowering и emission. Разделяются на `Error`/`Warning`/`Info`; `errors[]` AST мапятся в `Diagnostic` с префиксом `W_C_PARSER_*`/`E_C_PARSER_*`.
11. **Optional rustfmt.** Если `formatting.run_rustfmt = true`, вызывается `rustfmt`; при отсутствии — `I_RUSTFMT_UNAVAILABLE` и graceful skip.
12. **`GenerateResult`.** Содержит `status`, `code`, `diagnostics`, `metadata`. `code` — самодостаточный Rust-исходник; диагностики отделены от кода, если не включён `--embed-diagnostics-as-comments`.

---

## 4. Роли модулей `crates/rust-generator/src/`

| Модуль | Роль | Ключевые решения |
|---|---|---|
| `lib.rs` | Публичное API крейта | `GeneratorPlugin`, `GenerateInput`, `GenerateResult`, `GeneratorConfig`, `SourceSupport`, `create_generator`, `generate`, `validate_ast_json`; реэкспорт ключевых типов. |
| `input/` | Валидация и нормализация входа | `jsonschema`-валидация по `docs/ast-schema.json`; `AstJson`; `HashMap<NodeId, usize>`; проверка `(kind, data.type)`; `AstInfo`. |
| `ast/` | Модель входного AST | `Node { kind, span, children, data }`; `NodeKind` (внешний enum без serde tag); `NodeData` (внутренний enum с `#[serde(tag = "type")]` и `rename`); `deser.rs` — двухэтапный десериализатор; `RawNode`. |
| `mapping/` | Понижение AST → IR | `sources/mod.rs` — трейт `SourceLowering`; `sources/c/` — C-lowering; `ir/` — Rust-ориентированный IR; `adapters/` — трейт `SymbolAdapter` (без реализаций в MVP). |
| `emitter/` | Генерация Rust-текста | Source-agnostic. Принимает `IrModule`, выдаёт `String`. Индентация, скобки, `max_width`, Rust-ключевые слова (suffix), контекстная генерация `c"..."` по `IrStringLiteral.context`, типизированные заглушки `CharLiteral` по `IrCharLiteral.prefix`, `unsafe`-блоки, `extern "C"`, `#[repr(C)]`. Streaming через `generate_to_writer`. |
| `diagnostics/` | Диагностики | `Diagnostic { severity, code, message, span, node_kind, hint }`; стабильные коды; `Diagnostics` коллектор с `max_diagnostics`. |
| `config/` | Конфигурация | `GeneratorConfig` с `target`, `behavior`, `diagnostics`, `formatting`, `naming`; парсинг TOML; приоритет CLI > env > TOML > defaults. |
| `error.rs` | Ошибки | `GenerateError`, `LoweringError`, `ValidationError`; разделение fatal `Err` и нефатальных диагностик. |

Дополнительно:

- `crates/rust-generator-cli` — CLI-обёртка `generate`, `validate`, `describe`; коды возврата `0/1/2/3/4`; `--json`.
- `crates/rust-generator-ffi` — опциональный `cdylib`; граница только JSON-строки через указатель + длина; `catch_unwind`; освобождение через `CString::into_raw`/`CString::from_raw`.

---

## 5. Модель входного AST и двухэтапная десериализация

### 5.1. Эталонная модель

```rust
pub struct AstJson {
    pub version: String,
    pub language: String,
    pub source_length: usize,
    pub root: u32,
    pub nodes: Vec<Node>,
    pub errors: Vec<ParseError>,
    /// Маппинг opaque NodeId → индекс в nodes[]. Для c-parser v1.0 — тождественный.
    #[serde(skip)]
    pub node_index: HashMap<u32, usize>,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub kind: NodeKind,
    pub span: Span,
    pub children: Vec<u32>,
    pub data: Option<NodeData>,
}
```

`NodeKind` — внешний enum **без** `serde(tag)`. `NodeData` — внутренний enum с `#[serde(tag = "type")]` и `rename` для сокращений (`FunctionDef`, `VariableDecl`, `ParameterDecl`, `TypedefDecl`, `StructDef`, `UnionDef`, `EnumDef`).

### 5.2. Почему двухэтапная десериализация обязательна

Схема `c-parser` v1.0 асимметрична: `kind` — структурный тип узла, `data.type` — дискриминатор payload. Они не всегда совпадают. Прямое `#[serde(tag = "kind")]` на `Node` не способно выразить эту асимметрию и привело бы к ошибкам десериализации на реальном выходе `c-parser`.

Stage 1: `RawNode { kind: String, span, children, data: Option<Value> }`.  
Stage 2: `NodeKind::from_str(&raw.kind)`, затем `serde_json::from_value::<NodeData>(v)` с учётом `data.type` и сокращений.

После Stage 2 валидатор проверяет согласованность пары `(kind, data)`:

- структурные `kind` → `data == None`;
- `FunctionDefinition` → `data == Some(FunctionDef {..})`;
- `Preprocessor*` → `data == Some(PreprocessorDirective {..})` и `directive` соответствует суффиксу `kind`;
- и т.д.

При рассинхроне — `E_SCHEMA_VALIDATION`.

### 5.3. Толерантность опциональных полей и «худых» JSON

Все опциональные поля (`suffix`, `encoding`, `is_macro`, `Enumerator.value`, `StructDef.name`, `UnionDef.name`, `EnumDef.name`) десериализуются через `#[serde(default, deserialize_with = "deser::opt_string")]` / `deser::opt_bool`, что даёт `None` и при `null`, и при отсутствии ключа.

Обязательные примитивы/строки (`name`, `value`, `op`, `storage_class`, `directive`, `argument`) объявляются с `#[serde(default)]`, чтобы «худые» JSON-ы без ключа десериализовались без `missing field`.

`PreprocessorDirective.argument` — **всегда `String`**, `""` для директив без аргументов; никогда `null`. Явный `null` — `E_DESERIALIZATION`.

### 5.4. Эвристика прототипов функций

Схема v1.0 не содержит `FunctionDeclaration`. Зафиксирована эвристика:

> Если узел имеет `kind: "FunctionDefinition"`, но среди его `children` отсутствует `CompoundStatement`, то `rust-generator` трактует его как **прототип** и генерирует `extern "C" { fn ...; }` (`IrItem::ExternFnDecl`).

Эвристика реализована в `mapping/sources/c/items.rs::lower_function`. Тест `prototype_heuristic` падает при появлении `FunctionDeclaration` в схеме — это точка внимания при эволюции схемы.

### 5.5. Допущения о `span`, BOM и нормализации буфера

Генератор **полагается** на нормализацию, выполненную `c-parser` (см. §1.3):

> **[ДОПУЩЕНИЕ]** `c-parser` уже нормализовал входной буфер: UTF-8 BOM поглощён лексером на раннем этапе (архитектура `c-parser` §5.2). Значения `span` в JSON — абсолютные байтовые смещения относительно **нормализованного** буфера. `source_length` в AST отражает длину нормализованного буфера. Генератор **не выполняет** самостоятельной коррекции BOM и не сдвигает `span`. Инвариант `span.end <= source_length` проверяется в `input/` как defense-in-depth; при нарушении — `E_SCHEMA_VALIDATION`.

Практическое следствие для диагностик: `Diagnostic.span` в `GenerateResult` совпадает с `span` исходного AST и пригоден для подсветки в IDE/LSP без пересчёта смещений на стороне потребителя.

**Материальная фикстура.** Тест `bom_span_contract` опирается на **реально существующий** файл `tests/fixtures/with_bom.c`, начинающийся с байтов `EF BB BF` (UTF-8 BOM) и содержащий минимальный валидный C-фрагмент (например, `int main(void) { return 0; }\n` после BOM). Фикстура коммитится в репозиторий как бинарно-точный артефакт (байты BOM явно присутствуют, не «эмулируются» строкой в тесте). Тест проверяет:

1. `c-parser` → AST: первый токен имеет `span.start = 0`, `source_length` равен длине буфера после поглощения BOM;
2. `rust-generator` → `diagnostics[].span` согласован с нормализованным буфером;
3. генератор не выполняет самостоятельной коррекции BOM (регрессия — падение `bom_span_contract`).

Дополнительно `tests/fixtures/without_bom.c` с тем же содержимым без BOM используется для сравнения: AST-структуры должны совпадать с точностью до `span`-смещений, а `span.start` первого токена в обоих случаях равен `0`.

---

## 6. Thin Rust-oriented IR

IR — центральный артефакт, разделяющий lowering и emission. IR **не содержит** `kind`, `data.type`, `span` AST. Диагностические span-ы переносятся как метаданные в `IrNodeMeta`.

### 6.1. Эталонная модель

```rust
pub struct IrModule {
    pub items: Vec<IrItem>,
}

pub enum IrItem {
    Fn(IrFn),
    ExternFnDecl(IrFnDecl),
    Struct(IrStruct),
    Union(IrUnion),
    Enum(IrEnum),
    TypeAlias(IrTypeAlias),
    Static(IrStatic),
    ExternBlock(IrExternBlock),
    Use(IrUse),
    Comment(String),
}

pub struct IrFn {
    pub name: String,
    pub is_unsafe: bool,
    pub abi: Option<&'static str>,
    pub visibility: Visibility,
    pub params: Vec<IrParam>,
    pub ret: IrType,
    pub body: IrBlock,
    pub meta: IrNodeMeta,
}

pub enum IrType {
    CInt, CChar, CLong, /* ... */
    Pointer { mutability: Mutability, pointee: Box<IrType> },
    Array { elem: Box<IrType>, len: usize },
    FnPointer { abi: &'static str, args: Vec<IrType>, ret: Box<IrType> },
    Named(String),
    // ...
}

pub enum IrStmt { /* Block, If, While, For, Match, Return, Break, Continue, Expr, Let, ... */ }
pub enum IrExpr {
    Literal(IrLiteral),
    Ident(String),
    Binary { op: IrBinOp, lhs: Box<IrExpr>, rhs: Box<IrExpr> },
    Unary { op: IrUnOp, operand: Box<IrExpr> },
    Call { callee: Box<IrExpr>, args: Vec<IrExpr> },
    Index { base: Box<IrExpr>, index: Box<IrExpr> },
    Member { base: Box<IrExpr>, field: String, deref: bool },
    Cast { expr: Box<IrExpr>, to: IrType },
    // ...
}

/// Литерал с явным контекстом и префиксом исходного C-литерала.
/// Emitter применяет приведение по этим полям, не анализируя AST.
pub enum IrLiteral {
    Int { value: String, suffix: Option<String> },
    Float { value: String, suffix: Option<String> },
    String(IrStringLiteral),
    Char(IrCharLiteral),
    Bool(bool),
}

pub struct IrStringLiteral {
    pub value: String,
    pub context: StringContext, // Pointer | Array | CStr | Unknown
}

pub struct IrCharLiteral {
    pub value: String,
    /// Префикс исходного C-литерала: None (narrow), 'L', 'u', 'U', 'u8'.
    /// Определяет тип Rust-приведения и тип заглушки при lossy.
    pub prefix: CharPrefix,
    /// Признак lossy-конверсии: '\u{FFFD}' в value или multi-byte для narrow.
    pub lossy: bool,
}

#[derive(Clone, Copy)]
pub enum CharPrefix { Narrow, L, U, U16, U8 }

pub struct IrNodeMeta {
    pub ast_span: Span,
    pub ast_kind: &'static str, // для диагностик, не для emission-логики
}
```

### 6.2. Свойства IR

1. **Rust-ориентированность.** IR содержит конструкции, которые эмиттер умеет выразить напрямую: `IrFn`, `IrType`, `IrStmt`, `IrExpr`. Нет C-специфичных узлов.
2. **Source-agnostic.** IR не знает, из C, C++ или Python пришёл AST. `IrNodeMeta` содержит `ast_span`/`ast_kind` только для диагностик.
3. **Контекстная типизация строк.** `IrStringLiteral.context: StringContext` проставляется lowering; emitter только применяет (`Pointer` → `.as_ptr()`, `Array` → `*b"..."`, `CStr` → `c"..."`, `Unknown` → `c"..."` + `I_STRING_CONTEXT_ASSUMED`).
4. **Типизированная заглушка `CharLiteral`.** `IrCharLiteral` несёт `prefix: CharPrefix` и `lossy: bool`. При `lossy == true` emitter генерирует заглушку с типом, строго соответствующим префиксу: `Narrow`/`U8` → `0 as c_int` (для `U8` — `0 as u8`), `L`/`U` → `0 as u32`, `U16` → `0 as u16`. Универсальный `0` и невалидный byte literal запрещены (см. §7.4).
5. **Минимализм.** IR не моделирует C-семантику (bitfields, designated initializers, VLA). Неподдержанное — `IrItem::Comment` + диагностика.
6. **Точка расширения «толстого» IR.** Если в будущем потребуется оптимизация или межъязыковая трансформация, `mapping/ir/` расширяется, не затрагивая `emitter/`.

---

## 7. N×M-матрица и source-specific lowering

### 7.1. Принцип N×M

`code-bridge` — оркестратор N парсеров × M генераторов. Совместимость определяется пересечением деклараций:

| Сторона | Что декларирует |
|---|---|
| Парсер | `language()` — исходный язык; версии AST, которые он порождает. |
| Генератор | `target_language()` — целевой язык; `supported_sources()` — какие исходные языки AST он принимает и в каких версиях. |
| `code-bridge` | Матчит по `language ∈ supported_sources` и пересечению версий. |

Для MVP: `c-parser` → `language: "c"`, AST `1.x`; `rust-generator` → `target_language: "rust"`, `supported_sources: [{language: "c", min: "1.0", max: None}]`. Результат: `c-parser → rust-generator` работает.

### 7.2. Структура `mapping/`

```
mapping/
├── sources/
│   ├── mod.rs          # trait SourceLowering + реестр
│   └── c/
│       ├── mod.rs
│       ├── types.rs
│       ├── items.rs
│       ├── stmt.rs
│       ├── expr.rs
│       └── preprocessor.rs
├── ir/
└── adapters/
```

```rust
pub trait SourceLowering: Send + Sync {
    fn language(&self) -> &'static str;
    fn lower(
        &self,
        ast: &AstJson,
        config: &GeneratorConfig,
        diagnostics: &mut Diagnostics,
    ) -> Result<IrModule, LoweringError>;
}
```

### 7.3. Ключевое правило

`emitter/` и `ir/` **не знают** о source language. Единственная точка, где выбирается ветка lowering, — `mapping/sources/mod.rs::select_lowering(&ast.language)`. Добавление `mapping/sources/cpp/`:

- не меняет `ir/`;
- не меняет `emitter/`;
- не меняет `lib.rs` (кроме регистрации в реестре `SourceLowering`);
- требует обновления `supported_sources()` в `GeneratorPlugin`.

Это подтверждается тестом `no_source_language_in_emitter` (статический анализ импортов) и mock-parser compatibility test.

### 7.4. `CharLiteral`: типизированные заглушки при lossy-UTF-8

**Проблема.** `c-parser` материализует строковые значения через `String::from_utf8_lossy`; невалидные байты заменяются на `\u{FFFD}`. Для `CharLiteral` это означает, что `value` может содержать `\u{FFFD}` или иметь длину > 1 байт (для narrow-литерала без wide-префикса). Слепое приведение `b'\u{FFFD}' as c_int` — синтаксическая ошибка; универсальный `0` — потеря типа и потенциальные ошибки компиляции в контексте.

**Требование.** Lowering (`mapping/sources/c/expr.rs::lower_char_literal`) **обязан**:

1. Определить `prefix: CharPrefix` по исходному C-литералу (`None` → `Narrow`, `L` → `L`, `u` → `U16`, `U` → `U`, `u8` → `U8`).
2. Определить `lossy: bool` — `true`, если `value` содержит `\u{FFFD}` или (для `Narrow`) длина в байтах > 1.
3. Сформировать `IrLiteral::Char(IrCharLiteral { value, prefix, lossy })`.
4. При `lossy == true` — выдать `W_UNSUPPORTED_CHAR_LITERAL` (для `\u{FFFD}` дополнительно `W_STRING_LITERAL_LOSSY_UTF8`, если применимо).

**Emitter** применяет приведение строго по `prefix` и `lossy`:

| `prefix` | `lossy = false` | `lossy = true` (заглушка) |
|---|---|---|
| `Narrow` | `b'a' as c_int` | `0 as c_int /* TODO: invalid char literal */` |
| `L` | `'a' as u32` (через `char`) | `0 as u32 /* TODO: invalid char literal */` |
| `U` | `'a' as u32` (через `char`) | `0 as u32 /* TODO: invalid char literal */` |
| `U16` | `'a' as u16` (через `char`) | `0 as u16 /* TODO: invalid char literal */` |
| `U8` | `b'a' as u8` | `0 as u8 /* TODO: invalid char literal */` |

**Осознанный выбор для `U8`.** В C символьные литералы с префиксом `u8` имеют тип `char8_t` (C23) или `unsigned char`; в Rust-контексте идиоматично `u8`. Тип заглушки `0 as u8` (а не `0 as c_int`) выбран **осознанно** как более точное соответствие Rust-типу целевого выражения, снимающее лишние приведения в местах использования. Это фиксируется комментарием в коде:

```rust
// U8 (u8'...'): в C23 -> char8_t, в Rust-контексте идиоматично u8.
// Заглушка 0 as u8 (а не 0 as c_int) выбрана осознанно: целевой тип
// выражения — u8; лишнее приведение через c_int ухудшило бы читаемость
// и потенциально тип-инференс в downstream-выражениях.
```

Аналогичное обоснование продублировано в `docs/codegen-map.md` (раздел «Char literals»), чтобы решение не потерялось при ревью.

**Запрещено:** генерировать `b'\u{FFFD}' as c_int`, универсальный `0` без приведения.

**Пример:**

```rust
// C: 'a'
let c: c_int = b'a' as c_int;

// C: L'\u{FFFD}' (lossy)
// → W_UNSUPPORTED_CHAR_LITERAL
let c: u32 = 0 as u32; /* TODO: invalid char literal */

// C: u'\u{FFFD}' (lossy)
// → W_UNSUPPORTED_CHAR_LITERAL
let c: u16 = 0 as u16; /* TODO: invalid char literal */

// C: U'\u{FFFD}' (lossy)
// → W_UNSUPPORTED_CHAR_LITERAL
let c: u32 = 0 as u32; /* TODO: invalid char literal */
```

Покрытие тестами: `char_literal_lossy.rs` (snapshot для всех `prefix × lossy`), `compile_generated.rs` (фикстуры с lossy `CharLiteral` компилируются с `rustc --deny warnings`).

### 7.5. `PreprocessorDirective.argument`: экранирование и fallback

**Проблема.** `argument` — произвольная строка из исходного C-файла. Подстановка в `include!("...")` или `concat!(env!("OUT_DIR"), "/...")` без экранирования — синтаксическая ошибка Rust или инъекция кода.

**Инвариант (`mapping/sources/c/preprocessor.rs`).** Перед генерацией `include!("...")` / `concat!(...)` строка `argument` **обязана** пройти строгое экранирование для Rust-строковых литералов:

- `\` → `\\`;
- `"` → `\"`;
- `\n` → `\n`, `\r` → `\r`, `\t` → `\t`, `\0` → `\0`;
- прочие control-символы → `\u{...}`.

Функция `escape_rust_string(s: &str) -> String` — единая точка экранирования; покрыта property-тестом `proptest_escape_roundtrip`.

**Fallback для неэкранируемых конструкций.** Если после экранирования аргумент:

- содержит неразвёрнутый макрос (`#include HEADER_MACRO`, `#include <MACRO/HEADER.h>`);
- содержит множественные несвязанные кавычки или непарные `"`;
- содержит `<>`-обёртку, невозможную в `include!` без дополнительной обработки;
- содержит иные символы, делающие его невалидным аргументом `include!`/`concat!`,

то lowering **обязан** применить fallback:

1. `W_PREPROCESSOR_DIRECTIVE_FALLBACK` с указанием причины.
2. `IrItem::Comment("// TODO: cannot translate #include <argument>")`.
3. Не пытаться «угадать» раскрытие макроса — это ответственность препроцессора, а не генератора.

**Best-effort трансляция:**

| C | Rust |
|---|---|
| `#include "x.h"` | `include!("x.h")` (после экранирования) |
| `#include <x.h>` | fallback: `// TODO: system include <x.h> requires manual mapping to Rust FFI bindings` + `W_PREPROCESSOR_DIRECTIVE_FALLBACK`; `include!("…")` только через явную `GeneratorConfig::include_map` (`codegen-map.md` §3.9) |
| `#include MACRO` | fallback: `W_PREPROCESSOR_DIRECTIVE_FALLBACK` + TODO |
| `#define NAME value` | `const NAME: _ = value;` (простые) |
| `#ifdef`/`#if`/`#else`/`#endif` | `#[cfg(...)]` (простые условия) |
| `#pragma once` | `// #pragma once (ignored)` |
| прочие | `W_PREPROCESSOR_DIRECTIVE_FALLBACK` + TODO |

Функция `is_safe_include_arg(raw: &str) -> bool` — предикат допустимости прямой подстановки; при `false` — fallback. Покрыта unit-тестами и property-тестом.

---

## 8. Emitter: source-agnostic

### 8.1. Принцип разделения ответственности

Эмиттер принимает `IrModule` и выдаёт Rust-текст. Он **не содержит**:

- `match` по `NodeKind` или `data.type`;
- проверок `language` или `version` AST;
- knowledge о C-специфичных эвристиках (прототипы, `goto`, `switch`/fallthrough, `c"..."`-контексты, `CharLiteral`-префиксы, экранирование `argument`);
- обработки `ErrorNode` (это делает lowering, эмиттер получает готовый `IrItem::Comment` + диагностику);
- прямой работы с `span` AST (только через `IrNodeMeta` для диагностик).

Эмиттер содержит:

- индентацию, скобки, `max_width`;
- Rust-ключевые слова (suffix `_`);
- `unsafe`-блоки (`strict` по умолчанию);
- `extern "C"`, `#[repr(C)]`;
- импорт `core::ffi`, `core::ptr`;
- контекстную генерацию `c"..."` по `IrStringLiteral.context`;
- типизированные заглушки `CharLiteral` по `IrCharLiteral.prefix` и `lossy` (§7.4);
- литералы, escape-последовательности, numeric suffixes;
- `size_of`, casts, адресацию/разыменование;
- массивы, структурные инициализаторы;
- global/static, forward declarations, incomplete types;
- typedef chain;
- anonymous structs/unions/enums (`W_ANON_TYPE_GENERATED`).

### 8.2. Почему это критично для N×M

Если бы эмиттер знал о `kind`/`language`, добавление `cpp-parser` потребовало бы:

- добавления `match`-веток в emitter для C++-специфичных конструкций;
- дублирования логики индентации/escape/unsafe;
- риска регрессии C-генерации при изменениях под C++.

Разделение lowering/emission гарантирует: **C++ lowering** порождает тот же `IrModule`, что и C lowering, а emitter не меняется. Это и есть архитектурная основа тиражирования на `python-parser`, `rust-parser` и др.

### 8.3. Streaming writer

`generate_to_writer(input, writer)` пишет Rust-текст в `&mut dyn Write` без O(N) дополнительной памяти. Внутренне emitter использует буферизованный writer с контролем `max_width`; при превышении — перенос строки. `generate` — обёртка над `generate_to_writer` с `Vec<u8>`.

### 8.4. Postprocess

`formatting.run_rustfmt = true` → попытка `rustfmt`; при отсутствии — `I_RUSTFMT_UNAVAILABLE` и graceful skip. В CI compile-тестов `rustfmt` включён.

---

## 9. Конфигурация, диагностики, FFI

### 9.1. Конфигурация

`GeneratorConfig` содержит `target`, `behavior`, `diagnostics`, `formatting`, `naming`. Приоритет: CLI > env > TOML > defaults. Пример TOML — в ТЗ §8.

Ключевые поля:

- `behavior.allow_unsupported` (default `false`);
- `behavior.unsupported_policy` (`TodoComment` default | `CompileError` | `Skip`);
- `behavior.unsafe_strategy` (`Strict` default | `Minimal` — future);
- `behavior.overflow_strategy` (`RustDefault` default | `Wrapping` | `Checked`);
- `behavior.visibility` (`Pub` default | `Crate` | `Private`);
- `behavior.ast_errors_fail_on_error` (default `false`);
- `diagnostics.fail_on_warning` (default `false`);
- `diagnostics.max_diagnostics` (default `1000`, `0` = unlimited);
- `formatting.run_rustfmt` (default `false`);
- `naming.preserve_c_names` (default `true`);
- `naming.keyword_suffix` (default `"_"`).

### 9.2. Диагностики

`Diagnostic { severity, code, message, span, node_kind, hint }`. Коды стабильны; полный список — в ТЗ §9.1. Разделение:

- **fatal** → `Err(GenerateError)`: `E_UNSUPPORTED_AST_VERSION`, `E_UNSUPPORTED_LANGUAGE`, `E_SCHEMA_VALIDATION` (в части несовместимости);
- **нефатальные** → `diagnostics[]`: `W_UNSUPPORTED_CONSTRUCT`, `W_UNKNOWN_NODE_KIND`, `W_STRING_LITERAL_LOSSY_UTF8`, `W_UNSUPPORTED_CHAR_LITERAL`, `W_PREPROCESSOR_DIRECTIVE_FALLBACK`, `W_C_PARSER_*`, `I_*`.

Политика:

- **Библиотека:** продолжать при нефатальных `error`-диагностиках, если это не fatal incompatibility.
- **CLI:** `error` → exit code `4`; `--fail-on-warning` дополнительно триггерит `4`.

### 9.3. FFI

Surface: `rust_generator_generate`, `rust_generator_validate`, `rust_generator_describe`, `rust_generator_free_string`. Граница — только JSON и байтовые буферы; `String`, `Vec`, struct/enum не пересекают ABI.

**Panic safety.** Все FFI-функции обёрнуты в `std::panic::catch_unwind`. При перехвате возвращается валидный JSON:

```json
{
  "status": "error",
  "code": null,
  "diagnostics": [
    { "severity": "error", "code": "E_INTERNAL_PANIC",
      "message": "internal panic in rust-generator: <panic message>" }
  ],
  "metadata": {}
}
```

`config_json` парсится и применяется к `GeneratorConfig`. Нулевая длина допускается только для пустого `config_json`; null-указатели при ненулевой длине — `E_INVALID_ARGUMENT`.

---

## 10. Обоснование архитектурных решений

### 10.1. Почему Rust

- **Безопасность памяти без GC.** Ownership/borrowing исключают утечки, use-after-free и гонки данных — критично для инструмента, встраиваемого в `code-bridge` и LSP-серверы.
- **Предсказуемая производительность.** Нет пауз сборщика мусора; память освобождается детерминированно.
- **`Send + Sync`.** Независимые экземпляры генератора параллельны.
- **Безопасная граница FFI.** `CString::into_raw`/`CString::from_raw`; `catch_unwind` на границе.
- **MSRV 1.77** — из-за `c"..."` (C string literals). Проверяется в CI.

### 10.2. Почему thin IR, а не прямая генерация из AST

Прямая генерация `AST → Rust` смешала бы source-specific эвристики с emission-логикой. Это сделало бы невозможным:

- добавление нового source language без правок emitter;
- тестирование lowering отдельно от emission;
- замену emitter (например, на другой стиль кода) без правок lowering.

Thin IR — компромисс между «толстым» IR (дорого) и прямой генерацией (нерасширяемо). IR достаточно тонкий, чтобы не быть вторым AST, и достаточно выразительный, чтобы emitter был полным. `IrStringLiteral.context` и `IrCharLiteral.prefix/lossy` — примеры того, как source-specific информация проставляется lowering и используется emitter без знания о `kind`/`language`.

### 10.3. Почему двухэтапная десериализация

Схема `c-parser` v1.0 имеет асимметричный `kind` vs `data.type`. Прямое `#[serde(tag = "kind")]` невыразимо. Двухэтапная схема:

1. отделяет «сырое» чтение JSON от семантического маппинга;
2. позволяет выдавать `W_UNKNOWN_NODE_KIND` для неизвестных `kind` без падения;
3. позволяет валидировать `(kind, data.type)` после маппинга;
4. толерантна к «худым» JSON (благодаря `#[serde(default)]` на обязательных полях).

### 10.4. Почему `HashMap<NodeId, usize>`

`c-parser` v1.0 использует `NodeId = u32`, совпадающий с индексом в `nodes[]`. Но архитектура не должна зашивать это: будущие парсеры могут использовать opaque `NodeId` с поколениями. `HashMap<NodeId, usize>` на этапе `input/` делает код устойчивым к такому изменению без правок `mapping/` и `emitter/`.

### 10.5. Почему source-agnostic emitter

См. §8.2. Ключевая инвариант-формула: **`emitter/` не импортирует `ast/` и `mapping/sources/`**. Это проверяется статическим тестом `no_source_language_in_emitter`. Нарушение — архитектурная регрессия.

### 10.6. Почему `catch_unwind` на FFI

Паника в Rust, пересекающая границу `extern "C"`, — UB, приводящее к abort процесса-хоста. Для библиотеки, загружаемой в `code-bridge` или LSP-сервер, это недопустимо. `catch_unwind` + `E_INTERNAL_PANIC` гарантирует, что хост продолжит работу.

### 10.7. Почему типизированные заглушки, а не «молчаливый» `0`

Универсальный `0` в контексте `u32`/`u16`/`c_int` даёт разные типы и может привести к ошибкам компиляции при `rustc --deny warnings` (например, `0` без приведения в `let x: u32 = 0;` — ошибка inference в некоторых контекстах; в других — неявное приведение). Типизированная заглушка (`0 as u32`) сохраняет контракт типа и компилируется детерминированно. Это согласуется с требованием ТЗ §13.5 и §20 п.11. Для `U8` осознанно выбран `0 as u8` (Rust-идиоматично), с фиксацией выбора в `docs/codegen-map.md` и комментарии к коду (см. §7.4).

---

## 11. Интеграция с `code-bridge`

### 11.1. Статическая линковка — основной способ

`code-bridge` добавляет зависимость на `rust-generator`, регистрирует генератор в реестре и вызывает `generate`/`generate_to_writer`. Оболочка получает `GenerateResult` и передаёт `code` потребителю. `code-bridge` не зависит от внутренних типов `rust-generator`.

### 11.2. Динамическая загрузка — опционально

`rust-generator-ffi` собирается как `cdylib` и предоставляет `rust_generator_generate`, `rust_generator_validate`, `rust_generator_describe`, `rust_generator_free_string`. Граница обмена — только JSON-строки. `describe` даёт метаданные для матчинга (`supported_sources`); `generate` принимает AST JSON и config JSON.

### 11.3. Контракт совместимости

- Версия JSON-схемы AST — `1.x`; мажорное расхождение — `E_UNSUPPORTED_AST_VERSION`.
- Поле `language` обязательно; для MVP — `"c"`; `language ∉ supported_sources()` — `E_UNSUPPORTED_LANGUAGE`.
- Внутренние типы `rust-generator` (`AstJson`, `Node`, `Ir`, `GeneratorConfig`) не являются частью контракта.
- `SourceSupport` — декларация совместимости; `code-bridge` использует `supported_sources()` до `generate`, генератор повторно проверяет `language ∈ supported_sources()` (defense-in-depth).
- Опциональные поля `Diagnostic` могут добавляться без нарушения обратной совместимости в пределах мажорной версии.

---

## 12. Качество и ограничения

**Производительность.** Цель — генерация Rust из AST JSON, полученного из C-файла 1 МБ, не более чем за 200 мс на современном CPU без `rustfmt`; память — не более 20× размера входного JSON. Streaming `generate_to_writer` не требует O(N) дополнительной памяти.

**Надёжность.** Генератор не падает на невалидном JSON, неизвестных `kind`, битых `children`, out-of-range `error_index`, lossy-UTF-8, lossy-`CharLiteral`, аргументах препроцессора с макросами. Все такие случаи — диагностики и типизированные заглушки, а не panic. FFI защищён `catch_unwind`.

**Детерминизм.** Одинаковый вход + конфигурация → одинаковый выход. Никаких `HashMap`-итераций в порядке вывода; `Vec` и `BTreeMap` там, где нужна сортировка.

**Ограничения MVP.** Bitfields, designated initializers, attributes, inline asm, VLA, variadic definitions, полноценный препроцессор — вне scope. `Preprocessor*` — best-effort с обязательным экранированием и fallback для макросов. `goto` — state machine для структурированных случаев, partial для сложных. `unsafe_strategy = Minimal` — future. `CharLiteral` с lossy-UTF-8 — типизированная заглушка, а не восстановление исходного байта (невозможно после `from_utf8_lossy`).

**Расширяемость.** Именование `rust-generator`, `mapping/sources/<lang>/`, общий `ir/`, общий `emitter/`, `SourceSupport`, версионируемая схема — позволяют без пересмотра архитектуры добавить `mapping/sources/cpp/`, `mapping/sources/python/` и др.

---

## 13. Итог

Архитектура `rust-generator` строится вокруг трёх ключевых решений: **N×M-матрица совместимости** через единый JSON-контракт и `SourceSupport`, **thin Rust-oriented IR** как граница между lowering и emission, **source-agnostic emitter**, не знающий об исходном языке. Эти решения соответствуют ТЗ v1.1 и архитектуре `c-parser` v1.1, обеспечивают тиражирование на другие парсеры и генераторы без пересмотра ключевых решений и оставляют модуль самостоятельным Cargo-workspace с опциональным JSON-only FFI и `catch_unwind` на границе.

Гарантии со стороны `c-parser` (§1.3) и допущения о `span`/BOM (§5.5) зафиксированы как явный контракт. Типизированные заглушки `CharLiteral` (§7.4, с осознанным выбором `0 as u8` для `U8`) и обязательное экранирование `PreprocessorDirective.argument` с fallback для макросов (§7.5) закрывают edge-кейсы, критичные для компилируемости выходного кода. Материальная фикстура `tests/fixtures/with_bom.c` (§5.5) делает контракт `bom_span_contract` проверяемым, а не декларативным.

---

## Приложение A. Чек-лист архитектурных инвариантов

Проверяется в CI (тесты + статический анализ):

1. `emitter/` не импортирует `ast/` и `mapping/sources/` (`no_source_language_in_emitter`).
2. `ir/` не содержит `kind`, `data.type`, `language`, `version` AST.
3. `mapping/sources/mod.rs` — единственная точка выбора ветки lowering.
4. Все FFI-функции обёрнуты в `catch_unwind` (`ffi_panic_safety`).
5. Двухэтапная десериализация используется; прямого `#[serde(tag = "kind")]` на `Node` нет.
6. Опциональные поля десериализуются через `#[serde(default, deserialize_with)]`; обязательные — с `#[serde(default)]`.
7. `PreprocessorDirective.argument` — `String`, не `Option<String>`; явный `null` → `E_DESERIALIZATION`.
8. `ErrorNode.children` не понижаются (`error_node_children_not_lowered`).
9. `supported_sources()` повторно проверяется в `generate` (defense-in-depth).
10. `HashMap<NodeId, usize>` строится в `input/`; `mapping/` и `emitter/` не индексируют `nodes[]` напрямую по `NodeId`.
11. Детерминизм: снапшот-тесты стабильны при повторных прогонах.
12. Mock-parser compatibility test проходит; `supported_sources_declares_only_c` для MVP.
13. **`CharLiteral` с lossy-UTF-8 генерирует типизированную заглушку** (`0 as c_int` / `0 as u32` / `0 as u16` / `0 as u8`) **по префиксу**, а не универсальный `0` и не невалидный byte literal (`char_literal_lossy.rs`, `compile_generated.rs`).
14. **Аргументы `PreprocessorDirective` проходят `escape_rust_string` перед вставкой в `include!`/`concat!`**; аргументы с неразвёрнутыми макросами → fallback + `W_PREPROCESSOR_DIRECTIVE_FALLBACK` (`preprocessor_escape.rs`, `preprocessor_fallback.rs`).
15. **`span` принимаются как абсолютные байтовые смещения нормализованного буфера**; генератор не корректирует BOM; `bom_span_contract` проходит на **материальной фикстуре** `tests/fixtures/with_bom.c` (байты `EF BB BF` в начале файла, закоммичены как бинарно-точный артефакт). Рядом — `tests/fixtures/without_bom.c` для сравнения AST-структур.
16. **`U8`-заглушка `0 as u8`** — осознанный выбор, зафиксированный комментарием в `mapping/sources/c/expr.rs` и в `docs/codegen-map.md`.

## Приложение B. Точки расширения

| Точка | Файл | Действие при расширении |
|---|---|---|
| Новый source language | `mapping/sources/<lang>/` | Реализовать `SourceLowering`, зарегистрировать в реестре, добавить `SourceSupport`. |
| «Толстый» IR | `mapping/ir/` | Расширить `IrModule`/`IrItem`; emitter обновляется только при необходимости новых Rust-конструкций. |
| `SymbolAdapter` | `mapping/adapters/` | Реализовать трейт; lowering использует адаптер для резолвинга внешних символов. |
| Overflow strategy | `config/` + `mapping/` | Добавить вариант в `OverflowStrategy`; lowering учитывает при понижении арифметики. |
| Unsafe strategy | `config/` + `emitter/` | Добавить `Minimal`; emitter варьирует обёртку `unsafe`-блоков. |
| `Preprocessor*` | `mapping/sources/c/preprocessor.rs` | Расширить best-effort-трансляцию; fallback-политика — в `Diagnostics`. |
| Новый генератор | отдельный workspace | Реализовать `GeneratorPlugin`; `code-bridge` матчит по `supported_sources()`. |

## Приложение C. Чек-лист Code Review

Используется при приёмке PR от команды Middle+:

- [ ] В `ast/deser.rs` нет `#[serde(tag = "kind")]` на уровне `Node`.
- [ ] В `input/` строится `HashMap<NodeId, usize>`, и далее по коду доступ к узлам идёт только через него.
- [ ] В `mapping/sources/c/items.rs` реализована эвристика прототипов (отсутствие `CompoundStatement` → `ExternFnDecl`).
- [ ] В `mapping/sources/c/expr.rs` обработка `ErrorNode` **не** рекурсивно обходит `children`, а только читает `error_index`.
- [ ] В `emitter/` нет импортов из `ast::NodeKind` или `mapping::sources::c::`.
- [ ] Все функции в `rust-generator-ffi` обёрнуты в `ffi_wrap_json` с `catch_unwind`.
- [ ] Тест `deserialization_traps.rs` покрывает случай `"argument": null` для препроцессора (должен давать `E_DESERIALIZATION`).
- [ ] `IrCharLiteral` содержит `prefix: CharPrefix` и `lossy: bool`; emitter применяет приведение строго по ним (§7.4).
- [ ] Для `U8` в `mapping/sources/c/expr.rs` присутствует комментарий с обоснованием `0 as u8`; то же — в `docs/codegen-map.md` (§7.4).
- [ ] `mapping/sources/c/preprocessor.rs` использует `escape_rust_string` перед `include!`/`concat!`; `is_safe_include_arg` определяет fallback (§7.5).
- [ ] `tests/char_literal_lossy.rs` покрывает все комбинации `prefix × lossy`; `tests/compile_generated.rs` компилирует фикстуры с lossy `CharLiteral` с `rustc --deny warnings`.
- [ ] В репозитории присутствует **материальная** фикстура `tests/fixtures/with_bom.c` с байтами `EF BB BF` в начале; `tests/bom_span_contract.rs` подтверждает, что `span` из AST согласован с нормализованным буфером и генератор не корректирует BOM. Рядом — `tests/fixtures/without_bom.c`.
- [ ] `tests/preprocessor_escape.rs` и `tests/preprocessor_fallback.rs` покрывают экранирование и fallback для макросов.
- [ ] `tests/ffi_panic_safety.rs` подтверждает, что паника не пересекает границу `extern "C"`.
- [ ] `tests/mock_parser_compat.rs` проходит; `supported_sources_declares_only_c` подтверждает MVP-скоуп.
