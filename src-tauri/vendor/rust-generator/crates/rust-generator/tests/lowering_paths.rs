//! Lowering-branch coverage (task 7.5, ТЗ §20.25).
//!
//! AST fixtures for the `mapping/sources/c` branches the existing suites do
//! not reach: `if`/`while` statements, general and canonical `for` variants,
//! empty / bare-statement / nested-if-else switch bodies, ternary, float
//! literals, parenthesised expressions, assignments, string-context resolution
//! from assignment / call parents, non-constant enumerator values, type-position
//! edge cases (paren wrapper, anonymous aggregate, mixed-qualifier token, hex
//! array length, variadic function type), expression type inference and the
//! signed-overflow operand classification.
//!
//! Fixtures are assembled with the tiny [`Ast`] builder below (parents are
//! pushed first, children wired afterwards), so node indices cannot drift.
//! Spans are all `{0, 0}` with an oversized `source_length`, so the span
//! validator (`start <= end <= source_length`) passes deterministically.
//! These fixtures exercise lowering branches, not compilable output — the
//! compile contract lives in `tests/compile_generated.rs`.

use rust_generator::{
    create_generator, GenerateInput, GenerateResult, GenerationStatus, GeneratorConfig,
};

fn generate(ast_json: &str) -> GenerateResult {
    create_generator(GeneratorConfig::default())
        .generate(GenerateInput {
            ast_json,
            config: GeneratorConfig::default(),
        })
        .expect("pipeline must not error")
}

// ---------------------------------------------------------------------------
// Tiny AST builder
// ---------------------------------------------------------------------------

struct Ast {
    nodes: Vec<String>,
}

impl Ast {
    fn new() -> Self {
        Self { nodes: Vec::new() }
    }

    /// Push a node whose `children` are wired later with [`Ast::kids`].
    fn push(&mut self, kind: &str, data: &str) -> usize {
        let idx = self.nodes.len();
        self.nodes.push(format!(
            "{{ \"kind\": \"{kind}\", \"span\": {{\"start\":0,\"end\":0}}, \"children\": __KIDS__, \"data\": {data} }}"
        ));
        idx
    }

    /// Push a childless node.
    fn leaf(&mut self, kind: &str, data: &str) -> usize {
        let idx = self.nodes.len();
        self.nodes.push(format!(
            "{{ \"kind\": \"{kind}\", \"span\": {{\"start\":0,\"end\":0}}, \"children\": [], \"data\": {data} }}"
        ));
        idx
    }

