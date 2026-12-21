# Контракт кросс-модульной совместимости `rust-generator` ↔ `code-bridge` ↔ парсеры

**Версия документа:** 1.2
**Статус:** Утверждён
**Область применения:** `code-bridge`, `rust-generator`, все парсеры и генераторы экосистемы
**Связанные документы:** ТЗ `rust-generator` v1.1 (§2.3, §2.4, §7.1, §9.1, §16.11, §22, §23); `c-parser` `docs/integration-with-code-bridge.md` v1.1; `c-parser` `docs/api.md` v1.2 §4.5, §6; `docs/ast-schema.json` v1.0.

**История изменений:**
- v1.2 — учтена микро-правка финального ревью: в §5.1 `RawAstInfo` переведена с `String` на `Option<String>` (с `#[serde(default)]`). Это гарантирует, что явный `"version": null` / `"language": null` в malformed JSON не вызовет `serde`-ошибку типа, а схлопнется в `None` и будет обработан как `E_SCHEMA_VALIDATION` штатным путём (критично для детерминированного потока ошибок на FFI-границе).
- v1.1 — учтены замечания архитектурного ревью: (1) `ast_version_in_range` переписана с явным инвариантом «min/max в одной мажорной ветке», добавлен `debug_assert`; (2) исправлена ссылка §16.10 → §16.11; (3) маппинг ошибок defense-in-depth приведён к строгим кодам диагностик ТЗ §9.1 через `GenerateError::Diagnostic(Diagnostic { code: ... })`; (4) добавлено требование толерантного извлечения `RawAstInfo` до jsonschema-валидации; (5) добавлено архитектурное обоснование отказа от `kinds_handled` в MVP; (6) `describe` теперь обязан возвращать `max_ast_version: null`, а не пропускать ключ; (7) в процедуру добавления языка добавлен шаг обновления `deserialization_traps.rs`; (8) в чеклист ревьюера добавлена проверка обработки несовпадающего `major`.
- v1.0 — первая утверждённая версия. Зафиксированы: N×M-модель, контракт `SourceSupport`, алгоритм матчинга в `code-bridge`, defense-in-depth в `generate`, процедура добавления нового source language, стабильностный контракт `emitter/ir`, роль mock-parser test.

---

## 1. Назначение и границы документа

Настоящий документ формализует **контракт совместимости** между тремя сторонами:

1. **`code-bridge`** — оркестратор N×M;
2. **парсеры** (`c-parser`, в будущем `cpp-parser`, `python-parser`, `rust-parser`);
3. **генераторы** (`rust-generator`, в будущем `python-generator`, `go-generator`, `c-generator`).

Документ отвечает на четыре вопроса:

- **Кто с кем совместим** и как это определяется алгоритмически.
- **Какие декларации** обязана предоставить каждая сторона.
- **Что происходит при конфликте** (несовпадение языка, мажорной версии AST, отсутствии пересечения версий).
- **Как расширять систему** новыми языками, не ломая существующее.

**Границы.** Документ **не** описывает:

- внутренние типы `c-parser` (`Arena`, `NodeId`, `TextSlice`) — они не являются контрактом;
- формат AST (см. `docs/ast-schema.json`);
- конкретные правила lowering C→Rust (см. ТЗ §13 и `docs/codegen-map.md`).

Единственный формальный контракт формы — `docs/ast-schema.json` v1.x. Всё остальное — декларации совместимости поверх него.

---

## 2. Роли и инвариант N×M

### 2.1. Формула

> **Любой парсер × любой совместимый генератор → работает.**
> **Совместимость определяется пересечением деклараций `language` и диапазонов версий AST.**

### 2.2. Роли

| Сторона | Публичный контракт | Декларации |
|---|---|---|
| Парсер | трейт `ParserPlugin` | `language() -> &'static str`, версия AST, которую порождает |
| Генератор | трейт `GeneratorPlugin` | `target_language() -> &'static str`, `supported_sources() -> &[SourceSupport]` |
| `code-bridge` | реестры плагинов + матчер | не декларирует, **матчит** |

### 2.3. Схема взаимодействия

```mermaid
flowchart LR
    subgraph BRIDGE["code-bridge"]
        REG_P["ParserRegistry"]
        REG_G["GeneratorRegistry"]
        MATCH["Matcher\n(language + version range)"]
    end

    subgraph PARSERS["Парсеры"]
        CP["c-parser\nlanguage: c\nAST 1.x"]
        CPP["cpp-parser\nlanguage: cpp\nAST 1.x"]
        PY["python-parser\nlanguage: python\nAST 1.x"]
    end

    subgraph GENERATORS["Генераторы"]
        RG["rust-generator\ntarget: rust\nsources: c [1.0,∞)"]
        PG["python-generator\ntarget: python\nsources: c, cpp"]
        GG["go-generator\ntarget: go\nsources: c"]
    end

    CP -->|"JSON AST\n(language=c)"| REG_P
    CPP -->|"JSON AST\n(language=cpp)"| REG_P
    PY -->|"JSON AST\n(language=python)"| REG_P

    REG_P -->|"ast_info\n(language, version)"| MATCH
    REG_G -->|"supported_sources()"| MATCH
    MATCH -->|"выбор по\ntarget_language + supported_sources"| RG
    MATCH -->|"выбор"| PG
    MATCH -->|"выбор"| GG
```

### 2.4. Ключевой инвариант (Defense-in-depth)

> **Матчинг в `code-bridge` — необходимое, но не достаточное условие.**
> **Генератор обязан повторно проверить `language ∈ supported_sources()` внутри `generate`.**

Причины:

