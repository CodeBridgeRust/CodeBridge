//! C expression → Rust IR expression mapping.

use super::literal::IrStringLiteral;
use super::meta::IrNodeMeta;
use super::stmt::Stmt;
use super::types::IrType;

/// A Rust wrapper for expressions with diagnostics metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expr {
    /// Diagnostics metadata (span + original AST kind).
    pub meta: IrNodeMeta,
    /// The expression itself.
    pub expr: IrExpr,
}

/// All C expression forms mapped to Rust IR.
///
/// Each expression variant carries the children it needs:
/// - `BinaryExpr`, `AssignmentExpr`: left + right children
/// - `UnaryExpr`: single child
/// - `CallExpr`, `MemberExpr`, `IndexExpr`: typed access points
/// - `CastExpr`: target type + operand
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IrExpr {
    /// C identifier / variable / function reference.
    Identifier {
        /// The C identifier name.
        name: String,
    },

    /// C integer literal (may carry suffix like `UL`, `LL`).
    IntegerLiteral {
        /// The numeric value as a string (to handle arbitrary precision).
        value: String,
        /// The original C suffix (`ULL`, `LL`, `U`, etc.).
        suffix: Option<String>,
    },

    /// C floating-point literal.
    FloatLiteral {
        /// The literal value as a string.
        value: String,
        /// The original C suffix (`f`, `l`, `L`, etc.).
        suffix: Option<String>,
    },

    /// C string literal.
    StringLiteral(IrStringLiteral),

    /// C character literal.
    CharLiteral(super::literal::IrCharLiteral),

    /// `a <op> b` — all C binary operators.
    BinaryExpr {
        /// The operator (`+`, `-`, `*`, `/`, `%`, `==`, `!=`, `<`, `>`, `<=`, `>=`, `&&`, `||`, `&`, `|`, `^`, `<<`, `>>`).
        op: String,
        left: Box<Expr>,
        right: Box<Expr>,
    },

    /// `op a` or `a op` (postfix increment / decrement).
    UnaryExpr {
        /// The operator (`+`, `-`, `!`, `~`, `&` (address-of), `++`, `--`).
        op: String,
        operand: Box<Expr>,
    },

    /// `*p` — pointer dereference.
    ///
    /// Lowering routes the C dereference operator here (never `UnaryExpr`),
    /// and the emitter localises `unsafe` around it: `unsafe { (*p) }`
    /// (`docs/codegen-map.md` §3.7 — deref is always `unsafe` in Strict).
    Deref {
        /// The pointer operand.
        operand: Box<Expr>,
    },

    /// A Rust block expression `{ …stmts }` used as a value.
    ///
    /// Lowering builds this for C increment / decrement in value position —
    /// the `{ let __t = x; x += 1; __t }` (postfix) and `{ x += 1; x }`
    /// (prefix) idioms. The last statement may be a tail expression.
    Block {
        /// The block's statements; the final `IrStmt::Expression` renders as
        /// the block's tail value.
        stmts: Vec<Stmt>,
    },

    /// `a = b`, `a += b`, etc.
    AssignmentExpr {
        /// The operator (`=`, `+=`, `-=`, `*=`, `/=`, `%=`, `&=`, `|=`, `^=`, `<<=`, `>>=`).
        op: String,
        left: Box<Expr>,
        right: Box<Expr>,
    },

    /// `func(args...)` — function call.
    CallExpr {
        /// The callee (an identifier or a `*` dereference of a function pointer).
        callee: Box<Expr>,
        /// The argument expressions (in order).
        args: Vec<Expr>,
        /// The return type (used by the emitter to produce the Rust call syntax).
        ret_type: Box<IrType>,
    },

    /// `s.f` or `s->f` — struct/union member access.
    MemberExpr {
        /// The operator: `.` (direct) or `->` (via pointer).
        op: String,
        /// The struct/union/pointer expression.
        object: Box<Expr>,
        /// The member name.
        member: String,
        /// The object is a union: Rust field access is `unsafe`, so the emitter
        /// wraps it (`docs/codegen-map.md` §3.7 `MemberExpr`).
        is_union: bool,
    },

    /// `a[i]` — array / pointer indexing.
    IndexExpr {
        /// The array/pointer expression.
        base: Box<Expr>,
        /// The index expression.
        index: Box<Expr>,
        /// The base is a pointer: `unsafe { *base.add(index) }` instead of the
        /// bounds-checked `base[index]` (`docs/codegen-map.md` §3.7 `IndexExpr`).
        ptr_arith: bool,
    },

    /// `[value; count]` — Rust array-repeat expression. Used to zero-initialise
    /// declared arrays (`int a[3];` → `let a: [i32; 3] = [0; 3];`).
    ArrayRepeat {
        /// The repeated value expression.
        value: Box<Expr>,
        /// Number of elements.
        count: usize,
    },

    /// `core::ptr::addr_of!(place)` / `addr_of_mut!(place)` — C `&place` on an
    /// lvalue without creating a temporary (pointer init `T *p = &x;`). Keeps
    /// the pointer's provenance, so later writes through it are defined.
    AddrOf {
        /// The place expression (no `&` inside).
        place: Box<Expr>,
        /// `true` → `addr_of_mut!` (mutable target); `false` → `addr_of!`.
        mutable: bool,
    },

    /// `(type) expr` — C-style cast.
    CastExpr {
        /// The target type being cast to.
        target: Box<IrType>,
        /// The operand expression.
        operand: Box<Expr>,
        /// Function-pointer cast: Rust cannot `as`-cast a data pointer to a
        /// function pointer, so the emitter renders
        /// `unsafe { core::mem::transmute::<S, T>(expr) }`
        /// (`docs/codegen-map.md` §3.7 `CastExpr`).
        via_transmute: bool,
        /// Source type of the operand, required by `transmute` when
        /// `via_transmute` is set.
        source: Option<Box<IrType>>,
    },

    /// `cond ? then : else` — ternary / conditional expression.
    TernaryExpr {
        condition: Box<Expr>,
        then_branch: Box<Expr>,
        else_branch: Box<Expr>,
    },

    /// C truthiness coercion: `x` used as a boolean condition.
    ///
    /// The emitter renders this as `(x) != 0` so a C scalar (`int`, pointer,
    /// `_Bool`) tests against zero with exact C semantics — no implicit Rust
    /// `bool` conversion is performed in the emitter (`docs/codegen-map.md`
    /// §3.6). Lowering wraps every `if` / `while` / `do-while` / `for`
    /// condition in `Truthy`.
    Truthy {
        /// The scalar operand being tested against zero.
        operand: Box<Expr>,
    },

    /// `sizeof(type)` or `sizeof expr` (C11+ _Generic not yet).
    SizeofExpr {
        /// Whether this is `sizeof...` (variadic).
        is_variadic: bool,
        /// Either the type being sizeof'd or the operand (for `sizeof expr`).
        operand: SizeofOperand,
    },

    /// A construct lowering could not translate. It carries the source construct
    /// label, the reason and the already-lowered sub-expressions so the emitter
    /// can render `/* TODO: <reason>: <operands> */` plus a value-compatible
    /// placeholder (`docs/codegen-map.md` §3.7 `CallExpr`).
    Unsupported {
        /// Source construct label, e.g. `CallExpr`.
        kind: String,
        /// Why it could not be lowered, e.g. `macro invocation`.
        reason: String,
        /// Lowered operands, in source order, for the TODO comment.
        operands: Vec<Expr>,
    },
}

/// Operand for `sizeof` — either a type or an expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SizeofOperand {
    /// `sizeof(type_name)` — the type.
    Type(Box<IrType>),
    /// `sizeof expr` — the operand expression.
    Expr(Box<Expr>),
}
