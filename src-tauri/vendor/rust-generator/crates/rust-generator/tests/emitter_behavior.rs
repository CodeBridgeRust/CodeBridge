//! Emission rules baked into the emitter, exercised on hand-built IR.
//!
//! These tests construct an `IrModule` directly (using AST types only as
//! diagnostics metadata) and assert the emitter honours the invariants:
//! - `#[repr(C)]` on every struct / union
//! - `extern "C"` on every function
//! - a `void` return omits the arrow (never `-> ()`)
//! - `goto` injects `__state` only inside the function body
//! - Rust-keyword identifiers get the configured suffix

use rust_generator::ast::NodeKind;
use rust_generator::emitter::emit_module;
use rust_generator::error::Span;
use rust_generator::mapping::ir::expr::IrExpr;
use rust_generator::mapping::ir::stmt::IrStmt;
use rust_generator::mapping::ir::{
    Expr, IrIntKind, IrItem, IrModule, IrNodeMeta, IrType, Item, Spanned, Stmt, StructField,
};
use rust_generator::GeneratorConfig;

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

fn field(ty: IrType, name: Option<&str>) -> StructField {
    StructField {
        ty: spanned(ty),
        name: name.map(|s| s.to_string()),
        bit_width: None,
    }
}

fn emit(module: &IrModule) -> String {
    let mut buf: Vec<u8> = Vec::new();
    emit_module(module, &GeneratorConfig::default(), &mut buf).unwrap();
    String::from_utf8(buf).unwrap()
}

// --- tests ------------------------------------------------------------------

#[test]
fn void_function_omits_arrow_and_is_extern_c() {
    let mut module = IrModule::default();
    module.items.push(item(IrItem::Function {
        name: "do_nothing".into(),
        ret: spanned(IrType::Void),
        params: vec![spanned(IrType::Int(IrIntKind::Int))],
        body: Some(vec![]),
        storage_class: "extern".into(),
    }));

    let out = emit(&module);
    assert!(out.contains("extern \"C\""), "{out}");
    assert!(out.contains("fn do_nothing(_: i32) {"), "{out}");
    assert!(!out.contains("-> ()"), "must never print `-> ()`: {out}");
    assert!(!out.contains("->"), "void return must have no arrow: {out}");
}

#[test]
fn non_void_function_keeps_arrow() {
    let mut module = IrModule::default();
    module.items.push(item(IrItem::Function {
        name: "answer".into(),
        ret: spanned(IrType::Int(IrIntKind::Int)),
        params: vec![],
        body: Some(vec![stmt(IrStmt::Return {
            value: Some(int_expr("42")),
        })]),
        storage_class: "extern".into(),
    }));

    let out = emit(&module);
    assert!(out.contains("-> i32"), "{out}");
    assert!(out.contains("return 42;"), "{out}");
}

#[test]
fn every_function_carries_extern_c_including_prototypes() {
    let mut module = IrModule::default();
    // A prototype (body = None) must still be emitted with `extern "C"`.
    module.items.push(item(IrItem::Function {
        name: "proto".into(),
        ret: spanned(IrType::Void),
        params: vec![],
        body: None,
        storage_class: "extern".into(),
    }));

    let out = emit(&module);
    assert!(out.contains("extern \"C\""), "{out}");
    assert!(
        out.contains("fn proto() ;") || out.contains("fn proto();"),
        "{out}"
    );
}

#[test]
fn repr_c_on_struct_and_union_and_keyword_suffix() {
    let mut module = IrModule::default();
    module.items.push(item(IrItem::Struct {
        name: Some("Point".into()),
        fields: vec![
            field(IrType::Int(IrIntKind::Int), Some("x")),
            field(IrType::Int(IrIntKind::Int), Some("type")),
        ],
        storage_class: String::new(),
    }));
    module.items.push(item(IrItem::Union {
        name: Some("Value".into()),
        members: vec![field(IrType::Int(IrIntKind::Int), Some("i"))],
        storage_class: String::new(),
    }));

    let out = emit(&module);
    assert_eq!(out.matches("#[repr(C)]").count(), 2, "{out}");
    assert!(out.contains("pub struct Point"), "{out}");
    assert!(out.contains("pub union Value"), "{out}");
    // The Rust keyword `type` is renamed with the configured suffix.
    assert!(out.contains("type_:"), "{out}");
    assert!(!out.contains(" type: "), "{out}");
}

#[test]
fn goto_injects_local_state_only_inside_body() {
    let mut module = IrModule::default();
    module.items.push(item(IrItem::Function {
        name: "looped".into(),
        ret: spanned(IrType::Void),
        params: vec![],
        body: Some(vec![stmt(IrStmt::Goto {
            label: "again".into(),
        })]),
        storage_class: "extern".into(),
    }));

    let out = emit(&module);
    let fn_pos = out.find("fn looped").expect("function present");
    let state_pos = out.find("__state").expect("__state injected");
    // `__state` must appear after the `fn ... {` header, never before it.
    assert!(state_pos > fn_pos, "__state must be a body-local: {out}");
}