1. Динамическая загрузка через FFI не проходит через матчер `code-bridge` — вызывающий может передать произвольный JSON.
2. `code-bridge` — внешний модуль, его матчер может содержать баг или быть заменён.
3. Плагин должен быть **самодостаточен**: использоваться в CLI, в тестах, в статических примерах — без `code-bridge`.
4. Стоимость повторной проверки — O(k) по `supported_sources()`, k ≈ 1–3. Пренебрежимо.

---

## 3. Контракт `SourceSupport`

### 3.1. Тип

```rust
/// Декларация совместимости генератора с одним source language.
/// Один экземпляр = один язык. Возвращается из supported_sources().
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceSupport {
    /// Декларация языка источника. Должна совпадать с полем
    /// `language` в JSON AST, порождаемом парсером.
    pub language: &'static str,

    /// Минимальная (включительно) поддерживаемая версия AST.
    /// Семантическое версионирование, формат "MAJOR.MINOR".
    /// Проверяется по мажору и минору.
    pub min_ast_version: &'static str,

    /// Максимальная (включительно) поддерживаемая версия AST.
    /// `None` = открыт сверху (принимаются любые будущие минорные версии).
    /// `Some("2.0")` = потолок (для случая, когда схема получила
    /// несовместимое расширение в новой минорной ветке).
    pub max_ast_version: Option<&'static str>,
}
```

### 3.2. Семантика полей

| Поле | Инварианты | Значение |
|---|---|---|
| `language` | непустая, `lower_snake_case`, стабильна навсегда | должна совпадать с полем `language` JSON AST |
| `min_ast_version` | `MAJOR.MINOR`, `MAJOR ≥ 1` | нижняя граница включительно |
| `max_ast_version` | `None` или `MAJOR.MINOR`, `max ≥ min`, **`major(max) == major(min)`** | верхняя граница включительно; `None` — открыта |

### 3.3. Правила совпадения версий

**Инвариант диапазона.** Один `SourceSupport` описывает диапазон внутри **одной мажорной ветки**. Это прямое следствие `api.md` §6.2 (`c-parser`): несовпадение мажорной версии — жёсткий отказ, обратная совместимость гарантируется только внутри `1.x`. Если гипотетически потребуется поддержать `1.x ∪ 2.x`, это выражается **двумя** элементами `supported_sources()`, а не диапазоном `min="1.0", max="2.0"`.

Функция матчинга версий (используется и в `code-bridge`, и в генераторе):

```rust
/// Возвращает true, если AST-версия `ast_version` попадает в диапазон
/// [min_ast_version, max_ast_version] (обе границы включительны).
///
/// Семантика:
/// - major(ast_version) обязан совпасть с major(min_ast_version) —
///   иначе безусловный отказ (api.md c-parser §6.2: мажорное расхождение
///   несовместимо);
/// - minor(ast_version) >= minor(min_ast_version);
/// - если max_ast_version задан — minor(ast_version) <= minor(max).
///
/// Инвариант конфигурации: major(min) == major(max) при `Some(max)`.
/// Нарушение — ошибка декларации генератора (debug_assert + в релизе
/// трактуется как возврат false, чтобы не ломать code-bridge).
pub fn ast_version_in_range(
    ast_version: &str,
    support: &SourceSupport,
) -> bool {
    let (a_major, a_minor) = match parse_version(ast_version) {
        Some(v) => v,
        None => return false, // невалидный формат — не наша забота,
                              // E_SCHEMA_VALIDATION выставит вызывающий.
    };
    let (min_major, min_minor) = parse_version(support.min_ast_version)
        .expect("инвариант крейта: min_ast_version всегда валиден");

    // Вся декларация живёт в одной мажорной ветке.
    if a_major != min_major {
        return false;
    }
    if a_minor < min_minor {
        return false;
    }

    if let Some(max) = support.max_ast_version {
        let (max_major, max_minor) = parse_version(max)
            .expect("инвариант крейта: max_ast_version всегда валиден");
        // Защита от ошибочной декларации: min и max обязаны быть
        // в одной мажорной ветке (см. инвариант диапазона выше).
        debug_assert_eq!(
            min_major, max_major,
            "SourceSupport: min и max major версии должны совпадать"
        );
        if max_major != min_major {
            // В релизе — не паникуем, но и не принимаем вход:
            // безопаснее отклонить, чем непредсказуемо принять.
            return false;
        }
        if a_minor > max_minor {
            return false;
        }
    }

    true
}

fn parse_version(s: &str) -> Option<(u32, u32)> {
    let (major, minor) = s.split_once('.')?;
    Some((major.parse().ok()?, minor.parse().ok()?))
}
```

**Что изменилось относительно v1.0:** сравнение `major` для `max` теперь выполняется не как `a_major != max_major` (что сломало бы гипотетический диапазон `1.0..2.0`), а как инвариант конфигурации `min_major == max_major`; несовпадение мажоров между `ast_version` и `min` трактуется как безусловный отказ. Формулировка инварианта «одна мажорная ветка на декларацию» зафиксирована в §3.2 и в комментарии кода.

### 3.4. Правила для MVP `rust-generator`

```rust
impl GeneratorPlugin for RustGenerator {
    fn target_language(&self) -> &'static str { "rust" }

    fn supported_sources(&self) -> &[SourceSupport] {
        // Единственный реализованный source language в MVP.
        // max_ast_version = None: любые 1.y принимаются с I_MINOR_VERSION_MISMATCH.
        &[SourceSupport {
            language: "c",
            min_ast_version: "1.0",
            max_ast_version: None,
        }]
    }
}
```

**Обоснование `max_ast_version = None`:**

- Схема `1.x` гарантирует обратную совместимость (`c-parser` `docs/integration-with-code-bridge.md` §6.2).
- Минорные расширения не меняют существующие `kind`/`data.type`.
- Генератор толерантен к неизвестным полям (ТЗ §0 п.1: «принимать `1.x`, игнорировать неизвестные поля; `I_MINOR_VERSION_MISMATCH`»).
- Потолок ставится **только** при появлении несовместимого расширения (см. §10).

