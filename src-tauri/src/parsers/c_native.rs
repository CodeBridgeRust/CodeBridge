//! Нативный парсер C кода на базе крейта `c-parser` (CodeBridgeRust).
//!
//! В отличие от `c_parser/` (pycparser через Docker), работает прямо в
//! процессе приложения: C-исходник → AST в JSON-схеме v1.0
//! (`{version, language, source_length, root, nodes[], errors[]}`),
//! который потребляет `generators::rust_gen`.
//!
//! Директивы препроцессора (`#include`, `#define`, …) вырезаются из кода
//! до парсинга: парсер работает в режиме `Preprocessed` и трактует
//! строки директив как объявления. Имена подключённых заголовков
//! собираются отдельно — их использует модуль `libraries` (маппинг
//! C-библиотек на Rust-идиомы).

use anyhow::{Context, Result};

/// Результат парсинга C кода.
pub struct CNativeParse {
    /// AST в JSON-схеме v1.0 (готов к подаче в rust-generator).
    pub ast_json: String,
    /// Сообщения непатальных синтаксических ошибок (пусты при успехе).
    pub errors: Vec<String>,
    /// Имена заголовков из `#include <...>` / `#include "..."`.
    pub includes: Vec<String>,
}

/// Нативный парсер C (без Docker).
pub struct CNativeParser;

impl CNativeParser {
    /// Вырезает строки-директивы из C-кода, собирая имена `#include`.
    ///
    /// Возвращает `(очищенный_код, заголовки)`. Директивы других видов
    /// (`#define`, `#ifdef`, …) тоже вырезаются: в режиме `Preprocessed`
    /// они не имеют representation в AST и ломают разбор.
    pub fn strip_directives(code: &str) -> (String, Vec<String>) {
        let mut out = String::with_capacity(code.len());
        let mut includes = Vec::new();

        for line in code.lines() {
            let trimmed = line.trim_start();
            if let Some(rest) = trimmed.strip_prefix('#') {
                let directive = rest.trim_start();
                if let Some(spec) = directive.strip_prefix("include") {
                    let spec = spec.trim();
                    let name = if spec.starts_with('<') {
                        spec.trim_end_matches('>')
                            .trim_start_matches('<')
                            .to_string()
                    } else if spec.starts_with('"') {
                        spec.trim_end_matches('"')
                            .trim_start_matches('"')
                            .to_string()
                    } else {
                        spec.to_string()
                    };
                    if !name.is_empty() {
                        includes.push(name);
                    }
                }
                // Прочие директивы (#define и т.п.) просто отбрасываются.
                continue;
            }
            out.push_str(line);
            out.push('\n');
        }

        (out, includes)
    }

    /// Парсит C-код и возвращает JSON AST + диагностику.
    ///
    /// `Err` — только фатальные ошибки (ресурсы, внутренняя ошибка);
    /// синтаксические замечания попадают в `CNativeParse::errors`.
    pub fn parse(code: &str) -> Result<CNativeParse> {
        let (stripped, includes) = Self::strip_directives(code);

        let result = c_parser::parse(c_parser::ParseInput {
            source: stripped.as_bytes(),
            filename: Some("input.c"),
            config: c_parser::ParserConfig::default(),
        })
        .context("Фатальная ошибка парсера C")?;

        let errors = result
            .errors()
            .iter()
            .map(|e| e.message.clone())
            .collect();

        // Сериализация требует тот же буфер исходника, что и парсинг
        // (строковые поля материализуются по спанам).
        let ast_json =
            c_parser::serialize::ast_to_json(&result.ast, stripped.as_bytes())
                .context("Сериализация AST в JSON")?;

        Ok(CNativeParse {
            ast_json,
            errors,
            includes,
        })
    }
}