//! C → Rust type mapping.
//!
//! Every `IrType` variant carries the span of the original C type so
//! the emitter can produce accurate diagnostic spans.

use super::meta::IrNodeMeta;

/// A Rust wrapper that pairs any IR type with its source location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spanned {
    /// Diagnostics metadata (span + original AST kind).
    pub meta: IrNodeMeta,
    /// The actual type.
    pub ty: IrType,
    /// Declarator name (function parameter / variable). Empty when the C
    /// source has no name (unnamed parameter, anonymous struct, …).
    pub name: String,
}

/// C type representation mapped to Rust equivalents.
///
/// `IrType::Void` in a return-position signals the emitter to omit
/// the `-> R` arrow entirely (C `void` return → no arrow in Rust).
///
/// `*mut` vs `*const` is determined by whether the pointer is qualified
/// as `const` (C `const T*` → Rust `*const T`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IrType {
    // --- Primitive types ---
    /// C `void` / Rust `core::ffi::c_void` in value position; in a return
    /// position the emitter omits the `-> R` arrow (`emitter::return_arrow`).
    Void,
    /// C `bool` / Rust `bool`.
    Bool,
    /// C `char` / Rust `char`.
    Char,
    /// C signed integers: `char`, `short`, `int`, `long`, `long long`.
    Int(IrIntKind),
    /// C unsigned integers: `unsigned char`, `unsigned short`, `unsigned int`, `unsigned long`, `unsigned long long`.
    UInt(IrUIntKind),
    /// C floating-point types: `float`, `double`, `long double`.
    Float(IrFloatKind),
    /// C `size_t` / Rust `usize`.
    Usize,
    /// C `ssize_t` / `ptrdiff_t` / Rust `isize`.
    Isize,

    // --- Composite types ---
    /// C pointer: `T*` or `T const *`.
    Pointer(Box<IrType>, bool /* const-qualified */),
    /// C array: `T[N]` (size may be `None` for incomplete/variably-sized arrays).
    Array(Box<IrType>, Option<usize>),
    /// C function type: `(args...) -> Ret`.
    Function {
        /// Return type (may be `Void`).
        ret: Box<IrType>,
        /// Parameter types (each is a `Spanned` to preserve the parameter's span).
        params: Vec<Spanned>,
        /// Whether the function accepts a variable number of arguments.
        variadic: bool,
    },

    // --- Named types (typedef / struct/union/enum tags) ---
    /// A typedef'd or struct/union/enum-tagged type (name provided by the
    /// emitter, which resolves to a Rust type).
    Named {
        /// The C identifier / tag name.
        name: String,
    },

    /// A type alias created by `typedef`.
    Typedef {
        /// The name of the typedef.
        name: String,
    },

    /// An unrepresentable / partially-supported type (VLA size, cyclic
    /// typedef chain, unknown specifier). The emitter renders it as an
    /// inline comment plus `()` so the output stays syntactically valid.
    Opaque {
        /// Human-readable reason surfaced in the emitted comment and the
        /// matching `W_UNSUPPORTED_CONSTRUCT` diagnostic.
        reason: String,
    },
}

/// Signed integer kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IrIntKind {
    /// `char` (may be signed or unsigned depending on platform).
    Char,
    /// `short` / `short int`.
    Short,
    /// `int` / `signed` / `signed int`.
    Int,
    /// `long` / `long int` / `signed long`.
    Long,
    /// `long long` / `long long int` / `signed long long`.
    LongLong,
}

/// Unsigned integer kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IrUIntKind {
    /// `unsigned char`.
    UChar,
    /// `unsigned short` / `unsigned short int`.
    UShort,
    /// `unsigned int` / `unsigned`.
    UInt,
    /// `unsigned long` / `unsigned long int`.
    ULong,
    /// `unsigned long long` / `unsigned long long int`.
    ULongLong,
}

/// Floating-point kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IrFloatKind {
    /// `float`.
    Float,
    /// `double`.
    Double,
    /// `long double`.
    LongDouble,
}