### 3.5. Антипаттерны

| Антипаттерн | Проблема | Правильно |
|---|---|---|
| `max_ast_version: Some("1.999")` | Бессмысленный потолок, ломает forward-compat | `None` |
| `max_ast_version: Some("2.0")` при `min_ast_version: "1.0"` | Нарушает инвариант «одна мажорная ветка»; для 2.x нужен отдельный `SourceSupport` | Два `SourceSupport` или только `1.x` |
| `language: "C"` (uppercase) | Не совпадёт с `language: "c"` в JSON | `"c"` |
| Возврат `&[]` из `supported_sources()` | Генератор не совместим ни с чем | Хотя бы один `SourceSupport` или `unimplemented!()` |
| Декларировать `language: "cpp"` до реализации lowering | Матчер выберет генератор → `Error` в `generate` | Добавлять `SourceSupport` **строго после** готовности lowering-ветки |
| Потолок версии на основе собственного тестирования | Нарушает N×M-инвариант: обновление генератора требует обновления `max` | Использовать `None`, принимать неизвестные поля с warning |

---

## 4. Матчинг в `code-bridge`

### 4.1. Вход матчера

```rust
pub struct AstInfo {
    pub version: String,     // "1.0"
    pub language: String,    // "c"
    // ... (см. ТЗ §7.2)
}
```

`AstInfo` получается из:

- статический путь: JSON разобран в `code-bridge` (лёгкий `serde_json::Value`-парсинг только полей `version`/`language`);
- динамический путь: FFI-вызов `rust_generator_validate` возвращает `ast_info` в JSON.

### 4.2. Алгоритм матчинга

```rust
pub struct MatchError {
    pub code: &'static str,   // "E_NO_GENERATOR_FOR_TARGET", "E_NO_COMPATIBLE_GENERATOR",
                              // "E_AMBIGUOUS_GENERATOR"
    pub message: String,
}

pub fn pick_generator<'a>(
    generators: &'a [Box<dyn GeneratorPlugin>],
    ast_info: &AstInfo,
    target_language: &str,
) -> Result<&'a dyn GeneratorPlugin, MatchError> {
    // 1. Отфильтровать по целевому языку.
    let candidates: Vec<&dyn GeneratorPlugin> = generators
        .iter()
        .map(|b| b.as_ref())
        .filter(|g| g.target_language() == target_language)
        .collect();

    if candidates.is_empty() {
        return Err(MatchError {
            code: "E_NO_GENERATOR_FOR_TARGET",
            message: format!("no generator registered for target `{target_language}`"),
        });
    }

    // 2. Отфильтровать по совместимости (language ∈ supported_sources ∩ version range).
    let compatible: Vec<&dyn GeneratorPlugin> = candidates
        .into_iter()
        .filter(|g| {
            g.supported_sources().iter().any(|s| {
                s.language == ast_info.language
                    && ast_version_in_range(&ast_info.version, s)
            })
        })
        .collect();

    // 3. Разрешение неоднозначности.
    match compatible.len() {
        0 => Err(MatchError {
            code: "E_NO_COMPATIBLE_GENERATOR",
            message: format!(
                "no generator for target `{target_language}` supports \
                 language `{}` AST `{}`",
                ast_info.language, ast_info.version,
            ),
        }),
        1 => Ok(compatible[0]),
        n => {
            // MVP: ровно один генератор на target.
            // Future: приоритет по max_ast_version (более узкий) или
            // явной регистрации с весом (см. §4.4).
            // Пока — детерминированно отклоняем конфликт.
            Err(MatchError {
                code: "E_AMBIGUOUS_GENERATOR",
                message: format!(
                    "{n} generators match target `{target_language}` \
                     and language `{}` AST `{}`; \
                     ambiguity resolution is not implemented in MVP",
                    ast_info.language, ast_info.version,
                ),
            })
        }
    }
}
```

### 4.3. Диаграмма решений

```mermaid
flowchart TD
    A["AST JSON\n(language, version)"] --> B["target_language\nвыбран пользователем"]
    B --> C{"Есть генераторы\nс target_language?"}
    C -->|нет| E1["E_NO_GENERATOR_FOR_TARGET"]
    C -->|да| D{"Есть генератор с\nlanguage ∈ supported_sources\nи version ∈ [min,max]?"}
    D -->|нет| E2["E_NO_COMPATIBLE_GENERATOR"]
    D -->|да, ровно 1| OK["Выбран генератор"]
    D -->|да, >1| E3["E_AMBIGUOUS_GENERATOR\n(MVP)"]
    OK --> G["generate(GenerateInput)"]
    G --> H{"language ∈\nsupported_sources()?"}
    H -->|нет| E4["E_UNSUPPORTED_LANGUAGE\n(defense-in-depth)"]
    H -->|да| I["version ∈ range?"]
    I -->|нет| E5["E_UNSUPPORTED_AST_VERSION\n(defense-in-depth)"]
    I -->|да| J["Lowering + Emission"]
```

### 4.4. Порядок разрешения неоднозначности (future)

В MVP неоднозначность считается ошибкой. В будущем (при появлении конкурирующих генераторов на один target) правила:

1. **Более узкий `max_ast_version`** — приоритетнее (более специализированный генератор).
2. **Регистрация с весом** — `code-bridge` передаёт вес в `GeneratorRegistry::register_generator_with_weight`.
3. **Явный выбор** — CLI-флаг `--generator <name>` перекрывает автоматический матчинг.

Правила фиксируются в `docs/ast-compatibility.md` в момент перехода от MVP, **не раньше**.

---

## 5. Defense-in-depth в `generate`

### 5.1. Точки проверки

