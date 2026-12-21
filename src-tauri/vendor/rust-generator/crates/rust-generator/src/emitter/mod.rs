//! Rust emitter: walks the lowered IR and streams Rust source.
//!
//! The emitter is the last stage of the pipeline. It consumes exactly two
//! things — a lowered [`IrModule`] and a [`GeneratorConfig`] — and turns the
//! language-agnostic item / statement / expression trees into Rust text.
//!
//! ## Architectural invariant
//!
//! The emitter depends only on the IR container and the configuration. It
//! never references the source node model and never reaches back into the
//! language-specific lowering code. Every branch here matches on IR variants
//! (`IrItem`, `IrStmt`, `IrExpr`, `IrType`) — never on a source node kind.
//! This invariant is enforced by `tests/no_source_language_in_emitter.rs`.
//!
//! ## Emission rules baked into this module
//!
//! - `#[repr(C)]` is emitted on every struct and union.
//! - `extern "C"` is emitted on every function (definition or prototype).
//! - A `Void` return omits the `-> R` arrow entirely (never `-> ()`).
//! - `goto` lowering introduces `__state` as a local inside the function
//!   body only — never at module level.
//! - `unsafe` is emitted as a localized block (`unsafe { … }`) under the
//!   `Strict` strategy, or as an `unsafe fn` wrapper under `Unsafe`
//!   (`docs/codegen-map.md` §3.8); the emitter never decides *which*
//!   expression needs it — that is the lowering's decision, carried by IR flags.
//! - Literals are rendered from the IR's context/prefix fields only
//!   (`docs/codegen-map.md` §3.13): the emitter never infers them.

pub mod indent;
pub mod keywords;
pub mod writer;

use std::io::Write;

use crate::config::{GeneratorConfig, UnsafeStrategy, Visibility};
use crate::mapping::ir::expr::IrExpr;
use crate::mapping::ir::stmt::IrStmt;
use crate::mapping::ir::{
    CharPrefix, EnumVariant, Expr, IrCharLiteral, IrFloatKind, IrIntKind, IrItem, IrModule,
    IrStringLiteral, IrType, IrUIntKind, Item, MatchPattern, SizeofOperand, Spanned, Stmt,
    StringContext, StructField,
};

use keywords::sanitize_identifier;
use writer::CodeWriter;

// ---------------------------------------------------------------------------
// Public entry points
// ---------------------------------------------------------------------------

/// The emitter instance for one generation run.
///
/// Holds only the configuration; all traversal state lives in the [`CodeWriter`]
/// passed to [`Emitter::emit`].
pub struct Emitter<'a> {
    config: &'a GeneratorConfig,
}

impl<'a> Emitter<'a> {
    /// Create an emitter bound to `config`.
    pub fn new(config: &'a GeneratorConfig) -> Self {
        Self { config }
    }

    /// Walk `module` and stream Rust source into `sink`.
    ///
    /// Returns the first I/O error observed by the writer, if any. An empty
    /// module (no items) writes nothing and yields `Ok(())`.
    pub fn emit(&self, module: &IrModule, sink: &mut dyn Write) -> std::io::Result<()> {
        let mut w = CodeWriter::new(sink, self.config.formatting.indent_width);
        let item_count = module.items.len();
        for (idx, item) in module.items.iter().enumerate() {
            self.emit_item(&mut w, item);
            if idx + 1 < item_count {
                w.write_line("");
            }
        }
        w.finish()
    }

    // -- items --------------------------------------------------------------

