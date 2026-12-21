//! C type AST nodes → `IrType` lowering (ТЗ §13.3 / `docs/codegen-map.md` §3.5).
//!
//! Covers `TypeSpecifier`, `PointerType`, `ArrayType`, `FunctionType` and
//! typedef-name resolution with a recursion depth guard.
//!
//! ## AST representation assumptions (schema v1.0)
//!
//! Type kinds are structural (`data: null`) and the AST carries no source
//! buffer, so all type information comes from node subtrees:
//!
//! - `TypeSpecifier` children are `Identifier` nodes carrying the specifier
//!   tokens (`"unsigned"`, `"long"`, `"size_t"`, …);
//! - `PointerType` / `ArrayType` / `FunctionType` children hold the nested
//!   type subtree (pointee / element / return type + parameters);
//! - qualifier tokens (`const`, `volatile`, `restrict`) appear as
//!   `Identifier` children of `PointerType`;
//! - a declared type (typedef / parameter) is a single type-node root among
//!   the declaration's children.
//!
//! ## Mapping rules (ТЗ §13.3, §13.8)
//!
//! - `void` → `IrType::Void`; the emitter renders it as `core::ffi::c_void`
//!   in value position, so `void *` → `*mut core::ffi::c_void` and
//!   `const void *` → `*const core::ffi::c_void`.
//! - `volatile T *` stays `*mut T` at the type level — volatile access
//!   semantics are applied by the expression stage
//!   (`IrExpr::VolatileLoad` / `IrExpr::VolatileStore`), not by the type.
//! - `restrict` produces an informational `I_RESTRICT_IGNORED` and is
//!   otherwise dropped.
//! - VLA (`int a[n]`, non-constant size) → `W_UNSUPPORTED_CONSTRUCT` +
//!   `IrType::Opaque`.
//! - typedef chains resolve recursively through `TypeCtx::typedefs`; the
//!   recursion is bounded by `MAX_TYPEDEF_DEPTH` (C forbids cyclic typedefs,
//!   the guard protects malformed / synthetic ASTs).

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{NodeData, NodeId, NodeKind};
use crate::config::GeneratorConfig;
use crate::diagnostics::collector::DiagnosticCollector;
use crate::diagnostics::{I_RESTRICT_IGNORED, W_UNSUPPORTED_CONSTRUCT};
use crate::error::{Diagnostic, Severity, Span};
use crate::input::ParsedAst;
use crate::mapping::ir::{IrFloatKind, IrIntKind, IrNodeMeta, IrType, IrUIntKind, Spanned};

/// Maximum depth of typedef-name resolution before the chain is treated as
/// cyclic and lowered to `IrType::Opaque`.
pub const MAX_TYPEDEF_DEPTH: usize = 64;

/// Lowering state shared by every type translation in one `lower()` run.
pub(crate) struct TypeCtx<'a> {
    pub(crate) ast: &'a ParsedAst,
    pub(crate) config: &'a GeneratorConfig,
    /// Capped collector (`docs/diagnostics.md` §8): every diagnostic pushed here
    /// is subject to `diagnostics.max_diagnostics`.
    pub(crate) diagnostics: &'a mut DiagnosticCollector,
    /// Typedef name → fully-resolved aliased type (inserted in declaration
    /// order, so chains resolve forward).
    pub typedefs: BTreeMap<String, IrType>,
    /// Declared variable / parameter name → lowered type (globals and the
    /// current function's parameters, registered in declaration order).
    /// Expression lowering consults it for operand signedness
    /// (`W_SEMANTIC_LOSS_SIGNED_OVERFLOW`) — an absent entry simply means
    /// "type unknown".
    pub(crate) var_types: BTreeMap<String, IrType>,
    /// Deterministic per-`lower()`-run counters used to name anonymous
    /// `struct` / `union` / `enum` tags (`AnonStruct1`, `AnonUnion1`, …).
    pub anon_struct: u32,
    pub anon_union: u32,
    pub anon_enum: u32,
    /// Child node index → parent node index. Literal lowering reads the parent
    /// node to pick `StringContext` (`docs/codegen-map.md` §3.12).
    parents: BTreeMap<usize, usize>,
    /// Lowered `union` tag names: a `MemberExpr` whose base resolves to one of
    /// them is a union access and needs `unsafe` (codegen-map §3.7).
    pub union_names: BTreeSet<String>,
    /// Names that are assigned to somewhere in the currently lowered function
    /// (`x = …`, `x++`, `p[0] = …`, `*p = …`). Collected by a pre-pass before
    /// the body is lowered so block-scope `let` bindings can decide on
    /// `mut` without a second emitter pass.
    pub(crate) assigned_names: BTreeSet<String>,
}