**Требование к извлечению `AstInfo`.** До jsonschema-валидации и до двухэтапной десериализации генератор обязан извлечь поля `version` и `language` через **отдельную толерантную структуру** `RawAstInfo` с `#[serde(default)]` на всех полях типа `Option<String>`. Это гарантирует, что:

- «худой» JSON (ТЗ §23, §16.6) не упадёт на `missing field`;
- malformed JSON с явными `"version": null` / `"language": null` **не** вызовет `serde`-ошибку типа `invalid type: null, expected a string`, а схлопнется в `None` (стандартное поведение `Option<T>` для `null`);
- в случае несовместимого языка/версии возвращается осмысленный `E_UNSUPPORTED_LANGUAGE` / `E_UNSUPPORTED_AST_VERSION`, а при пустых/отсутствующих значениях — `E_SCHEMA_VALIDATION`, а не сырая ошибка `serde`;
- на FFI-границе `catch_unwind` формирует валидный JSON-ответ об ошибке (ТЗ §11.2) детерминированно, без зависимости от поведения `serde` на `null`-значениях строковых полей.

```rust
#[derive(Deserialize)]
struct RawAstInfo {
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    language: Option<String>,
}
```

**Почему `Option<String>`, а не `String` с `#[serde(default)]`.** `#[serde(default)]` обрабатывает **отсутствие** ключа, но **не** обрабатывает явный `null`: `String::deserialize(null)` → `Err(invalid type: null, expected a string)`. Для достижения 100% устойчивости к malformed JSON на границе (особенно критично для FFI) поля объявляются `Option<String>`; `#[serde(default)]` оставлен для единообразия обработки отсутствующего ключа.

Отсутствие `version` или `language`, либо их `null`, либо пустая строка — всё это трактуется как `E_SCHEMA_VALIDATION` (не как «неизвестный язык» — это семантически разные ошибки).

```rust
impl GeneratorPlugin for RustGenerator {
    fn generate(
        &self,
        input: GenerateInput<'_>,
    ) -> Result<GenerateResult, GenerateError> {
        // 1. Толерантное извлечение AstInfo (RawAstInfo с #[serde(default)],
        //    поля Option<String>; null/отсутствие/"" → E_SCHEMA_VALIDATION).
        let raw = self.extract_raw_ast_info(input.ast_json)?;

        let (version, language) = match (raw.version, raw.language) {
            (Some(v), Some(l)) if !v.is_empty() && !l.is_empty() => (v, l),
            _ => {
                return Err(GenerateError::Diagnostic(Diagnostic {
                    severity: Severity::Error,
                    code: "E_SCHEMA_VALIDATION".to_string(),
                    message:
                        "AST JSON must contain non-empty `version` and `language`"
                            .to_string(),
                    span: None,
                    node_kind: None,
                    hint: None,
                }));
            }
        };

        // 2. Defense-in-depth: язык.
        //    Ошибка маппится в строгий Diagnostic-код из ТЗ §9.1.
        if !self
            .supported_sources()
            .iter()
            .any(|s| s.language == language)
        {
            return Err(GenerateError::Diagnostic(Diagnostic {
                severity: Severity::Error,
                code: "E_UNSUPPORTED_LANGUAGE".to_string(),
                message: format!(
                    "Generator does not support language `{language}`"
                ),
                span: None,
                node_kind: None,
                hint: Some(format!(
                    "Supported languages: {:?}",
                    self.supported_sources()
                        .iter()
                        .map(|s| s.language)
                        .collect::<Vec<_>>()
                )),
            }));
        }

        // 3. Defense-in-depth: версия.
        let support = self
            .supported_sources()
            .iter()
            .find(|s| s.language == language)
            .expect("уже проверили выше");
        if !ast_version_in_range(&version, support) {
            return Err(GenerateError::Diagnostic(Diagnostic {
                severity: Severity::Error,
                code: "E_UNSUPPORTED_AST_VERSION".to_string(),
                message: format!(
                    "AST version `{version}` is not in supported range [{}, {}]",
                    support.min_ast_version,
                    support.max_ast_version.unwrap_or("∞"),
                ),
                span: None,
                node_kind: None,
                hint: None,
            }));
        }

        // 4. Минорное расхождение → Info-диагностика, не ошибка.
        //    (I_MINOR_VERSION_MISMATCH — ТЗ §9.1.)
        //    Диагностика добавляется в результат, не блокирует lowering.

        // 5. Только теперь — jsonschema-валидация, двухэтапная десериализация,
        //    lowering, emission.
        self.generate_inner(input, &version, &language)
    }
}
```

**Соответствие `GenerateError`.** Вариант `GenerateError::Diagnostic(Diagnostic)` — это обёртка, гарантирующая, что все ошибки, пересекающие публичную границу (в т.ч. FFI), несут строгий код из §9.1. Никаких «абстрактных» вариантов вроде `GenerateError::UnsupportedLanguage { .. }` — иначе код приходилось бы маппить в `Diagnostic` на каждой границе, с риском расхождения.

### 5.2. Почему проверка **до** jsonschema

- jsonschema-валидация дороже (обходит всё дерево).
- Несовместимый язык — фатальная ошибка, при которой валидация бессмысленна.
- Ранний отказ снижает нагрузку на FFI-границу (важно для `catch_unwind`).
- `RawAstInfo` — тривиальная десериализация без аллокаций дерева, безопасная на «худых» и malformed JSON (включая `null` в `version`/`language`).

### 5.3. Поведение при конфликте