    fn emit_item(&self, w: &mut CodeWriter<'_>, item: &Item) {
        match &item.item {
            IrItem::Function {
                name,
                ret,
                params,
                body,
                storage_class,
            } => self.emit_function(w, name, ret, params, body.as_deref(), storage_class),
            IrItem::ExternFnDecl {
                abi,
                name,
                ret,
                params,
            } => self.emit_extern_fn_decl(w, abi, name, ret, params),
            IrItem::Comment { text } => w.write_comment(text),
            IrItem::IncludeMacro { path } => {
                // `path` is already escaped by the lowering (`util::escape`).
                w.write_line(&format!("include!(\"{path}\");"));
            }
            IrItem::Const { name, value } => {
                let ident = self.sanitize(name);
                // `_` is the spec-mandated placeholder annotation
                // (`docs/codegen-map.md` §3.9: `pub const NAME: _ = value;`).
                w.write_line(&format!("{}const {ident}: _ = {value};", self.vis()));
            }
            IrItem::CompileError { message } => {
                w.write_line(&format!("compile_error!(\"{message}\");"));
            }
            IrItem::CfgBlock {
                condition,
                then_items,
                else_items,
            } => {
                for item in then_items {
                    w.write_line(&format!("#[cfg({condition})]"));
                    self.emit_item(w, item);
                }
                for item in else_items {
                    w.write_line(&format!("#[cfg(not({condition}))]"));
                    self.emit_item(w, item);
                }
            }
            IrItem::Typedef { name, aliased } => {
                let ident = self.sanitize(name);
                let ty = self.type_to_string(&aliased.ty);
                w.write_line(&format!("{}type {ident} = {ty};", self.vis()));
            }
            IrItem::Struct { name, fields, .. } => {
                self.emit_composite(w, "struct", name.as_deref(), fields)
            }
            IrItem::Union { name, members, .. } => {
                self.emit_composite(w, "union", name.as_deref(), members)
            }
            IrItem::Enum {
                name,
                underlying_type,
                variants,
                ..
            } => self.emit_enum(w, name.as_deref(), underlying_type.as_ref(), variants),
            IrItem::Variable {
                name,
                ty,
                init,
                storage_class,
            } => self.emit_variable(w, name, &ty.ty, init.as_ref(), storage_class),
        }
    }

    fn emit_function(
        &self,
        w: &mut CodeWriter<'_>,
        name: &str,
        ret: &Spanned,
        params: &[Spanned],
        body: Option<&[Stmt]>,
        storage_class: &str,
    ) {
        let ident = self.sanitize(name);
        let args = params
            .iter()
            .map(|p| {
                let pname = if p.name.is_empty() {
                    "_".to_string()
                } else {
                    self.sanitize(&p.name)
                };
                format!("{pname}: {}", self.type_to_string(&p.ty))
            })
            .collect::<Vec<_>>()
            .join(", ");
        // void return → no arrow at all.
        let arrow = return_arrow(&ret.ty, self);

        // A prototype has no body: emit it inside an `extern "C"` block so the
        // `extern "C"` linkage is still present for every function.
        let body = match body {
            Some(body) => body,
            None => {
                self.emit_extern_fn_decl(w, "C", name, ret, params);
                return;
            }
        };

        // `static` linkage keeps the item private regardless of configured
        // visibility; everything else honours the config.
        let vis = if storage_class.contains("static") {
            ""
        } else {
            self.vis()
        };

        w.write_line(&format!(
            "{vis}unsafe extern \"C\" fn {ident}({args}){arrow} {{"
        ));
        w.indent();
        // goto lowering: `__state` is a function-local, never module-level.
        if body_has_goto(body) {
            w.write_line("let mut __state: i32 = 0;");
        }
        self.emit_stmts(w, body);
        w.dedent();
        w.write_line("}");
    }

    /// Prototype rendering: `extern "C" { pub fn name(args) -> R; }`
    /// (`docs/codegen-map.md` §3.2, ТЗ §5.7). A `void` return omits the arrow.
    fn emit_extern_fn_decl(
        &self,
        w: &mut CodeWriter<'_>,
        abi: &str,
        name: &str,
        ret: &Spanned,
        params: &[Spanned],
    ) {
        let ident = self.sanitize(name);
        let args = params
            .iter()
            .map(|p| {
                let pname = if p.name.is_empty() {
                    "_".to_string()
                } else {
                    self.sanitize(&p.name)
                };
                format!("{pname}: {}", self.type_to_string(&p.ty))
            })
            .collect::<Vec<_>>()
            .join(", ");
        let arrow = return_arrow(&ret.ty, self);

        w.write_line(&format!("extern \"{abi}\" {{"));
        w.indent();
        w.write_line(&format!("{}fn {ident}({args}){arrow};", self.vis()));
        w.dedent();
        w.write_line("}");
    }

