//! Indentation tracking for the emitter.
//!
//! The emitter never thinks about column counts directly — it asks an
//! `Indent` for the current prefix and calls `indent()` / `dedent()` around
//! every block. The width comes from `GeneratorConfig::formatting.indent_width`
//! so the whole pipeline respects the user's formatting policy.

/// Tracks the current nesting depth and turns it into a whitespace prefix.
///
/// `Indent` is intentionally stateful: the emitter owns exactly one instance
/// per generation run and mutates it as it descends into function bodies,
/// control-flow blocks, and item braces.
#[derive(Debug, Clone)]
pub struct Indent {
    /// Spaces emitted per nesting level.
    width: usize,
    /// Current nesting depth (0 = column 0).
    level: usize,
}

impl Indent {
    /// Create an `Indent` with the given per-level width.
    pub fn new(width: usize) -> Self {
        Self { width, level: 0 }
    }

    /// Current nesting depth.
    pub fn level(&self) -> usize {
        self.level
    }

    /// Spaces per level.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Increase the nesting depth by one.
    pub fn indent(&mut self) {
        self.level += 1;
    }

    /// Decrease the nesting depth by one (never below zero).
    pub fn dedent(&mut self) {
        self.level = self.level.saturating_sub(1);
    }

    /// Return the whitespace prefix for the current depth.
    pub fn prefix(&self) -> String {
        " ".repeat(self.level * self.width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_tracks_depth() {
        let mut ind = Indent::new(4);
        assert_eq!(ind.prefix(), "");
        ind.indent();
        assert_eq!(ind.prefix(), "    ");
        ind.indent();
        assert_eq!(ind.prefix(), "        ");
        assert_eq!(ind.level(), 2);
    }

    #[test]
    fn dedent_never_goes_negative() {
        let mut ind = Indent::new(2);
        ind.dedent();
        ind.dedent();
        assert_eq!(ind.level(), 0);
        assert_eq!(ind.prefix(), "");
    }

    #[test]
    fn respects_custom_width() {
        let mut ind = Indent::new(1);
        ind.indent();
        ind.indent();
        assert_eq!(ind.prefix(), "  ");
    }
}
