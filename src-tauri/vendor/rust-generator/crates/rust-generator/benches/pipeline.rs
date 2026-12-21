//! Criterion benchmarks for the generation pipeline (task 7.5, ТЗ §20.26).
//!
//! Five stages are measured on a deterministic synthetic C AST of at least
//! 1 MiB (the size target of the ≤ 200 мс/МБ release goal):
//!
//! | bench            | pipeline stage                                          |
//! |------------------|---------------------------------------------------------|
//! | `json_parse`     | stage 1 — raw JSON parse (`serde_json::Value`)          |
//! | `deserialization`| `input/` — schema validation + two-step deser + domain |
//! | `lowering`       | `mapping/sources/c` — `IrModule` production             |
//! | `emission`       | `emitter/` — IR → Rust source                           |
//! | `total`          | the whole `GeneratorPlugin::generate` run               |
//!
//! Run with `cargo bench -p rust-generator`. Per ТЗ §20.26 the CI job runs
//! the benchmarks *without* a threshold and publishes the reports; the
//! ≤ 200 мс/МБ goal is tracked in `docs/benchmarks.md`.

use criterion::{black_box, criterion_group, criterion_main, Criterion};
use rust_generator::{
    create_generator, diagnostics::collector::DiagnosticCollector, emitter, input,
    mapping::sources::select_lowering, GenerateInput, GeneratorConfig,
};

// ---------------------------------------------------------------------------
// Synthetic ≥ 1 MiB AST fixture
// ---------------------------------------------------------------------------

/// Number of functions in the fixture (each holds `STMTS_PER_FN` statements).
const FUNCTIONS: usize = 40;
/// Binary-expression statements per function (`x + y` over literals).
const STMTS_PER_FN: usize = 60;

/// Push a node whose `children` array is filled in later via [`set_kids`]
/// (children always follow their parent in the array, so the indices are not
/// known when the parent is emitted). Returns the node's index.
fn push_parent(nodes: &mut Vec<String>, kind: &str, data: &str) -> usize {
    let idx = nodes.len();
    nodes.push(format!(
        "{{ \"kind\": \"{kind}\", \"span\": {{\"start\":0,\"end\":0}}, \"children\": __KIDS__, \"data\": {data} }}"
    ));
    idx
}

/// Push a leaf node (no children). Returns the node's index.
fn push_leaf(nodes: &mut Vec<String>, kind: &str, data: &str) -> usize {
    let idx = nodes.len();
    nodes.push(format!(
        "{{ \"kind\": \"{kind}\", \"span\": {{\"start\":0,\"end\":0}}, \"children\": [], \"data\": {data} }}"
    ));
    idx
}

