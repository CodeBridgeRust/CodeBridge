# Карта маппинга AST → Rust

**Версия документа:** 1.2
**Статус:** живой документ (обновляется вместе с кодом)
**Применимо к:** `rust-generator` `0.1.0`
**Source-языки в документе:** `c` (MVP); заголовки `cpp`/`python`/`rust` зарезервированы.
**Целевой язык:** `rust` (`Edition2021`/`Edition2024`, MSRV `1.77`).
**Связанные документы:** ТЗ `rust-generator` v1.1 (§13, §14, §17); `docs/ast-schema.json` v1.0; `docs/ast-compatibility.md`; `parser-algorithm.md` v1.2.

**История изменений:**

- **v1.2** — учтены замечания ревью `Approved with mandatory revisions`:
  1. §3.3 `VariableDeclaration`: уточнено, что `const` — квалификатор типа, а не `storage_class`; обработка через `IrType::Const` (п. 1.1).
  2. §3.9 `PreprocessorInclude`: `<>`-заголовки по умолчанию `W_PREPROCESSOR_DIRECTIVE_FALLBACK`, а не `include!(concat!(env!("OUT_DIR"), …))` (п. 1.2).
  3. §3.7 `CallExpr`: `is_macro == Some(true)` → немедленный `W_UNSUPPORTED_CONSTRUCT` + `// TODO: macro invocation` (п. 2.1).
  4. §3.6 `GotoStatement`: `__state` и `loop` инкапсулированы **внутри** `IrFn.body`, не на уровне `IrModule` (п. 2.2).
  5. §3.4 `Enumerator`: добавлено требование локального состояния `last_enum_value` (п. 2.3).
  6. §3.7 `SizeofExpr`: добавлено условие для `FunctionType`/функционального типа (п. 2.4).
  7. §3.5.1 `TypeSpecifier`: уточнён `void` в return-позиции (эмиттер опускает `-> ()`) (п. 4).
  8. §3.7 `CastExpr`: уточнены касты указателя на функцию — `partial`, `unsafe`, `W_UNSUPPORTED_CONSTRUCT` (п. 4).
  9. §3.13: `U'a'` явно через `'a' as u32` (п. 4).
  10. §4: добавлены тест-кейсы из ревью.
- **v1.1** — первая версия документа; сводная таблица покрытия; шаблоны для будущих языков.
- **v1.0** — начальная таблица из ТЗ §17.

---

## 0. Назначение и правила ведения

Документ фиксирует **единственный согласованный контракт** маппинга `AST JSON → Rust` для `language: "c"` и является источником истины для:

- реализации `mapping/sources/c/*`;
- IR-схемы (`mapping/ir/`);
- snapshot/compile-тестов;
- `rust-generator-cli describe` (секция `supported_kinds`, embed через `include_str!`).

**Правила ведения:**

1. Каждая запись обязана иметь: `Status`, `Input`, `IR`, `Rust`, `Условия`, `Тесты`.
2. Изменение маппинга без обновления этого документа и snapshot-тестов — блокирующий CI-дефект.
3. Новые конструкции добавляются в §3.x, не «дописываются» в конец §3. При расширении языка — новый раздел §5+.
4. `Status` — строгий enum: `support` | `partial` | `unsupported` | `future`.
5. `Input` всегда явно указывает `kind` и (если есть payload) `data.type`. Несовпадение — `E_SCHEMA_VALIDATION` (см. §5.5 ТЗ).

**Легенда статусов:**

| Status | Значение |
|---|---|
| `support` | Полная трансляция, compile-тест проходит, warning только при известных ограничениях. |
| `partial` | Трансляция с ограничениями; часть форм → TODO/`unsupported`; compile-тест проходит для подмножества. |
| `unsupported` | В MVP не реализовано; `W_UNSUPPORTED_CONSTRUCT` + TODO. |
| `future` | Вне MVP; зарезервировано в архитектуре. |

**Общие IR-инварианты (применимы ко всем записям):**

- `emitter/` работает только с `Ir*`; знания о source-языке в `emitter/` нет.
- `IrType` нормализует C-типы в Rust-типы (`CInt`, `CChar`, `Pointer`, `Array`, `FnPointer`, `Void`, `Named`, `Opaque`).
- `unsafe` строго локализован: lowering помечает `IrFn.is_unsafe`, `IrExpr::Deref`/`IrExpr::PtrArith` рождают `unsafe`-блок; эмиттер не разворачивает `unsafe` эвристически.
- Любая диагностика содержит `node_kind` и `span`; `W_C_PARSER_ERROR`/`E_C_PARSER_ERROR` — из `errors[]` (см. §13.17 ТЗ).
- `IrStringLiteral { value, context: StringContext }` — контекст проставляет lowering, эмиттер только применяет (`Pointer`/`Array`/`CStr`/`Unknown`).

---

## 1. Сводная таблица покрытия MVP

| Раздел | Кол-во `kind` | `support` | `partial` | `unsupported` |
|---|---|---|---|---|
| §3.1 Top-level / TU | 1 | 1 | 0 | 0 |
| §3.2 Functions | 1 (`FunctionDefinition` в двух режимах) | 2 режима | 0 | 0 |
| §3.3 Declarations | 3 | 2 | 1 (`VariableDeclaration`) | 0 |
| §3.4 Aggregates | 4 | 3 | 1 (`EnumDeclaration`) | 0 |
| §3.5 Types | 4 | 3 | 1 (`ArrayType`) | 0 |
| §3.6 Statements | 17 | 16 | 1 (`LabelStatement`) | 0 |
| §3.7 Expressions | 13 | 11 | 1 (`CastExpr`) | 1 (`SizeofExpr` VLA/функция) |
| §3.8 Literals | 4 | 4 | 0 | 0 |
| §3.9 Preprocessor | 13 | 0 | 13 (best-effort) | 0 |
| §3.10 ErrorNode | 1 | 1 | 0 | 0 |
| **Итого `kind` в MVP** | **61** | **~44** | **~16** | **~1** |

> `unsupported`-конструкции, отсутствующие в схеме v1.0 (bitfields, designated initializers, attributes, inline asm, comments), перечислены в §3.11 как «вне scope MVP» и не входят в `kind`-enum.

---

## 3. Маппинг для `language: "c"` (MVP)

### 3.1. TranslationUnit

#### `TranslationUnit`

- **Status:** `support`
- **Input:** `kind: "TranslationUnit"`, `data: null` (структурный), `children: [NodeId; N]`.
- **IR:** `Ir::Module(IrModule { items: Vec<IrItem> })`; порядок `items` = порядок `children`.
- **Rust:** последовательность top-level items в одном модуле (`mod` не генерируется — контракт «самодостаточный исходник», §6.1 ТЗ).
- **Условия:** порядок узлов стабилен; корневой `children` обходится без переупорядочивания. `TranslationUnit.root` обязан совпадать с `ast.root` (§5.1 ТЗ), иначе `E_SCHEMA_VALIDATION`.
- **Тесты:** snapshot `tu_order_stable`; compile `empty_tu` (`children: []` → пустой файл).

---

### 3.2. Functions

#### `FunctionDefinition` — полное определение (эвристика: есть `CompoundStatement`)

- **Status:** `support`
- **Input:** `kind: "FunctionDefinition"`, `data.type: "FunctionDef"`, `{ name: String, storage_class: String }` (`"" | "extern" | "static" | "inline"`). Признак определения: среди `children` есть `kind == "CompoundStatement"` (ТЗ §5.7).
- **IR:** `IrItem::Fn(IrFn { is_unsafe: true, abi: Some("C"), visibility, params, ret, body })`.
- **Rust:**
  ```rust
  pub unsafe extern "C" fn name(
      p0: T0, p1: T1, /* ... */
  ) -> R {
      /* тело */
  }
  ```
  - `visibility` из `GeneratorConfig.behavior.visibility` (default `Pub`).
  - **`-> R` опускается при `ret == IrType::Void`.** Эмиттер **не** печатает `-> ()` для void-функций (соответствует идиоматике Rust и исключает `unused_parens`-warning в strict-режиме).
  - `storage_class == "static"` → `pub(crate)` (или `private` при `visibility == Private`), без `extern`.
- **Условия:**
  - Всегда `unsafe extern "C"` в `unsafe_strategy = Strict`; `Minimal` — future (см. §11 ТЗ).
  - `storage_class == "extern"` не меняет ABI (уже `extern "C"`).
  - `storage_class == "inline"` — lowering игнорирует (info-диагностика не выдаётся); `#[inline]` в MVP не эмитится — Rust-код компилируется и без него.
  - Variadic-определения → `W_VARIADIC_DEFINITION_UNSUPPORTED` + TODO (§3.7 `CallExpr`).
- **Тесты:** snapshot `fn_simple`, `fn_void` (проверка отсутствия `-> ()`), `fn_static`; compile `cargo_deny_warnings_fn`.

