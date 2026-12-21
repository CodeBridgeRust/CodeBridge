//! Emitter path coverage (task 7.5, ТЗ §20.25).
//!
//! Direct-IR tests for the emitter branches the current lowering does not
//! produce yet (legacy `Switch`/`Case`/`Default` nodes, `ForRange`, const
//! match patterns, labels, block expressions, anonymous composites, enum
//! defaults, …) and the emitter's config-driven behaviour (visibility,
//! unsafe strategy, literal escaping). Same hand-built-IR pattern as
//! `emitter_behavior.rs`.

use rust_generator::ast::NodeKind;
use rust_generator::emitter::emit_module;
use rust_generator::error::Span;
use rust_generator::mapping::ir::expr::IrExpr;
use rust_generator::mapping::ir::literal::{
    CharPrefix, IrCharLiteral, IrStringLiteral, StringContext,
};
use rust_generator::mapping::ir::stmt::{IrStmt, MatchArm, MatchPattern};
use rust_generator::mapping::ir::{
    Expr, IrFloatKind, IrIntKind, IrItem, IrModule, IrNodeMeta, IrType, IrUIntKind, Item,
    SizeofOperand, Spanned, Stmt, StructField,
};
use rust_generator::{GeneratorConfig, UnsafeStrategy, Visibility};

// --- IR construction helpers ------------------------------------------------

fn meta() -> IrNodeMeta {
    IrNodeMeta::new(Span::default(), NodeKind::TranslationUnit)
}

fn item(i: IrItem) -> Item {
    Item {
        meta: meta(),
        item: i,
    }
}

fn spanned(ty: IrType) -> Spanned {
    Spanned {
        meta: meta(),
        ty,
        name: String::new(),
    }
}

fn stmt(s: IrStmt) -> Stmt {
    Stmt {
        meta: meta(),
        stmt: s,
    }
}

fn expr(e: IrExpr) -> Expr {
    Expr {
        meta: meta(),
        expr: e,
    }
}

fn int_expr(value: &str) -> Expr {
    expr(IrExpr::IntegerLiteral {
        value: value.to_string(),
        suffix: None,
    })
}

fn ident(name: &str) -> Expr {
    expr(IrExpr::Identifier {
        name: name.to_string(),
    })
}

fn field(ty: IrType, name: Option<&str>) -> StructField {
    StructField {
        ty: spanned(ty),
        name: name.map(|s| s.to_string()),
        bit_width: None,
    }
}

fn fn_item(name: &str, body: Vec<Stmt>) -> Item {
    item(IrItem::Function {
        name: name.into(),
        ret: spanned(IrType::Void),
        params: vec![],
        body: Some(body),
        storage_class: String::new(),
    })
}

fn emit(module: &IrModule) -> String {
    emit_with(module, &GeneratorConfig::default())
}

fn emit_with(module: &IrModule, config: &GeneratorConfig) -> String {
    let mut buf: Vec<u8> = Vec::new();
    emit_module(module, config, &mut buf).unwrap();
    String::from_utf8(buf).unwrap()
}

// --- statements -------------------------------------------------------------

#[test]
fn if_with_else_renders_else_block() {
    let mut module = IrModule::default();
    module.items.push(fn_item(
        "f",
        vec![stmt(IrStmt::If {
            condition: expr(IrExpr::Truthy {
                operand: Box::new(ident("x")),
            }),
            then_branch: vec![stmt(IrStmt::Break)],
            else_branch: Some(vec![stmt(IrStmt::Continue)]),
        })],
    ));

    let out = emit(&module);
    assert!(out.contains("if (x) != 0 {"), "{out}");
    assert!(out.contains("} else {"), "{out}");
    assert!(out.contains("break;") && out.contains("continue;"), "{out}");
}

#[test]
fn for_range_renders_range_loop() {
    let mut module = IrModule::default();
    module.items.push(fn_item(
        "f",
        vec![stmt(IrStmt::ForRange {
            var: "i".into(),
            from: int_expr("0"),
            to: ident("n"),
            body: vec![stmt(IrStmt::Break)],
        })],
    ));

    let out = emit(&module);
    assert!(out.contains("for i in 0..n {"), "{out}");
}