impl<'a> TypeCtx<'a> {
    pub fn new(
        ast: &'a ParsedAst,
        config: &'a GeneratorConfig,
        diagnostics: &'a mut DiagnosticCollector,
    ) -> Self {
        // Parent links, resolved once: the same child id may appear twice in a
        // DAG-shaped AST, in which case the first occurrence wins.
        let mut parents: BTreeMap<usize, usize> = BTreeMap::new();
        for (idx, node) in ast.node.nodes.iter().enumerate() {
            for &child in &node.children {
                if let Some(&cidx) = ast.node_index.get(&NodeId(child)) {
                    parents.entry(cidx).or_insert(idx);
                }
            }
        }

        Self {
            ast,
            config,
            diagnostics,
            typedefs: BTreeMap::new(),
            var_types: BTreeMap::new(),
            anon_struct: 0,
            anon_union: 0,
            anon_enum: 0,
            parents,
            union_names: BTreeSet::new(),
            assigned_names: BTreeSet::new(),
        }
    }

    // -- node access helpers ------------------------------------------------

    /// Resolved child positions of `idx` (invalid child ids are skipped;
    /// input validation guarantees they exist for conformant ASTs).
    pub fn child_indices(&self, idx: usize) -> Vec<usize> {
        let raw = &self.ast.node.nodes[idx];
        raw.children
            .iter()
            .filter_map(|&child| self.ast.node_index.get(&NodeId(child)).copied())
            .collect()
    }

    pub(crate) fn node_kind(&self, idx: usize) -> NodeKind {
        self.ast.kind_data[idx].0.clone()
    }

    pub(crate) fn node_data(&self, idx: usize) -> Option<&NodeData> {
        self.ast.kind_data[idx].1.as_ref()
    }

    pub(crate) fn node_span(&self, idx: usize) -> Span {
        self.ast.node.nodes[idx]
            .span
            .map(|s| Span {
                start: s.start as usize,
                end: s.end as usize,
            })
            .unwrap_or_default()
    }

    /// Diagnostics metadata for the IR wrapper of the node at `idx`.
    pub fn meta(&self, idx: usize) -> IrNodeMeta {
        IrNodeMeta::new(self.node_span(idx), self.node_kind(idx))
    }

    /// Parent node index, when the node is reachable as a child (the root and
    /// orphan nodes have none).
    pub(crate) fn parent(&self, idx: usize) -> Option<usize> {
        self.parents.get(&idx).copied()
    }

    pub(crate) fn ident_name(&self, idx: usize) -> Option<String> {
        match self.node_data(idx) {
            Some(NodeData::Identifier { name }) if !name.is_empty() => Some(name.clone()),
            _ => None,
        }
    }

    /// Store a fully-built diagnostic through the collector (the cap applies).
    pub(crate) fn push_diagnostic(&mut self, diagnostic: Diagnostic) {
        self.diagnostics.push(diagnostic);
    }

    pub(crate) fn push_diag(
        &mut self,
        severity: Severity,
        code: &str,
        message: String,
        idx: usize,
    ) {
        self.push_diag_hint(severity, code, message, None, idx);
    }

    /// Diagnostic with the `hint` field filled in — `docs/diagnostics.md` makes
    /// it mandatory for some codes (`W_STRING_LITERAL_LOSSY_UTF8`,
    /// `W_PREPROCESSOR_DIRECTIVE_FALLBACK`).
    pub(crate) fn push_diag_hint(
        &mut self,
        severity: Severity,
        code: &str,
        message: String,
        hint: Option<String>,
        idx: usize,
    ) {
        self.diagnostics.push(Diagnostic {
            severity,
            code: code.to_string(),
            message,
            span: Some(self.node_span(idx)),
            node_kind: Some(format!("{:?}", self.node_kind(idx))),
            hint,
            source: None,
        });
    }