#### `FunctionDefinition` — прототип (эвристика: нет `CompoundStatement`)

- **Status:** `support`
- **Input:** `kind: "FunctionDefinition"`, `data.type: "FunctionDef"`, `children` не содержит `CompoundStatement`.
- **IR:** `IrItem::ExternFnDecl(IrFnDecl { abi: "C", name, params, ret })`.
- **Rust:**
  ```rust
  extern "C" {
      pub fn name(p0: T0, p1: T1) -> R;
  }
  ```
  - Для `ret == IrType::Void` — `pub fn name(...);` без `-> ()`.
- **Условия:**
  - Эвристика зафиксирована в ТЗ §5.7. При появлении `FunctionDeclaration` в схеме — тест `prototype_heuristic` обязан упасть (напоминание пересмотреть эвристику).
  - Прототип без `storage_class`/`extern` всё равно `extern "C"`.
- **Тесты:** snapshot `proto_simple`, `proto_void`; тест-тревога `prototype_heuristic` (на будущее).

---

### 3.3. Declarations

#### `ParameterDeclaration`

- **Status:** `support`
- **Input:** `kind: "ParameterDeclaration"`, `data.type: "ParameterDecl"`, `{ name: String }`. Тип извлекается из `children` (см. §3.5).
- **IR:** `IrParam { name: String, ty: IrType }`.
- **Rust:** `name: T` в списке параметров. Для указателей/массивов — параметры, а не тип возврата.
- **Условия:** `name == ""` (безымянный) → `arg0`, `arg1`, … с `W_ANON_TYPE_GENERATED` (info) при необходимости избежать коллизий; фактически — в `IrParam.name` проставляется синтетическое имя.
- **Тесты:** snapshot `param_named`, `param_unnamed`.

#### `VariableDeclaration`

- **Status:** `partial`
- **Input:** `kind: "VariableDeclaration"`, `data.type: "VariableDecl"`, `{ name: String, storage_class: String }`.
- **IR:** диспетчеризация по `storage_class` **и** квалификатору типа (`IrType::Const`):
  - `storage_class == ""` / `"auto"` / `"register"` и **тип без `const`** (локальная) → `IrStmt::Let { name, ty, init, mutability: Mut }`.
  - `storage_class == ""` и **тип содержит `const`** на верхнем уровне (файловая область видимости, C-семантика internal linkage):
    - если `init` — константное выражение → `IrItem::Const(IrStatic { name, ty, init })`;
    - иначе → `IrItem::Static` + `W_UNSUPPORTED_CONSTRUCT` (Rust не допускает non-const init в `const`, а `static` без `mut` с не-const init невозможен; lowering оставляет `static mut` с комментарием `// TODO: const qualifier dropped, non-const initializer`).
  - `storage_class == "static"` → `IrItem::Static(IrStatic { name, ty, init, mutability: Mut })`.
  - `storage_class == "extern"` → `IrItem::ExternBlock` с `static mut name: T;`.
- **Rust:**
  ```rust
  // storage_class == "", const qualifier, const init
  pub const NAME: T = /* init */;

  // storage_class == "", const qualifier, non-const init
  // → W_UNSUPPORTED_CONSTRUCT + комментарий
  pub static mut NAME: T = /* init */; // TODO: const qualifier dropped, non-const initializer

  // storage_class == "static"
  pub static mut NAME: T = /* init */;

  // storage_class == "extern"
  extern "C" {
      pub static mut NAME: T;
  }

  // локальная
  let mut NAME: T = /* init */;
  ```
- **Условия (важно):**
  - **`const` в C — это квалификатор типа, а не storage class.** В AST `c-parser` v1.0 `const` не попадает в `data.storage_class`; он присутствует только как часть `TypeSpecifier`-span. Если `c-parser` когда-либо начнёт возвращать `storage_class == "const"`, это трактуется как **артефакт/упрощение**, не как отдельный storage class: lowering нормализует его в `IrType::Const` на верхнем уровне типа и далее действует по правилам выше. Явное указание `storage_class == "const"` в `data` — `W_UNSUPPORTED_CONSTRUCT` + `// TODO: unexpected storage_class = const`.
  - Глобальные инициализаторы: const-выражения транслируются в `const`-контекст; вызовы функций в инициализаторе → `W_UNSUPPORTED_CONSTRUCT` + TODO (для `static mut` Rust не допускает non-const init).
  - `restrict` → `I_RESTRICT_IGNORED` (§13.8 ТЗ).
  - `const` — на уровне `IrType`, не отдельным kind.
- **Тесты:** snapshot `var_local`, `var_static`, `var_extern`, `var_const_with_const_init`, `var_const_with_nonconst_init`; compile `static_init_const`, `const_init_const`.

#### `TypedefDeclaration`

- **Status:** `support`
- **Input:** `kind: "TypedefDeclaration"`, `data.type: "TypedefDecl"`, `{ name: String }`.
- **IR:** `IrItem::TypeAlias(IrTypeAlias { name, ty })`.
- **Rust:** `pub type Name = T;`
- **Условия:**
  - Цепочки typedef: `typedef A B; typedef B C;` → две `TypeAlias`. Циклические typedef невозможны в C, но защита от рекурсии при lowering присутствует (`DepthLimit`).
  - `typedef struct S { ... } S;` — lowering создаёт `IrStruct` + `IrTypeAlias` (см. §3.4).
- **Тесты:** snapshot `typedef_simple`, `typedef_chain`.

---

### 3.4. Aggregates

#### `StructDeclaration`

- **Status:** `support`
- **Input:** `kind: "StructDeclaration"`, `data.type: "StructDef"`, `{ name: Option<String> }`. `None` — anonymous.
- **IR:** `IrItem::Struct(IrStruct { name: String, fields: Vec<IrField> })`.
- **Rust:**
  ```rust
  #[repr(C)]
  pub struct Name {
      pub f0: T0,
      pub f1: T1,
      /* ... */
  }
  ```
  - Anonymous: `W_ANON_TYPE_GENERATED` (info); имя — `AnonStructN` (детерминированный счётчик).
- **Условия:**
  - Поля — `pub` согласно `GeneratorConfig.behavior.visibility`.
  - Bitfields (`BitField` в схеме отсутствует) — `unsupported` (см. §3.11).
  - Пустая структура: `pub struct Name;` с `#[repr(C)]` недопустим — генерируется `pub struct Name { _opaque: [u8; 0] }` (info `W_ANON_TYPE_GENERATED` не нужен, это не анонимный тип).
  - Forward declaration (`struct S;`) — в схеме v1.0 отдельного `kind` нет; `incomplete type` при использовании → `W_UNSUPPORTED_CONSTRUCT` + TODO (§3.11).
- **Тесты:** snapshot `struct_simple`, `struct_anon`, `struct_empty`; compile `repr_c_layout`.

#### `UnionDeclaration`

- **Status:** `support`
- **Input:** `kind: "UnionDeclaration"`, `data.type: "UnionDef"`, `{ name: Option<String> }`.
- **IR:** `IrItem::Union(IrUnion { name, fields })`.
- **Rust:**
  ```rust
  #[repr(C)]
  pub union Name {
      pub f0: T0,
      pub f1: T1,
  }
  ```
- **Условия:** доступ к полям — только в `unsafe` (Rust); lowering не вставляет `unsafe` сам — это обязанность caller-site. Если union читается как lvalue в C, в Rust это будет `unsafe { u.f0 }` — lowering ставит `IrExpr::UnsafeAccess` вокруг доступа, эмиттер печатает блок. См. compile-тест `union_access_unsafe` (§4).
- **Тесты:** snapshot `union_simple`; compile `union_access_unsafe` (проверка, что `u.a = 5;` обёрнуто в `unsafe { … }`).

#### `EnumDeclaration`

- **Status:** `partial`
- **Input:** `kind: "EnumDeclaration"`, `data.type: "EnumDef"`, `{ name: Option<String> }`; `children` — `Enumerator`.
- **IR:** `IrItem::Enum(IrEnum { name, repr: IrType::CInt, variants })` + при необходимости `IrItem::TypeAlias`.
- **Rust (канонический случай):**
  ```rust
  pub type Name = core::ffi::c_int;
  pub const A: Name = 0;
  pub const B: Name = 1;
  /* ... */
  ```
  Для явных значений (`= 42`): `pub const A: Name = 42;`.
- **Условия:**
  - C-enum без `name` (anonymous) — генерируется `AnonEnumN` (`W_ANON_TYPE_GENERATED`).
  - Явные значения с выражениями (`= A | B`) — lowering резолвит в `const`-выражение; если резолв невозможен → `W_UNSUPPORTED_CONSTRUCT` + TODO.
  - Отрицательные значения: `c_int` допускает; для `unsigned` — `c_uint`.
  - `#[repr(C)] enum` не генерируется (семантика C-enum ≠ Rust-enum); выбор `type + const` — намеренный, зафиксирован в `docs/architecture.md`.