    fn emit_composite(
        &self,
        w: &mut CodeWriter<'_>,
        keyword: &str,
        name: Option<&str>,
        fields: &[StructField],
    ) {
        w.write_line("#[repr(C)]");
        let ident = match name {
            Some(n) => self.sanitize(n),
            None => "__anon".to_string(),
        };
        w.write_line(&format!("{}{keyword} {ident} {{", self.vis()));
        w.indent();
        for (idx, field) in fields.iter().enumerate() {
            let fname = match &field.name {
                Some(n) => self.sanitize(n),
                None => format!("field_{idx}"),
            };
            let ty = self.type_to_string(&field.ty.ty);
            match field.bit_width {
                Some(bits) => {
                    // repr(C) cannot express C bitfields directly.
                    w.write_line(&format!("pub {fname}: {ty}, // bitfield: {bits} bits"));
                }
                None => w.write_line(&format!("pub {fname}: {ty},")),
            }
        }
        w.dedent();
        w.write_line("}");
    }

    fn emit_enum(
        &self,
        w: &mut CodeWriter<'_>,
        name: Option<&str>,
        underlying: Option<&Spanned>,
        variants: &[EnumVariant],
    ) {
        // A C `enum` is NOT lowered to a Rust `enum`: it becomes an integer
        // type alias plus one `const` per enumerator (docs/codegen-map.md §3.4).
        let base = match underlying {
            Some(spanned) => self.type_to_string(&spanned.ty),
            None => "i32".to_string(),
        };
        let ident = match name {
            Some(n) => self.sanitize(n),
            None => "__anon".to_string(),
        };
        w.write_line(&format!("{}type {ident} = {base};", self.vis()));
        for variant in variants {
            let vname = self.sanitize(&variant.name);
            let value = match &variant.value {
                Some(expr) => expr_value(expr),
                None => "0".to_string(),
            };
            w.write_line(&format!("{}const {vname}: {ident} = {value};", self.vis()));
        }
    }

    fn emit_variable(
        &self,
        w: &mut CodeWriter<'_>,
        name: &str,
        ty: &IrType,
        init: Option<&Expr>,
        storage_class: &str,
    ) {
        let ident = self.sanitize(name);
        let ty_str = self.type_to_string(ty);
        let init_str = match init {
            Some(expr) => self.expr_to_string(expr),
            None => "0".to_string(),
        };
        if storage_class.contains("extern") {
            w.write_line("extern \"C\" {");
            w.indent();
            w.write_line(&format!("static {ident}: {ty_str};"));
            w.dedent();
            w.write_line("}");
        } else {
            w.write_line(&format!(
                "{}static mut {ident}: {ty_str} = {init_str};",
                self.vis()
            ));
        }
    }

    // -- statements ---------------------------------------------------------

    fn emit_stmts(&self, w: &mut CodeWriter<'_>, stmts: &[Stmt]) {
        for stmt in stmts {
            self.emit_stmt(w, stmt);
        }
    }