    /// Unsupported / unresolvable type position → `IrType::Opaque` plus a
    /// `W_UNSUPPORTED_CONSTRUCT` warning carrying `reason`.
    fn opaque(&mut self, reason: &str, idx: usize) -> IrType {
        self.push_diag(
            Severity::Warning,
            W_UNSUPPORTED_CONSTRUCT,
            reason.to_string(),
            idx,
        );
        IrType::Opaque {
            reason: reason.to_string(),
        }
    }

    pub(crate) fn is_type_kind(&self, kind: &NodeKind) -> bool {
        matches!(
            kind,
            NodeKind::TypeSpecifier
                | NodeKind::PointerType
                | NodeKind::ArrayType
                | NodeKind::FunctionType
                | NodeKind::ParenExpr
                | NodeKind::StructDeclaration
                | NodeKind::UnionDeclaration
                | NodeKind::EnumDeclaration
        )
    }

    // -- entry points --------------------------------------------------------

    /// Lower the type represented by the subtree rooted at `idx`.
    pub fn lower_type(&mut self, idx: usize) -> IrType {
        match self.node_kind(idx) {
            NodeKind::TypeSpecifier => self.lower_type_specifier(idx),
            NodeKind::PointerType => self.lower_pointer(idx),
            NodeKind::ArrayType => self.lower_array(idx),
            NodeKind::FunctionType => self.lower_function(idx),
            NodeKind::ParameterDeclaration => self.lower_declaration_type(idx),
            NodeKind::ParenExpr => {
                // Transparent wrapper: lower the first type child.
                match self
                    .child_indices(idx)
                    .into_iter()
                    .find(|&c| self.is_type_kind(&self.node_kind(c)))
                {
                    Some(c) => self.lower_type(c),
                    None => self.opaque("parenthesized type has no type subtree", idx),
                }
            }
            NodeKind::Identifier => match self.ident_name(idx) {
                Some(name) => self.resolve_named(&name, 0, idx),
                None => self.opaque("identifier in type position has no name", idx),
            },
            kind @ (NodeKind::StructDeclaration
            | NodeKind::UnionDeclaration
            | NodeKind::EnumDeclaration) => {
                let name = match self.node_data(idx) {
                    Some(NodeData::StructDef { name })
                    | Some(NodeData::UnionDef { name })
                    | Some(NodeData::EnumDef { name }) => name.clone(),
                    _ => None,
                };
                match name {
                    Some(name) => IrType::Named { name },
                    None => self.opaque(
                        &format!("anonymous {kind:?} in type position (named tag required)"),
                        idx,
                    ),
                }
            }
            other => self.opaque(
                &format!("unsupported construct in type position: {other:?}"),
                idx,
            ),
        }
    }

    /// Lower the declared type of a typedef / parameter / (future) variable
    /// declaration: the first type-node child forms the type.
    pub fn lower_declaration_type(&mut self, decl_idx: usize) -> IrType {
        let children = self.child_indices(decl_idx);
        let typed = children.iter().copied().find(|&c| {
            let kind = self.node_kind(c);
            kind == NodeKind::Identifier || self.is_type_kind(&kind)
        });
        match typed {
            Some(c) => self.lower_type(c),
            None => self.opaque("declaration has no type subtree", decl_idx),
        }
    }

    // -- expression type inference -------------------------------------------