- **Тесты:** snapshot `enum_implicit`, `enum_explicit`, `enum_anon`; compile `enum_as_c_int`.

#### `Enumerator`

- **Status:** `support`
- **Input:** `kind: "Enumerator"`, `data.type: "Enumerator"`, `{ name: String, value: Option<String> }` (явное — `Some`, неявное — `None` или отсутствие ключа).
- **IR:** `IrEnumVariant { name, value: IrExpr }`; неявное значение — автоинкремент lowering-ом (`IrExpr::IntLit(n)`).
- **Rust:** `pub const NAME: EnumType = <value>;`
- **Условия:**
  - `value == Some(s)` — lowering парсит числовой литерал (`0x..`, `0..`, `'a'`); нечисловое выражение — `W_UNSUPPORTED_CONSTRUCT`.
  - **Lowering обязан поддерживать локальное состояние `last_enum_value` в контексте текущего `EnumDeclaration`.** Если `value == None`, используется `last_enum_value + 1`; начальное значение — `0` при входе в новый `EnumDeclaration`. После обработки варианта с явным `value == Some(s)` (резолвнутым) `last_enum_value = resolved_value`; после неявного — `last_enum_value += 1`. Состояние сбрасывается при выходе из `EnumDeclaration` и **не перетекает** между соседними enum-декларациями.
- **Тесты:** snapshot `enumerator_implicit`, `enumerator_explicit`, `enumerator_hex`, `enumerator_mixed` (явный → неявный → явный).

---

### 3.5. Types

#### `TypeSpecifier`

- **Status:** `support`
- **Input:** `kind: "TypeSpecifier"`, `data: null`; тип извлекается из span-текста (после нормализации). Lowering принимает решение по `TypeSpecifier`-span.
- **IR:** `IrType` (см. §3.5.1).
- **Rust:** таблица из §13.3 ТЗ.
- **Условия:** неизвестный `TypeSpecifier` (например, `_Atomic` в C11, если появится в span) → `W_UNSUPPORTED_CONSTRUCT`; `_Generic`/`_Atomic` — `[УТОЧНИТЬ]` (open question §22.8).

#### 3.5.1. Таблица `TypeSpecifier → IrType`

| C | `IrType` | Rust | Примечание |
|---|---|---|---|
| `int` | `CInt` | `core::ffi::c_int` | — |
| `unsigned int` | `CUnsignedInt` | `core::ffi::c_uint` | — |
| `long` | `CLong` | `core::ffi::c_long` | — |
| `unsigned long` | `CUnsignedLong` | `core::ffi::c_ulong` | — |
| `long long` | `CLongLong` | `core::ffi::c_longlong` | — |
| `unsigned long long` | `CUnsignedLongLong` | `core::ffi::c_ulonglong` | — |
| `char` | `CChar` | `core::ffi::c_char` | signedness по `target_profile` |
| `signed char` | `CSChar` | `core::ffi::c_schar` | — |
| `unsigned char` | `CUChar` | `core::ffi::c_uchar` | — |
| `float` | `CFloat` | `core::ffi::c_float` | — |
| `double` | `CDouble` | `core::ffi::c_double` | — |
| `_Bool` | `Bool` | `bool` | — |
| `size_t` | `Usize` | `usize` | — |
| `ssize_t` | `Isize` | `isize` | open question §22.7 |
| `ptrdiff_t` | `Isize` | `isize` | — |
| `void` | `Void` | `core::ffi::c_void` (в `*T`); **в return-позиции** → эмиттер **опускает** `-> R` (никакого `-> ()`) | — |
| custom (`target_profile=Custom`) | `CustomInt { bits, signed }` | `i32`/`u32`/`i64`/… | — |

#### `PointerType`

- **Status:** `support`
- **Input:** `kind: "PointerType"`, `data: null`; pointee — из `children`.
- **IR:** `IrType::Pointer { mutability, pointee: Box<IrType> }`.
- **Rust:**
  - `T*` без `const` → `*mut T`;
  - `const T*` → `*const T`;
  - `void*` → `*mut core::ffi::c_void`; `const void*` → `*const core::ffi::c_void`.
- **Условия:**
  - `volatile T*` → `*mut T`; lowering проставляет `IrType::Volatile` внутрь pointee, эмиттер выводит `read_volatile`/`write_volatile` только в `IrExpr::VolatileLoad`/`IrExpr::VolatileStore` (§13.8 ТЗ).
  - `restrict T*` → `I_RESTRICT_IGNORED` (info).
- **Тесты:** snapshot `ptr_simple`, `ptr_const`, `ptr_void`, `ptr_volatile`.

#### `ArrayType`

- **Status:** `partial`
- **Input:** `kind: "ArrayType"`, `data: null`; element — из `children`, длина — из span/`size` (по схеме v1.0 `size` не вынесен в data → извлекается lowering-ом).
- **IR:** `IrType::Array { elem: Box<IrType>, len: usize }`.
- **Rust:** `[T; N]`.
- **Условия:**
  - VLA (`int arr[n]`) — `W_UNSUPPORTED_CONSTRUCT` + TODO; `len` не константен.
  - Incomplete array `T arr[]` в параметре → `*mut T` (decay, §13.9); в поле структуры — `W_UNSUPPORTED_CONSTRUCT` (требует `[T; 0]`, но семантика иная).
- **Тесты:** snapshot `array_fixed`, `array_param_decay`; compile `array_size`.

#### `FunctionType`

- **Status:** `partial`
- **Input:** `kind: "FunctionType"`, `data: null`; возвращаемый тип и параметры — из `children`.
- **IR:** `IrType::FnPointer { abi: "C", args: Vec<IrType>, ret: Box<IrType> }`.
- **Rust:** `Option<unsafe extern "C" fn(A0, A1) -> R>`.
- **Условия:**
  - `Option<...>` — чтобы C-семантика `NULL`-указателя на функцию работала (ТЗ §13.9).
  - Вариадические function pointers — `W_VARIADIC_DEFINITION_UNSUPPORTED`; в типе — `...` не представим в Rust → `W_UNSUPPORTED_CONSTRUCT` + TODO (эмиттер генерирует `Option<unsafe extern "C" fn(...)>` в комментарии).
- **Тесты:** snapshot `fnptr_simple`, `fnptr_returns_void`.

---

### 3.6. Statements

#### `CompoundStatement`

- **Status:** `support`
- **Input:** `kind: "CompoundStatement"`, `data: null`.
- **IR:** `IrBlock { stmts: Vec<IrStmt> }`.
- **Rust:** `{ ... }`; пустой блок → `{}`.
- **Условия:** вложенные `CompoundStatement` — без изменений; shadowing C-переменных сохраняется (Rust разрешает shadowing в одном блоке).
- **Тесты:** snapshot `block_empty`, `block_nested`.

#### `IfStatement`

- **Status:** `support`
- **Input:** `kind: "IfStatement"`, `data: null`; `children` — `[cond, then, else?]`.
- **IR:** `IrStmt::If { cond: IrExpr, then: IrBlock, else_: Option<IrBlock> }`.
- **Rust:** `if cond { ... } else { ... }`.
- **Условия:** `cond` приводится lowering-ом к `bool` (C-семантика: `x != 0`); эмиттер не делает неявных приведений, кроме `IrExpr::Truthy(x)` → `(x) != 0` (helper).
- **Тесты:** snapshot `if_simple`, `if_else`, `if_no_else`.

#### `WhileStatement`

- **Status:** `support`
- **Input:** `kind: "WhileStatement"`, `data: null`; `children` — `[cond, body]`.
- **IR:** `IrStmt::While { cond: IrExpr, body: IrBlock }`.
- **Rust:** `while cond { ... }`.
- **Условия:** `cond` через `IrExpr::Truthy` (см. `IfStatement`).
- **Тесты:** snapshot `while_simple`.

#### `DoWhileStatement`

- **Status:** `support`
- **Input:** `kind: "DoWhileStatement"`, `data: null`; `children` — `[body, cond]`.
- **IR:** `IrStmt::Loop { body }` + `IrStmt::If { cond: !cond, then: break }` в конце.
- **Rust:**
  ```rust
  loop {
      { /* body */ }
      if !(cond) { break; }
  }
  ```
- **Условия:** `!` через `IrExpr::Not(Truthy(cond))`.
- **Тесты:** snapshot `do_while`.

#### `ForStatement`

- **Status:** `support`
- **Input:** `kind: "ForStatement"`, `data: null`; `children` — `[init?, cond?, step?, body]` (порядок в схеме — по `parser-algorithm.md` §4.1).
- **IR:**
  - канонический `for (i = 0; i < n; i++)` → `IrStmt::ForRange { var: Ident, from: 0, to: n }`;
  - иначе → `IrStmt::Block { init; While { cond, body + step } }`.