#[test]
fn legacy_switch_case_default_render_comments() {
    // The legacy `Switch`/`Case`/`Default` IR nodes render as comments plus
    // their bodies; the lowering never produces them today, but the emitter
    // must stay total.
    let mut module = IrModule::default();
    module.items.push(fn_item(
        "f",
        vec![stmt(IrStmt::Switch {
            condition: ident("x"),
            body: vec![
                stmt(IrStmt::Case {
                    value: int_expr("1"),
                    body: vec![stmt(IrStmt::Break)],
                }),
                stmt(IrStmt::Default {
                    body: vec![stmt(IrStmt::Continue)],
                }),
            ],
        })],
    ));

    let out = emit(&module);
    assert!(out.contains("// switch on x"), "{out}");
    assert!(out.contains("// case 1"), "{out}");
    assert!(out.contains("// default"), "{out}");
    assert!(out.contains("break;") && out.contains("continue;"), "{out}");
}

#[test]
fn match_const_pattern_renders_const_arm() {
    let mut module = IrModule::default();
    module.items.push(fn_item(
        "f",
        vec![stmt(IrStmt::Match {
            scrutinee: ident("x"),
            arms: vec![
                MatchArm {
                    pattern: MatchPattern::Const {
                        expr: int_expr("MAX"),
                    },
                    body: vec![stmt(IrStmt::Break)],
                },
                MatchArm {
                    pattern: MatchPattern::Default,
                    body: vec![],
                },
            ],
        })],
    ));

    let out = emit(&module);
    assert!(out.contains("const { MAX } => {"), "{out}");
    assert!(out.contains("_ => {"), "{out}");
}

#[test]
fn let_stmt_all_forms() {
    let mut module = IrModule::default();
    module.items.push(fn_item(
        "f",
        vec![
            stmt(IrStmt::Let {
                name: "a".into(),
                mutable: true,
                ty: Some(IrType::Int(IrIntKind::Int)),
                init: Some(int_expr("1")),
            }),
            stmt(IrStmt::Let {
                name: "b".into(),
                mutable: false,
                ty: None,
                init: None,
            }),
            stmt(IrStmt::Let {
                name: "c".into(),
                mutable: true,
                ty: Some(IrType::Bool),
                init: None,
            }),
        ],
    ));

    let out = emit(&module);
    assert!(out.contains("let mut a: i32 = 1;"), "{out}");
    assert!(out.contains("let b;"), "{out}");
    assert!(out.contains("let mut c: bool;"), "{out}");
}

#[test]
fn return_without_value_and_label_stmt() {
    let mut module = IrModule::default();
    module.items.push(fn_item(
        "f",
        vec![
            stmt(IrStmt::Return { value: None }),
            stmt(IrStmt::Label {
                label: "end".into(),
                body: Box::new(stmt(IrStmt::Break)),
            }),
        ],
    ));

    let out = emit(&module);
    assert!(out.contains("return;"), "{out}");
    assert!(out.contains("// end"), "{out}");
}

// --- expressions ------------------------------------------------------------

#[test]
fn float_literal_renders_value_without_suffix() {
    let mut module = IrModule::default();
    module.items.push(fn_item(
        "f",
        vec![stmt(IrStmt::Expression(expr(IrExpr::FloatLiteral {
            value: "1.5".into(),
            suffix: Some("f".into()),
        })))],
    ));

    let out = emit(&module);
    assert!(out.contains("1.5;"), "{out}");
}