    /// Best-effort type of an expression subtree. Expression lowering uses it to
    /// decide pointer arithmetic (`IndexExpr`), union access (`MemberExpr`),
    /// function-pointer casts (`CastExpr`) and `StringContext` from the parent
    /// node. `None` means "type unknown" — the caller keeps the conservative
    /// fallback rather than guessing.
    pub(crate) fn infer_expr_type(&mut self, idx: usize) -> Option<IrType> {
        let kids = self.child_indices(idx);
        match self.node_kind(idx) {
            NodeKind::Identifier => match self.ident_name(idx) {
                Some(name) => self.var_types.get(&name).cloned(),
                None => None,
            },
            NodeKind::ParenExpr => kids.first().and_then(|&c| self.infer_expr_type(c)),
            NodeKind::StringLiteral => Some(IrType::Pointer(Box::new(IrType::Char), true)),
            NodeKind::CharLiteral => Some(IrType::Char),
            NodeKind::IntegerLiteral => Some(IrType::Int(IrIntKind::Int)),
            NodeKind::FloatLiteral => Some(IrType::Float(IrFloatKind::Double)),
            NodeKind::CastExpr => kids
                .iter()
                .find(|&c| self.is_type_kind(&self.node_kind(*c)))
                .map(|&c| self.lower_type(c)),
            NodeKind::UnaryExpr => {
                let op = match self.node_data(idx) {
                    Some(NodeData::UnaryExpr { op, .. }) => op.clone(),
                    _ => return None,
                };
                let inner = kids.first().and_then(|&c| self.infer_expr_type(c));
                match op.as_str() {
                    "&" => inner.map(|t| IrType::Pointer(Box::new(t), false)),
                    "*" => match inner {
                        Some(IrType::Pointer(inner, _)) => Some((*inner).clone()),
                        Some(IrType::Array(inner, _)) => Some((*inner).clone()),
                        _ => None,
                    },
                    _ => inner,
                }
            }
            NodeKind::CallExpr => match kids.first().and_then(|&c| self.infer_expr_type(c)) {
                Some(IrType::Function { ret, .. }) => Some((*ret).clone()),
                _ => None,
            },
            NodeKind::IndexExpr => match kids.first().and_then(|&c| self.infer_expr_type(c)) {
                Some(IrType::Pointer(inner, _)) | Some(IrType::Array(inner, _)) => {
                    Some((*inner).clone())
                }
                _ => None,
            },
            _ => None,
        }
    }

    // -- TypeSpecifier --------------------------------------------------------

    fn lower_type_specifier(&mut self, idx: usize) -> IrType {
        let tokens: Vec<String> = self
            .child_indices(idx)
            .into_iter()
            .filter(|&c| self.node_kind(c) == NodeKind::Identifier)
            .filter_map(|c| self.ident_name(c))
            .collect();
        self.specifier_tokens(&tokens, idx)
    }

    /// Map specifier tokens to `IrType` strictly per the ТЗ §13.3 table.
    fn specifier_tokens(&mut self, tokens: &[String], idx: usize) -> IrType {
        if tokens.is_empty() {
            return self.opaque("type specifier has no tokens", idx);
        }

        let mut unsigned = false;
        let mut explicit_signed = false;
        let mut longs: u32 = 0;
        let mut has_char = false;
        let mut has_short = false;
        let mut has_int = false;
        let mut has_float = false;
        let mut has_double = false;
        let mut has_bool = false;
        let mut has_void = false;
        let mut is_size_t = false;
        let mut is_signed_size = false;
        let mut known_base = false;
        let mut unknown: Option<String> = None;

        for token in tokens {
            match token.as_str() {
                "unsigned" => unsigned = true,
                "signed" => explicit_signed = true,
                "char" => {
                    has_char = true;
                    known_base = true;
                }
                "short" => {
                    has_short = true;
                    known_base = true;
                }
                "int" => {
                    has_int = true;
                    known_base = true;
                }
                "long" => {
                    longs += 1;
                    known_base = true;
                }
                "float" => {
                    has_float = true;
                    known_base = true;
                }
                "double" => {
                    has_double = true;
                    known_base = true;
                }
                "_Bool" | "bool" => {
                    has_bool = true;
                    known_base = true;
                }
                "void" => {
                    has_void = true;
                    known_base = true;
                }
                "size_t" => {
                    is_size_t = true;
                    known_base = true;
                }
                "ssize_t" | "ptrdiff_t" => {
                    is_signed_size = true;
                    known_base = true;
                }
                // Value-level qualifiers: dropped for scalar types; pointer
                // qualifiers are handled in `PointerType`.
                "const" | "volatile" | "restrict" => {}
                _ => unknown = Some(token.clone()),
            }
        }

        // A non-keyword token (without a keyword base) is a typedef / tag
        // name and resolves through the typedef map.
        if let Some(name) = unknown {
            if known_base {
                return self.opaque(
                    &format!("unknown type specifier token '{name}' mixed with keywords"),
                    idx,
                );
            }
            return self.resolve_named(&name, 0, idx);
        }

        if has_bool {
            return IrType::Bool;
        }
        if is_size_t {
            return IrType::Usize;
        }
        if is_signed_size {
            return IrType::Isize;
        }
        if has_void {
            return IrType::Void;
        }
        if has_float {
            return IrType::Float(IrFloatKind::Float);
        }
        if has_double {
            // `long double` → f64 (platform `c_long_double` collapsed, §13.3).
            return IrType::Float(if longs >= 1 {
                IrFloatKind::LongDouble
            } else {
                IrFloatKind::Double
            });
        }

        if has_char {
            return if unsigned {
                IrType::UInt(IrUIntKind::UChar)
            } else if explicit_signed {
                IrType::Int(IrIntKind::Char)
            } else {
                IrType::Char
            };
        }
        if has_short {
            return if unsigned {
                IrType::UInt(IrUIntKind::UShort)
            } else {
                IrType::Int(IrIntKind::Short)
            };
        }
        if longs >= 2 {
            return if unsigned {
                IrType::UInt(IrUIntKind::ULongLong)
            } else {
                IrType::Int(IrIntKind::LongLong)
            };
        }
        if longs == 1 {
            return if unsigned {
                IrType::UInt(IrUIntKind::ULong)
            } else {
                IrType::Int(IrIntKind::Long)
            };
        }
        // `int`, `signed`, `unsigned`, or a bare specifier (implicit int).
        let _ = has_int;
        if unsigned {
            IrType::UInt(IrUIntKind::UInt)
        } else {
            IrType::Int(IrIntKind::Int)
        }
    }