- **Rust (канонический):**
  ```rust
  for i in 0..n { /* body */ }
  ```
- **Rust (общий):**
  ```rust
  {
      let mut i = 0;
      while i < n {
          { /* body */ }
          i += 1;
      }
  }
  ```
- **Условия:**
  - Каноничность определяется эвристикой lowering (`docs/architecture.md`); порог — точное совпадение с шаблоном `i = <const>; i < <expr>; i++`.
  - `break`/`continue` внутри тела — см. §3.6.
- **Тесты:** snapshot `for_canonical`, `for_general`; compile `for_range_bound`.

#### `SwitchStatement` + `CaseStatement` + `DefaultStatement`

- **Status:** `support`
- **Input:** `kind: "SwitchStatement"` (`data: null`), `children` — `[expr, stmt...]`; `CaseStatement` (`data: null`), `DefaultStatement` (`data: null`) — только внутри `SwitchStatement`.
- **IR:**
  - без fallthrough → `IrStmt::Match { expr, arms: Vec<(Pattern, IrBlock)> }`;
  - с fallthrough → `IrStmt::If`-цепочка / `IrStmt::Loop + IrStmt::If(break)` (ТЗ §13.12) + `I_SWITCH_FALLTHROUGH_TRANSLATED` (info).
- **Rust (без fallthrough):**
  ```rust
  match expr {
      C1 => { /* body1 */ }
      C2 => { /* body2 */ }
      _  => { /* default */ }
  }
  ```
- **Rust (fallthrough):**
  ```rust
  let __sw = expr;
  'sw: loop {
      if __sw == C1 { { body1 }; /* fallthrough → */ }
      if __sw == C2 { { body2 }; break 'sw; }
      /* ... */
      break 'sw;
  }
  ```
- **Условия:**
  - `CaseStatement` содержит константное выражение → паттерн `const { … }` или литерал.
  - Диапазоны `case 1 ... 5:` — `W_UNSUPPORTED_CONSTRUCT` (нет `RangePattern` для констант-выражений без lowering-резолва).
  - `break` внутри `case` без fallthrough → `break 'sw` (метка); lowering проставляет метку.
  - Fallthrough-обнаружение: `CaseStatement` без `break` в конце тела → следующий `CaseStatement` достигается; эвристика lowering.
- **Тесты:** snapshot `switch_simple`, `switch_fallthrough` (проверка: генерируется именно `'sw: loop { … break 'sw; }`, а **не** вложенный `match`, который при fallthrough не скомпилируется), `switch_default`; compile `switch_fallthrough_compiles`.

#### `ReturnStatement`

- **Status:** `support`
- **Input:** `kind: "ReturnStatement"`, `data: null`; `children` — `[expr?]`.
- **IR:** `IrStmt::Return(Option<IrExpr>)`.
- **Rust:** `return expr;` / `return;`.
- **Условия:** `IrFn.ret == Void` → `return;`; иначе `IrExpr`.
- **Тесты:** snapshot `return_value`, `return_void`.

#### `BreakStatement` / `ContinueStatement`

- **Status:** `support`
- **Input:** `kind: "BreakStatement"`/`"ContinueStatement"`, `data: null`.
- **IR:** `IrStmt::Break(Option<Label>)` / `IrStmt::Continue(Option<Label>)`.
- **Rust:** `break;` / `continue;`; для labeled (switch с fallthrough) → `break 'sw;`.
- **Условия:**
  - Labeled break/continue вне `switch`/`loop` с меткой — `W_UNSUPPORTED_CONSTRUCT` (редкий C-паттерн, не в MVP).
- **Тесты:** snapshot `break_loop`, `continue_loop`.

#### `GotoStatement`

- **Status:** `support` (best-effort); `[ОТСЛЕДИТЬ]`
- **Input:** `kind: "GotoStatement"`, `data: null`; `children` — `[label-identifier]`.
- **IR:** `IrStmt::StateAssign { state_var: "__state", target: LabelId }`.
- **Rust:** state machine (§13.13 ТЗ):
  ```rust
  // внутри тела функции:
  let mut __state: u32 = 0;
  loop {
      match __state {
          0 => { /* before goto */ __state = 1; }
          1 => { /* target */ break; }
          _ => break,
      }
  }
  ```
- **Условия:**
  - **Переменная `__state` и цикл `loop` инкапсулируются внутри `IrFn.body`** (то есть в блоке соответствующей функции), а **не** на уровне `IrModule`. Генерация `__state` как `static`/модульной переменной недопустима: это сломает рекурсивные вызовы и многопоточность (каждый вызов функции должен иметь собственный `__state`).
  - Все `GotoStatement` + `LabelStatement` в функции собираются lowering-ом в один state machine; сложные goto (вне одного function-body, cross-block) → `W_UNSUPPORTED_CONSTRUCT` + TODO.
  - `I_GOTO_TRANSLATED_STATE_MACHINE` (info) — обязательна.
  - Диагностика `W_UNSUPPORTED_CONSTRUCT` при `goto` за пределы текущего `CompoundStatement`-поддерева.
  - Имена `__state` и метка `'sw` (для `switch`) — зарезервированы lowering; коллизия с пользовательскими идентификаторами исключается суффиксом `_` (Rust-ключевые слова) и `__` префиксом (зарезервированный namespace).
- **Тесты:** snapshot `goto_simple`, `goto_forward`, `goto_backward`; compile `state_machine` (в т.ч. проверка, что `__state` — локальная переменная внутри `fn`, а не `static`).

#### `LabelStatement`

- **Status:** `partial`
- **Input:** `kind: "LabelStatement"`, `data: null`; `children` — `[label-identifier, stmt]`.
- **IR:** `IrStmt::Label(LabelId)` (только в контексте `GotoStatement`); вне `goto`-контекста — игнорируется (no-op) с `W_UNSUPPORTED_CONSTRUCT` в строгом режиме.
- **Rust:** в составе state machine — `1 => { /* target */ break; }`.
- **Условия:** вне `goto`-контекста — `unsupported` (метка без `goto` не имеет смысла в Rust-коде).
- **Тесты:** snapshot `label_in_goto`.

#### `ExpressionStatement`

- **Status:** `support`
- **Input:** `kind: "ExpressionStatement"`, `data: null`; `children` — `[expr]`.
- **IR:** `IrStmt::Expr(IrExpr)`.
- **Rust:** `expr;` (при `IrExpr::Unit` — `;`).
- **Условия:** эмиттер опускает `;` для `IrExpr::Block`-подобных; lowering гарантирует корректный `IrExpr`.
- **Тесты:** snapshot `expr_stmt`.

#### `NullStatement`

- **Status:** `support`
- **Input:** `kind: "NullStatement"`, `data: null`.
- **IR:** нет (no-op).
- **Rust:** `;` (или `{}`).
- **Условия:** не генерирует кода; допустим в `for`-init/cond/step.
- **Тесты:** snapshot `null_stmt`.

---

### 3.7. Expressions

#### `Identifier`

- **Status:** `support`
- **Input:** `kind: "Identifier"`, `data.type: "Identifier"`, `{ name: String }`.
- **IR:** `IrExpr::Ident { name }` (или `IrType::Named` в type-контексте).
- **Rust:** `name` после keyword-suffixing (`preserve_c_names = true`, `keyword_suffix = "_"`).
- **Условия:**
  - Rust-keyword (`match`, `type`, `fn`, …) → `match_`, `type_`; `I_KEYWORD_RENAMED` (info).
  - Коллизии с генерируемыми именами (`__state`, `AnonStructN`) — суффикс `_c` при необходимости.
- **Тесты:** snapshot `ident_simple`, `ident_keyword`; proptest `identifier_escaping`.

#### `IntegerLiteral`

- **Status:** `support`
- **Input:** `kind: "IntegerLiteral"`, `data.type: "IntegerLiteral"`, `{ value: String, suffix: Option<String> }`.
- **IR:** `IrExpr::IntLit { value, suffix }`.
- **Rust:** `value` + маппинг суффикса:
  - `u` → `u32` (или `c_uint` при C-контексте);
  - `l` → `i64` (`c_long`);
  - `ul` → `u64`;
  - `ll` → `i64` (`c_longlong`);
  - `ull` → `u64`;
  - без суффикса → `i32`/`c_int` (в C-контексте).
- **Условия:** overflow при явном суффиксе — `W_SEMANTIC_LOSS_SIGNED_OVERFLOW` (ТЗ §13.7).
- **Тесты:** snapshot `int_dec`, `int_hex`, `int_suffix`.

#### `FloatLiteral`