| Ситуация | Код диагностики | Severity | Прерывает? |
|---|---|---|---|
| `version`/`language` отсутствуют, `null` или пусты | `E_SCHEMA_VALIDATION` | Error | да |
| `language ∉ supported_sources()` | `E_UNSUPPORTED_LANGUAGE` | Error | да |
| `major(version) != major(min)` | `E_UNSUPPORTED_AST_VERSION` | Error | да |
| `minor(version) < minor(min)` | `E_UNSUPPORTED_AST_VERSION` | Error | да |
| `minor(version) > minor(max)` | `E_UNSUPPORTED_AST_VERSION` | Error | да |
| `minor(version) != minor(min)` и диапазон открыт | `I_MINOR_VERSION_MISMATCH` | Info | нет |
| `version` не парсится как `MAJOR.MINOR` | `E_SCHEMA_VALIDATION` | Error | да |

**Все коды взяты из ТЗ §9.1 дословно.** Mapping в `GenerateError::Diagnostic(Diagnostic { code, severity, message, .. })` — единственная точка пересечения границы; FFI-обёртка сериализует `Diagnostic` в `diagnostics[]` без дополнительной трансляции.

### 5.4. Отличие `code-bridge` и генератора

| Аспект | `code-bridge` | Генератор |
|---|---|---|
| Когда | до вызова `generate` | в начале `generate` |
| Зачем | маршрутизация | self-consistency, FFI, CLI |
| Что проверяет | `target_language`, `language`, `version` | `language`, `version` |
| Что не проверяет | схему, `kind`/`data.type` | — (проверяет дальше) |
| Коды ошибок | свои `MatchError::code` | строго `Diagnostic::code` из §9.1 |

**Дублирование проверок намеренно.** Это классический defense-in-depth: каждая граница доверяет только своим проверкам.

---

## 6. Регистрация и discovery

### 6.1. Статическая линковка

```rust
use rust_generator::{create_generator, GeneratorConfig, GeneratorPlugin};

// В code-bridge:
let generator: Box<dyn GeneratorPlugin> =
    create_generator(GeneratorConfig::default());
registry.register_generator(generator);
```

`code-bridge` **не** импортирует `RustGenerator` (конкретный тип). Только `GeneratorPlugin` + `create_generator`. Это гарантирует заменяемость.

### 6.2. Динамическая загрузка (FFI)

```rust
// code-bridge:
let lib = libloading::Library::new("librust_generator_ffi.so")?;

// 1. Discovery: describe() даёт метаданные для матчинга.
let describe_fn: Symbol<unsafe extern "C" fn(*const u8, usize) -> *mut c_char> =
    lib.get(b"rust_generator_describe\0")?;
let describe_json = call_and_free(describe_fn, &[])?;
let meta: DescribeResponse = serde_json::from_str(&describe_json)?;

// 2. Регистрация метаданных в реестре — БЕЗ загрузки кода генератора
//    в процесс до момента матчинга.
registry.register_dynamic_generator(
    "rust-generator",
    meta.target_language,    // "rust"
    meta.supported_sources,  // [{language:"c", min:"1.0", max:null}]
    lib,
);

// 3. При матчинге — вызов generate() через FFI.
```

**Требование:** `describe()` возвращает `supported_sources` в том же формате, что и `supported_sources()` в трейте. Это позволяет `code-bridge` использовать единый матчер для статических и динамических генераторов.

### 6.3. Формат `describe`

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
  "limitations": ["goto → state machine (best-effort)", "..."]
}
```

`supported_sources` — **обязательное** поле. Отсутствие или пустой массив → `code-bridge` отклоняет регистрацию.

**Контракт сериализации `max_ast_version`.** Поле `max_ast_version` **всегда присутствует** в JSON-ответе `describe`. При `None` оно сериализуется как `null`, **а не** пропускается. Это соответствует контракту опциональных полей `c-parser` `docs/api.md` §4.5 (потребитель проверяет значение, а не наличие ключа; для строковых/версионных полей `None → null`). На `code-bridge` это накладывает требование: парсить `supported_sources` через `Option<String>` (а не через `#[serde(default)]` со значением по умолчанию), чтобы отличать «открытый сверху» от «поля нет».

---

## 7. Добавление нового source language (сценарий `cpp`)

### 7.1. Что должно измениться в `rust-generator`

**Только две вещи:**

1. Новая ветка `mapping/sources/cpp/`.
2. Обновление `supported_sources()`.

#### 7.1.1. Новая ветка lowering

```text
crates/rust-generator/src/mapping/sources/
├── mod.rs                  # БЕЗ ИЗМЕНЕНИЙ (трейт SourceLowering)
├── c/
│   ├── mod.rs
│   ├── types.rs
│   ├── items.rs
│   ├── stmt.rs
│   ├── expr.rs
│   └── preprocessor.rs
└── cpp/                    # НОВАЯ ВЕТКА
    ├── mod.rs              # реализация SourceLowering для C++
    ├── types.rs
    ├── items.rs
    ├── stmt.rs
    ├── expr.rs
    └── templates.rs        # C++-специфика
```

**Контракт `SourceLowering` (напоминание):**

```rust
pub trait SourceLowering: Send + Sync {
    fn language(&self) -> &'static str;
    fn lower(
        &self,
        ast: &AstJson,
        config: &GeneratorConfig,
        diagnostics: &mut Diagnostics,
    ) -> Result<Ir, LoweringError>;
}
```

`CppLowering` реализует тот же трейт. Никаких изменений в `mod.rs` реестра не требуется: реестр уже умеет хранить `HashMap<&'static str, Box<dyn SourceLowering>>`.

#### 7.1.2. Обновление `supported_sources()`

```rust
impl GeneratorPlugin for RustGenerator {
    fn supported_sources(&self) -> &[SourceSupport] {
        &[
            SourceSupport { language: "c",   min_ast_version: "1.0", max_ast_version: None },
            SourceSupport { language: "cpp", min_ast_version: "1.0", max_ast_version: None },
        ]
    }
}
```

### 7.2. Что **нельзя** трогать

