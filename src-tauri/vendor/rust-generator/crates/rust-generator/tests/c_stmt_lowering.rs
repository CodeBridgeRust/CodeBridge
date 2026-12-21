//! Task 4.3 — C lowering of control-flow statements (ТЗ §13, `docs/codegen-map.md` §3.6).
//!
//! Snapshot tests (AST JSON → emitted Rust) through the full public pipeline:
//! - `for_canonical` — `for (i = 0; i < 10; i++)` → `IrStmt::ForRange` → `for i in 0..10 { }`.
//! - `do_while`      — `do { } while (0)` → `IrStmt::Loop` + trailing `if !((0) != 0) { break; }`.
//!
//! Conditions carry C truthiness through `IrExpr::Truthy(x)` → `(x) != 0`; the
//! `do-while` exit negates it with `UnaryExpr("!", Truthy(x))`.

use rust_generator::{
    create_generator, GenerateInput, GenerateResult, GenerationStatus, GeneratorConfig,
};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn generate(ast_json: &str) -> GenerateResult {
    create_generator(GeneratorConfig::default())
        .generate(GenerateInput {
            ast_json,
            config: GeneratorConfig::default(),
        })
        .expect("pipeline must not error")
}

/// `void loop_test(void) { for (int i = 0; i < 10; i++) { } }`
const FOR_CANONICAL_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 44, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":44}, "children": [1], "data": null },
        { "kind": "FunctionDefinition", "span": {"start":0,"end":44}, "children": [2],
          "data": { "type": "FunctionDef", "name": "loop_test", "storage_class": "" } },
        { "kind": "CompoundStatement", "span": {"start":20,"end":44}, "children": [3], "data": null },

        { "kind": "ForStatement", "span": {"start":22,"end":42}, "children": [4,5,6,7], "data": null },
        { "kind": "VariableDeclaration", "span": {"start":27,"end":33}, "children": [8],
          "data": { "type": "VariableDecl", "name": "i", "storage_class": "" } },
        { "kind": "BinaryExpr", "span": {"start":35,"end":40}, "children": [9,10],
          "data": { "type": "BinaryExpr", "op": "<" } },
        { "kind": "UnaryExpr", "span": {"start":41,"end":43}, "children": [11],
          "data": { "type": "UnaryExpr", "op": "++", "prefix": false } },
        { "kind": "CompoundStatement", "span": {"start":43,"end":44}, "children": [], "data": null },

        { "kind": "IntegerLiteral", "span": {"start":31,"end":32}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "0" } },
        { "kind": "Identifier", "span": {"start":35,"end":36}, "children": [],
          "data": { "type": "Identifier", "name": "i" } },
        { "kind": "IntegerLiteral", "span": {"start":39,"end":41}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "10" } },
        { "kind": "Identifier", "span": {"start":42,"end":43}, "children": [],
          "data": { "type": "Identifier", "name": "i" } }
    ],
    "errors": []
}"#;

/// `void do_test(void) { do { ; } while (0); }`
const DO_WHILE_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 34, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":34}, "children": [1], "data": null },
        { "kind": "FunctionDefinition", "span": {"start":0,"end":34}, "children": [2],
          "data": { "type": "FunctionDef", "name": "do_test", "storage_class": "" } },
        { "kind": "CompoundStatement", "span": {"start":20,"end":34}, "children": [3], "data": null },

        { "kind": "DoWhileStatement", "span": {"start":22,"end":33}, "children": [4,6], "data": null },
        { "kind": "CompoundStatement", "span": {"start":25,"end":27}, "children": [5], "data": null },
        { "kind": "NullStatement", "span": {"start":26,"end":27}, "children": [], "data": null },
        { "kind": "IntegerLiteral", "span": {"start":31,"end":32}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "0" } }
    ],
    "errors": []
}"#;

// ---------------------------------------------------------------------------
// for_canonical
// ---------------------------------------------------------------------------