    fn emit_stmt(&self, w: &mut CodeWriter<'_>, stmt: &Stmt) {
        match &stmt.stmt {
            IrStmt::Compound { body } => {
                w.write_line("{");
                w.indent();
                self.emit_stmts(w, body);
                w.dedent();
                w.write_line("}");
            }
            IrStmt::If {
                condition,
                then_branch,
                else_branch,
            } => {
                w.write_line(&format!("if {} {{", self.cond_to_string(condition)));
                w.indent();
                self.emit_stmts(w, then_branch);
                w.dedent();
                match else_branch {
                    Some(alt) => {
                        w.write_line("} else {");
                        w.indent();
                        self.emit_stmts(w, alt);
                        w.dedent();
                        w.write_line("}");
                    }
                    None => w.write_line("}"),
                }
            }
            IrStmt::While { condition, body } => {
                w.write_line(&format!("while {} {{", self.cond_to_string(condition)));
                w.indent();
                self.emit_stmts(w, body);
                w.dedent();
                w.write_line("}");
            }
            IrStmt::Loop { body } => {
                w.write_line("loop {");
                w.indent();
                self.emit_stmts(w, body);
                w.dedent();
                w.write_line("}");
            }
            IrStmt::ForRange {
                var,
                from,
                to,
                body,
            } => {
                let ident = self.sanitize(var);
                w.write_line(&format!(
                    "for {ident} in {}..{} {{",
                    self.expr_to_string(from),
                    self.expr_to_string(to)
                ));
                w.indent();
                self.emit_stmts(w, body);
                w.dedent();
                w.write_line("}");
            }
            IrStmt::Switch { condition, body } => {
                w.write_comment(&format!(
                    "switch on {} (match lowering pending)",
                    self.expr_to_string(condition)
                ));
                self.emit_stmts(w, body);
            }
            IrStmt::Case { value, body } => {
                w.write_comment(&format!("case {}", self.expr_to_string(value)));
                self.emit_stmts(w, body);
            }
            IrStmt::Default { body } => {
                w.write_comment("default");
                self.emit_stmts(w, body);
            }
            IrStmt::Match { scrutinee, arms } => {
                w.write_line(&format!("match {} {{", self.expr_to_string(scrutinee)));
                w.indent();
                for arm in arms {
                    let pattern = match &arm.pattern {
                        MatchPattern::Literal { value } => value.clone(),
                        MatchPattern::Const { expr } => {
                            format!("const {{ {} }}", self.expr_to_string(expr))
                        }
                        MatchPattern::Default => "_".to_string(),
                    };
                    w.write_line(&format!("{pattern} => {{"));
                    w.indent();
                    self.emit_stmts(w, &arm.body);
                    w.dedent();
                    w.write_line("}");
                }
                w.dedent();
                w.write_line("}");
            }
            IrStmt::LoopLabeled { label, body } => {
                w.write_line(&format!("'{label}: loop {{"));
                w.indent();
                self.emit_stmts(w, body);
                w.dedent();
                w.write_line("}");
            }
            IrStmt::BreakTo { label } => {
                w.write_line(&format!("break '{label};"));
            }
            IrStmt::Let {
                name,
                mutable,
                ty,
                init,
            } => {
                let ident = self.sanitize(name);
                let mutability = if *mutable { "mut " } else { "" };
                let annotation = match ty {
                    Some(t) => format!(": {}", self.type_to_string(t)),
                    None => String::new(),
                };
                let value = match init {
                    Some(e) => format!(" = {}", self.expr_to_string(e)),
                    None => String::new(),
                };
                w.write_line(&format!("let {mutability}{ident}{annotation}{value};"));
            }
            IrStmt::Return { value } => match value {
                Some(expr) => w.write_line(&format!("return {};", self.expr_to_string(expr))),
                None => w.write_line("return;"),
            },
            IrStmt::Break => w.write_line("break;"),
            IrStmt::Continue => w.write_line("continue;"),
            IrStmt::Goto { label } => {
                // goto lowering via `__state` is a later stage; record the jump.
                w.write_comment(&format!("goto {label}"));
            }
            IrStmt::Label { label, body } => {
                w.write_comment(label);
                self.emit_stmt(w, body);
            }
            IrStmt::Expression(expr) => w.write_line(&format!("{};", self.expr_to_string(expr))),
        }
    }

    // -- expressions --------------------------------------------------------

    /// Render a control-flow condition. `if` / `while` conditions must not be
    /// wrapped in parentheses (`unused_parens` under `rustc -D warnings`), so
    /// a top-level binary emits without its wrapper; operands keep their own
    /// grouping.
    fn cond_to_string(&self, expr: &Expr) -> String {
        match &expr.expr {
            IrExpr::BinaryExpr { op, left, right } => {
                format!(
                    "{} {op} {}",
                    self.expr_to_string(left),
                    self.expr_to_string(right)
                )
            }
            _ => self.expr_to_string(expr),
        }
    }