    fn kids(&mut self, idx: usize, children: &[usize]) {
        let list = children
            .iter()
            .map(|c| c.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let slot = &mut self.nodes[idx];
        *slot = slot.replace("__KIDS__", &format!("[{list}]"));
    }

    fn ident(&mut self, name: &str) -> usize {
        self.leaf(
            "Identifier",
            &format!("{{ \"type\": \"Identifier\", \"name\": \"{name}\" }}"),
        )
    }

    fn int(&mut self, value: &str) -> usize {
        self.leaf(
            "IntegerLiteral",
            &format!("{{ \"type\": \"IntegerLiteral\", \"value\": \"{value}\" }}"),
        )
    }

    fn float(&mut self, value: &str, suffix: Option<&str>) -> usize {
        let suffix = match suffix {
            Some(s) => format!("\"{s}\""),
            None => "null".to_string(),
        };
        self.leaf(
            "FloatLiteral",
            &format!(
                "{{ \"type\": \"FloatLiteral\", \"value\": \"{value}\", \"suffix\": {suffix} }}"
            ),
        )
    }

    fn string(&mut self, value: &str) -> usize {
        self.leaf(
            "StringLiteral",
            &format!("{{ \"type\": \"StringLiteral\", \"value\": \"{value}\" }}"),
        )
    }

    /// A `TypeSpecifier` subtree for one identifier token (`int`, `void`, …).
    fn ts(&mut self, token: &str) -> usize {
        let id = self.ident(token);
        let idx = self.push("TypeSpecifier", "null");
        self.kids(idx, &[id]);
        idx
    }

    /// `void f(...)` return-type specifier + its identifier child.
    fn fn_header(&mut self, name: &str, params: &[usize], body: usize) -> usize {
        let ret = self.ts("void");
        let fn_idx = self.push(
            "FunctionDefinition",
            &format!(
                "{{ \"type\": \"FunctionDef\", \"name\": \"{name}\", \"storage_class\": \"\" }}"
            ),
        );
        let mut children = vec![ret];
        children.extend_from_slice(params);
        children.push(body);
        self.kids(fn_idx, &children);
        fn_idx
    }

    fn compound(&mut self, stmts: &[usize]) -> usize {
        let idx = self.push("CompoundStatement", "null");
        self.kids(idx, stmts);
        idx
    }

    fn expr_stmt(&mut self, expr: usize) -> usize {
        let idx = self.push("ExpressionStatement", "null");
        self.kids(idx, &[expr]);
        idx
    }

    fn build(&self, root: usize) -> String {
        let body = self
            .nodes
            .iter()
            .map(|n| format!("        {n}"))
            .collect::<Vec<_>>()
            .join(",\n");
        format!(
            "{{\n    \"version\": \"1.0\", \"language\": \"c\", \"source_length\": 999999999, \"root\": {root},\n    \"nodes\": [\n{body}\n    ],\n    \"errors\": []\n}}\n"
        )
    }
}

// ---------------------------------------------------------------------------
// if / while statements
// ---------------------------------------------------------------------------

#[test]
fn if_else_and_while_lower() {
    // void f(int x) { if (x) { 1; } else { 2; } while (x) { 3; } }
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let cond = ast.ident("x");
    let t1 = ast.int("1");
    let t1_s = ast.expr_stmt(t1);
    let then_body = ast.compound(&[t1_s]);
    let t2 = ast.int("2");
    let t2_s = ast.expr_stmt(t2);
    let else_body = ast.compound(&[t2_s]);
    let if_stmt = ast.push("IfStatement", "null");
    ast.kids(if_stmt, &[cond, then_body, else_body]);

    let while_cond = ast.ident("x");
    let t3 = ast.int("3");
    let t3_s = ast.expr_stmt(t3);
    let while_body = ast.compound(&[t3_s]);
    let while_stmt = ast.push("WhileStatement", "null");
    ast.kids(while_stmt, &[while_cond, while_body]);

    let body = ast.compound(&[if_stmt, while_stmt]);
    let param = ast.push(
        "ParameterDeclaration",
        "{ \"type\": \"ParameterDecl\", \"name\": \"x\" }",
    );
    let param_ty = ast.ts("int");
    ast.kids(param, &[param_ty]);
    let f = ast.fn_header("f", &[param], body);

    ast.kids(tu, &[f]);
    let result = generate(&ast.build(tu));

    assert_eq!(
        result.status,
        GenerationStatus::Success,
        "{:?}",
        result.diagnostics
    );
    let code = &result.code;
    assert!(code.contains("if (x) != 0 {"), "{code}");
    assert!(code.contains("} else {"), "{code}");
    assert!(code.contains("while (x) != 0 {"), "{code}");
    assert!(
        code.contains("1;") && code.contains("2;") && code.contains("3;"),
        "{code}"
    );
}

// ---------------------------------------------------------------------------
// `for` variants
// ---------------------------------------------------------------------------

#[test]
fn for_empty_header_becomes_loop() {
    // void f(void) { for (;;) { 1; } }
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let t4 = ast.int("1");
    let t4_s = ast.expr_stmt(t4);
    let body = ast.compound(&[t4_s]);
    let for_stmt = ast.push("ForStatement", "null");
    ast.kids(for_stmt, &[body]);
    let fn_body = ast.compound(&[for_stmt]);
    let f = ast.fn_header("f", &[], fn_body);

    ast.kids(tu, &[f]);
    let result = generate(&ast.build(tu));
    assert!(result.code.contains("loop {"), "{}", result.code);
}

#[test]
fn for_general_form_becomes_while_with_step() {
    // void f(int n) { for (i = 0; i <= n; i++) { 1; } }
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let init = ast.push(
        "AssignmentExpr",
        "{ \"type\": \"AssignmentExpr\", \"op\": \"=\" }",
    );
    let i1 = ast.ident("i");
    let zero = ast.int("0");
    ast.kids(init, &[i1, zero]);

    let cond = ast.push("BinaryExpr", "{ \"type\": \"BinaryExpr\", \"op\": \"<=\" }");
    let i2 = ast.ident("i");
    let n = ast.ident("n");
    ast.kids(cond, &[i2, n]);

    let step = ast.push(
        "UnaryExpr",
        "{ \"type\": \"UnaryExpr\", \"op\": \"++\", \"prefix\": false }",
    );
    let i3 = ast.ident("i");
    ast.kids(step, &[i3]);

    let t5 = ast.int("1");
    let t5_s = ast.expr_stmt(t5);
    let body = ast.compound(&[t5_s]);
    let for_stmt = ast.push("ForStatement", "null");
    ast.kids(for_stmt, &[init, cond, step, body]);
    let fn_body = ast.compound(&[for_stmt]);

    let param = ast.push(
        "ParameterDeclaration",
        "{ \"type\": \"ParameterDecl\", \"name\": \"n\" }",
    );
    let param_ty = ast.ts("int");
    ast.kids(param, &[param_ty]);
    let f = ast.fn_header("f", &[param], fn_body);

    ast.kids(tu, &[f]);
    let result = generate(&ast.build(tu));
    let code = &result.code;
    // Сравнение уже булево — обёртка `!= 0` не нужна.
    assert!(code.contains("while i <= n {"), "{code}");
    assert!(code.contains("i = 0;"), "{code}");
}

#[test]
fn for_bare_expression_init_lowers() {
    // void f(int n) { for (g(); i < n;) { 1; } }
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let callee = ast.ident("g");
    let call = ast.push("CallExpr", "{ \"type\": \"CallExpr\" }");
    ast.kids(call, &[callee]);

    let cond = ast.push("BinaryExpr", "{ \"type\": \"BinaryExpr\", \"op\": \"<\" }");
    let i = ast.ident("i");
    let n = ast.ident("n");
    ast.kids(cond, &[i, n]);

    let t6 = ast.int("1");
    let t6_s = ast.expr_stmt(t6);
    let body = ast.compound(&[t6_s]);
    let for_stmt = ast.push("ForStatement", "null");
    ast.kids(for_stmt, &[call, cond, body]);
    let fn_body = ast.compound(&[for_stmt]);

    let param = ast.push(
        "ParameterDeclaration",
        "{ \"type\": \"ParameterDecl\", \"name\": \"n\" }",
    );
    let param_ty = ast.ts("int");
    ast.kids(param, &[param_ty]);
    let f = ast.fn_header("f", &[param], fn_body);

    ast.kids(tu, &[f]);
    let result = generate(&ast.build(tu));
    let code = &result.code;
    assert!(code.contains("g();"), "status={:?} diags={:?}\ncode: {code}", result.status, result.diagnostics);
    // Сравнение уже булево — обёртка `!= 0` не нужна.
    assert!(code.contains("while i < n {"), "{code}");
}

#[test]
fn for_plus_equals_step_stays_canonical() {
    // void f(int n) { for (int i = 0; i < n; i += 1) { 1; } }
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let init_ty = ast.ts("int");
    let init_val = ast.int("0");
    let init = ast.push(
        "VariableDeclaration",
        "{ \"type\": \"VariableDecl\", \"name\": \"i\", \"storage_class\": \"\" }",
    );
    ast.kids(init, &[init_ty, init_val]);

    let cond = ast.push("BinaryExpr", "{ \"type\": \"BinaryExpr\", \"op\": \"<\" }");
    let i = ast.ident("i");
    let n = ast.ident("n");
    ast.kids(cond, &[i, n]);

    let step = ast.push(
        "AssignmentExpr",
        "{ \"type\": \"AssignmentExpr\", \"op\": \"+=\" }",
    );
    let i2 = ast.ident("i");
    let one = ast.int("1");
    ast.kids(step, &[i2, one]);

    let t7 = ast.int("1");
    let t7_s = ast.expr_stmt(t7);
    let body = ast.compound(&[t7_s]);
    let for_stmt = ast.push("ForStatement", "null");
    ast.kids(for_stmt, &[init, cond, step, body]);
    let fn_body = ast.compound(&[for_stmt]);

    let param = ast.push(
        "ParameterDeclaration",
        "{ \"type\": \"ParameterDecl\", \"name\": \"n\" }",
    );
    let param_ty = ast.ts("int");
    ast.kids(param, &[param_ty]);
    let f = ast.fn_header("f", &[param], fn_body);

    ast.kids(tu, &[f]);
    let result = generate(&ast.build(tu));
    assert!(result.code.contains("for i in 0..n {"), "{}", result.code);
}

// ---------------------------------------------------------------------------
// switch edge cases
// ---------------------------------------------------------------------------

#[test]
fn switch_without_cases_keeps_control_expr() {
    // void f(int x) { switch (x) { } }
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let ctrl = ast.ident("x");
    let switch = ast.push("SwitchStatement", "null");
    ast.kids(switch, &[ctrl]);

    let body = ast.compound(&[switch]);
    let param = ast.push(
        "ParameterDeclaration",
        "{ \"type\": \"ParameterDecl\", \"name\": \"x\" }",
    );
    let param_ty = ast.ts("int");
    ast.kids(param, &[param_ty]);
    let f = ast.fn_header("f", &[param], body);
    let _ = f;

    ast.kids(tu, &[f]);
    let result = generate(&ast.build(tu));
    assert!(result.code.contains("x;"), "{}", result.code);
}

#[test]
fn switch_bare_statement_joins_last_case() {
    // void f(int x) { switch (x) { case 1: 5; 6; } }
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let ctrl = ast.ident("x");
    let case_val = ast.int("1");
    let t12 = ast.int("5");
    let case_stmt = ast.expr_stmt(t12);
    let case = ast.push("CaseStatement", "null");
    ast.kids(case, &[case_val, case_stmt]);
    let t13 = ast.int("6");
    let bare = ast.expr_stmt(t13);

    let switch = ast.push("SwitchStatement", "null");
    ast.kids(switch, &[ctrl, case, bare]);

    let body = ast.compound(&[switch]);
    let param = ast.push(
        "ParameterDeclaration",
        "{ \"type\": \"ParameterDecl\", \"name\": \"x\" }",
    );
    let param_ty = ast.ts("int");
    ast.kids(param, &[param_ty]);
    let f = ast.fn_header("f", &[param], body);
    let _ = f;

    ast.kids(tu, &[f]);
    let result = generate(&ast.build(tu));
    let code = &result.code;
    assert!(code.contains("match x {"), "{code}");
    assert!(code.contains("5;") && code.contains("6;"), "{code}");
}

#[test]
fn switch_match_strips_nested_breaks() {
    // void f(int x) { switch (x) { case 1: if (x) { break; } else { 5; } break;
    //  case 2: 6; break; } }
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let ctrl = ast.ident("x");

    // case 1: if (x) { break; } else { 5; } break;
    let case1_val = ast.int("1");
    let if_cond = ast.ident("x");
    let t10 = ast.leaf("BreakStatement", "null");
    let if_then = ast.compound(&[t10]);
    let t8 = ast.int("5");
    let t8_s = ast.expr_stmt(t8);
    let if_else = ast.compound(&[t8_s]);
    let if_stmt = ast.push("IfStatement", "null");
    ast.kids(if_stmt, &[if_cond, if_then, if_else]);
    let case1_break = ast.leaf("BreakStatement", "null");
    let case1 = ast.push("CaseStatement", "null");
    ast.kids(case1, &[case1_val, if_stmt, case1_break]);

    // case 2: 6; break;
    let case2_val = ast.int("2");
    let t14 = ast.int("6");
    let case2_stmt = ast.expr_stmt(t14);
    let case2_break = ast.leaf("BreakStatement", "null");
    let case2 = ast.push("CaseStatement", "null");
    ast.kids(case2, &[case2_val, case2_stmt, case2_break]);

    let switch = ast.push("SwitchStatement", "null");
    ast.kids(switch, &[ctrl, case1, case2]);

    let body = ast.compound(&[switch]);
    let param = ast.push(
        "ParameterDeclaration",
        "{ \"type\": \"ParameterDecl\", \"name\": \"x\" }",
    );
    let param_ty = ast.ts("int");
    ast.kids(param, &[param_ty]);
    let f = ast.fn_header("f", &[param], body);
    let _ = f;

    ast.kids(tu, &[f]);
    let result = generate(&ast.build(tu));
    let code = &result.code;
    assert!(
        code.contains("match x {"),
        "status={:?} diags={:?}\ncode: {code}",
        result.status,
        result.diagnostics
    );
    assert!(code.contains("} else {"), "{code}");
    assert!(code.contains("5;") && code.contains("6;"), "{code}");
    assert!(
        !code.contains("break;"),
        "switch-level breaks stripped: {code}"
    );
}

#[test]
fn switch_fallthrough_labels_nested_break() {
    // void f(int x) { switch (x) { case 1: if (x) { 5; } else { break; }
    //  case 2: 6; } }
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let ctrl = ast.ident("x");

    // case 1: if (x) { 5; } else { break; }   — ends with the `if`: fallthrough
    let case1_val = ast.int("1");
    let if_cond = ast.ident("x");
    let t9 = ast.int("5");
    let t9_s = ast.expr_stmt(t9);
    let if_then = ast.compound(&[t9_s]);
    let t11 = ast.leaf("BreakStatement", "null");
    let if_else = ast.compound(&[t11]);
    let if_stmt = ast.push("IfStatement", "null");
    ast.kids(if_stmt, &[if_cond, if_then, if_else]);
    let case1 = ast.push("CaseStatement", "null");
    ast.kids(case1, &[case1_val, if_stmt]);

    // case 2: 6;
    let case2_val = ast.int("2");
    let t15 = ast.int("6");
    let case2_stmt = ast.expr_stmt(t15);
    let case2 = ast.push("CaseStatement", "null");
    ast.kids(case2, &[case2_val, case2_stmt]);

    let switch = ast.push("SwitchStatement", "null");
    ast.kids(switch, &[ctrl, case1, case2]);

    let body = ast.compound(&[switch]);
    let param = ast.push(
        "ParameterDeclaration",
        "{ \"type\": \"ParameterDecl\", \"name\": \"x\" }",
    );
    let param_ty = ast.ts("int");
    ast.kids(param, &[param_ty]);
    let f = ast.fn_header("f", &[param], body);
    let _ = f;

    ast.kids(tu, &[f]);
    let result = generate(&ast.build(tu));
    let code = &result.code;
    assert!(
        code.contains("'sw: loop {"),
        "status={:?} diags={:?}\ncode: {code}",
        result.status,
        result.diagnostics
    );
    assert!(code.contains("break 'sw;"), "{code}");
    assert!(code.contains("5;") && code.contains("6;"), "{code}");
}

// ---------------------------------------------------------------------------
// Ternary / float / paren / assignment expressions
// ---------------------------------------------------------------------------

#[test]
fn ternary_lowers_to_if_expression() {
    // void f(int x) { x ? 1 : 2; }
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let cond = ast.ident("x");
    let then_v = ast.int("1");
    let else_v = ast.int("2");
    let tern = ast.push("TernaryExpr", "{ \"type\": \"TernaryExpr\" }");
    ast.kids(tern, &[cond, then_v, else_v]);
    let stmt = ast.expr_stmt(tern);

    let body = ast.compound(&[stmt]);
    let param = ast.push(
        "ParameterDeclaration",
        "{ \"type\": \"ParameterDecl\", \"name\": \"x\" }",
    );
    let param_ty = ast.ts("int");
    ast.kids(param, &[param_ty]);
    let f = ast.fn_header("f", &[param], body);
    let _ = f;

    ast.kids(tu, &[f]);
    let result = generate(&ast.build(tu));
    assert!(
        result.code.contains("if (x) != 0 { 1 } else { 2 };"),
        "{}",
        result.code
    );
}

#[test]
fn float_literals_lower_and_long_double_warns() {
    // void f(void) { 1.5; 2.5l; }
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let plain = ast.float("1.5", None);
    let long = ast.float("2.5", Some("l"));
    let s1 = ast.expr_stmt(plain);
    let s2 = ast.expr_stmt(long);
    let body = ast.compound(&[s1, s2]);
    let f = ast.fn_header("f", &[], body);
    let _ = f;

    ast.kids(tu, &[f]);
    let result = generate(&ast.build(tu));
    let code = &result.code;
    assert_eq!(result.status, GenerationStatus::Partial);
    assert!(code.contains("1.5;") && code.contains("2.5;"), "{code}");
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.message.contains("long-double")),
        "{:?}",
        result.diagnostics
    );
}

