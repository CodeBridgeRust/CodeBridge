//! Diagnostics collection policy (`docs/diagnostics.md` §8, ТЗ §8).
//!
//! The collector is the single place where `diagnostics.max_diagnostics` is
//! enforced:
//!
//! - `max_diagnostics = 0` — unlimited;
//! - once `max` entries are stored, further diagnostics are **dropped**;
//! - `finalize()` appends one terminal `I_DIAGNOSTICS_TRUNCATED` entry, so the
//!   caller sees `len() == max + 1` when anything was dropped
//!   (`docs/diagnostics.md` §8: "the last entry is the terminal one");
//! - the terminal entry is `Info`, so it never changes `GenerationStatus`
//!   (`docs/diagnostics.md` §2.2) and never affects CLI exit codes.
//!
//! Lowering branches push through the collector instead of a raw `Vec`, which
//! is what makes the cap observable during a run rather than after it.

use crate::diagnostics::I_DIAGNOSTICS_TRUNCATED;
use crate::error::{Diagnostic, Severity};

/// Accumulates the diagnostics of one generation run and enforces the cap.
#[derive(Debug, Clone)]
pub struct DiagnosticCollector {
    /// `0` means unlimited (`docs/diagnostics.md` §8).
    max: usize,
    diagnostics: Vec<Diagnostic>,
    /// Entries that arrived after the cap was reached.
    dropped: usize,
}

impl DiagnosticCollector {
    /// Collector for one run with the configured cap.
    pub fn new(max_diagnostics: usize) -> Self {
        Self {
            max: max_diagnostics,
            diagnostics: Vec::new(),
            dropped: 0,
        }
    }

    /// Record `diagnostic`. Returns `false` when the cap was already reached
    /// and the entry was dropped instead of stored.
    pub fn push(&mut self, diagnostic: Diagnostic) -> bool {
        if self.max != 0 && self.diagnostics.len() >= self.max {
            self.dropped += 1;
            return false;
        }
        self.diagnostics.push(diagnostic);
        true
    }

    /// Entries stored so far (the terminal entry is not included until
    /// `finalize`).
    pub fn len(&self) -> usize {
        self.diagnostics.len()
    }

    pub fn is_empty(&self) -> bool {
        self.diagnostics.is_empty()
    }

    /// Entries dropped because of the cap.
    pub fn dropped(&self) -> usize {
        self.dropped
    }

    /// Entries stored so far.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// Close the run: append the terminal truncation entry when anything was
    /// dropped and hand out the collected diagnostics.
    ///
    /// The counter is cleared on the call, so a second `finalize` returns an
    /// empty vector and never repeats the terminal entry.
    pub fn finalize(&mut self) -> Vec<Diagnostic> {
        if self.dropped > 0 {
            self.diagnostics.push(Diagnostic {
                severity: Severity::Info,
                code: I_DIAGNOSTICS_TRUNCATED.to_string(),
                message: format!(
                    "diagnostics truncated at {max}; increase diagnostics.max_diagnostics to see more",
                    max = self.max
                ),
                span: None,
                node_kind: None,
                hint: None,
                source: None,
            });
        }
        self.dropped = 0;
        std::mem::take(&mut self.diagnostics)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warning(i: usize) -> Diagnostic {
        Diagnostic {
            severity: Severity::Warning,
            code: crate::diagnostics::W_UNSUPPORTED_CONSTRUCT.to_string(),
            message: format!("unsupported construct: {i}"),
            span: None,
            node_kind: Some("GotoStatement".to_string()),
            hint: None,
            source: None,
        }
    }

    /// DoD for the cap: 1500 warnings with the default cap of 1000 keeps the
    /// first 1000 and appends the terminal `I_DIAGNOSTICS_TRUNCATED` entry.
    #[test]
    fn truncates_at_cap_and_appends_terminal_entry() {
        let mut collector = DiagnosticCollector::new(1000);
        for i in 0..1500 {
            collector.push(warning(i));
        }

        assert_eq!(collector.len(), 1000);
        assert_eq!(collector.dropped(), 500);

        let diagnostics = collector.finalize();
        assert_eq!(diagnostics.len(), 1001, "1000 kept + 1 terminal");
        assert_eq!(diagnostics.last().unwrap().code, I_DIAGNOSTICS_TRUNCATED);
        assert_eq!(diagnostics.last().unwrap().severity, Severity::Info);
        assert!(diagnostics[..1000]
            .iter()
            .all(|d| d.severity == Severity::Warning));
        assert!(diagnostics[0].message.contains("0"));
        assert!(diagnostics[999].message.contains("999"));
        assert!(!diagnostics.iter().any(|d| d.message.contains("1499")));
    }

    /// `max_diagnostics = 0` is unlimited: nothing is dropped, no terminal entry.
    #[test]
    fn zero_means_unlimited() {
        let mut collector = DiagnosticCollector::new(0);
        for i in 0..1500 {
            assert!(collector.push(warning(i)));
        }
        assert_eq!(collector.dropped(), 0);
        let diagnostics = collector.finalize();
        assert_eq!(diagnostics.len(), 1500);
        assert!(!diagnostics
            .iter()
            .any(|d| d.code == I_DIAGNOSTICS_TRUNCATED));
    }

    /// Under the cap nothing is truncated.
    #[test]
    fn under_cap_keeps_everything() {
        let mut collector = DiagnosticCollector::new(10);
        for i in 0..10 {
            assert!(collector.push(warning(i)));
        }
        let diagnostics = collector.finalize();
        assert_eq!(diagnostics.len(), 10);
        assert!(!diagnostics
            .iter()
            .any(|d| d.code == I_DIAGNOSTICS_TRUNCATED));
    }

    /// The terminal entry is appended once, even if `finalize` is called twice.
    #[test]
    fn finalize_is_idempotent() {
        let mut collector = DiagnosticCollector::new(1);
        collector.push(warning(0));
        collector.push(warning(1));
        let first = collector.finalize();
        assert_eq!(first.len(), 2);
        assert_eq!(first[1].code, I_DIAGNOSTICS_TRUNCATED);
        assert!(collector.finalize().is_empty());
    }

    /// The cap is reported in the message exactly as documented.
    #[test]
    fn terminal_message_matches_documentation() {
        let mut collector = DiagnosticCollector::new(1000);
        for i in 0..1001 {
            collector.push(warning(i));
        }
        let diagnostics = collector.finalize();
        assert_eq!(
            diagnostics.last().unwrap().message,
            "diagnostics truncated at 1000; increase diagnostics.max_diagnostics to see more"
        );
    }
}