- **Status:** `partial`
- **Input:** `kind: "FloatLiteral"`, `data.type: "FloatLiteral"`, `{ value: String, suffix: Option<String> }`.
- **IR:** `IrExpr::FloatLit { value, suffix }`.
- **Rust:** `value` + суффикс:
  - `f`/`F` → `f32`;
  - `l`/`L` → `f64` (`W_UNSUPPORTED_CONSTRUCT` — long double в Rust отсутствует).
- **Условия:** `l`/`L` → `f64` + `W_UNSUPPORTED_CONSTRUCT`; иначе — `f64` (дефолт C).
- **Тесты:** snapshot `float_simple`, `float_f32`, `float_long_double`.

#### `StringLiteral`

- **Status:** `support`
- **Input:** `kind: "StringLiteral"`, `data.type: "StringLiteral"`, `{ value: String, encoding: Option<String> }`.
- **IR:** `IrExpr::StringLit(IrStringLiteral { value, context: StringContext })`.
- **Rust:** таблица контекстов (§3.12):
  - `Pointer` → `c"…".as_ptr()`;
  - `Array` → `*b"…\0"`;
  - `CStr` → `c"…"`;
  - `Unknown` → `c"…"` + `I_STRING_CONTEXT_ASSUMED` (info).
- **Условия:**
  - `` (U+FFFD) в `value` → `W_STRING_LITERAL_LOSSY_UTF8`; `b"…"` запрещён (§13.4 ТЗ).
  - `encoding == Some("u8"|"u"|"U"|"L")` → аналогично, но с warning `W_UNSUPPORTED_CONSTRUCT` для не-ASCII (`u8"…"` → `c"…"` lossy).
- **Тесты:** snapshot `str_ptr_ctx`, `str_array_ctx`, `str_cstr_ctx`, `str_lossy`; compile `cstr_as_ptr`, `byte_array_lit` (проверка, что `char s[] = "hello";` → `*b"hello\0"`, а не `c"hello"`).

#### `CharLiteral`

- **Status:** `support`
- **Input:** `kind: "CharLiteral"`, `data.type: "CharLiteral"`, `{ value: String, encoding: Option<String> }`.
- **IR:** `IrExpr::CharLit { value, encoding }` + `IrExpr::Lossy { placeholder_ty }`.
- **Rust:** таблица (§3.13):
  - narrow `'a'` → `b'a' as c_int`;
  - `u8'a'` → `b'a' as u8`;
  - `L'a'` / `U'a'` → `'a' as u32`;
  - `u'a'` → `'a' as u16`.
  - lossy (`value` содержит ``, или длина narrow > 1 байт) → `W_UNSUPPORTED_CHAR_LITERAL` + заглушка по префиксу:
    - narrow → `0 as c_int`;
    - `L`/`U` → `0 as u32`;
    - `u` → `0 as u16`;
    - `u8` → `0 as u8`.
- **Условия:** `value` с экранированием `\'`, `\\`, `\n` — декодируется; `\xNN` — конвертируется.
- **Тесты:** snapshot `char_narrow`, `char_u8`, `char_wide_L`, `char_wide_u`, `char_lossy`; compile `char_placeholders`.

#### `BinaryExpr`

- **Status:** `support`
- **Input:** `kind: "BinaryExpr"`, `data.type: "BinaryExpr"`, `{ op: String }`; `children` — `[lhs, rhs]`.
- **IR:** `IrExpr::Binary { op, lhs, rhs }`.
- **Rust:** `lhs op rhs`; операторы C → Rust:
  - `+ - * / % << >> & | ^ == != < > <= >= && ||` — identity;
  - C-специфичные (`->*`, `.*`) — не в C, `unsupported`.
- **Условия:**
  - `W_SEMANTIC_LOSS_SIGNED_OVERFLOW` для `+`, `-`, `*` над signed.
  - Short-circuit `&&`/`||` — сохраняется.
  - Деление на 0 — `W_UNSUPPORTED_CONSTRUCT` не выдаётся (compile-time const-eval), runtime panic возможен — это UB C, отражается как Rust panic; документируется в `docs/architecture.md`.
- **Тесты:** snapshot `bin_add`, `bin_logic`, `bin_shift`.

#### `UnaryExpr`

- **Status:** `support`
- **Input:** `kind: "UnaryExpr"`, `data.type: "UnaryExpr"`, `{ op: String, prefix: bool }`; `children` — `[operand]`.
- **IR:** `IrExpr::Unary { op, operand, prefix }`.
- **Rust:**
  - `+ - ! ~ * & ++ --` → identity (для `*`, `&` — в `unsafe`-блоке при `unsafe_strategy = Strict`).
  - `*p` → `unsafe { *p }`;
  - `&x` → `&x` / `&mut x` (по контексту);
  - `++`/`--` (prefix/postfix) → `x += 1`/`x -= 1`; постфикс — `let __t = x; x += 1; __t` (если значение используется);
  - `volatile` load/store — `IrExpr::VolatileLoad`/`VolatileStore` (см. §13.8).
- **Условия:**
  - `*` deref — всегда `unsafe` в Strict.
  - `sizeof` — отдельный `SizeofExpr`, не `UnaryExpr`.
- **Тесты:** snapshot `unary_neg`, `unary_deref`, `unary_inc`, `unary_volatile`.

#### `AssignmentExpr`

- **Status:** `support`
- **Input:** `kind: "AssignmentExpr"`, `data.type: "AssignmentExpr"`, `{ op: String }`; `children` — `[lhs, rhs]`.
- **IR:** `IrExpr::Assign { op, lhs, rhs }`.
- **Rust:** `lhs op rhs`; для `=`, `+=`, `-=`, `*=`, `/=`, `%=`, `<<=`, `>>=`, `&=`, `|=`, `^=`.
- **Условия:** `lhs` — lvalue; lowering проверяет; иначе `E_UNSUPPORTED_LANGUAGE` (некорректный AST).
- **Тесты:** snapshot `assign_simple`, `assign_compound`.

#### `CallExpr`

- **Status:** `support`
- **Input:** `kind: "CallExpr"`, `data.type: "CallExpr"`, `{ is_macro: Option<bool> }`; `children` — `[callee, args...]`.
- **IR:** `IrExpr::Call { callee, args }` — **только при `is_macro != Some(true)`**.
- **Rust:** `callee(args…)`.
- **Условия (жёстко):**
  - **Если `is_macro == Some(true)`** — lowering **обязан немедленно**:
    1. Выдать `W_UNSUPPORTED_CONSTRUCT` (warning) с сообщением `macro invocation is not expanded in MVP`.
    2. Не генерировать `IrExpr::Call`, а сгенерировать заглушку `IrExpr::Unsupported { kind: "CallExpr", reason: "macro" }` (эмиттер печатает `// TODO: macro invocation: <callee>(...)` и `unreachable!()`-совместимую заглушку типа `IrExpr::Unsupported`).
    3. Не пытаться «раскрыть» макрос — это ответственность препроцессора.
  - `is_macro: None` — трактуется как `false` (ТЗ §4.2 `parser-algorithm.md`); генерируется обычный вызов.
  - Variadic call-site — lowering не меняет (Rust-эмиттер вызывает extern-функцию как есть; compile-тест для variadic call-site не входит в MVP).
- **Тесты:** snapshot `call_simple`, `call_is_macro_true` (проверка: `// TODO: macro invocation` + warning), `call_variadic_site`.

#### `MemberExpr`

- **Status:** `support`
- **Input:** `kind: "MemberExpr"`, `data.type: "MemberExpr"`, `{ op: "." | "->" }`; `children` — `[base, field]`.
- **IR:** `IrExpr::Field { base, field, via_ptr: bool }`.
- **Rust:**
  - `.` → `base.field` (если base — union → `unsafe { base.field }`);
  - `->` → `unsafe { (*base).field }`.
- **Условия:** `via_ptr = true` всегда `unsafe` в Strict; union-access — `unsafe`.
- **Тесты:** snapshot `member_dot`, `member_arrow`, `member_union`.

#### `IndexExpr`

- **Status:** `support`
- **Input:** `kind: "IndexExpr"`, `data.type: "IndexExpr"`; `children` — `[base, index]`.
- **IR:** `IrExpr::Index { base, index, ptr_arith: bool }`.
- **Rust:**
  - `arr[i]` (массив) → `arr[i]` (с bounds-check);
  - `p[i]` (указатель) → `unsafe { *p.add(i) }`.
- **Условия:** `ptr_arith` проставляется lowering по типу `base`; `unsafe` обязателен.
- **Тесты:** snapshot `index_array`, `index_ptr`.

#### `CastExpr`