    fn expr_to_string(&self, expr: &Expr) -> String {
        match &expr.expr {
            IrExpr::Identifier { name } => self.sanitize(name),
            IrExpr::IntegerLiteral { value, .. } => value.clone(),
            IrExpr::FloatLiteral { value, .. } => value.clone(),
            IrExpr::StringLiteral(lit) => self.string_literal(lit),
            IrExpr::CharLiteral(lit) => char_literal(lit),
            IrExpr::BinaryExpr { op, left, right } => {
                let rust_op = op.as_str();
                format!(
                    "({} {rust_op} {})",
                    self.expr_to_string(left),
                    self.expr_to_string(right)
                )
            }
            IrExpr::UnaryExpr { op, operand } => {
                let target = self.expr_to_string(operand);
                match op.as_str() {
                    "-" => format!("-{target}"),
                    // `!` binds tighter than `!=`, so a `Truthy` operand must be
                    // parenthesized to yield `!(x != 0)` and not `(!x) != 0`.
                    "!" => format!("!({target})"),
                    "~" => format!("!({target})"),
                    "*" => format!("(*{target})"),
                    "&" => format!("&{target}"),
                    "++" => format!("({target} + 1)"),
                    "--" => format!("({target} - 1)"),
                    other => format!("{other}{target}"),
                }
            }
            // Dereference: `unsafe` is localised here — the IR marks the
            // access, the emitter never spreads `unsafe` heuristically.
            IrExpr::Deref { operand } => {
                self.unsafe_block(format!("(*{})", self.expr_to_string(operand)))
            }
            IrExpr::Block { stmts } => self.inline_block(stmts),
            IrExpr::AssignmentExpr { op, left, right } => {
                // Assignment into a dereferenced pointer: the LHS `unsafe`
                // wrapper would turn the place into a value (`unsafe { … } = x`
                // is not an assignment). Render the place directly — the
                // enclosing `unsafe extern "C" fn` body already provides the
                // unsafe context.
                match &left.expr {
                    IrExpr::Deref { operand } => format!(
                        "(*{}) {op} {}",
                        self.expr_to_string(operand),
                        self.expr_to_string(right)
                    ),
                    // Pointer arithmetic assignment (`p[i] = x` on a raw
                    // pointer) — same reason: render the place, no `unsafe`
                    // block around the target.
                    IrExpr::IndexExpr {
                        base,
                        index,
                        ptr_arith: true,
                    } => format!(
                        "(*{}.add({})) {op} {}",
                        self.expr_to_string(base),
                        self.expr_to_string(index),
                        self.expr_to_string(right)
                    ),
                    _ => format!(
                        "{} {op} {}",
                        self.expr_to_string(left),
                        self.expr_to_string(right)
                    ),
                }
            }
            IrExpr::CallExpr { callee, args, .. } => {
                let rendered = args
                    .iter()
                    .map(|a| self.expr_to_string(a))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{}({rendered})", self.expr_to_string(callee))
            }
            // `->` and union access are `unsafe` in Rust; the lowering flags
            // which access needs the wrapper (`docs/codegen-map.md` §3.7).
            IrExpr::MemberExpr {
                op,
                object,
                member,
                is_union,
            } => {
                let obj = self.expr_to_string(object);
                let field = self.sanitize(member);
                let access = if op == "->" {
                    format!("(*{obj}).{field}")
                } else {
                    format!("{obj}.{field}")
                };
                if op == "->" || *is_union {
                    self.unsafe_block(access)
                } else {
                    access
                }
            }
            IrExpr::IndexExpr {
                base,
                index,
                ptr_arith,
            } => {
                let b = self.expr_to_string(base);
                let i = self.expr_to_string(index);
                if *ptr_arith {
                    self.unsafe_block(format!("*{b}.add({i})"))
                } else {
                    format!("{b}[{i}]")
                }
            }
            IrExpr::ArrayRepeat { value, count } => {
                format!("[{}; {}]", self.expr_to_string(value), count)
            }
            IrExpr::AddrOf { place, mutable } => {
                let macro_name = if *mutable { "addr_of_mut!" } else { "addr_of!" };
                format!("core::ptr::{macro_name}({})", self.expr_to_string(place))
            }
            IrExpr::CastExpr {
                target,
                operand,
                via_transmute,
                source,
            } => {
                let value = self.expr_to_string(operand);
                let to = self.type_to_string(target);
                if *via_transmute {
                    // Rust cannot `as`-cast a data pointer to a function pointer.
                    let from = match source {
                        Some(t) => self.type_to_string(t),
                        None => "*mut core::ffi::c_void".to_string(),
                    };
                    return self
                        .unsafe_block(format!("core::mem::transmute::<{from}, {to}>({value})"));
                }
                format!("({value} as {to})")
            }
            // A construct lowering could not translate: the TODO comment plus a
            // value-compatible placeholder keeps the output compilable.
            IrExpr::Unsupported {
                kind,
                reason,
                operands,
            } => {
                let detail = match operands.as_slice() {
                    [] => String::new(),
                    [first] => self.expr_to_string(first),
                    [callee, args @ ..] if kind.as_str() == "CallExpr" => format!(
                        "{}({})",
                        self.expr_to_string(callee),
                        args.iter()
                            .map(|a| self.expr_to_string(a))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    parts => parts
                        .iter()
                        .map(|o| self.expr_to_string(o))
                        .collect::<Vec<_>>()
                        .join(", "),
                };
                let comment = if detail.is_empty() {
                    format!("/* TODO: {reason} */")
                } else {
                    format!("/* TODO: {reason}: {detail} */")
                };
                format!("{comment} unreachable!()")
            }
            IrExpr::TernaryExpr {
                condition,
                then_branch,
                else_branch,
            } => format!(
                "if {} {{ {} }} else {{ {} }}",
                self.expr_to_string(condition),
                self.expr_to_string(then_branch),
                self.expr_to_string(else_branch)
            ),
            IrExpr::Truthy { operand } => format!("({}) != 0", self.expr_to_string(operand)),
            IrExpr::SizeofExpr { operand, .. } => match operand {
                SizeofOperand::Type(ty) => {
                    format!("core::mem::size_of::<{}>()", self.type_to_string(ty))
                }
                SizeofOperand::Expr(e) => {
                    format!("core::mem::size_of_val(&{})", self.expr_to_string(e))
                }
            },
        }
    }

    /// Apply the `StringContext` chosen by lowering (codegen-map §3.12). The
    /// emitter never decides the context itself.
    fn string_literal(&self, lit: &IrStringLiteral) -> String {
        match lit.context {
            StringContext::Pointer => format!("c\"{}\".as_ptr()", escape_c_string(&lit.value)),
            // The C object is an array of `char`, so the NUL is part of the value.
            StringContext::Array => format!("*b\"{}\\0\"", escape_byte_string(&lit.value)),
            StringContext::SignedCharArray => {
                format!(
                    "b\"{}\\0\".map(|c| c as i8)",
                    escape_byte_string(&lit.value)
                )
            }
            StringContext::CStr | StringContext::Unknown => {
                format!("c\"{}\"", escape_c_string(&lit.value))
            }
        }
    }

    /// Render an `IrExpr::Block` as a one-line Rust block expression. The
    /// final `IrStmt::Expression` is the block's tail value (rendered without
    /// a semicolon).
    fn inline_block(&self, stmts: &[Stmt]) -> String {
        if stmts.is_empty() {
            return "{}".to_string();
        }
        let parts: Vec<String> = stmts
            .iter()
            .enumerate()
            .map(|(idx, stmt)| self.inline_stmt(stmt, idx + 1 == stmts.len()))
            .collect();
        format!("{{ {} }}", parts.join(" "))
    }

    /// Render one statement as a single line for use inside a block
    /// expression. Statement shapes without an inline form go through the
    /// line writer and have their lines folded together.
    fn inline_stmt(&self, stmt: &Stmt, tail: bool) -> String {
        match &stmt.stmt {
            IrStmt::Let {
                name,
                mutable,
                ty,
                init,
            } => {
                let ident = self.sanitize(name);
                let mutability = if *mutable { "mut " } else { "" };
                let annotation = match ty {
                    Some(t) => format!(": {}", self.type_to_string(t)),
                    None => String::new(),
                };
                let value = match init {
                    Some(e) => format!(" = {}", self.expr_to_string(e)),
                    None => String::new(),
                };
                format!("let {mutability}{ident}{annotation}{value};")
            }
            IrStmt::Expression(expr) if tail => self.expr_to_string(expr),
            _ => {
                let mut buf: Vec<u8> = Vec::new();
                {
                    let mut sub = CodeWriter::new(&mut buf, 0);
                    self.emit_stmt(&mut sub, stmt);
                }
                String::from_utf8_lossy(&buf)
                    .lines()
                    .map(|line| line.trim())
                    .filter(|line| !line.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            }
        }
    }

    // -- types --------------------------------------------------------------

    fn type_to_string(&self, ty: &IrType) -> String {
        match ty {
            // `void` in a value position is `core::ffi::c_void`; return
            // positions never reach here (the arrow is omitted).
            IrType::Void => "core::ffi::c_void".to_string(),
            IrType::Usize => "usize".to_string(),
            IrType::Isize => "isize".to_string(),
            IrType::Bool => "bool".to_string(),
            IrType::Char => "i8".to_string(),
            IrType::Int(kind) => match kind {
                IrIntKind::Char => "i8".to_string(),
                IrIntKind::Short => "i16".to_string(),
                IrIntKind::Int => "i32".to_string(),
                IrIntKind::Long => "i64".to_string(),
                IrIntKind::LongLong => "i64".to_string(),
            },
            IrType::UInt(kind) => match kind {
                IrUIntKind::UChar => "u8".to_string(),
                IrUIntKind::UShort => "u16".to_string(),
                IrUIntKind::UInt => "u32".to_string(),
                IrUIntKind::ULong => "u64".to_string(),
                IrUIntKind::ULongLong => "u64".to_string(),
            },
            IrType::Float(kind) => match kind {
                IrFloatKind::Float => "f32".to_string(),
                IrFloatKind::Double => "f64".to_string(),
                IrFloatKind::LongDouble => "f64".to_string(),
            },
            IrType::Pointer(inner, is_const) => {
                let kw = if *is_const { "const" } else { "mut" };
                format!("*{kw} {}", self.type_to_string(inner))
            }
            IrType::Array(inner, Some(len)) => format!("[{}; {len}]", self.type_to_string(inner)),
            IrType::Array(inner, None) => format!("*mut {}", self.type_to_string(inner)),
            IrType::Function {
                ret,
                params,
                variadic,
            } => {
                let args = params
                    .iter()
                    .map(|p| self.type_to_string(&p.ty))
                    .collect::<Vec<_>>();
                let args = if *variadic {
                    format!("{}, ...", args.join(", "))
                } else {
                    args.join(", ")
                };
                format!(
                    "unsafe extern \"C\" fn({}){}",
                    args,
                    return_arrow(ret, self)
                )
            }
            IrType::Named { name } | IrType::Typedef { name } => self.sanitize(name),
            IrType::Opaque { reason } => format!("/* opaque: {reason} */ ()"),
        }
    }

    // -- helpers ------------------------------------------------------------

    /// Wrap a construct that requires `unsafe` (deref, `->`, union access,
    /// pointer arithmetic, `transmute`). The IR marks which accesses need it;
    /// the emitter localises the block and never spreads `unsafe` heuristically
    /// (ТЗ §13.10, `UnsafeStrategy::Strict`).
    fn unsafe_block(&self, rendered: String) -> String {
        match self.config.behavior.unsafe_strategy {
            UnsafeStrategy::Strict => format!("unsafe {{ {rendered} }}"),
            UnsafeStrategy::Minimal => rendered,
        }
    }

    fn vis(&self) -> &'static str {
        match self.config.behavior.visibility {
            Visibility::Pub => "pub ",
            Visibility::Crate => "crate ",
            Visibility::Private => "",
        }
    }

    fn sanitize(&self, name: &str) -> String {
        sanitize_identifier(name, &self.config.naming.keyword_suffix).into_owned()
    }
}

/// Convenience wrapper: run an [`Emitter`] over `module` into `sink`.
pub fn emit_module(
    module: &IrModule,
    config: &GeneratorConfig,
    sink: &mut dyn Write,
) -> std::io::Result<()> {
    Emitter::new(config).emit(module, sink)
}

// ---------------------------------------------------------------------------
// Free helpers (no source-language knowledge)
// ---------------------------------------------------------------------------

/// Return the Rust arrow for a return type, omitting it entirely for `void`.
fn return_arrow(ret: &IrType, emitter: &Emitter<'_>) -> String {
    match ret {
        IrType::Void => String::new(),
        other => format!(" -> {}", emitter.type_to_string(other)),
    }
}

/// Render the numeric value of an integer-literal expression.
fn expr_value(expr: &Expr) -> String {
    match &expr.expr {
        IrExpr::IntegerLiteral { value, .. } => value.clone(),
        _ => String::new(),
    }
}

/// Escape a Rust byte-string body (`b"…"`) — control characters take the
/// `\xNN` form, which is the only one a byte literal accepts.
fn escape_byte_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => {
                out.push_str(&format!("\\x{:02X}", c as u32));
            }
            _ => out.push(c),
        }
    }
    out
}