| Модуль | Причина |
|---|---|
| `emitter/` | Не знает о source language. Работает только с `Ir`. |
| `mapping/ir/` | Rust-ориентированный, language-agnostic. |
| `mapping/sources/mod.rs` | Трейт `SourceLowering` и реестр не меняются. |
| `ast/` | Входной AST-типы общие для всех источников (в пределах одной schema-версии). |
| `input/` | jsonschema-валидация общая. |
| `diagnostics/` | Коды общие, добавляются только source-specific при необходимости. |
| `config/` | Конфигурация общая. |
| `lib.rs` публичный API | `GeneratorPlugin` не меняется. |

**Инвариант:** `emitter/` и `mapping/ir/` **не имеют** `use crate::mapping::sources::c::...`. Если такое появилось — это архитектурная ошибка, требующая ревью.

### 7.3. Что может потребоваться

| Ситуация | Действие |
|---|---|
| C++-специфичные `kind` в схеме (шаблоны, namespaces) | Расширение `NodeKind` в `ast/node_kind.rs` — **добавление** вариантов, без переименования существующих. |
| C++-специфичные `data.type` | Добавление вариантов `NodeData`. |
| Диагностики C++-специфики | Новые коды `W_CPP_*`, `E_CPP_*` в `diagnostics/`. |
| Конфигурация C++ lowering | Поля в `GeneratorConfig`, специфичные для C++ (например, `cpp_std`). |

**Каждое из этих изменений — аддитивное.** Обратная совместимость с C сохраняется.

### 7.4. Процедура (пошагово)

1. **Реализовать `CppLowering`** в `mapping/sources/cpp/`.
2. **Написать lowering-тесты** для C++-конструкций (snapshot + compile).
3. **Добавить `SourceSupport`** в `supported_sources()` — строго после готовности lowering (§3.5).
4. **Обновить `describe()`** — возвращает расширенный `supported_sources` автоматически (читает `supported_sources()`).
5. **Добавить mock-parser test** для C++-AST JSON (синтетический, не от `cpp-parser`).
6. **Обновить `tests/deserialization_traps.rs`** (или создать `tests/deserialization_traps_cpp.rs`): покрыть толерантность к `null`/отсутствию ключей для новых `NodeData`-вариантов C++ (ТЗ §16.6). Без этого любое расширение схемы может регрессировать на «худых» JSON.
7. **Обновить `docs/codegen-map.md`** — таблица C++ → Rust.
8. **Обновить `docs/ast-compatibility.md`** — новый source language.
9. **CI:** прогнать существующие C-тесты — регрессий быть не должно (аддитивность).

**Критерий готовности:** `code-bridge` с зарегистрированным `rust-generator` после обновления принимает `language: "cpp"` AST и успешно генерирует Rust.

### 7.5. Антипаттерны при добавлении языка

| Антипаттерн | Проблема |
|---|---|
| Добавить `language: "cpp"` в `supported_sources()` до готовности `CppLowering` | `code-bridge` выберет генератор → `E_UNSUPPORTED_LANGUAGE` или panic |
| Реализовать C++-lowering через `if language == "cpp"` в `emitter/` | Нарушение архитектуры; `emitter/` не знает о языках |
| Изменить существующие `NodeKind`/`NodeData` для C++ | Ломает C-ветку |
| Ветвление в `ast/deser.rs` по `language` | Десериализация должна быть language-agnostic |
| `#[cfg(feature = "cpp")]` в `lib.rs` с другим `supported_sources()` | Усложняет распространение; лучше — feature-gate только для lowering-модуля |
| Пропуск шага 7.4.6 (deserialization_traps для нового языка) | Расширение `NodeData` без покрытия толерантности к `null`/missing → регрессии на «худых» JSON |

---

## 8. Mock-parser compatibility test

### 8.1. Назначение

**Доказательство N×M-готовности в MVP.** Тест подаёт синтетические AST JSON, **не произведённые** `c-parser`, но соответствующие схеме, и проверяет:

1. Генератор принимает их (`Success` или `Partial`).
2. Сгенерированный код компилируется.
3. Snapshot совпадает.

### 8.2. Требования

| № | Требование |
|---|---|
| 1 | В `tests/mock_parser_compat.rs` — минимум 3 фикстуры, conformant к схеме, `language: "c"`, **не** созданные `c-parser`. |
| 2 | Для каждой: `generate` → `Success`/`Partial`; `rustc --deny warnings` проходит. |
| 3 | Snapshot-тест (`insta`) на выход. |
| 4 | Отдельный тест `supported_sources_declares_only_c` — проверяет, что MVP не декларирует другие языки. |
| 5 | В `docs/ast-compatibility.md` — раздел «Cross-parser compatibility» со списком фикстур. |

Реализация п.3: `insta` (dev-dependency `crates/rust-generator`), тест
`mock_output_matches_snapshots` — по одному снимку на фикстуру плюс снимок
диагностик; снимки лежат в `tests/snapshots/` (`mock_parser_compat__<фикстура>.snap`).
Обновление: `INSTA_UPDATE=always cargo test -p rust-generator --test mock_parser_compat`;
в CI (`CI=true`) снимки не пишутся и любое расхождение понижает тест.

### 8.3. Пример фикстуры

```json
{
  "version": "1.0",
  "language": "c",
  "source_length": 15,
  "root": 0,
  "nodes": [
    { "kind": "TranslationUnit", "span": {"start": 0, "end": 15}, "children": [1], "data": null },
    { "kind": "FunctionDefinition", "span": {"start": 0, "end": 15}, "children": [2, 3], "data": { "type": "FunctionDef", "name": "main", "storage_class": "" } },
    { "kind": "TypeSpecifier", "span": {"start": 0, "end": 3}, "children": [], "data": null },
    { "kind": "CompoundStatement", "span": {"start": 8, "end": 15}, "children": [4], "data": null },
    { "kind": "ReturnStatement", "span": {"start": 10, "end": 14}, "children": [], "data": null }
  ],
  "errors": []
}
```