#[test]
fn for_canonical() {
    let result = generate(FOR_CANONICAL_AST);

    assert_eq!(result.status, GenerationStatus::Success);
    assert!(
        result.diagnostics.is_empty(),
        "canonical for: no diagnostics"
    );
    assert_eq!(
        result.code,
        "pub unsafe extern \"C\" fn loop_test() {\n\
         \x20   for i in 0..10 {\n\
         \x20   }\n\
         }\n",
        "a canonical for (v = 0; v < 10; v++) lowers to a Rust range loop"
    );
}

// ---------------------------------------------------------------------------
// do_while
// ---------------------------------------------------------------------------

#[test]
fn do_while() {
    let result = generate(DO_WHILE_AST);

    assert_eq!(result.status, GenerationStatus::Success);
    assert!(result.diagnostics.is_empty(), "do-while: no diagnostics");
    assert_eq!(
        result.code,
        "pub unsafe extern \"C\" fn do_test() {\n\
         \x20   loop {\n\
         \x20       if !((0) != 0) {\n\
         \x20           break;\n\
         \x20       }\n\
         \x20   }\n\
         }\n",
        "do-while lowers to a loop with a trailing negated-condition break"
    );
}

// ---------------------------------------------------------------------------
// switch / goto fixtures (task 4.4)
// ---------------------------------------------------------------------------

/// `void sw(void) { switch (1) { case 1: 5; break; case 2: 6; break; default: 7; } }`
const SWITCH_MATCH_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 64, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":64}, "children": [1], "data": null },
        { "kind": "FunctionDefinition", "span": {"start":0,"end":64}, "children": [2],
          "data": { "type": "FunctionDef", "name": "sw", "storage_class": "" } },
        { "kind": "CompoundStatement", "span": {"start":20,"end":64}, "children": [3], "data": null },

        { "kind": "SwitchStatement", "span": {"start":22,"end":63}, "children": [4,5,9,13], "data": null },
        { "kind": "IntegerLiteral", "span": {"start":29,"end":30}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "1" } },

        { "kind": "CaseStatement", "span": {"start":32,"end":44}, "children": [6,7,8], "data": null },
        { "kind": "IntegerLiteral", "span": {"start":37,"end":38}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "1" } },
        { "kind": "ExpressionStatement", "span": {"start":40,"end":41}, "children": [15], "data": null },
        { "kind": "BreakStatement", "span": {"start":42,"end":44}, "children": [], "data": null },

        { "kind": "CaseStatement", "span": {"start":46,"end":58}, "children": [10,11,12], "data": null },
        { "kind": "IntegerLiteral", "span": {"start":51,"end":52}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "2" } },
        { "kind": "ExpressionStatement", "span": {"start":53,"end":55}, "children": [16], "data": null },
        { "kind": "BreakStatement", "span": {"start":56,"end":58}, "children": [], "data": null },

        { "kind": "DefaultStatement", "span": {"start":60,"end":63}, "children": [14], "data": null },
        { "kind": "ExpressionStatement", "span": {"start":61,"end":63}, "children": [17], "data": null },

        { "kind": "IntegerLiteral", "span": {"start":40,"end":41}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "5" } },
        { "kind": "IntegerLiteral", "span": {"start":54,"end":55}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "6" } },
        { "kind": "IntegerLiteral", "span": {"start":62,"end":63}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "7" } }
    ],
    "errors": []
}"#;

