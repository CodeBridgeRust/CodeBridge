//! Printing of diagnostics to stderr, filtered by `--log-level`
//! (`docs/diagnostics.md` §5.2 — the level never affects the exit code).

use rust_generator::error::{Diagnostic, Severity};

use crate::config::LogLevel;

fn label(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Note => "note",
        Severity::Info => "info",
    }
}

pub fn print(diagnostics: &[Diagnostic], level: LogLevel) {
    for d in diagnostics {
        if level.prints(d.severity) {
            eprintln!("{}: {}: {}", label(d.severity), d.code, d.message);
        }
    }
}