#[test]
fn paren_expr_is_transparent_and_empty_paren_warns() {
    // void f(void) { (1); (); }
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let inner = ast.int("1");
    let paren1 = ast.push("ParenExpr", "null");
    ast.kids(paren1, &[inner]);
    let s1 = ast.expr_stmt(paren1);

    let paren2 = ast.push("ParenExpr", "null");
    ast.kids(paren2, &[]);
    let s2 = ast.expr_stmt(paren2);

    let body = ast.compound(&[s1, s2]);
    let f = ast.fn_header("f", &[], body);
    let _ = f;

    ast.kids(tu, &[f]);
    let result = generate(&ast.build(tu));
    let code = &result.code;
    assert!(code.contains("1;"), "{code}");
    assert_eq!(result.status, GenerationStatus::Partial);
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.message.contains("parenthesised expression is empty")),
        "{:?}",
        result.diagnostics
    );
}

#[test]
fn assignment_exprs_lower() {
    // int COUNTER = 0;  void f(void) { COUNTER = 5; COUNTER += 2; }
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let counter_ty = ast.ts("int");
    let zero = ast.int("0");
    let counter = ast.push(
        "VariableDeclaration",
        "{ \"type\": \"VariableDecl\", \"name\": \"COUNTER\", \"storage_class\": \"\" }",
    );
    ast.kids(counter, &[counter_ty, zero]);

    let c1 = ast.ident("COUNTER");
    let five = ast.int("5");
    let asgn1 = ast.push(
        "AssignmentExpr",
        "{ \"type\": \"AssignmentExpr\", \"op\": \"=\" }",
    );
    ast.kids(asgn1, &[c1, five]);
    let st1 = ast.expr_stmt(asgn1);

    let c2 = ast.ident("COUNTER");
    let two = ast.int("2");
    let asgn2 = ast.push(
        "AssignmentExpr",
        "{ \"type\": \"AssignmentExpr\", \"op\": \"+=\" }",
    );
    ast.kids(asgn2, &[c2, two]);
    let st2 = ast.expr_stmt(asgn2);

    let body = ast.compound(&[st1, st2]);
    let f = ast.fn_header("f", &[], body);
    let _ = f;

    ast.kids(tu, &[counter, f]);
    let result = generate(&ast.build(tu));
    let code = &result.code;
    assert!(code.contains("COUNTER = 5;"), "{code}");
    assert!(code.contains("COUNTER += 2;"), "{code}");
}