/// `void swf(void) { switch (1) { case 1: 5; case 2: 6; break; default: 7; } }`
const SWITCH_FALLTHROUGH_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 60, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":60}, "children": [1], "data": null },
        { "kind": "FunctionDefinition", "span": {"start":0,"end":60}, "children": [2],
          "data": { "type": "FunctionDef", "name": "swf", "storage_class": "" } },
        { "kind": "CompoundStatement", "span": {"start":20,"end":60}, "children": [3], "data": null },

        { "kind": "SwitchStatement", "span": {"start":22,"end":59}, "children": [4,5,8,12], "data": null },
        { "kind": "IntegerLiteral", "span": {"start":29,"end":30}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "1" } },

        { "kind": "CaseStatement", "span": {"start":32,"end":41}, "children": [6,7], "data": null },
        { "kind": "IntegerLiteral", "span": {"start":37,"end":38}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "1" } },
        { "kind": "ExpressionStatement", "span": {"start":40,"end":41}, "children": [14], "data": null },

        { "kind": "CaseStatement", "span": {"start":43,"end":53}, "children": [9,10,11], "data": null },
        { "kind": "IntegerLiteral", "span": {"start":48,"end":49}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "2" } },
        { "kind": "ExpressionStatement", "span": {"start":51,"end":52}, "children": [15], "data": null },
        { "kind": "BreakStatement", "span": {"start":53,"end":55}, "children": [], "data": null },

        { "kind": "DefaultStatement", "span": {"start":56,"end":59}, "children": [13], "data": null },
        { "kind": "ExpressionStatement", "span": {"start":57,"end":59}, "children": [16], "data": null },

        { "kind": "IntegerLiteral", "span": {"start":40,"end":41}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "5" } },
        { "kind": "IntegerLiteral", "span": {"start":51,"end":52}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "6" } },
        { "kind": "IntegerLiteral", "span": {"start":58,"end":59}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "7" } }
    ],
    "errors": []
}"#;

/// `void gt(void) { goto skip; 1; skip: 2; }`
const GOTO_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 40, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":40}, "children": [1], "data": null },
        { "kind": "FunctionDefinition", "span": {"start":0,"end":40}, "children": [2],
          "data": { "type": "FunctionDef", "name": "gt", "storage_class": "" } },
        { "kind": "CompoundStatement", "span": {"start":18,"end":40}, "children": [3,4,5], "data": null },

        { "kind": "GotoStatement", "span": {"start":20,"end":26}, "children": [7], "data": null },
        { "kind": "ExpressionStatement", "span": {"start":27,"end":29}, "children": [8], "data": null },
        { "kind": "LabelStatement", "span": {"start":30,"end":39}, "children": [6,9], "data": null },
        { "kind": "Identifier", "span": {"start":30,"end":34}, "children": [],
          "data": { "type": "Identifier", "name": "skip" } },
        { "kind": "Identifier", "span": {"start":25,"end":29}, "children": [],
          "data": { "type": "Identifier", "name": "skip" } },
        { "kind": "IntegerLiteral", "span": {"start":27,"end":28}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "1" } },
        { "kind": "ExpressionStatement", "span": {"start":36,"end":38}, "children": [10], "data": null },
        { "kind": "IntegerLiteral", "span": {"start":36,"end":37}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "2" } }
    ],
    "errors": []
}"#;

/// `void gt2(void) { while (1) { goto end; } end: ; }` — goto crosses blocks.
const NESTED_GOTO_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 44, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":44}, "children": [1], "data": null },
        { "kind": "FunctionDefinition", "span": {"start":0,"end":44}, "children": [2],
          "data": { "type": "FunctionDef", "name": "gt2", "storage_class": "" } },
        { "kind": "CompoundStatement", "span": {"start":19,"end":44}, "children": [3,4], "data": null },

        { "kind": "WhileStatement", "span": {"start":21,"end":38}, "children": [5,6], "data": null },
        { "kind": "LabelStatement", "span": {"start":39,"end":43}, "children": [7,9], "data": null },
        { "kind": "IntegerLiteral", "span": {"start":28,"end":29}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "1" } },
        { "kind": "CompoundStatement", "span": {"start":31,"end":38}, "children": [8], "data": null },
        { "kind": "Identifier", "span": {"start":34,"end":37}, "children": [],
          "data": { "type": "Identifier", "name": "end" } },
        { "kind": "GotoStatement", "span": {"start":33,"end":37}, "children": [10], "data": null },
        { "kind": "NullStatement", "span": {"start":43,"end":44}, "children": [], "data": null },
        { "kind": "Identifier", "span": {"start":39,"end":42}, "children": [],
          "data": { "type": "Identifier", "name": "end" } }
    ],
    "errors": []
}"#;

// ---------------------------------------------------------------------------
// switch_simple — no fallthrough → `match`
// ---------------------------------------------------------------------------