- **Status:** `partial`
- **Input:** `kind: "CastExpr"`, `data.type: "CastExpr"`; `children` — `[expr, type]`.
- **IR:** `IrExpr::Cast { expr, to: IrType }`.
- **Rust:** `expr as T`.
- **Условия:**
  - Числовые/указательные касты — `support`.
  - Касты указатель↔целое — `expr as usize` / `usize as *mut T`; `W_UNSUPPORTED_CONSTRUCT` если `target_profile` не позволяет (не MVP-путь).
  - **Касты указателя на функцию** (`(void(*)())ptr` и т.п.): Rust не поддерживает прямой `as`-каст между указателем на данные и указателем на функцию. Lowering генерирует `core::mem::transmute::<*mut c_void, Option<unsafe extern "C" fn(...)>>(ptr)` (или через `usize`-промежуток, если `transmute` не применим по размеру). Это **всегда `unsafe`**; диагностика — `W_UNSUPPORTED_CONSTRUCT` с сообщением `function pointer cast requires unsafe transmute; verify ABI`. Эмиттер оборачивает в `unsafe { … }`.
  - **Касты с `IrType::Opaque`** (incomplete type) → `W_UNSUPPORTED_CONSTRUCT` + TODO.
- **Тесты:** snapshot `cast_int`, `cast_ptr`, `cast_fnptr_transmute`; compile `fnptr_cast_unsafe` (проверка наличия `unsafe`-блока).

#### `TernaryExpr`

- **Status:** `support`
- **Input:** `kind: "TernaryExpr"`, `data.type: "TernaryExpr"`; `children` — `[cond, then, else]`.
- **IR:** `IrExpr::If { cond, then, else_ }` (в expression-позиции).
- **Rust:** `if cond { then } else { else_ }`.
- **Условия:** `cond` через `Truthy`; тип результата ветвей — unification в lowering.
- **Тесты:** snapshot `ternary_simple`.

#### `SizeofExpr`

- **Status:** `support` (тип/простое lvalue); `unsupported` для VLA и FunctionType
- **Input:** `kind: "SizeofExpr"`, `data.type: "SizeofExpr"`, `{ is_variadic: bool }`; `children` — `[type?|expr?]`.
- **IR:** `IrExpr::SizeOfType(IrType)` / `IrExpr::SizeOfVal(IrExpr)`.
- **Rust:**
  - `sizeof(T)` → `core::mem::size_of::<T>()`;
  - `sizeof(expr)` (простой lvalue) → `core::mem::size_of_val(&expr)`;
  - VLA (`is_variadic == true`) → `W_UNSUPPORTED_CONSTRUCT` + TODO.
- **Условия:**
  - **Применение `sizeof` к `FunctionType`** (`sizeof(int(*)(int))` — размер указателя, не функции; либо `sizeof(функциональный тип)` — extension): lowering распознаёт `FunctionType` в `children` и выдаёт `W_UNSUPPORTED_CONSTRUCT` + `// TODO: sizeof function type; use core::mem::size_of::<Option<unsafe extern "C" fn(...)>>()` (если пользователь уверен, что это размер указателя, он заменит вручную). Для `sizeof(expr)`, где `expr` — вызов функции (`sizeof(f())`), тоже `W_UNSUPPORTED_CONSTRUCT` + TODO (C в этом случае возвращает размер возвращаемого типа, но MVP не резолвит тип функции).
  - Сложные выражения (`sizeof(a + b)`) — `W_UNSUPPORTED_CONSTRUCT`; lvalue-only.
- **Тесты:** snapshot `sizeof_type`, `sizeof_val`, `sizeof_vla`, `sizeof_fn_type` (ожидается warning + TODO); compile `sizeof_lvalue_only`.

#### `ParenExpr`

- **Status:** `support`
- **Input:** `kind: "ParenExpr"`, `data: null`; `children` — `[expr]`.
- **IR:** нет (transparent; скобки в C-семантике не нужны).
- **Rust:** `(expr)` сохраняется только там, где lowering помечает приоритет; эмиттер расставляет скобки по IR-приоритету.
- **Условия:** `IrExpr::Paren` в IR не создаётся; приоритет вычисляется эмиттером.
- **Тесты:** snapshot `paren_redundant`.

---

### 3.8. IR-типы, участвующие в маппинге

```rust
pub enum IrType {
    Void, Bool, CInt, CUnsignedInt, CLong, CUnsignedLong,
    CLongLong, CUnsignedLongLong, CChar, CSChar, CUChar,
    CFloat, CDouble, Usize, Isize,
    Named(String),                    // typedef / struct / union / enum name
    Pointer { mutability: Mutability, pointee: Box<IrType>, volatile: bool },
    Array { elem: Box<IrType>, len: usize },
    FnPointer { abi: &'static str, args: Vec<IrType>, ret: Box<IrType> },
    Const(Box<IrType>),
    Opaque { name: String, reason: String }, // for partial
}
```

---

### 3.9. Preprocessor

> Все `Preprocessor*` — `partial` (best-effort). Аргумент всегда `String` (не `Option<String>`). Fallback при макросах (§13.16 ТЗ) — обязателен. Экранирование — обязательное (§3.14).

#### `PreprocessorInclude`

- **Status:** `partial`
- **Input:** `kind: "PreprocessorInclude"`, `data.type: "PreprocessorDirective"`, `{ directive: "include", argument: String }`.
- **IR:** `IrItem::Use` / `IrItem::IncludeMacro` / `IrItem::Comment`.
- **Rust:**
  - `#include "x.h"` (локальный заголовок) → `include!("x.h")` (после экранирования) — **при условии**, что `argument` удовлетворяет `is_safe_include_arg` (§3.14) **и** путь относительный (не начинается с `/`).
  - `#include <x.h>` (системный заголовок) — **по умолчанию `W_PREPROCESSOR_DIRECTIVE_FALLBACK` + `// TODO: system include <x.h> requires manual mapping to Rust FFI bindings`**. Трансляция в `include!(concat!(env!("OUT_DIR"), "/x.h"))` **запрещена в MVP**: генератор не контролирует `build.rs` целевого проекта, слепая генерация `include!` для системных заголовков гарантированно приведёт к ошибке компиляции `no such file or directory`.
  - Трансляция `<>` в `include!` допустима **только** через явную конфигурацию (`GeneratorConfig.include_map: BTreeMap<String, IncludeTarget>`), задающую безопасный локальный путь; при отсутствии записи — fallback.
  - `#include MACRO` / непарные `"` → `W_PREPROCESSOR_DIRECTIVE_FALLBACK` + `// TODO: cannot translate #include <argument>`.
- **Условия:** `argument` экранируется через `escape_rust_string` (§3.14); fallback-детектор `is_safe_include_arg` (§3.14).
- **Тесты:** snapshot `include_quoted_local`, `include_angle_fallback` (ожидается fallback, **не** `include!(concat!(env!("OUT_DIR"), …))`), `include_angle_mapped`, `include_macro_fallback`, `include_escaped`.

#### `PreprocessorDefine`

- **Status:** `partial`
- **Input:** `kind: "PreprocessorDefine"`, `data.type: "PreprocessorDirective"`, `{ directive: "define", argument: String }`.
- **IR:** `IrItem::Const` (простые) / `IrItem::Comment` (fallback).
- **Rust:**
  - `#define NAME value` (простое) → `pub const NAME: _ = value;`;
  - функциональный макрос / variadic / `#define NAME(args)` → `W_PREPROCESSOR_DIRECTIVE_FALLBACK` + TODO.
- **Условия:** `argument` с `#` (stringification), `##` (concatenation), вариадическими — fallback.
- **Тесты:** snapshot `define_const`, `define_macro_fallback`.

#### `PreprocessorUndef`

- **Status:** `partial`
- **Input:** `kind: "PreprocessorUndef"`, `data.type: "PreprocessorDirective"`, `{ directive: "undef", argument: String }`.
- **IR:** `IrItem::Comment` (no-op).
- **Rust:** `// #undef NAME (ignored)`.
- **Условия:** `W_PREPROCESSOR_DIRECTIVE_FALLBACK` (info) — `undef` без `define` не имеет смысла.
- **Тесты:** snapshot `undef_ignored`.

#### `PreprocessorIf` / `PreprocessorIfdef` / `PreprocessorIfndef` / `PreprocessorElif` / `PreprocessorElse` / `PreprocessorEndif`

- **Status:** `partial`
- **Input:** все `kind` → `data.type: "PreprocessorDirective"`, `{ directive, argument }`. Для `#endif` и `#else` — `argument: ""` (не `null`; см. §3.14).
- **IR:** `IrItem::CfgBlock { condition, then_items, else_items }` (для простых условий).
- **Rust:**
  ```rust
  #[cfg(condition)]
  { /* then */ }
  #[cfg(not(condition))]
  { /* else */ }
  ```