// ---------------------------------------------------------------------------
// StringLiteral context resolution from the parent node
// ---------------------------------------------------------------------------

#[test]
fn string_context_from_assignment() {
    // char *CP;  void f(void) { CP = "x"; }
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let char_ts = ast.ts("char");
    let ptr = ast.push("PointerType", "null");
    ast.kids(ptr, &[char_ts]);
    let cp = ast.push(
        "VariableDeclaration",
        "{ \"type\": \"VariableDecl\", \"name\": \"CP\", \"storage_class\": \"\" }",
    );
    ast.kids(cp, &[ptr]);

    let cp_id = ast.ident("CP");
    let x = ast.string("x");
    let asgn = ast.push(
        "AssignmentExpr",
        "{ \"type\": \"AssignmentExpr\", \"op\": \"=\" }",
    );
    ast.kids(asgn, &[cp_id, x]);
    let st = ast.expr_stmt(asgn);

    let body = ast.compound(&[st]);
    let f = ast.fn_header("f", &[], body);
    let _ = f;

    ast.kids(tu, &[cp, f]);
    let result = generate(&ast.build(tu));
    assert!(
        result.code.contains("c\"x\".as_ptr()"),
        "assignment to a `char *` resolves the Pointer context: {}",
        result.code
    );
}

#[test]
fn string_context_unknown_callee_decays_to_pointer() {
    // void f(void) { g("x"); }
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let g = ast.ident("g");
    let x = ast.string("x");
    let call = ast.push("CallExpr", "{ \"type\": \"CallExpr\" }");
    ast.kids(call, &[g, x]);
    let st = ast.expr_stmt(call);

    let body = ast.compound(&[st]);
    let f = ast.fn_header("f", &[], body);
    let _ = f;

    ast.kids(tu, &[f]);
    let result = generate(&ast.build(tu));
    assert!(
        result.code.contains("g(c\"x\".as_ptr());"),
        "unknown callee decays the literal to a pointer: {}",
        result.code
    );
}