    // -- typedef chains -------------------------------------------------------

    /// Resolve a bare name used in type position. Known typedefs expand
    /// recursively to their final aliased type; the depth guard turns cyclic
    /// chains into `IrType::Opaque` + `W_UNSUPPORTED_CONSTRUCT`.
    fn resolve_named(&mut self, name: &str, depth: usize, idx: usize) -> IrType {
        if depth >= MAX_TYPEDEF_DEPTH {
            return self.opaque(
                &format!(
                    "typedef chain '{name}' exceeds the {MAX_TYPEDEF_DEPTH}-step resolution limit (cyclic typedef?)"
                ),
                idx,
            );
        }
        let entry = self.typedefs.get(name).cloned();
        match entry {
            Some(IrType::Named { name: target }) | Some(IrType::Typedef { name: target }) => {
                self.resolve_named(&target, depth + 1, idx)
            }
            Some(resolved) => resolved,
            None => IrType::Named {
                name: name.to_string(),
            },
        }
    }

    // -- PointerType -----------------------------------------------------------

    fn lower_pointer(&mut self, idx: usize) -> IrType {
        let mut is_const = false;
        let mut has_restrict = false;
        let mut pointee: Option<IrType> = None;

        for c in self.child_indices(idx) {
            if self.node_kind(c) == NodeKind::Identifier {
                match self.ident_name(c).as_deref() {
                    Some("const") => is_const = true,
                    // `volatile` is dropped here: `volatile T *` → `*mut T`,
                    // access semantics come from VolatileLoad/Store lowering.
                    Some("volatile") => {}
                    Some("restrict") => has_restrict = true,
                    // A non-qualifier identifier is a named pointee.
                    Some(name) => pointee = Some(self.resolve_named(name, 0, c)),
                    None => {}
                }
            } else {
                pointee = Some(self.lower_type(c));
            }
        }

        if has_restrict {
            self.push_diag(
                Severity::Info,
                I_RESTRICT_IGNORED,
                "restrict qualifier has no Rust equivalent and was ignored".to_string(),
                idx,
            );
        }

        let pointee = match pointee {
            Some(ty) => ty,
            None => self.opaque("pointer type has no pointee subtree", idx),
        };
        IrType::Pointer(Box::new(pointee), is_const)
    }

    // -- ArrayType --------------------------------------------------------------