/// Fill the `children` array of a previously pushed parent.
fn set_kids(nodes: &mut [String], idx: usize, kids: &[usize]) {
    let list = kids
        .iter()
        .map(|k| k.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let slot = &mut nodes[idx];
    *slot = slot.replace("__KIDS__", &format!("[{list}]"));
}

/// Build a deterministic C AST: `FUNCTIONS` functions, each with
/// `STMTS_PER_FN` `1 + 2`-style binary-expression statements, plus one struct,
/// one enum and one file-scope static for item-lowering variety. Every span is
/// `{0, 0}` and `source_length` is oversized, so the span validator
/// (`start <= end <= source_length`) always passes.
fn build_large_ast() -> String {
    let mut nodes: Vec<String> = Vec::new();
    let tu = push_parent(&mut nodes, "TranslationUnit", "null");

    let mut top_level: Vec<usize> = Vec::new();

    // -- struct S { int a; int b; int c; } ---------------------------------
    let struct_idx = push_parent(
        &mut nodes,
        "StructDeclaration",
        "{ \"type\": \"StructDef\", \"name\": \"S\" }",
    );
    let mut fields = Vec::new();
    for name in ["a", "b", "c"] {
        let field = push_parent(
            &mut nodes,
            "ParameterDeclaration",
            &format!("{{ \"type\": \"ParameterDecl\", \"name\": \"{name}\" }}"),
        );
        let ts = push_parent(&mut nodes, "TypeSpecifier", "null");
        let id = push_leaf(
            &mut nodes,
            "Identifier",
            "{ \"type\": \"Identifier\", \"name\": \"int\" }",
        );
        set_kids(&mut nodes, ts, &[id]);
        set_kids(&mut nodes, field, &[ts]);
        fields.push(field);
    }
    set_kids(&mut nodes, struct_idx, &fields);
    top_level.push(struct_idx);

    // -- enum E { EA, EB, EC, ED } ------------------------------------------
    let enum_idx = push_parent(
        &mut nodes,
        "EnumDeclaration",
        "{ \"type\": \"EnumDef\", \"name\": \"E\" }",
    );
    let mut enumerators = Vec::new();
    for name in ["EA", "EB", "EC", "ED"] {
        enumerators.push(push_leaf(
            &mut nodes,
            "Enumerator",
            &format!("{{ \"type\": \"Enumerator\", \"name\": \"{name}\" }}"),
        ));
    }
    set_kids(&mut nodes, enum_idx, &enumerators);
    top_level.push(enum_idx);

    // -- static int COUNTER = 0; --------------------------------------------
    let var = push_parent(
        &mut nodes,
        "VariableDeclaration",
        "{ \"type\": \"VariableDecl\", \"name\": \"COUNTER\", \"storage_class\": \"static\" }",
    );
    let ts = push_parent(&mut nodes, "TypeSpecifier", "null");
    let id_int = push_leaf(
        &mut nodes,
        "Identifier",
        "{ \"type\": \"Identifier\", \"name\": \"int\" }",
    );
    set_kids(&mut nodes, ts, &[id_int]);
    let zero = push_leaf(
        &mut nodes,
        "IntegerLiteral",
        "{ \"type\": \"IntegerLiteral\", \"value\": \"0\" }",
    );
    set_kids(&mut nodes, var, &[ts, zero]);
    top_level.push(var);

    // -- FUNCTIONS × STMTS_PER_FN binary-expression statements ---------------
    for f in 0..FUNCTIONS {
        let fn_idx = push_parent(
            &mut nodes,
            "FunctionDefinition",
            &format!(
                "{{ \"type\": \"FunctionDef\", \"name\": \"f{f}\", \"storage_class\": \"\" }}"
            ),
        );
        top_level.push(fn_idx);

        // Return type: `void`.
        let ret_ts = push_parent(&mut nodes, "TypeSpecifier", "null");
        let ret_void = push_leaf(
            &mut nodes,
            "Identifier",
            "{ \"type\": \"Identifier\", \"name\": \"void\" }",
        );
        set_kids(&mut nodes, ret_ts, &[ret_void]);

        // Body: a compound statement of expression statements.
        let body = push_parent(&mut nodes, "CompoundStatement", "null");
        let mut stmts = Vec::new();
        for _ in 0..STMTS_PER_FN {
            let stmt = push_parent(&mut nodes, "ExpressionStatement", "null");
            let bin = push_parent(
                &mut nodes,
                "BinaryExpr",
                "{ \"type\": \"BinaryExpr\", \"op\": \"+\" }",
            );
            let lhs = push_leaf(
                &mut nodes,
                "IntegerLiteral",
                "{ \"type\": \"IntegerLiteral\", \"value\": \"1\" }",
            );
            let rhs = push_leaf(
                &mut nodes,
                "IntegerLiteral",
                "{ \"type\": \"IntegerLiteral\", \"value\": \"2\" }",
            );
            set_kids(&mut nodes, bin, &[lhs, rhs]);
            set_kids(&mut nodes, stmt, &[bin]);
            stmts.push(stmt);
        }
        set_kids(&mut nodes, body, &stmts);
        set_kids(&mut nodes, fn_idx, &[ret_ts, body]);
    }

    set_kids(&mut nodes, tu, &top_level);

    let body = nodes
        .iter()
        .map(|n| format!("        {n}"))
        .collect::<Vec<_>>()
        .join(",\n");
    format!(
        "{{\n    \"version\": \"1.0\", \"language\": \"c\", \"source_length\": 999999999, \"root\": 0,\n    \"nodes\": [\n{body}\n    ],\n    \"errors\": []\n}}\n"
    )
}

// ---------------------------------------------------------------------------
// Benchmarks
// ---------------------------------------------------------------------------

fn benchmark_pipeline(c: &mut Criterion) {
    let json = build_large_ast();
    assert!(
        json.len() >= 1024 * 1024,
        "fixture must be >= 1 MiB for the ≤ 200 мс/МБ goal, got {} bytes",
        json.len()
    );
    let config = GeneratorConfig::default();

    let mut group = c.benchmark_group("pipeline");

    // -- 1. raw JSON parse (pipeline stage 1) --------------------------------
    group.bench_function("json_parse", |b| {
        b.iter(|| serde_json::from_str::<serde_json::Value>(black_box(&json)).unwrap())
    });

    // -- 2. input/ — schema validation + two-step deserialization ------------
    group.bench_function("deserialization", |b| {
        b.iter(|| input::parse_and_validate(black_box(&json)).expect("fixture must validate"))
    });

    // -- 3. mapping/sources/c — lowering to IR -------------------------------
    let parsed = input::parse_and_validate(&json).expect("fixture must validate");
    let lowering = select_lowering("c").expect("C lowering must be registered");
    group.bench_function("lowering", |b| {
        b.iter(|| {
            let mut collector = DiagnosticCollector::new(usize::MAX);
            lowering
                .lower(black_box(&parsed), black_box(&config), &mut collector)
                .expect("lowering must not fail")
        })
    });

    // -- 4. emitter/ — IR to Rust source -------------------------------------
    let ir = {
        let mut collector = DiagnosticCollector::new(usize::MAX);
        lowering
            .lower(&parsed, &config, &mut collector)
            .expect("lowering must not fail")
    };
    group.bench_function("emission", |b| {
        let mut sink: Vec<u8> = Vec::new();
        b.iter(|| {
            sink.clear();
            emitter::emit_module(black_box(&ir), black_box(&config), &mut sink)
                .expect("emitter I/O must not fail");
        })
    });

    // -- 5. the whole generate() run ------------------------------------------
    let generator = create_generator(config.clone());
    group.bench_function("total", |b| {
        b.iter(|| {
            generator
                .generate(GenerateInput {
                    ast_json: black_box(&json),
                    config: config.clone(),
                })
                .expect("pipeline must not error")
        })
    });

    group.finish();
}

criterion_group!(benches, benchmark_pipeline);
criterion_main!(benches);