#[test]
fn string_context_from_fnptr_parameter() {
    // void (*FP)(char *);  void f(void) { FP("x"); }
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let void_ts = ast.ts("void");
    let char_ts = ast.ts("char");
    let char_ptr = ast.push("PointerType", "null");
    ast.kids(char_ptr, &[char_ts]);
    let param = ast.push(
        "ParameterDeclaration",
        "{ \"type\": \"ParameterDecl\", \"name\": \"\" }",
    );
    ast.kids(param, &[char_ptr]);
    let fn_type = ast.push("FunctionType", "null");
    ast.kids(fn_type, &[void_ts, param]);
    let fp = ast.push(
        "VariableDeclaration",
        "{ \"type\": \"VariableDecl\", \"name\": \"FP\", \"storage_class\": \"\" }",
    );
    ast.kids(fp, &[fn_type]);

    let fp_id = ast.ident("FP");
    let x = ast.string("x");
    let call = ast.push("CallExpr", "{ \"type\": \"CallExpr\" }");
    ast.kids(call, &[fp_id, x]);
    let st = ast.expr_stmt(call);

    let body = ast.compound(&[st]);
    let f = ast.fn_header("f", &[], body);
    let _ = f;

    ast.kids(tu, &[fp, f]);
    let result = generate(&ast.build(tu));
    assert!(
        result.code.contains("FP(c\"x\".as_ptr());"),
        "the declared `char *` parameter drives the context: {}",
        result.code
    );
}

// ---------------------------------------------------------------------------
// Enumerators, function declarators, type-position edge cases
// ---------------------------------------------------------------------------

#[test]
fn enum_nonconstant_value_falls_back_to_implicit() {
    // enum E { A = foo + 1, B };
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let a = ast.leaf(
        "Enumerator",
        "{ \"type\": \"Enumerator\", \"name\": \"A\", \"value\": \"foo + 1\" }",
    );
    let b = ast.leaf(
        "Enumerator",
        "{ \"type\": \"Enumerator\", \"name\": \"B\", \"value\": null }",
    );
    let e = ast.push(
        "EnumDeclaration",
        "{ \"type\": \"EnumDef\", \"name\": \"E\" }",
    );
    ast.kids(e, &[a, b]);

    ast.kids(tu, &[e]);
    let result = generate(&ast.build(tu));
    let code = &result.code;
    assert_eq!(result.status, GenerationStatus::Partial);
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.message.contains("non-constant value")),
        "{:?}",
        result.diagnostics
    );
    assert!(code.contains("pub const A: E = 0;"), "{code}");
    assert!(code.contains("pub const B: E = 1;"), "{code}");
}

#[test]
fn function_declarator_identifier_child_is_not_the_return_type() {
    // int add(int a);  — with the declarator identifier among the children.
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let ret = ast.ts("int");
    let param = ast.push(
        "ParameterDeclaration",
        "{ \"type\": \"ParameterDecl\", \"name\": \"a\" }",
    );
    let param_ty = ast.ts("int");
    ast.kids(param, &[param_ty]);
    let declarator = ast.ident("add");
    let f = ast.push(
        "FunctionDefinition",
        "{ \"type\": \"FunctionDef\", \"name\": \"add\", \"storage_class\": \"\" }",
    );
    ast.kids(f, &[ret, param, declarator]);

    ast.kids(tu, &[f]);
    let result = generate(&ast.build(tu));
    assert_eq!(
        result.code, "extern \"C\" {\n    pub fn add(a: i32) -> i32;\n}\n",
        "{}",
        result.code
    );
}

