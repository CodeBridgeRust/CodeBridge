//! Модуль парсинга C кода для цепочки C → Python.
//!
//! Парсинг нативный: крей `c-parser` (в `vendor/`) строит JSON AST по
//! схеме v1.0, [`native_adapter`] переводит её в pycparser-совместимый
//! JSON, а `ast_converter` + `node_handlers` собирают из него `ASTNode`,
//! который потребляет `generators::python_gen`.
//!
//! Структура модуля:
//! - `native_adapter` - адаптер JSON AST v1.0 → pycparser-JSON
//! - `ast_converter` - конвертация JSON в ASTNode
//! - `node_handlers` - обработчики различных типов узлов AST

pub mod ast_converter;
pub mod native_adapter;
pub mod node_handlers;

use anyhow::Result;
use log::info;

use self::ast_converter::AstConverter;

use crate::ast::ASTNode;
use crate::parsers::Parser as BaseParser;

/// Парсер C (нативный, без Docker)
pub struct CParser;

impl CParser {
    /// Асинхронный метод парсинга.
    ///
    /// Цепочка: C-код → `c-parser` (JSON AST v1.0) → pycparser-JSON →
    /// `ASTNode`. Директивы препроцессора вырезаются парсером.
    pub async fn parse_async(code: &str) -> Result<ASTNode> {
        let code = code.to_string();
        let parsed = tokio::task::spawn_blocking(move || {
            crate::parsers::c_native::CNativeParser::parse(&code)
        })
        .await
        .map_err(|e| anyhow::anyhow!("Парсинг C кода: {e}"))??;

        if !parsed.errors.is_empty() {
            info!(
                "Парсер C сообщил замечаний: {} (продолжаем с частичным AST)",
                parsed.errors.len()
            );
        }

        let pyc = native_adapter::convert(&parsed.ast_json)?;
        // convert_json_to_ast ожидает конверт сервиса: {success, ast}.
        let envelope = serde_json::json!({ "success": true, "ast": pyc });
        AstConverter::convert_json_to_ast(&envelope.to_string())
    }
}

impl Default for CParser {
    fn default() -> Self {
        Self
    }
}

impl BaseParser for CParser {
    fn parse(code: &str) -> Result<ASTNode> {
        let parsed = crate::parsers::c_native::CNativeParser::parse(code)?;
        let pyc = native_adapter::convert(&parsed.ast_json)?;
        let envelope = serde_json::json!({ "success": true, "ast": pyc });
        AstConverter::convert_json_to_ast(&envelope.to_string())
    }

    fn is_available() -> bool {
        // Парсер нативный — доступен всегда.
        true
    }
}