#[test]
fn unary_operator_forms() {
    let mut module = IrModule::default();
    let tilde = expr(IrExpr::UnaryExpr {
        op: "~".into(),
        operand: Box::new(ident("x")),
    });
    let inc = expr(IrExpr::UnaryExpr {
        op: "++".into(),
        operand: Box::new(ident("x")),
    });
    let dec = expr(IrExpr::UnaryExpr {
        op: "--".into(),
        operand: Box::new(ident("x")),
    });
    let plus = expr(IrExpr::UnaryExpr {
        op: "+".into(),
        operand: Box::new(ident("x")),
    });
    module.items.push(fn_item(
        "f",
        vec![
            stmt(IrStmt::Expression(tilde)),
            stmt(IrStmt::Expression(inc)),
            stmt(IrStmt::Expression(dec)),
            stmt(IrStmt::Expression(plus)),
        ],
    ));

    let out = emit(&module);
    assert!(out.contains("!(x);"), "{out}");
    assert!(out.contains("(x + 1);"), "{out}");
    assert!(out.contains("(x - 1);"), "{out}");
    assert!(out.contains("+x;"), "{out}");
}

#[test]
fn call_expr_renders_arguments() {
    let mut module = IrModule::default();
    module.items.push(fn_item(
        "f",
        vec![stmt(IrStmt::Expression(expr(IrExpr::CallExpr {
            callee: Box::new(ident("g")),
            args: vec![int_expr("1"), int_expr("2")],
            ret_type: Box::new(IrType::Int(IrIntKind::Int)),
        })))],
    ));

    let out = emit(&module);
    assert!(out.contains("g(1, 2);"), "{out}");
}

#[test]
fn member_plain_access_is_not_unsafe() {
    let mut module = IrModule::default();
    module.items.push(fn_item(
        "f",
        vec![stmt(IrStmt::Expression(expr(IrExpr::MemberExpr {
            op: ".".into(),
            object: Box::new(ident("obj")),
            member: "field".into(),
            is_union: false,
        })))],
    ));

    let out = emit(&module);
    assert!(out.contains("obj.field;"), "{out}");
    // No unsafe *block* around the access (the `unsafe fn` header is fine).
    assert!(!out.contains("unsafe {"), "{out}");
}

#[test]
fn index_expr_pointer_and_array_forms() {
    let mut module = IrModule::default();
    module.items.push(fn_item(
        "f",
        vec![
            stmt(IrStmt::Expression(expr(IrExpr::IndexExpr {
                base: Box::new(ident("p")),
                index: Box::new(int_expr("0")),
                ptr_arith: true,
            }))),
            stmt(IrStmt::Expression(expr(IrExpr::IndexExpr {
                base: Box::new(ident("a")),
                index: Box::new(int_expr("1")),
                ptr_arith: false,
            }))),
        ],
    ));

    let out = emit(&module);
    assert!(out.contains("unsafe { *p.add(0) };"), "{out}");
    assert!(out.contains("a[1];"), "{out}");
}

#[test]
fn deref_renders_unsafe_block() {
    let mut module = IrModule::default();
    module.items.push(fn_item(
        "f",
        vec![stmt(IrStmt::Expression(expr(IrExpr::Deref {
            operand: Box::new(ident("p")),
        })))],
    ));

    let out = emit(&module);
    assert!(out.contains("unsafe { (*p) };"), "{out}");
}

#[test]
fn cast_forms_plain_and_transmute() {
    let plain = expr(IrExpr::CastExpr {
        target: Box::new(IrType::UInt(IrUIntKind::UInt)),
        operand: Box::new(ident("x")),
        via_transmute: false,
        source: None,
    });
    // transmute without a resolved source type falls back to `*mut c_void`.
    let no_source = expr(IrExpr::CastExpr {
        target: Box::new(IrType::Function {
            ret: Box::new(IrType::Void),
            params: vec![],
            variadic: false,
        }),
        operand: Box::new(ident("p")),
        via_transmute: true,
        source: None,
    });
    // transmute with a resolved source type.
    let with_source = expr(IrExpr::CastExpr {
        target: Box::new(IrType::Function {
            ret: Box::new(IrType::Int(IrIntKind::Int)),
            params: vec![spanned(IrType::Int(IrIntKind::Int))],
            variadic: false,
        }),
        operand: Box::new(ident("p")),
        via_transmute: true,
        source: Some(Box::new(IrType::Pointer(Box::new(IrType::Void), false))),
    });
    let mut module = IrModule::default();
    module.items.push(fn_item(
        "f",
        vec![
            stmt(IrStmt::Expression(plain)),
            stmt(IrStmt::Expression(no_source)),
            stmt(IrStmt::Expression(with_source)),
        ],
    ));

    let out = emit(&module);
    assert!(out.contains("(x as u32);"), "{out}");
    assert!(
        out.contains("core::mem::transmute::<*mut core::ffi::c_void, unsafe extern \"C\" fn()>"),
        "{out}"
    );
    assert!(
        out.contains(
            "core::mem::transmute::<*mut core::ffi::c_void, unsafe extern \"C\" fn(i32) -> i32>"
        ),
        "{out}"
    );
}

