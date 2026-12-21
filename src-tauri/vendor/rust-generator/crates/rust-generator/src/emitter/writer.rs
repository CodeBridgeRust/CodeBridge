//! Streaming code writer.
//!
//! The emitter never accumulates the generated program in memory. Every
//! construct is pushed straight into a `std::io::Write` sink through
//! `CodeWriter`, which also owns the indentation state and latches the first
//! I/O failure so the traversal can continue without propagating errors at
//! every leaf.
//!
//! `CodeWriter` is deliberately free of any notion of a source language: it
//! only knows about lines, indentation, and byte sinks.

use std::io::Write;

use super::indent::Indent;

/// A line-oriented, indentation-aware wrapper around a byte sink.
///
/// All `write_*` methods are best-effort: once an I/O error is observed it is
/// stored and later surfaced by [`CodeWriter::finish`], so a broken pipe deep
/// inside a nested block does not derail the traversal.
pub struct CodeWriter<'a> {
    sink: &'a mut dyn Write,
    indent: Indent,
    error: Option<std::io::Error>,
    line_count: usize,
}

impl<'a> CodeWriter<'a> {
    /// Wrap `sink`, using `indent_width` spaces per nesting level.
    pub fn new(sink: &'a mut dyn Write, indent_width: usize) -> Self {
        Self {
            sink,
            indent: Indent::new(indent_width),
            error: None,
            line_count: 0,
        }
    }

    /// Enter a deeper nesting level.
    pub fn indent(&mut self) {
        self.indent.indent();
    }

    /// Leave the current nesting level.
    pub fn dedent(&mut self) {
        self.indent.dedent();
    }

    /// Current indentation prefix.
    pub fn prefix(&self) -> String {
        self.indent.prefix()
    }

    /// Write `text` on its own line, prefixed by the current indentation.
    ///
    /// An empty `text` emits a bare newline (no trailing spaces on blank lines).
    pub fn write_line(&mut self, text: &str) {
        if text.is_empty() {
            self.write_raw_bytes(b"\n");
        } else {
            let prefix = self.indent.prefix();
            self.write_raw_str(&prefix);
            self.write_raw_str(text);
            self.write_raw_bytes(b"\n");
        }
        self.line_count += 1;
    }

    /// Write text with no leading indentation and no trailing newline — used
    /// to build a line incrementally (e.g. `if ... {`).
    pub fn write_inline(&mut self, text: &str) {
        self.write_raw_str(text);
    }

    /// Emit a single-line `//` comment at the current indentation.
    pub fn write_comment(&mut self, text: &str) {
        self.write_line(&format!("// {text}"));
    }

    /// Total number of logical lines emitted so far.
    pub fn line_count(&self) -> usize {
        self.line_count
    }

    /// The first I/O error observed, if any.
    pub fn error(&self) -> Option<&std::io::Error> {
        self.error.as_ref()
    }

    /// Consume the writer and return any latched I/O error.
    pub fn finish(self) -> std::io::Result<()> {
        match self.error {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }

    // --- internal primitives ---------------------------------------------

    fn write_raw_str(&mut self, text: &str) {
        self.write_raw_bytes(text.as_bytes());
    }

    fn write_raw_bytes(&mut self, bytes: &[u8]) {
        if self.error.is_some() {
            return;
        }
        if let Err(err) = self.sink.write_all(bytes) {
            // Latch only the first error; later calls short-circuit.
            self.error = Some(err);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_indented_lines() {
        let mut buf: Vec<u8> = Vec::new();
        {
            let mut w = CodeWriter::new(&mut buf, 2);
            w.write_line("fn main() {");
            w.indent();
            w.write_line("let x = 0;");
            w.dedent();
            w.write_line("}");
        }
        let out = String::from_utf8(buf).unwrap();
        assert_eq!(out, "fn main() {\n  let x = 0;\n}\n");
    }

    #[test]
    fn blank_line_has_no_trailing_spaces() {
        let mut buf: Vec<u8> = Vec::new();
        {
            let mut w = CodeWriter::new(&mut buf, 4);
            w.indent();
            w.write_line("");
        }
        assert_eq!(String::from_utf8(buf).unwrap(), "\n");
    }

    #[test]
    fn latches_first_io_error() {
        struct Failing;
        impl Write for Failing {
            fn write(&mut self, _b: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("boom"))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut sink = Failing;
        let mut w = CodeWriter::new(&mut sink, 4);
        w.write_line("a");
        w.write_line("b");
        assert!(w.error().is_some());
        assert!(w.finish().is_err());
    }
}
