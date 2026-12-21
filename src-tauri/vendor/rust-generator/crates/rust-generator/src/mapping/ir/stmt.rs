//! C statement → Rust IR statement mapping.

use super::expr::Expr;
use super::meta::IrNodeMeta;
use super::types::IrType;

/// A Rust wrapper for statements with diagnostics metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stmt {
    /// Diagnostics metadata (span + original AST kind).
    pub meta: IrNodeMeta,
    /// The statement itself.
    pub stmt: IrStmt,
}

/// All C statement forms mapped to Rust IR.
///
/// Control flow maps directly: `if` → `if`, `while` → `while`, etc.
/// C has no `let` statements — variable declarations become `Stmt::Decl`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IrStmt {
    /// `{ ... }` — compound statement / block.
    Compound {
        /// The statements inside the block.
        body: Vec<Stmt>,
    },

    /// `if (cond) then [else else]` — if / else-if / else.
    ///
    /// `elif` chains are represented as nested `if` inside `else`.
    If {
        condition: Expr,
        then_branch: Vec<Stmt>,
        else_branch: Option<Vec<Stmt>>,
    },

    /// `while (cond) body` — pre-test loop.
    While { condition: Expr, body: Vec<Stmt> },

    /// `loop { ... }` — Rust infinite loop.
    ///
    /// C `do { body } while (cond);` lowers to a `Loop` whose body is the
    /// original body statements followed by `If { !Truthy(cond) → [Break] }`
    /// (`docs/codegen-map.md` §3.6): the post-test exit lives inside the loop
    /// body, so no dedicated `do-while` IR node is required.
    Loop { body: Vec<Stmt> },

    /// Canonical C `for` lowered to a Rust range loop.
    ///
    /// `for (var = <const>; var < to; var++)` → `for var in from..to { body }`.
    /// A non-canonical `for` lowers to `Compound { init; While { cond, body +
    /// step } }` and never uses this node (`docs/codegen-map.md` §3.6).
    ForRange {
        /// Loop variable name (the emitter applies the keyword suffix).
        var: String,
        /// Inclusive lower bound — the `for`-init value.
        from: Expr,
        /// Exclusive upper bound — the `var < to` condition's right operand.
        to: Expr,
        /// Loop body statements.
        body: Vec<Stmt>,
    },

    /// `switch (expr) { cases... }` — switch statement.
    Switch {
        /// The controlling expression.
        condition: Expr,
        /// The compound body (contains case/default labels).
        body: Vec<Stmt>,
    },

    /// `case value:` — case label inside a switch.
    Case {
        /// The case value (integer literal or expression).
        value: Expr,
        /// Statements belonging to this case.
        body: Vec<Stmt>,
    },

    /// `default:` — default label inside a switch.
    Default {
        /// Statements belonging to the default label.
        body: Vec<Stmt>,
    },

    /// `match scrutinee { pattern => { body } ... }` — a `switch` lowered
    /// without fallthrough (`docs/codegen-map.md` §3.6).
    Match {
        /// The controlling expression.
        scrutinee: Expr,
        /// The arms, source order; the `_` arm (if any) is moved last.
        arms: Vec<MatchArm>,
    },

    /// `'label: loop { ... }` — labeled infinite loop.
    ///
    /// A `switch` **with** fallthrough lowers to a labeled `loop` whose body
    /// is an `if __sw == C { ... }` chain ending in `break 'label;`
    /// (ТЗ §13.12). A nested `match` is forbidden for fallthrough switches.
    LoopLabeled {
        /// Loop label name (the emitter renders it as `'{label}`).
        label: String,
        /// Loop body statements.
        body: Vec<Stmt>,
    },

    /// `break 'label;` — labeled break (switch fallthrough machinery).
    BreakTo {
        /// Target loop label name (rendered as `break '{label};`).
        label: String,
    },

    /// `let [mut] name[: ty] [= init];` — compiler-generated local binding.
    ///
    /// Used only for lowering-synthesised names (`__sw` for fallthrough
    /// switches, `__state` for the `goto` state machine). The state-machine
    /// binding lives **inside** the function body, never at module level
    /// (`docs/codegen-map.md` §3.6 `GotoStatement`).
    Let {
        /// Binding name (emitted through the identifier sanitiser).
        name: String,
        /// Whether the binding is `mut`.
        mutable: bool,
        /// Optional type annotation.
        ty: Option<IrType>,
        /// Optional initialiser.
        init: Option<Expr>,
    },

    /// `return [expr];` — return statement.
    Return {
        /// `None` → bare `return;` (void return).
        value: Option<Expr>,
    },

    /// `break;` — break out of enclosing loop/switch.
    Break,

    /// `continue;` — skip to next iteration.
    Continue,

    /// `goto label;` — unconditional jump.
    ///
    /// `GotoStatement` + `LabelStatement` in a function body are rewritten by
    /// lowering into a `let mut __state … loop { match __state … }` state
    /// machine (ТЗ §13.13) built from this node list — a `Goto` reaching the
    /// emitter means the jump crossed block boundaries and only a
    /// `W_UNSUPPORTED_CONSTRUCT` fallback remains.
    Goto {
        /// The target label name.
        label: String,
    },

    /// `label:` — a label that `goto` can target.
    Label {
        /// The label name.
        label: String,
        /// The statement the label points to.
        body: Box<Stmt>,
    },

    /// `expr;` — a bare expression statement.
    Expression(Expr),
}

/// One arm of an `IrStmt::Match`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchArm {
    /// Arm pattern.
    pub pattern: MatchPattern,
    /// Arm body statements (`switch`-level `break` already elided).
    pub body: Vec<Stmt>,
}

/// Pattern of a `match` arm lowered from `case` / `default`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MatchPattern {
    /// Integer-literal pattern (`case 1:` → `1 =>`).
    Literal {
        /// Literal text, emitted verbatim.
        value: String,
    },
    /// Non-literal constant expression (`case CONST:` → `const { CONST } =>`).
    Const {
        /// The constant expression.
        expr: Expr,
    },
    /// Catch-all `_ =>` (lowered `default:`).
    Default,
}
