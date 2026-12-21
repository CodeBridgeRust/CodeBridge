//! Генератор Rust кода на базе крейта `rust-generator` (CodeBridgeRust).
//!
//! Потребляет JSON AST схему v1.0 (выход `parsers::c_native`) и выдаёт
//! Rust-исходник. Конфигурация подобрана «максимально терпимой»:
//! неподдерживаемые конструкции не валят генерацию, а попадают в
//! комментарии `// TODO: …` и диагностику (`Status::Partial`).

use anyhow::{Context, Result};
use rust_generator::{GenerateInput, GeneratorConfig};

/// Результат генерации Rust кода.
pub struct RustGenOutput {
    /// Сгенерированный Rust-исходник.
    pub code: String,
    /// Сообщения диагностики (warning'и и т.п.).
    pub diagnostics: Vec<String>,
    /// Был ли результат частичным (есть предупреждения).
    pub partial: bool,
}

/// Обёртка над `rust_generator::generate`.
pub struct RustGen;

impl RustGen {
    /// Генерирует Rust-код из JSON AST.
    pub fn generate(ast_json: &str) -> Result<RustGenOutput> {
        let mut config = GeneratorConfig::default();
        // Неподдерживаемые конструкции — TODO-комментарии, а не отказ.
        config.behavior.allow_unsupported = true;
        config.behavior.unsupported_policy =
            rust_generator::UnsupportedPolicy::TodoComment;

        let result = rust_generator::generate(GenerateInput {
            ast_json,
            config,
        })
        .context("Фатальная ошибка генератора Rust")?;

        let diagnostics = result
            .diagnostics
            .iter()
            .map(|d| format!("[{}] {}", severity_label(&d.severity), d.message))
            .collect();

        Ok(RustGenOutput {
            code: result.code,
            diagnostics,
            partial: result.status == rust_generator::GenerationStatus::Partial,
        })
    }
}

/// Метка уровня диагностики для сообщений.
fn severity_label(severity: &rust_generator::Severity) -> &'static str {
    match severity {
        rust_generator::Severity::Error => "error",
        rust_generator::Severity::Warning => "warning",
        rust_generator::Severity::Note => "note",
        rust_generator::Severity::Info => "info",
    }
}