#[test]
fn unsupported_renders_todo_with_operands() {
    // Two-operand form: the CallExpr special case renders `callee(args)`.
    let call_like = expr(IrExpr::Unsupported {
        kind: "CallExpr".into(),
        reason: "macro invocation".into(),
        operands: vec![ident("MACRO"), int_expr("1")],
    });
    // Three-operand form: the generic join path.
    let trio = expr(IrExpr::Unsupported {
        kind: "TernaryExpr".into(),
        reason: "unresolved".into(),
        operands: vec![ident("a"), ident("b"), ident("c")],
    });
    let mut module = IrModule::default();
    module.items.push(fn_item(
        "f",
        vec![
            stmt(IrStmt::Expression(call_like)),
            stmt(IrStmt::Expression(trio)),
        ],
    ));

    let out = emit(&module);
    assert!(
        out.contains("/* TODO: macro invocation: MACRO(1) */ unreachable!();"),
        "{out}"
    );
    assert!(out.contains("/* TODO: unresolved: a, b, c */"), "{out}");
}

#[test]
fn ternary_renders_if_expression() {
    let mut module = IrModule::default();
    module.items.push(fn_item(
        "f",
        vec![stmt(IrStmt::Expression(expr(IrExpr::TernaryExpr {
            condition: Box::new(expr(IrExpr::Truthy {
                operand: Box::new(ident("c")),
            })),
            then_branch: Box::new(int_expr("1")),
            else_branch: Box::new(int_expr("2")),
        })))],
    ));

    let out = emit(&module);
    assert!(out.contains("if (c) != 0 { 1 } else { 2 }"), "{out}");
}

#[test]
fn sizeof_expression_operand_renders_size_of_val() {
    let mut module = IrModule::default();
    module.items.push(fn_item(
        "f",
        vec![stmt(IrStmt::Expression(expr(IrExpr::SizeofExpr {
            is_variadic: false,
            operand: SizeofOperand::Expr(Box::new(ident("x"))),
        })))],
    ));

    let out = emit(&module);
    assert!(out.contains("core::mem::size_of_val(&x);"), "{out}");
}

#[test]
fn block_expression_forms() {
    // Empty block.
    let empty = expr(IrExpr::Block { stmts: vec![] });
    // Block with a `let` and a tail expression.
    let with_tail = expr(IrExpr::Block {
        stmts: vec![
            stmt(IrStmt::Let {
                name: "__t".into(),
                mutable: false,
                ty: Some(IrType::Int(IrIntKind::Int)),
                init: Some(ident("x")),
            }),
            stmt(IrStmt::Expression(int_expr("1"))),
        ],
    });
    let mut module = IrModule::default();
    module.items.push(fn_item(
        "f",
        vec![
            stmt(IrStmt::Expression(empty)),
            stmt(IrStmt::Expression(with_tail)),
        ],
    ));

    let out = emit(&module);
    assert!(out.contains("{};"), "{out}");
    assert!(out.contains("{ let __t: i32 = x; 1 }"), "{out}");
}

// --- literals ---------------------------------------------------------------