#[test]
fn switch_simple() {
    let result = generate(SWITCH_MATCH_AST);

    assert_eq!(result.status, GenerationStatus::Success);
    assert!(
        result.diagnostics.is_empty(),
        "no-fallthrough switch: no diagnostics"
    );
    assert_eq!(
        result.code,
        "pub unsafe extern \"C\" fn sw() {\n\
         \x20   match 1 {\n\
         \x20       1 => {\n\
         \x20           5;\n\
         \x20       }\n\
         \x20       2 => {\n\
         \x20           6;\n\
         \x20       }\n\
         \x20       _ => {\n\
         \x20           7;\n\
         \x20       }\n\
         \x20   }\n\
         }\n",
        "a switch without fallthrough lowers to a Rust match"
    );
}

// ---------------------------------------------------------------------------
// switch_fallthrough — `'sw: loop` chain, never a nested `match`
// ---------------------------------------------------------------------------

#[test]
fn switch_fallthrough() {
    let result = generate(SWITCH_FALLTHROUGH_AST);

    // The only diagnostic is the mandated info notice — output stays Success.
    assert_eq!(result.status, GenerationStatus::Success);
    assert!(
        result.diagnostics.iter().any(|d| d.code
            == rust_generator::I_SWITCH_FALLTHROUGH_TRANSLATED
            && d.severity == rust_generator::Severity::Info),
        "fallthrough switch must carry I_SWITCH_FALLTHROUGH_TRANSLATED: {:?}",
        result.diagnostics
    );

    let code = &result.code;
    assert!(code.contains("'sw: loop {"), "hard constraint #1: {code}");
    assert!(code.contains("let mut __sw = 1;"), "__sw binding: {code}");
    assert!(code.contains("if __sw == 1 {"), "guard chain: {code}");
    assert!(code.contains("__sw = 2;"), "fallthrough re-arm: {code}");
    assert!(code.contains("break 'sw;"), "labeled exit: {code}");
    assert!(
        !code.contains("match"),
        "fallthrough must NOT use a nested match: {code}"
    );
}

// ---------------------------------------------------------------------------
// goto_simple — `__state` state machine, function-local
// ---------------------------------------------------------------------------

#[test]
fn goto_simple() {
    let result = generate(GOTO_AST);

    assert_eq!(result.status, GenerationStatus::Success);
    assert!(
        result.diagnostics.iter().any(|d| d.code
            == rust_generator::I_GOTO_TRANSLATED_STATE_MACHINE
            && d.severity == rust_generator::Severity::Info),
        "goto lowering must carry I_GOTO_TRANSLATED_STATE_MACHINE: {:?}",
        result.diagnostics
    );

    let code = &result.code;
    let fn_pos = code.find("fn gt").expect("function present");
    let state_pos = code
        .find("let mut __state: u32 = 0;")
        .expect("hard constraint #2: __state binding");
    assert!(
        state_pos > fn_pos,
        "__state must be a function-local: {code}"
    );
    assert!(
        !code.contains("static mut __state"),
        "__state is never module-level: {code}"
    );
    assert!(
        code.contains("loop {") && code.contains("match __state {"),
        "{code}"
    );
    // The dead statement after the goto is dropped, as it is in C: the only
    // `1;` remaining in the body is the `__state = 1;` jump assignment.
    assert_eq!(
        code.matches("1;").count(),
        1,
        "dead code after goto must be dropped: {code}"
    );
}

// ---------------------------------------------------------------------------
// goto crossing block boundaries → W_UNSUPPORTED_CONSTRUCT (constraint #3)
// ---------------------------------------------------------------------------

#[test]
fn goto_across_blocks_is_unsupported() {
    let result = generate(NESTED_GOTO_AST);

    assert_eq!(result.status, GenerationStatus::Partial);
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == rust_generator::W_UNSUPPORTED_CONSTRUCT),
        "cross-block goto must warn: {:?}",
        result.diagnostics
    );
    // No state machine is built for a cross-block jump.
    assert!(!result.code.contains("match __state"), "{:?}", result.code);
}

// ---------------------------------------------------------------------------
// goto_forward / goto_backward / switch_default
// ---------------------------------------------------------------------------