- **Условия:**
  - Простые условия (`#ifdef NAME`, `#ifndef NAME`, `#if 0`, `#if 1`) — трансляция.
  - Сложные (`#if defined(A) && B > 2`) → `W_PREPROCESSOR_DIRECTIVE_FALLBACK` + TODO.
  - `#elif` — цепочка `#[cfg(...)]`/`#[cfg(not(...))]`.
  - `#endif` / `#else` с `argument: ""` — lowering обрабатывает корректно; `#[serde(default)]` для `argument` **не срабатывает** (поле обязательное в схеме), но «худые» JSON-ы без поля `argument` десериализуются через `#[serde(default)]` (ТЗ §5.5) — тест `deserialization_traps::preprocessor_no_argument` это проверяет.
- **Тесты:** snapshot `ifdef_simple`, `if_1`, `if_complex_fallback`, `endif_empty_argument` (проверка `argument: ""`).

#### `PreprocessorPragma`

- **Status:** `partial`
- **Input:** `kind: "PreprocessorPragma"`, `data.type: "PreprocessorDirective"`, `{ directive: "pragma", argument: String }`.
- **IR:** `IrItem::Comment`.
- **Rust:** `// #pragma <argument> (ignored)`; `#pragma once` — то же + info `I_PREPROCESSOR_IGNORED` (не в enum → использовать `W_PREPROCESSOR_DIRECTIVE_FALLBACK` с info-семантикой).
- **Условия:** `#pragma pack` — `W_PREPROCESSOR_DIRECTIVE_FALLBACK` (Rust не поддерживает в MVP); `#pragma GCC …` — то же.
- **Тесты:** snapshot `pragma_once`, `pragma_pack_fallback`.

#### `PreprocessorLine` / `PreprocessorError` / `PreprocessorWarning`

- **Status:** `partial`
- **Input:** `kind: "Preprocessor*"`, `data.type: "PreprocessorDirective"`, `{ directive, argument }`.
- **IR:** `IrItem::Comment` (line); `IrItem::DiagnosticMarker` (error/warning).
- **Rust:**
  - `#line N "file"` → `// #line N "file" (ignored)`;
  - `#error "msg"` → `compile_error!("msg")` (после экранирования) — `support` в этом узком смысле;
  - `#warning "msg"` → `// #warning "msg"` + `W_C_PARSER_ERROR`/warning-диагностика.
- **Условия:** `#error` — `E_C_PARSER_ERROR` severity на AST-уровне; `#warning` — `W_C_PARSER_ERROR`.
- **Тесты:** snapshot `line_ignored`, `error_compile_error`, `warning_diagnostic`.

---

### 3.10. ErrorNode

#### `ErrorNode`

- **Status:** `support`
- **Input:** `kind: "ErrorNode"`, `data.type: "ErrorNode"`, `{ error_index: u32 }`.
- **IR:** `IrItem::Comment` + diagnostics из `ast.errors[error_index]`.
- **Rust:** `// ERROR: <message>` (или пропуск при `embed_diagnostics_as_comments = false`).
- **Условия:**
  - **`children` не понижаются** (ТЗ §13.17) — критично.
  - `error_index >= errors.len()` → `E_SCHEMA_VALIDATION` — **на этапе `input/`**, до начала lowering.
  - Диагностика мапится в `W_C_PARSER_{code}` / `E_C_PARSER_{code}` (severity из `errors[i].severity`).
- **Тесты:** snapshot `error_node_resolved`, `error_node_children_skipped`; тест `error_index_out_of_range` → `E_SCHEMA_VALIDATION` **до** lowering.

---

### 3.11. Вне scope MVP (unsupported)

Перечислено для прозрачности; `kind` в схеме v1.0 отсутствует, lowering не имеет ветки:

| Конструкция C | Причина |
|---|---|
| `bitfields` (`int x : 3;`) | не в схеме v1.0 |
| designated initializers (`.field = ...`) | не в схеме v1.0 |
| `__attribute__((...))`, `[[...]]` | не в схеме v1.0 |
| `inline asm` (`asm(...)`) | не в схеме v1.0 |
| комментарии | не в схеме v1.0 (ТЗ §0.5) |
| `_Atomic`, `_Generic` | open question §22.8 |
| VLA (`int a[n]`) | `W_UNSUPPORTED_CONSTRUCT` (см. `ArrayType` partial) |
| bitwise copy union через memcpy | lowering не требуется — транслируется как обычный call |
| exceptions/longjmp/setjmp | не в C AST |
| K&R declarations | не в схеме v1.0 |
| variadic definitions | `W_VARIADIC_DEFINITION_UNSUPPORTED` |

При появлении соответствующего `kind` в схеме `1.x` — добавить запись в §3.x (см. правила ведения).

---

### 3.12. Контекстная типизация `c"..."` (сводная таблица)

Lowering проставляет `StringContext`; эмиттер применяет.

| C-контекст | `StringContext` | Rust | Warning/Info |
|---|---|---|---|
| `char *s = "x";` | `Pointer` | `c"x".as_ptr()` | — |
| `char s[] = "x";` | `Array` | `*b"x\0"` | — |
| `fputs("x", …)` | `Pointer` (arg decay) | `fputs(c"x".as_ptr(), …)` | — |
| `struct S { char *name; } s = {"x"};` | `Pointer` (field) | `S { name: c"x".as_ptr() }` | — |
| `const char *msg = "…";` | `Pointer` | `c"…".as_ptr()` | — |
| Функция ожидает `&CStr` (адаптер) | `CStr` | `c"…"` | — |
| Контекст не определён | `Unknown` | `c"…"` | `I_STRING_CONTEXT_ASSUMED` (info) |
| `value` содержит `` | любой | по контексту | `W_STRING_LITERAL_LOSSY_UTF8` |
| `encoding ∈ {u8,u,U,L}` | по контексту | `c"…"` (lossy) | `W_UNSUPPORTED_CONSTRUCT` |

---

### 3.13. `CharLiteral` — таблица заглушек и префиксов (v1.1)

| C | `encoding` | Rust (валидный) | Rust (lossy) | Warning |
|---|---|---|---|---|
| `'a'` | `None` | `b'a' as c_int` | `0 as c_int; /* TODO: invalid char literal */` | `W_UNSUPPORTED_CHAR_LITERAL` |
| `u8'a'` | `Some("u8")` | `b'a' as u8` | `0 as u8; /* TODO */` | `W_UNSUPPORTED_CHAR_LITERAL` |
| `L'a'` | `Some("L")` | `'a' as u32` | `0 as u32; /* TODO */` | `W_UNSUPPORTED_CHAR_LITERAL` |
| `u'a'` | `Some("u")` | `'a' as u16` | `0 as u16; /* TODO */` | `W_UNSUPPORTED_CHAR_LITERAL` |
| `U'a'` | `Some("U")` | `'a' as u32` | `0 as u32; /* TODO */` | `W_UNSUPPORTED_CHAR_LITERAL` |
| `'ab'` (multi-byte) | `None` | — | `0 as c_int; /* TODO */` | `W_UNSUPPORTED_CHAR_LITERAL` |
| `'\u{FFFD}'` | `None` | — | `0 as c_int; /* TODO */` | `W_UNSUPPORTED_CHAR_LITERAL` |

**Триггер lossy:** `value` содержит `` U+FFFD, **или** (для narrow без wide-префикса) байтовая длина > 1. Lossy-заглушка **не** пытается приводить `b'\u{FFFD}'` — синтаксически некорректно (ТЗ §13.5).

---

### 3.14. Экранирование `argument` препроцессора

**Правило:** перед подстановкой в `include!("…")` / `concat!(env!("OUT_DIR"), "/…")` / `compile_error!("…")` строка **обязана** быть экранирована.

**Матрица:**

| Символ | Rust-escape |
|---|---|
| `\` | `\\` |
| `"` | `\"` |
| `\n` | `\n` |
| `\r` | `\r` |
| `\t` | `\t` |
| `\0` | `\0` |
| прочие control | `\u{XX}` |
| `<…>` (include) | внешняя обёртка `<>` снимается; inner экранируется; **по умолчанию — fallback** (см. §3.9 `PreprocessorInclude`) |
| неразвёрнутый макрос | **fallback**, не escape |

**Fallback-триггеры (`is_safe_include_arg == false`):**

1. неразвёрнутый макрос (`HEADER_MACRO`, `MACRO/HEADER.h`);
2. множественные несвязанные `"` / непарные `"`;
3. `<…>`-обёртка (для MVP — **всегда** fallback, если не сконфигурирован `include_map`);
4. иные символы, делающие аргумент невалидным для `include!`/`concat!`.

При fallback: `W_PREPROCESSOR_DIRECTIVE_FALLBACK` + `// TODO: cannot translate <directive> <argument>`.

Эталонные примеры — ТЗ §24.9, §24.10.

---

## 4. Сквозные требования к эмиттеру (по этому маппингу)