#[test]
fn string_context_cstr_and_unknown_with_escapes() {
    let cstr = expr(IrExpr::StringLiteral(IrStringLiteral {
        value: "a\"b\\c".into(),
        context: StringContext::CStr,
    }));
    // Unknown context with control characters → `\u{XX}` form.
    let unknown = expr(IrExpr::StringLiteral(IrStringLiteral {
        value: "x\u{1}y".into(),
        context: StringContext::Unknown,
    }));
    let mut module = IrModule::default();
    module.items.push(fn_item(
        "f",
        vec![
            stmt(IrStmt::Expression(cstr)),
            stmt(IrStmt::Expression(unknown)),
        ],
    ));

    let out = emit(&module);
    assert!(out.contains("c\"a\\\"b\\\\c\""), "{out}");
    assert!(out.contains("c\"x\\u{1}y\""), "{out}");
}

#[test]
fn byte_string_escapes_control_and_quote() {
    let array = expr(IrExpr::StringLiteral(IrStringLiteral {
        value: "a\"\n\u{1}b".into(),
        context: StringContext::Array,
    }));
    let mut module = IrModule::default();
    module
        .items
        .push(fn_item("f", vec![stmt(IrStmt::Expression(array))]));

    let out = emit(&module);
    // `"` → `\"`, `\n` → `\n`, control → `\xNN`, NUL appended.
    assert!(out.contains("*b\"a\\\"\\n\\x01b\\0\""), "{out}");
}

#[test]
fn char_literal_escape_forms() {
    let quote_narrow = expr(IrExpr::CharLiteral(IrCharLiteral {
        value: '\'',
        prefix: CharPrefix::Narrow,
        lossy: false,
    }));
    let control_narrow = expr(IrExpr::CharLiteral(IrCharLiteral {
        value: '\u{1}',
        prefix: CharPrefix::Narrow,
        lossy: false,
    }));
    let u8_plain = expr(IrExpr::CharLiteral(IrCharLiteral {
        value: 'a',
        prefix: CharPrefix::U8,
        lossy: false,
    }));
    let quote_wide = expr(IrExpr::CharLiteral(IrCharLiteral {
        value: '\"',
        prefix: CharPrefix::L,
        lossy: false,
    }));
    let control_wide = expr(IrExpr::CharLiteral(IrCharLiteral {
        value: '\u{1}',
        prefix: CharPrefix::U16,
        lossy: false,
    }));
    let mut module = IrModule::default();
    module.items.push(fn_item(
        "f",
        vec![
            stmt(IrStmt::Expression(quote_narrow)),
            stmt(IrStmt::Expression(control_narrow)),
            stmt(IrStmt::Expression(u8_plain)),
            stmt(IrStmt::Expression(quote_wide)),
            stmt(IrStmt::Expression(control_wide)),
        ],
    ));

    let out = emit(&module);
    assert!(out.contains("b'\\'' as core::ffi::c_int"), "{out}");
    assert!(out.contains("b'\\x01' as core::ffi::c_int"), "{out}");
    assert!(out.contains("b'a' as u8"), "{out}");
    assert!(out.contains("'\"' as u32"), "{out}");
    assert!(out.contains("'\\u{1}' as u16"), "{out}");
}

// --- items ------------------------------------------------------------------

#[test]
fn extern_fn_decl_item_renders_extern_block() {
    let mut module = IrModule::default();
    module.items.push(item(IrItem::ExternFnDecl {
        abi: "C",
        name: "c_add".into(),
        ret: spanned(IrType::Int(IrIntKind::Int)),
        params: vec![spanned(IrType::Int(IrIntKind::Int))],
    }));

    let out = emit(&module);
    assert!(out.contains("extern \"C\" {"), "{out}");
    assert!(out.contains("pub fn c_add(_: i32) -> i32;"), "{out}");
}

#[test]
fn static_storage_function_is_private() {
    let mut module = IrModule::default();
    module.items.push(item(IrItem::Function {
        name: "helper".into(),
        ret: spanned(IrType::Void),
        params: vec![],
        body: Some(vec![]),
        storage_class: "static".into(),
    }));

    let out = emit(&module);
    assert!(out.contains("unsafe extern \"C\" fn helper()"), "{out}");
    assert!(!out.contains("pub unsafe extern \"C\" fn helper"), "{out}");
}