### 8.4. Проверка, что фикстуры **не** от `c-parser`

Механизм: в `tests/mock_parser_compat.rs` — комментарий-шапка с источником каждой фикстуры и явная метка в имени файла:

```text
tests/fixtures/mock_parser/
├── minimal_main.ast.json              # handwritten, not c-parser output
├── pointer_arith.ast.json             # handwritten: extern pointer + IndexExpr
├── struct_and_enum.ast.json           # handwritten: DAG node reuse (two parents)
├── call_and_assign.ast.json           # handwritten: DAG node reuse
├── char_literal_stub.ast.json         # handwritten: quoted CharLiteral value, explicit `suffix: null`
└── typedef_and_string_array.ast.json  # handwritten: array length incl. NUL
```

Фикстуры выбраны так, чтобы каждая доказывала отдельный контракт: `jsonschema`-валидация
(форма), прием генератором (`Success`/`Partial`), компиляция `rustc --edition 2021 -D
warnings` и детерминизм вывода. `struct_init` в список не входит: `InitializerList`
понижается в более позднем этапе, и его частичный вывод (`pub static mut X: Point = 0;`)
не компилируется — фикстура, которая не компилируется, не доказывает совместимость.

Тесты в `tests/mock_parser_compat.rs`: `every_mock_fixture_passes_jsonschema_and_compiles`
(п.1–2), `mock_output_is_deterministic`, `mock_output_matches_snapshots` и
`mock_diagnostics_match_snapshot` (п.3), `snapshot_gate_covers_every_documented_fixture`
(фикстура без снимка или без упоминания в §8.4 падает), `fixtures_are_not_c_parser_output`
(DAG-переиспользование узлов невозможно в древовидном выводе `c-parser`),
`supported_sources_declares_only_c` (п.4).

CI-проверка: сравнение с реальным выходом `c-parser` не выполняется, но `ast_from_json` + jsonschema-валидация подтверждают conformant к схеме.

---

## 9. Версионирование AST и forward-compatibility

### 9.1. Политика `1.x`

| Изменение | Действие `code-bridge` | Действие генератора |
|---|---|---|
| Патч (`1.0.0` → `1.0.1`) | Игнорировать | Игнорировать (поле `version` — `MAJOR.MINOR`, без patch) |
| Минорное (`1.0` → `1.1`) | Принять, предупредить | `I_MINOR_VERSION_MISMATCH`, продолжить |
| Мажорное (`1.x` → `2.0`) | `E_UNSUPPORTED_AST_VERSION` | `E_UNSUPPORTED_AST_VERSION` |

### 9.2. Что считается минорным изменением

**Разрешено (минорное):**

- добавление новых `kind` (не затрагивающих существующие);
- добавление новых `data.type`;
- добавление необязательных полей в `data`;
- расширение допустимых значений существующих полей (например, новый `storage_class`).

**Запрещено (мажорное):**

- удаление `kind`/`data.type`;
- переименование `kind`/`data.type`;
- изменение типа существующего поля (например, `String` → `Number`);
- превращение необязательного поля в обязательное;
- изменение семантики `children`/`root`.

### 9.3. Forward-compatibility генератора

Генератор **обязан**:

- игнорировать неизвестные поля в `data` (`#[serde(default)]`, `#[serde(flatten)]` для catch-all);
- при `--allow-unsupported` — выдавать `W_UNKNOWN_NODE_KIND` + TODO;
- без `--allow-unsupported` — `E_UNKNOWN_NODE_KIND` (fatal для неизвестного `kind`).

**Не обязан:**

- понимать семантику новых `kind`;
- генерировать для них код.

### 9.4. Forward path для нового языка (future)

Когда появляется `cpp-parser` с расширенной схемой (например, `1.1` с C++-специфичными `kind`):

1. `rust-generator` **не** должен сломаться на C-входе (`1.0`) — это уже проверено.
2. `rust-generator` **должен** принять C++-вход (`1.1`) с `I_MINOR_VERSION_MISMATCH`, если задекларировал `language: "cpp"`.
3. C++-специфичные `kind`, не поддержанные `CppLowering`, → `W_UNSUPPORTED_CONSTRUCT` + partial.
4. Только при появлении **несовместимого** расширения (например, `2.0`) — поднимается `max_ast_version`.

---

## 10. Открытые вопросы (перенесены из ТЗ §22)

Ниже — вопросы, которые **не блокируют MVP**, но должны быть разрешены до перехода к N×M с несколькими языками. Каждый вопрос имеет явный маркер и план разрешения.

| № | Вопрос | Влияние | План |
|---|---|---|---|
| 1 | Как обрабатывать non-C `kind` в `ast/node_kind.rs`? | Расширяемость `NodeKind` | `NodeKind::Unknown(String)` не вводить; вместо этого — мажорная версия схемы `2.0`. `[ОТСЛЕДИТЬ]` |
| 2 | Семантика `kind` при разных `language` | Возможен конфликт: `Identifier` в C и Python семантически различаются | Универсальное подмножество `kind` + language-specific расширения. `[УТОЧНИТЬ]` |
| 3 | Нужен ли `SourceSupport::kinds_handled: Vec<String>`? | Гранулярность матчинга | **Отказ в MVP обоснован:** матчинг по `language` + диапазону версий AST — необходимое и достаточное условие на уровне `code-bridge`. Детальная проверка поддержки конкретного `kind` выполняется *после* матчинга, внутри lowering-ветки, и регулируется `--allow-unsupported` (ТЗ §0 п.3, §5.2). `kinds_handled` создал бы избыточную связанность и дублирование логики валидации. Возврат к вопросу — только при появлении «частично совместимых» генераторов (future). `[ЗАКРЫТО для MVP]` |
| 4 | Runtime-проверка `max_ast_version` при матчинге | `code-bridge` должен вызывать `ast_version_in_range` симметрично | Уже реализовано в §4.2. `[ЗАКРЫТО]` |
| 5 | Разрешение неоднозначности при >1 генераторе | Future | См. §4.4. `[ОТСЛЕДИТЬ]` |
| 6 | Кросс-парсерная совместимость: что если `cpp-parser` порождает `language: "c"` (для C-подмножества)? | Допустимо, если AST conformant | `cpp-parser` **обязан** декларировать `language: "cpp"`; для C-подмножества — отдельный режим `cpp-parser --c-subset` с `language: "c"` (future). `[УТОЧНИТЬ]` |
| 7 | Нужен ли диапазон, пересекающий мажорные ветки (`1.0..2.0`)? | Инвариант §3.3 | Нет: модель — один `SourceSupport` = одна мажорная ветка. Поддержка `1.x ∪ 2.x` выражается двумя элементами `supported_sources()`. `[ЗАКРЫТО]` |