    fn lower_array(&mut self, idx: usize) -> IrType {
        let mut elem: Option<IrType> = None;
        let mut const_len: Option<usize> = None;
        let mut vla_size_name: Option<String> = None;

        for c in self.child_indices(idx) {
            let kind = self.node_kind(c);
            if kind == NodeKind::IntegerLiteral {
                if const_len.is_none() && vla_size_name.is_none() {
                    match self.integer_literal_value(c) {
                        Some(n) => const_len = Some(n),
                        None => {
                            vla_size_name = Some("non-numeric integer literal".to_string());
                        }
                    }
                }
            } else if kind == NodeKind::Identifier {
                if let Some(name) = self.ident_name(c) {
                    // First identifier: element type when it names a known
                    // typedef or the element slot is still empty and a size
                    // is already present; otherwise it is the VLA size.
                    let names_typedef = self.typedefs.contains_key(&name);
                    if elem.is_none() && (names_typedef || const_len.is_some()) {
                        elem = Some(self.resolve_named(&name, 0, c));
                    } else if const_len.is_none() && vla_size_name.is_none() {
                        vla_size_name = Some(name);
                    }
                }
            } else if self.is_type_kind(&kind) {
                if elem.is_none() {
                    elem = Some(self.lower_type(c));
                }
            } else if const_len.is_none() && vla_size_name.is_none() {
                // Any other expression node is a non-constant size.
                vla_size_name = Some(format!("{kind:?} expression"));
            }
        }

        let elem = match elem {
            Some(ty) => ty,
            None => return self.opaque("array type has no element subtree", idx),
        };

        if let Some(name) = vla_size_name {
            return self.opaque(
                &format!("variable-length array (size '{name}' is not a compile-time constant)"),
                idx,
            );
        }
        IrType::Array(Box::new(elem), const_len)
    }

    /// Parse an `IntegerLiteral` payload as an array length. Returns `None`
    /// for non-numeric / overflowing literals.
    fn integer_literal_value(&self, idx: usize) -> Option<usize> {
        let raw = match self.node_data(idx) {
            Some(NodeData::IntegerLiteral { value, .. }) => value.clone(),
            _ => return None,
        };
        let text = raw.trim();
        let prefix = text.get(0..2).map(|p| p.to_ascii_lowercase());
        let (digits, radix) = match prefix.as_deref() {
            Some("0x") => (&text[2..], 16),
            Some("0b") => (&text[2..], 2),
            Some("0o") => (&text[2..], 8),
            _ => (text, 10),
        };
        // Strip C integer suffixes (`u`, `l`, `ul`, `ll`, `ull`).
        let digits: String = digits
            .chars()
            .filter(|c| !matches!(c, 'u' | 'U' | 'l' | 'L'))
            .collect();
        u64::from_str_radix(&digits, radix).ok().map(|n| n as usize)
    }

    // -- FunctionType ------------------------------------------------------------

    pub(crate) fn lower_function(&mut self, idx: usize) -> IrType {
        let mut ret: Option<IrType> = None;
        let mut params: Vec<Spanned> = Vec::new();
        let mut variadic = false;

        for c in self.child_indices(idx) {
            let kind = self.node_kind(c);
            if kind == NodeKind::ParameterDeclaration {
                if self.child_indices(c).is_empty() {
                    // `(void)` parameter — no Rust parameter.
                    continue;
                }
                let meta = self.meta(c);
                let ty = self.lower_declaration_type(c);
                params.push(Spanned {
                    meta,
                    ty,
                    name: String::new(),
                });
            } else if kind == NodeKind::Identifier {
                if self.ident_name(c).as_deref() == Some("...") {
                    variadic = true;
                }
                // A declarator-name identifier child is ignored.
            } else if ret.is_none() && self.is_type_kind(&kind) {
                ret = Some(self.lower_type(c));
            }
        }

        if variadic {
            self.push_diag(
                Severity::Warning,
                W_UNSUPPORTED_CONSTRUCT,
                "variadic function-pointer type: `...` is not representable in a Rust fn type"
                    .to_string(),
                idx,
            );
        }

        IrType::Function {
            ret: Box::new(ret.unwrap_or(IrType::Void)),
            params,
            variadic,
        }
    }
}