#[test]
fn anonymous_composite_with_unnamed_bitfield() {
    let mut module = IrModule::default();
    module.items.push(item(IrItem::Struct {
        name: None,
        fields: vec![
            StructField {
                ty: spanned(IrType::Int(IrIntKind::Int)),
                name: None,
                bit_width: None,
            },
            StructField {
                ty: spanned(IrType::UInt(IrUIntKind::UInt)),
                name: Some("flags".into()),
                bit_width: Some(3),
            },
        ],
        storage_class: String::new(),
    }));

    let out = emit(&module);
    assert!(out.contains("pub struct __anon {"), "{out}");
    assert!(out.contains("pub field_0: i32,"), "{out}");
    assert!(out.contains("pub flags: u32, // bitfield: 3 bits"), "{out}");
}

#[test]
fn enum_defaults_and_non_integer_variant_value() {
    let mut module = IrModule::default();
    module.items.push(item(IrItem::Enum {
        name: None,
        underlying_type: None,
        variants: vec![
            rust_generator::mapping::ir::EnumVariant {
                name: "A".into(),
                value: None,
            },
            rust_generator::mapping::ir::EnumVariant {
                name: "B".into(),
                value: Some(int_expr("5")),
            },
            // A non-integer variant value renders as an empty numeric slot
            // (`expr_value` fallback).
            rust_generator::mapping::ir::EnumVariant {
                name: "C".into(),
                value: Some(expr(IrExpr::BinaryExpr {
                    op: "+".into(),
                    left: Box::new(int_expr("1")),
                    right: Box::new(int_expr("2")),
                })),
            },
        ],
        storage_class: String::new(),
    }));

    let out = emit(&module);
    assert!(out.contains("pub type __anon = i32;"), "{out}");
    assert!(out.contains("pub const A: __anon = 0;"), "{out}");
    assert!(out.contains("pub const B: __anon = 5;"), "{out}");
    assert!(out.contains("pub const C: __anon = ;"), "{out}");
}

#[test]
fn static_mut_variable_with_default_init() {
    let mut module = IrModule::default();
    module.items.push(item(IrItem::Variable {
        name: "COUNTER".into(),
        ty: spanned(IrType::Int(IrIntKind::Int)),
        init: None,
        storage_class: String::new(),
    }));

    let out = emit(&module);
    assert!(out.contains("pub static mut COUNTER: i32 = 0;"), "{out}");
}

#[test]
fn cfg_block_renders_else_branch() {
    let mut module = IrModule::default();
    module.items.push(item(IrItem::CfgBlock {
        condition: "feature = \"X\"".into(),
        then_items: vec![item(IrItem::Const {
            name: "A".into(),
            value: "1".into(),
        })],
        else_items: vec![item(IrItem::Const {
            name: "B".into(),
            value: "2".into(),
        })],
    }));

    let out = emit(&module);
    assert!(out.contains("#[cfg(feature = \"X\")]"), "{out}");
    assert!(out.contains("#[cfg(not(feature = \"X\"))]"), "{out}");
}

// --- types and config -------------------------------------------------------