/// `void gb(void) { top: 1; goto top; }` — backward goto (loop).
const GOTO_BACKWARD_AST: &str = r#"{"version":"1.0","language":"c","source_length":32,"root":0,
 "nodes":[
  {"kind":"TranslationUnit","span":{"start":0,"end":32},"children":[1],"data":null},
  {"kind":"FunctionDefinition","span":{"start":0,"end":32},"children":[2],
   "data":{"type":"FunctionDef","name":"gb","storage_class":""}},
  {"kind":"CompoundStatement","span":{"start":17,"end":32},"children":[3,4],"data":null},
  {"kind":"LabelStatement","span":{"start":19,"end":26},"children":[6,7],"data":null},
  {"kind":"GotoStatement","span":{"start":26,"end":31},"children":[5],"data":null},
  {"kind":"Identifier","span":{"start":26,"end":29},"children":[],
   "data":{"type":"Identifier","name":"top"}},
  {"kind":"Identifier","span":{"start":19,"end":22},"children":[],
   "data":{"type":"Identifier","name":"top"}},
  {"kind":"ExpressionStatement","span":{"start":23,"end":25},"children":[8],"data":null},
  {"kind":"IntegerLiteral","span":{"start":23,"end":24},"children":[],
   "data":{"type":"IntegerLiteral","value":"1"}}],
 "errors":[]}"#;

/// `void swd(void) { switch (1) { default: 7; } }`
const SWITCH_DEFAULT_AST: &str = r#"{"version":"1.0","language":"c","source_length":41,"root":0,
 "nodes":[
  {"kind":"TranslationUnit","span":{"start":0,"end":41},"children":[1],"data":null},
  {"kind":"FunctionDefinition","span":{"start":0,"end":41},"children":[2],
   "data":{"type":"FunctionDef","name":"swd","storage_class":""}},
  {"kind":"CompoundStatement","span":{"start":20,"end":41},"children":[3],"data":null},
  {"kind":"SwitchStatement","span":{"start":22,"end":40},"children":[4,5],"data":null},
  {"kind":"IntegerLiteral","span":{"start":29,"end":30},"children":[],
   "data":{"type":"IntegerLiteral","value":"1"}},
  {"kind":"DefaultStatement","span":{"start":32,"end":40},"children":[6],"data":null},
  {"kind":"ExpressionStatement","span":{"start":40,"end":41},"children":[7],"data":null},
  {"kind":"IntegerLiteral","span":{"start":40,"end":41},"children":[],
   "data":{"type":"IntegerLiteral","value":"7"}}],
 "errors":[]}"#;

#[test]
fn goto_forward() {
    // `goto_simple` fixture is a forward jump: the target label gets the next
    // state id and the dead statement after the `goto` is dropped.
    let result = generate(GOTO_AST);
    assert_eq!(result.status, GenerationStatus::Success);
    let code = &result.code;
    assert!(
        code.contains("__state = 1;"),
        "forward jump assigns the target state: {code}"
    );
    assert!(code.contains("2;"), "label target body preserved: {code}");
}

#[test]
fn goto_backward() {
    let result = generate(GOTO_BACKWARD_AST);
    assert_eq!(result.status, GenerationStatus::Success);
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == rust_generator::I_GOTO_TRANSLATED_STATE_MACHINE),
        "{:?}",
        result.diagnostics
    );
    let code = &result.code;
    assert!(code.contains("match __state {"), "{code}");
    assert!(
        code.contains("__state = 1;"),
        "jump back to the label state: {code}"
    );
    assert!(
        code.contains("continue;"),
        "loop iteration restarts dispatch: {code}"
    );
}

#[test]
fn switch_default() {
    let result = generate(SWITCH_DEFAULT_AST);
    assert_eq!(result.status, GenerationStatus::Success);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let code = &result.code;
    assert!(code.contains("match 1 {"), "{code}");
    assert!(
        code.contains("_ => {"),
        "default becomes the last catch-all arm: {code}"
    );
    assert!(code.contains("7;"), "{code}");
}