| Аспект | Требование |
|---|---|
| `unsafe` | `IrFn.is_unsafe`, `IrExpr::Deref`, `IrExpr::PtrArith`, `IrExpr::Field(via_ptr)`, `IrExpr::UnsafeAccess`, `IrExpr::Cast` (для fnptr-кастов) — единственные точки `unsafe` в Strict-режиме. |
| `extern "C"` | Все `IrItem::Fn` и `IrItem::ExternFnDecl` — `extern "C"`. |
| `#[repr(C)]` | Все `IrItem::Struct`, `IrItem::Union` — `#[repr(C)]`. |
| **`void` return** | Эмиттер **опускает** `-> R` для `ret == IrType::Void` (никогда не печатает `-> ()`). |
| Импорты | `use core::ffi::*;` (эмиттер не пишет префикс `core::ffi::` на каждом типе); при отсутствии `c_*` — `use` с `#[allow(unused_imports)]`. |
| Ключевые слова | suffix (`_`); `W_KEYWORD_RENAMED` (info). |
| Visibility | `pub`/`pub(crate)`/private по конфигу. |
| Детерминизм | `BTreeMap` для lookup-ов; `Vec` для порядка. |
| `W_SEMANTIC_LOSS_SIGNED_OVERFLOW` | Только на `+ - *` над signed (`CInt`/`CLong`/`CLongLong`). |
| `W_ANON_TYPE_GENERATED` | При генерации имени `AnonStructN`/`AnonEnumN`/`AnonUnionN` (info). |
| `I_RESTRICT_IGNORED` | При `restrict` в `PointerType` (info). |
| `__state` | **Только** как локальная переменная внутри `IrFn.body`; не `static`, не на уровне `IrModule`. |
| `switch` fallthrough | Метка `'sw: loop` + `break 'sw`; не вложенные `match`. |
| `include!` для `<>` | **Не генерируется** без явной записи в `GeneratorConfig.include_map`. |

### 4.1. Обязательные compile-тест-фикстуры (из ревью)

Добавляются в `tests/compile_generated.rs`:

1. **`char s[] = "hello";`** → эмиттер генерирует `*b"hello\0"` (не `c"hello"`); код компилируется без warning-ов о типах.
2. **`union U { int a; float b; }; void f() { U u; u.a = 5; }`** → доступ `u.a = 5;` обёрнут в `unsafe { … }`; код компилируется.
3. **`switch` с fallthrough** → эмиттер генерирует `'sw: loop { … break 'sw; }`, а не вложенный `match`; код компилируется.
4. **`sizeof(int(*)(int))`** → warning `W_UNSUPPORTED_CONSTRUCT` + TODO; фикстура с `#[deny(warnings)]`-эмитированным кодом компилируется при условии, что пользователь заменил TODO (compile-тест проверяет только синтаксическую корректность заглушки).
5. **`is_macro: true` в `CallExpr`** → эмиттер генерирует `// TODO: macro invocation` + заглушку; код компилируется.
6. **`#include <stdio.h>`** → эмиттер генерирует `// TODO: system include <stdio.h> requires manual mapping to Rust FFI bindings`; код компилируется (TODO в комментарии не мешает).

### 4.2. Обязательные snapshot-тест-фикстуры (из ревью)

Добавляются в `tests/snapshots/`:

1. **`switch_fallthrough`** — проверка точной строки `'sw: loop { … break 'sw; }` и отсутствия `match`.
2. **`var_const_with_const_init`** и **`var_const_with_nonconst_init`** — проверка `pub const NAME: T = …` vs `pub static mut NAME: T = …; // TODO: const qualifier dropped…`.
3. **`include_angle_fallback`** — проверка, что для `<stdio.h>` генерируется fallback-комментарий, а **не** `include!(concat!(env!("OUT_DIR"), "/stdio.h"))`.
4. **`call_is_macro_true`** — проверка `// TODO: macro invocation` + warning.
5. **`goto_simple`** — проверка, что `__state` и `loop` находятся **внутри** тела `fn`, а не на уровне модуля.

### 4.3. Обязательные тесты десериализации (из ревью)

Добавляются в `tests/deserialization_traps.rs`:

1. **`preprocessor_no_argument`** — `#endif` с `argument: ""`; проверка, что `#[serde(default)]`/прямой парсинг не падает с `missing field`.
2. **`error_index_out_of_range`** — `ErrorNode` с `error_index = 5`, но `errors: []`; проверка `E_SCHEMA_VALIDATION` **на этапе `input/`**, до начала lowering.
3. **`error_node_children_skipped`** — `ErrorNode` с `children: [99, 100]`; проверка, что `input/` валидирует `children`-ссылки (индексы 99/100 должны существовать) и что `lowering` **не** обходит `children` (в lowering-логе нет обращений к `nodes[99]`/`nodes[100]`).
4. **`preprocessor_argument_empty`** — `argument: ""` для `#endif`/`#else`; проверка успешной десериализации в `String`.

---

## 5. Маппинг для `language: cpp` (Future)

> Раздел зарезервирован. MVP не реализуется. При добавлении `cpp-parser` — заполнить по образцу §3.

Шаблон записи:

```
#### `<NodeKind>`
- **Status:** future
- **Input:** `kind: "…"`, `data.type: "…"`, `{ … }`
- **IR:** `IrItem::…` / `IrExpr::…` / `IrType::…`
- **Rust:** …
- **Условия:** …
- **Тесты:** …
```

Ожидаемые новые `kind` (не в схеме v1.0): `ClassDeclaration`, `TemplateDeclaration`, `LambdaExpr`, `NewExpr`, `DeleteExpr`, `ThrowExpr`, `TryStatement`, `CatchStatement`, `NamespaceDeclaration`, `UsingDeclaration`, `OperatorOverload`, `ReferenceType` (`T&`), `RvalueReferenceType` (`T&&`), `AutoType`, `DecltypeExpr`, `StaticAssert`.

Ключевые архитектурные вопросы (не блокирующие MVP):

- `mapping/sources/cpp/` — отдельная ветка lowering; `emitter/` не меняется.
- `kind` в схеме — либо расширение `$defs.NodeKind` (минорная версия схемы), либо отдельная `cpp`-схема. **`[УТОЧНИТЬ]`** (ТЗ §2.3, §22.9).

---

## 6. Маппинг для `language: python` (Future)

> Раздел зарезервирован. MVP не реализуется. Схема `python-parser` — `[УТОЧНИТЬ]` (не специфицирована).

Ожидаемые `kind` (при условии единой схемы): `FunctionDef`, `ClassDef`, `If`, `For`, `While`, `Try`, `With`, `Import`, `ImportFrom`, `Assign`, `AugAssign`, `Call`, `Attribute`, `Subscript`, `BinOp`, `UnaryOp`, `Compare`, `BoolOp`, `Lambda`, `Comprehension`.

Открытые вопросы:

- Единая ли схема с C (`$defs.NodeKind` расширяется) или отдельная (`docs/ast-schema-python.json`)? **`[УТОЧНИТЬ]`**.
- Семантика `kind` при разных `language` — **`[УТОЧНИТЬ]`** (ТЗ §2.3, §22.10).

---

## 7. Маппинг для `language: rust` (Future)

> Раздел зарезервирован. MVP не реализуется. `rust-parser` — потенциальный второй парсер для `code-bridge`.

`rust-generator` для `language: "rust"` — семантически идентичная трансляция (identity), но с нормализацией к канонам `rustfmt`/`clippy`. Смысл — унификация пайплайна `code-bridge` и возможность `c → rust → rust` тестов.

`[УТОЧНИТЬ]` — нужно ли это направление в принципе, или `rust-parser` будет использоваться только как источник для `python-generator`/`go-generator`.

---

## 8. Чек-лист расширения документа

При добавлении нового `kind` в §3:

1. Запись создана по шаблону (Status, Input, IR, Rust, Условия, Тесты).
2. `Status` обновлён в §1 (сводная таблица).
3. Snapshot-тест добавлен в `tests/snapshots/`.
4. Compile-тест добавлен в `tests/compile_generated.rs` (если статус `support`/`partial`).
5. Запись в `docs/diagnostics.md` — если появился новый код.
6. `rust-generator-cli describe` (`supported_kinds`) обновится автоматически (embed `include_str!`), проверить вручную.
7. `docs/ast-compatibility.md` — если затронута кросс-модульная семантика.

---

## 9. Ссылки

- ТЗ `rust-generator` v1.1, §13, §14, §17, §24.6, §24.8, §24.9, §24.10.
- `docs/ast-schema.json` v1.0, `$defs.NodeKind`, `$defs.NodeData`, per-kind enforcement в `$defs.Node.allOf`.
- `parser-algorithm.md` v1.2, §4.1, §4.2, §5.2, §5.3, §5.4, §6.2.
- `docs/ast-compatibility.md` — ловушки `c-parser` v1.0 и кросс-модульный контракт.
- `docs/diagnostics.md` — коды и политики.
- `docs/architecture.md` — pipeline, IR, эмиттер, N×M-модель.