#[test]
fn typedef_of_parenthesized_type() {
    // typedef (int) MyInt;
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let int_ts = ast.ts("int");
    let paren = ast.push("ParenExpr", "null");
    ast.kids(paren, &[int_ts]);
    let td = ast.push(
        "TypedefDeclaration",
        "{ \"type\": \"TypedefDecl\", \"name\": \"MyInt\" }",
    );
    ast.kids(td, &[paren]);

    ast.kids(tu, &[td]);
    let result = generate(&ast.build(tu));
    assert_eq!(result.code, "pub type MyInt = i32;\n", "{}", result.code);
}

#[test]
fn anonymous_aggregate_type_is_opaque() {
    // struct { int x; } ANON;
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let field = ast.push(
        "ParameterDeclaration",
        "{ \"type\": \"ParameterDecl\", \"name\": \"x\" }",
    );
    let field_ty = ast.ts("int");
    ast.kids(field, &[field_ty]);
    let anon = ast.push(
        "StructDeclaration",
        "{ \"type\": \"StructDef\", \"name\": null }",
    );
    ast.kids(anon, &[field]);
    let var = ast.push(
        "VariableDeclaration",
        "{ \"type\": \"VariableDecl\", \"name\": \"ANON\", \"storage_class\": \"\" }",
    );
    ast.kids(var, &[anon]);

    ast.kids(tu, &[var]);
    let result = generate(&ast.build(tu));
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.message.contains("anonymous")),
        "{:?}",
        result.diagnostics
    );
    assert!(
        result.code.contains("/* opaque:"),
        "the opaque type keeps the output syntactically valid: {}",
        result.code
    );
}

#[test]
fn mixed_qualifier_tokens_are_opaque() {
    // `int foo X;` — an unknown token mixed with a keyword base.
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let int_id = ast.ident("int");
    let foo_id = ast.ident("foo");
    let ts = ast.push("TypeSpecifier", "null");
    ast.kids(ts, &[int_id, foo_id]);
    let var = ast.push(
        "VariableDeclaration",
        "{ \"type\": \"VariableDecl\", \"name\": \"X\", \"storage_class\": \"\" }",
    );
    ast.kids(var, &[ts]);

    ast.kids(tu, &[var]);
    let result = generate(&ast.build(tu));
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.message.contains("mixed with keywords")),
        "{:?}",
        result.diagnostics
    );
}

#[test]
fn array_length_accepts_hex_literal() {
    // int ARR[0x10];
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let int_ts = ast.ts("int");
    let len = ast.int("0x10");
    let arr = ast.push("ArrayType", "null");
    ast.kids(arr, &[int_ts, len]);
    let var = ast.push(
        "VariableDeclaration",
        "{ \"type\": \"VariableDecl\", \"name\": \"ARR\", \"storage_class\": \"\" }",
    );
    ast.kids(var, &[arr]);

    ast.kids(tu, &[var]);
    let result = generate(&ast.build(tu));
    assert!(
        result.code.contains("[i32; 16]"),
        "0x10 parses as 16: {}",
        result.code
    );
}

#[test]
fn variadic_function_type_warns() {
    // typedef void (*PF)(int, ...);
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let void_ts = ast.ts("void");
    let int_ts = ast.ts("int");
    let param = ast.push(
        "ParameterDeclaration",
        "{ \"type\": \"ParameterDecl\", \"name\": \"\" }",
    );
    ast.kids(param, &[int_ts]);
    let dots = ast.ident("...");
    let fn_type = ast.push("FunctionType", "null");
    ast.kids(fn_type, &[void_ts, param, dots]);
    let td = ast.push(
        "TypedefDeclaration",
        "{ \"type\": \"TypedefDecl\", \"name\": \"PF\" }",
    );
    ast.kids(td, &[fn_type]);

    ast.kids(tu, &[td]);
    let result = generate(&ast.build(tu));
    assert_eq!(result.status, GenerationStatus::Partial);
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.message.contains("variadic function-pointer type")),
        "{:?}",
        result.diagnostics
    );
}

// ---------------------------------------------------------------------------
// Expression type inference branches
// ---------------------------------------------------------------------------

#[test]
fn infer_paren_and_deref_union_bases() {
    // union U { int a; };  union U *UP;
    // void f(void) { (UP)->a; (*UP)->a; }
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    // union U { int a; }
    let field = ast.push(
        "ParameterDeclaration",
        "{ \"type\": \"ParameterDecl\", \"name\": \"a\" }",
    );
    let field_ty = ast.ts("int");
    ast.kids(field, &[field_ty]);
    let u = ast.push(
        "UnionDeclaration",
        "{ \"type\": \"UnionDef\", \"name\": \"U\" }",
    );
    ast.kids(u, &[field]);

    // union U *UP;
    let u_ref = ast.leaf(
        "UnionDeclaration",
        "{ \"type\": \"UnionDef\", \"name\": \"U\" }",
    );
    let ptr = ast.push("PointerType", "null");
    ast.kids(ptr, &[u_ref]);
    let up = ast.push(
        "VariableDeclaration",
        "{ \"type\": \"VariableDecl\", \"name\": \"UP\", \"storage_class\": \"\" }",
    );
    ast.kids(up, &[ptr]);

    // (UP)->a
    let up1 = ast.ident("UP");
    let paren = ast.push("ParenExpr", "null");
    ast.kids(paren, &[up1]);
    let a1 = ast.ident("a");
    let m1 = ast.push("MemberExpr", "{ \"type\": \"MemberExpr\", \"op\": \"->\" }");
    ast.kids(m1, &[paren, a1]);
    let s1 = ast.expr_stmt(m1);

    // (*UP)->a
    let up2 = ast.ident("UP");
    let deref = ast.push(
        "UnaryExpr",
        "{ \"type\": \"UnaryExpr\", \"op\": \"*\", \"prefix\": true }",
    );
    ast.kids(deref, &[up2]);
    let a2 = ast.ident("a");
    let m2 = ast.push("MemberExpr", "{ \"type\": \"MemberExpr\", \"op\": \"->\" }");
    ast.kids(m2, &[deref, a2]);
    let s2 = ast.expr_stmt(m2);

    let body = ast.compound(&[s1, s2]);
    let f = ast.fn_header("f", &[], body);
    let _ = f;

    ast.kids(tu, &[u, up, f]);
    let result = generate(&ast.build(tu));
    let code = &result.code;
    // Both bases resolve to the union tag through inference → both `->`
    // accesses are unsafe-localised (the deref base nests its own block).
    assert!(code.contains("unsafe { (*UP).a };"), "{code}");
    assert!(code.contains("unsafe { (*unsafe { (*UP) }).a };"), "{code}");
}