#[test]
fn type_to_string_covers_every_primitive() {
    let params = vec![
        spanned(IrType::Void),
        spanned(IrType::Bool),
        spanned(IrType::Char),
        spanned(IrType::Usize),
        spanned(IrType::Isize),
        spanned(IrType::Int(IrIntKind::Char)),
        spanned(IrType::Int(IrIntKind::Short)),
        spanned(IrType::Int(IrIntKind::Int)),
        spanned(IrType::Int(IrIntKind::Long)),
        spanned(IrType::Int(IrIntKind::LongLong)),
        spanned(IrType::UInt(IrUIntKind::UChar)),
        spanned(IrType::UInt(IrUIntKind::UShort)),
        spanned(IrType::UInt(IrUIntKind::UInt)),
        spanned(IrType::UInt(IrUIntKind::ULong)),
        spanned(IrType::UInt(IrUIntKind::ULongLong)),
        spanned(IrType::Float(IrFloatKind::Float)),
        spanned(IrType::Float(IrFloatKind::Double)),
        spanned(IrType::Float(IrFloatKind::LongDouble)),
        spanned(IrType::Pointer(Box::new(IrType::Int(IrIntKind::Int)), true)),
        spanned(IrType::Array(
            Box::new(IrType::Int(IrIntKind::Int)),
            Some(4),
        )),
        spanned(IrType::Array(Box::new(IrType::Int(IrIntKind::Int)), None)),
        spanned(IrType::Named { name: "S".into() }),
        spanned(IrType::Typedef {
            name: "MyInt".into(),
        }),
        spanned(IrType::Opaque {
            reason: "vla".into(),
        }),
    ];
    let mut module = IrModule::default();
    module.items.push(item(IrItem::Function {
        name: "f".into(),
        ret: spanned(IrType::Void),
        params,
        body: Some(vec![]),
        storage_class: String::new(),
    }));

    let out = emit(&module);
    for expected in [
        "_: core::ffi::c_void",
        "_: bool",
        "_: i8",
        "_: usize",
        "_: isize",
        "_: i16",
        "_: i32",
        "_: i64",
        "_: u8",
        "_: u16",
        "_: u32",
        "_: u64",
        "_: f32",
        "_: f64",
        "_: *const i32",
        "_: [i32; 4]",
        "_: *mut i32",
        "_: S",
        "_: MyInt",
        "_: /* opaque: vla */ ()",
    ] {
        assert!(out.contains(expected), "missing {expected}: {out}");
    }
}

#[test]
fn function_type_param_renders_extern_fn_and_variadic() {
    let plain = spanned(IrType::Function {
        ret: Box::new(IrType::Int(IrIntKind::Int)),
        params: vec![spanned(IrType::Int(IrIntKind::Int))],
        variadic: false,
    });
    let variadic = spanned(IrType::Function {
        ret: Box::new(IrType::Void),
        params: vec![spanned(IrType::Int(IrIntKind::Int))],
        variadic: true,
    });
    let mut module = IrModule::default();
    module.items.push(item(IrItem::Function {
        name: "f".into(),
        ret: spanned(IrType::Void),
        params: vec![plain, variadic],
        body: Some(vec![]),
        storage_class: String::new(),
    }));

    let out = emit(&module);
    assert!(out.contains("unsafe extern \"C\" fn(i32) -> i32"), "{out}");
    assert!(out.contains("unsafe extern \"C\" fn(i32, ...)"), "{out}");
}

#[test]
fn minimal_unsafe_strategy_omits_blocks() {
    let mut config = GeneratorConfig::default();
    config.behavior.unsafe_strategy = UnsafeStrategy::Minimal;
    let mut module = IrModule::default();
    module.items.push(fn_item(
        "f",
        vec![stmt(IrStmt::Expression(expr(IrExpr::Deref {
            operand: Box::new(ident("p")),
        })))],
    ));

    let out = emit_with(&module, &config);
    assert!(out.contains("(*p);"), "{out}");
    assert!(!out.contains("unsafe {"), "{out}");
}

#[test]
fn crate_and_private_visibility() {
    let mut crate_config = GeneratorConfig::default();
    crate_config.behavior.visibility = Visibility::Crate;
    let mut private_config = GeneratorConfig::default();
    private_config.behavior.visibility = Visibility::Private;

    let mut module = IrModule::default();
    module.items.push(item(IrItem::Struct {
        name: Some("S".into()),
        fields: vec![field(IrType::Int(IrIntKind::Int), Some("x"))],
        storage_class: String::new(),
    }));

    let crate_out = emit_with(&module, &crate_config);
    assert!(crate_out.contains("crate struct S {"), "{crate_out}");
    let private_out = emit_with(&module, &private_config);
    assert!(private_out.contains("struct S {"), "{private_out}");
    assert!(!private_out.contains("pub struct"), "{private_out}");
}