/// Escape a Rust `c"…"` body. C escapes that have no Rust spelling (`\a`, `\v`)
/// arrive here already decoded as control characters and are rendered as
/// `\u{XX}` (`docs/codegen-map.md` §3.14).
fn escape_c_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => out.push_str(&format!("\\u{{{:X}}}", c as u32)),
            _ => out.push(c),
        }
    }
    out
}

/// Render a C character literal per the prefix table (`docs/codegen-map.md`
/// §3.13). A lossy literal is never rendered as `b'\u{FFFD}'` — that is
/// syntactically invalid — it becomes the prefix-scoped stub plus a TODO.
fn char_literal(lit: &IrCharLiteral) -> String {
    if lit.lossy {
        return format!(
            "/* TODO: invalid char literal */ 0 as {}",
            char_stub_type(lit.prefix)
        );
    }
    match lit.prefix {
        CharPrefix::Narrow => format!("b'{}' as core::ffi::c_int", escape_byte_char(lit.value)),
        CharPrefix::U8 => format!("b'{}' as u8", escape_byte_char(lit.value)),
        CharPrefix::L | CharPrefix::U => format!("'{}' as u32", escape_char(lit.value)),
        CharPrefix::U16 => format!("'{}' as u16", escape_char(lit.value)),
    }
}