#[test]
fn infer_index_member_base() {
    // struct S { int x; };  struct S ARR[4];  void f(void) { ARR[0].x; }
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let field = ast.push(
        "ParameterDeclaration",
        "{ \"type\": \"ParameterDecl\", \"name\": \"x\" }",
    );
    let field_ty = ast.ts("int");
    ast.kids(field, &[field_ty]);
    let s = ast.push(
        "StructDeclaration",
        "{ \"type\": \"StructDef\", \"name\": \"S\" }",
    );
    ast.kids(s, &[field]);

    let s_ref = ast.leaf(
        "StructDeclaration",
        "{ \"type\": \"StructDef\", \"name\": \"S\" }",
    );
    let four = ast.int("4");
    let arr_ty = ast.push("ArrayType", "null");
    ast.kids(arr_ty, &[s_ref, four]);
    let arr = ast.push(
        "VariableDeclaration",
        "{ \"type\": \"VariableDecl\", \"name\": \"ARR\", \"storage_class\": \"\" }",
    );
    ast.kids(arr, &[arr_ty]);

    let arr_id = ast.ident("ARR");
    let zero = ast.int("0");
    let index = ast.push("IndexExpr", "{ \"type\": \"IndexExpr\" }");
    ast.kids(index, &[arr_id, zero]);
    let x = ast.ident("x");
    let member = ast.push("MemberExpr", "{ \"type\": \"MemberExpr\", \"op\": \".\" }");
    ast.kids(member, &[index, x]);
    let st = ast.expr_stmt(member);

    let body = ast.compound(&[st]);
    let f = ast.fn_header("f", &[], body);
    let _ = f;

    ast.kids(tu, &[s, arr, f]);
    let result = generate(&ast.build(tu));
    assert!(
        result.code.contains("ARR[0].x"),
        "array-of-struct index resolves to the element type: {}",
        result.code
    );
}

#[test]
fn infer_call_member_base() {
    // struct S { int x; };  struct S (*FP)(void);  void f(void) { FP()->x; }
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let field = ast.push(
        "ParameterDeclaration",
        "{ \"type\": \"ParameterDecl\", \"name\": \"x\" }",
    );
    let field_ty = ast.ts("int");
    ast.kids(field, &[field_ty]);
    let s = ast.push(
        "StructDeclaration",
        "{ \"type\": \"StructDef\", \"name\": \"S\" }",
    );
    ast.kids(s, &[field]);

    let s_ref = ast.leaf(
        "StructDeclaration",
        "{ \"type\": \"StructDef\", \"name\": \"S\" }",
    );
    let void_param = ast.push(
        "ParameterDeclaration",
        "{ \"type\": \"ParameterDecl\", \"name\": \"\" }",
    );
    ast.kids(void_param, &[]);
    let fn_type = ast.push("FunctionType", "null");
    ast.kids(fn_type, &[s_ref, void_param]);
    let fp = ast.push(
        "VariableDeclaration",
        "{ \"type\": \"VariableDecl\", \"name\": \"FP\", \"storage_class\": \"\" }",
    );
    ast.kids(fp, &[fn_type]);

    let fp_id = ast.ident("FP");
    let call = ast.push("CallExpr", "{ \"type\": \"CallExpr\" }");
    ast.kids(call, &[fp_id]);
    let x = ast.ident("x");
    let member = ast.push("MemberExpr", "{ \"type\": \"MemberExpr\", \"op\": \".\" }");
    ast.kids(member, &[call, x]);
    let st = ast.expr_stmt(member);

    let body = ast.compound(&[st]);
    let f = ast.fn_header("f", &[], body);
    let _ = f;

    ast.kids(tu, &[s, fp, f]);
    let result = generate(&ast.build(tu));
    assert!(
        result.code.contains("FP().x"),
        "the call's resolved return type feeds the member access: {}",
        result.code
    );
}

#[test]
fn cast_to_anonymous_type_is_unsupported() {
    // void f(int *p) { ((struct { int x; }))p; }
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let field = ast.push(
        "ParameterDeclaration",
        "{ \"type\": \"ParameterDecl\", \"name\": \"x\" }",
    );
    let field_ty = ast.ts("int");
    ast.kids(field, &[field_ty]);
    let anon = ast.push(
        "StructDeclaration",
        "{ \"type\": \"StructDef\", \"name\": null }",
    );
    ast.kids(anon, &[field]);

    let p = ast.ident("p");
    let cast = ast.push("CastExpr", "{ \"type\": \"CastExpr\" }");
    ast.kids(cast, &[p, anon]);
    let st = ast.expr_stmt(cast);

    let body = ast.compound(&[st]);
    let param = ast.push(
        "ParameterDeclaration",
        "{ \"type\": \"ParameterDecl\", \"name\": \"p\" }",
    );
    let int_ts = ast.ts("int");
    let ptr = ast.push("PointerType", "null");
    ast.kids(ptr, &[int_ts]);
    ast.kids(param, &[ptr]);
    let f = ast.fn_header("f", &[param], body);
    let _ = f;

    ast.kids(tu, &[f]);
    let result = generate(&ast.build(tu));
    assert_eq!(result.status, GenerationStatus::Partial);
    // The opaque target becomes an `IrExpr::Unsupported` stub (the anonymous
    // aggregate itself is reported by the type-position diagnostic).
    assert!(
        result.code.contains("/* TODO: cast to incomplete type"),
        "{}",
        result.code
    );
    assert!(result.code.contains("unreachable!()"), "{}", result.code);
}