---

## 11. Чеклист ревьюера (для PR в `code-bridge`/генераторы)

При ревью изменений, затрагивающих кросс-модульный контракт:

- [ ] `supported_sources()` не пуст, `language` в `lower_snake_case`.
- [ ] `min_ast_version` / `max_ast_version` соответствуют реально протестированным версиям.
- [ ] **`ast_version_in_range` корректно обрабатывает `major(ast) != major(min)` — возвращает `false`, не паникует, не сравнивает строки лексикографически.**
- [ ] Если `max_ast_version = Some(..)`, `major(min) == major(max)` (инвариант §3.3). В коде — `debug_assert`; в тестах — negative-case.
- [ ] При добавлении `language` — реализована соответствующая ветка `mapping/sources/<lang>/`.
- [ ] `emitter/` и `mapping/ir/` **не** содержат `use`-путей на конкретный source language.
- [ ] Defense-in-depth в `generate` реализован (проверка `language` + `version`).
- [ ] Ошибки defense-in-depth возвращаются через `GenerateError::Diagnostic(Diagnostic { code: "E_UNSUPPORTED_*", .. })` — строгие коды из ТЗ §9.1, без абстрактных enum-вариантов.
- [ ] Извлечение `AstInfo` до jsonschema-валидации идёт через толерантную `RawAstInfo` (`Option<String>` + `#[serde(default)]`); отсутствие/`null`/пустые `version` и `language` → `E_SCHEMA_VALIDATION`.
- [ ] `describe()` возвращает актуальный `supported_sources` (не хардкод) и `max_ast_version: null` при `None` (§6.3).
- [ ] Mock-parser test покрывает новый `language` или `version`.
- [ ] `tests/deserialization_traps.rs` (или аналог) покрывает новые `NodeData`-варианты на `null`/отсутствие ключа.
- [ ] `docs/ast-compatibility.md` обновлён.
- [ ] `code-bridge`-матчер протестирован на комбинации (parser × generator), включая negative-case (несовместимый язык).
- [ ] При изменении `ast/node_kind.rs` / `ast/node_data.rs` — добавление **аддитивное**, без переименования.

---

## 12. Чеклист интеграции `rust-generator` в `code-bridge`

Пошаговая инструкция (статическая линковка):

1. Добавить зависимость `rust-generator` в `Cargo.toml` `code-bridge`.
2. Создать `Box<dyn GeneratorPlugin>` через `create_generator(GeneratorConfig::default())`.
3. Зарегистрировать в `GeneratorRegistry`.
4. Убедиться, что `registry` содержит `c-parser` (`ParserPlugin`) и `rust-generator`.
5. Реализовать матчер: `pick_generator(generators, &ast_info, "rust")`.
6. Вызвать `pick_generator` перед `generate`; обработать `MatchError`.
7. Вызвать `generator.generate(GenerateInput { ast_json, config })`; ошибки получать через `GenerateError::Diagnostic(Diagnostic { .. })`.
8. **Не** полагаться на `code-bridge`-матчинг как на единственную защиту: defense-in-depth в `generate` обязателен.
9. Прогнать `tests/mock_parser_compat.rs`-эквивалент в `code-bridge` — убедиться, что генератор принимает AST не только от `c-parser`.
10. Для FFI-пути: вызвать `rust_generator_describe`, распарсить `supported_sources` (с учётом контракта `max_ast_version: null`), зарегистрировать метаданные, использовать `rust_generator_generate` при матчинге.

Для динамической линковки — дополнительно:

11. Собрать `rust-generator-ffi` как `cdylib`.
12. Проверить парность `into_raw`/`from_raw` через `rust_generator_free_string`.
13. Проверить `catch_unwind`: подать вход, вызывающий панику, → `E_INTERNAL_PANIC`, процесс-хост жив.

---

## 13. Ссылки

- ТЗ `rust-generator` v1.1 — §2.3 (N×M), §2.4 (MVP), §7.1 (`SourceSupport`), §9.1 (коды диагностик), §16.11 (mock-parser test), §22 (открытые вопросы), §23 (допущения).
- `c-parser` `docs/integration-with-code-bridge.md` v1.1 — стиль и структура контракта, версионирование AST (§6.2 — мажорная несовместимость).
- `c-parser` `docs/api.md` v1.2 — §4.5 (контракт опциональных полей `null`/missing), §6 (`ParserPlugin`, инкрементальный режим).
- `docs/ast-schema.json` v1.0 — единственный формальный контракт формы.
- `docs/codegen-map.md` — карта C→Rust (расширяется при добавлении языка).
- `docs/generator-api.md` — `GeneratorPlugin`, `SourceSupport`, конфигурация.
- `docs/integration-with-code-bridge.md` (`rust-generator`) — пошаговая инструкция интеграции генератора.