/// The Rust type of the lossy char-literal stub, per prefix (§3.13).
fn char_stub_type(prefix: CharPrefix) -> &'static str {
    match prefix {
        CharPrefix::Narrow => "core::ffi::c_int",
        CharPrefix::L | CharPrefix::U => "u32",
        CharPrefix::U16 => "u16",
        CharPrefix::U8 => "u8",
    }
}

/// Escape one character inside a `b'…'` byte literal.
fn escape_byte_char(c: char) -> String {
    match c {
        '\'' => "\\'".to_string(),
        '\\' => "\\\\".to_string(),
        '\n' => "\\n".to_string(),
        '\t' => "\\t".to_string(),
        '\r' => "\\r".to_string(),
        c if c.is_ascii_graphic() => c.to_string(),
        c if c.is_control() => format!("\\x{:02X}", c as u32),
        c => c.to_string(),
    }
}

/// Escape one character inside a `'…'` char literal.
fn escape_char(c: char) -> String {
    match c {
        '\'' => "\\'".to_string(),
        '\\' => "\\\\".to_string(),
        '\n' => "\\n".to_string(),
        '\t' => "\\t".to_string(),
        '\r' => "\\r".to_string(),
        c if c.is_control() => format!("\\u{{{:X}}}", c as u32),
        c => c.to_string(),
    }
}

/// Scan a statement list for a `goto` so the caller can inject `__state`.
fn body_has_goto(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match &s.stmt {
        IrStmt::Goto { .. } => true,
        IrStmt::Compound { body }
        | IrStmt::While { body, .. }
        | IrStmt::Loop { body }
        | IrStmt::Switch { body, .. }
        | IrStmt::Case { body, .. }
        | IrStmt::Default { body } => body_has_goto(body),
        IrStmt::If {
            then_branch,
            else_branch,
            ..
        } => body_has_goto(then_branch) || else_branch.as_deref().is_some_and(body_has_goto),
        IrStmt::ForRange { body, .. } => body_has_goto(body),
        IrStmt::LoopLabeled { body, .. } => body_has_goto(body),
        IrStmt::Match { arms, .. } => arms.iter().any(|arm| body_has_goto(&arm.body)),
        _ => false,
    })
}