// ---------------------------------------------------------------------------
// Signed-overflow operand classification
// ---------------------------------------------------------------------------

#[test]
fn overflow_warning_skips_unsigned_float_pointer_operands() {
    // int I; unsigned U; float F; char *P;
    // void f(void) {
    //     I + 1;  Q + 1;  *P + 1;   // warn: signed / unknown / deref
    //     &I + 1;  U + 1;  F + 1;  P + 1;  1u + 1;   // no warning
    // }
    let mut ast = Ast::new();
    let tu = ast.push("TranslationUnit", "null");

    let mut globals = Vec::new();
    for (name, ty) in [("I", "int"), ("U", "unsigned"), ("F", "float")] {
        let ts = ast.ts(ty);
        let var = ast.push(
            "VariableDeclaration",
            &format!(
                "{{ \"type\": \"VariableDecl\", \"name\": \"{name}\", \"storage_class\": \"\" }}"
            ),
        );
        ast.kids(var, &[ts]);
        globals.push(var);
    }
    let char_ts = ast.ts("char");
    let char_ptr = ast.push("PointerType", "null");
    ast.kids(char_ptr, &[char_ts]);
    let p_var = ast.push(
        "VariableDeclaration",
        "{ \"type\": \"VariableDecl\", \"name\": \"P\", \"storage_class\": \"\" }",
    );
    ast.kids(p_var, &[char_ptr]);
    globals.push(p_var);

    let mut stmts = Vec::new();
    // I + 1 — signed → warning.
    let i = ast.ident("I");
    let one = ast.int("1");
    let b1 = ast.push("BinaryExpr", "{ \"type\": \"BinaryExpr\", \"op\": \"+\" }");
    ast.kids(b1, &[i, one]);
    stmts.push(ast.expr_stmt(b1));

    // Q + 1 — undeclared → unknown → warning.
    let q = ast.ident("Q");
    let one2 = ast.int("1");
    let b2 = ast.push("BinaryExpr", "{ \"type\": \"BinaryExpr\", \"op\": \"+\" }");
    ast.kids(b2, &[q, one2]);
    stmts.push(ast.expr_stmt(b2));

    // *P + 1 — deref → unknown → warning.
    let p_id = ast.ident("P");
    let deref = ast.push(
        "UnaryExpr",
        "{ \"type\": \"UnaryExpr\", \"op\": \"*\", \"prefix\": true }",
    );
    ast.kids(deref, &[p_id]);
    let one3 = ast.int("1");
    let b3 = ast.push("BinaryExpr", "{ \"type\": \"BinaryExpr\", \"op\": \"+\" }");
    ast.kids(b3, &[deref, one3]);
    stmts.push(ast.expr_stmt(b3));

    // &I + 1 — address-of → pointer → no warning.
    let i2 = ast.ident("I");
    let addr = ast.push(
        "UnaryExpr",
        "{ \"type\": \"UnaryExpr\", \"op\": \"&\", \"prefix\": true }",
    );
    ast.kids(addr, &[i2]);
    let one4 = ast.int("1");
    let b4 = ast.push("BinaryExpr", "{ \"type\": \"BinaryExpr\", \"op\": \"+\" }");
    ast.kids(b4, &[addr, one4]);
    stmts.push(ast.expr_stmt(b4));

    // U + 1 — unsigned → no warning.
    let u = ast.ident("U");
    let one5 = ast.int("1");
    let b5 = ast.push("BinaryExpr", "{ \"type\": \"BinaryExpr\", \"op\": \"+\" }");
    ast.kids(b5, &[u, one5]);
    stmts.push(ast.expr_stmt(b5));

    // F + 1 — float → no warning.
    let f_id = ast.ident("F");
    let one6 = ast.int("1");
    let b6 = ast.push("BinaryExpr", "{ \"type\": \"BinaryExpr\", \"op\": \"+\" }");
    ast.kids(b6, &[f_id, one6]);
    stmts.push(ast.expr_stmt(b6));

    // P + 1 — pointer → no warning.
    let p2 = ast.ident("P");
    let one7 = ast.int("1");
    let b7 = ast.push("BinaryExpr", "{ \"type\": \"BinaryExpr\", \"op\": \"+\" }");
    ast.kids(b7, &[p2, one7]);
    stmts.push(ast.expr_stmt(b7));

    // 1u + 1 — suffixed unsigned → no warning.
    let unsigned_one = ast.leaf(
        "IntegerLiteral",
        "{ \"type\": \"IntegerLiteral\", \"value\": \"1\", \"suffix\": \"u\" }",
    );
    let one8 = ast.int("1");
    let b8 = ast.push("BinaryExpr", "{ \"type\": \"BinaryExpr\", \"op\": \"+\" }");
    ast.kids(b8, &[unsigned_one, one8]);
    stmts.push(ast.expr_stmt(b8));

    let body = ast.compound(&stmts);
    let f = ast.fn_header("f", &[], body);
    let _ = f;

    let mut top = globals;
    top.push(f);
    ast.kids(tu, &top);

    let result = generate(&ast.build(tu));
    let overflow_warnings = result
        .diagnostics
        .iter()
        .filter(|d| d.code == rust_generator::W_SEMANTIC_LOSS_SIGNED_OVERFLOW)
        .count();
    assert_eq!(
        overflow_warnings, 3,
        "exactly I+1, Q+1 and *P+1 warn: {:?}",
        result.diagnostics
    );
}
