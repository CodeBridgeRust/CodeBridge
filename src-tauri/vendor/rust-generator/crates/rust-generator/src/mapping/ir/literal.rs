//! Literal types: character and string literals with C encoding information.

/// C character-literal prefix (encoding modifier).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CharPrefix {
    /// Narrow (char*) — the default for single-quoted literals.
    #[default]
    Narrow,
    /// Wide (wchar_t*) — L prefix.
    L,
    /// UTF-32 (char32_t*) — U prefix.
    U,
    /// UTF-16 (char16_t*) — `u` prefix (lossy stub → `0 as u16`).
    U16,
    /// UTF-8 (char8_t*) — u8 (C23) prefix.
    U8,
}

/// Context of a string literal — determines the Rust type to emit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StringContext {
    /// Passed to a function expecting `*const c_char` — emit as `b"..."` (Cow<str>).
    Pointer,
    /// Used as an inline array — emit as `[u8; N]`.
    Array,
    /// Used as an inline array of signed `char` (`i8` in the generator's
    /// type map) — emit as `b"…\0".map(|c| c as i8)`, because byte-string
    /// literals are `[u8; N]`.
    SignedCharArray,
    /// Used with `std::ffi::CStr::from_bytes_with_nul` / `c"..."` — emit as `b"...\0"`.
    CStr,
    /// Unclear context (fallback) — emit as `b"..."` with a TODO comment.
    #[default]
    Unknown,
}

/// A C character literal with encoding and lossiness information.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IrCharLiteral {
    /// The character value (already decoded, may be a placeholder for lossy cases).
    pub value: char,
    /// The C prefix / encoding modifier.
    pub prefix: CharPrefix,
    /// Whether the original C literal contained lossy / non-UTF-8 bytes.
    pub lossy: bool,
}

/// A C string literal with context information.
///
/// The `value` does **not** include the trailing null — that is added
/// by the emitter depending on `context`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IrStringLiteral {
    /// The decoded string value (without surrounding quotes).
    pub value: String,
    /// Determines what Rust type the emitter should produce.
    pub context: StringContext,
}
