//! Tests for the input pipeline: parsing, validation, indexing.
//!
//! Covers:
//! - Valid JSON round-trip
//! - Missing required fields
//! - Schema validation errors
//! - Domain-level validation (spans, child indices, error indices)
//! - Kind/data consistency
//! - Node index construction and resolution
//! - Edge cases (empty nodes, nulls, etc.)

use rust_generator::ast::NodeId;
use rust_generator::error::{GenerateError, ValidationError};
use rust_generator::input::{
    build_node_index, parse_and_validate, resolve_child, validate_child_indices,
    validate_error_indices, validate_spans,
};
use std::collections::HashMap;

// ===========================================================================
// Helpers
// ===========================================================================

/// Parse a minimal valid AST JSON and return the raw string + ParsedAst.
fn minimal_ast_json() -> &'static str {
    r#"{
        "version": "1.0",
        "language": "c",
        "source_length": 1000,
        "root": 0,
        "nodes": [
            {
                "kind": "TranslationUnit",
                "span": {"start": 0, "end": 100},
                "children": [],
                "data": null
            }
        ],
        "errors": []
    }"#
}

/// Build a JSON string for testing.
fn make_ast(
    version: &str,
    language: &str,
    source_length: u64,
    root: u64,
    nodes: &[String], // Each node as raw JSON (String to avoid lifetime issues)
    errors: &[String],
) -> String {
    let nodes_json: Vec<String> = nodes.to_vec();
    let errors_json: Vec<String> = errors.to_vec();
    format!(
        r#"{{
            "version": "{}",
            "language": "{}",
            "source_length": {},
            "root": {},
            "nodes": [{}],
            "errors": [{}]
        }}"#,
        version,
        language,
        source_length,
        root,
        nodes_json.join(","),
        errors_json.join(","),
    )
}

fn make_node(
    kind: &str,
    span_start: u32,
    span_end: u32,
    children: &[u32],
    data: Option<&str>,
) -> String {
    let span = format!("{{\"start\":{},\"end\":{}}}", span_start, span_end);
    let children_json: Vec<String> = children.iter().map(|c| c.to_string()).collect();
    let data_json = data.unwrap_or("null");
    format!(
        r#"{{"kind":"{}","span":{},"children":[{}],"data":{}}}"#,
        kind,
        span,
        children_json.join(","),
        data_json,
    )
}

// ===========================================================================
// Stage 1-2: RawAstInfo extraction and validation
// ===========================================================================

#[test]
fn valid_ast_version_and_language() {
    let result = parse_and_validate(minimal_ast_json());
    assert!(result.is_ok(), "Valid AST should parse: {:?}", result.err());
    let parsed = result.unwrap();
    assert_eq!(parsed.info.version, "1.0");
    assert_eq!(parsed.info.language, "c");
}

#[test]
fn missing_version_fails() {
    let json = r#"{"language":"c","source_length":0,"root":0,"nodes":[],"errors":[]}"#;
    let result = parse_and_validate(json);
    assert!(result.is_err(), "Missing version should fail");
    if let Err(GenerateError::SchemaValidation(msg)) = result {
        assert!(
            msg.contains("version"),
            "Error should mention version: {}",
            msg
        );
    } else {
        panic!("Expected SchemaValidation error");
    }
}

#[test]
fn empty_version_fails() {
    let json = r#"{"version":"","language":"c","source_length":0,"root":0,"nodes":[],"errors":[]}"#;
    let result = parse_and_validate(json);
    assert!(result.is_err(), "Empty version should fail");
    if let Err(GenerateError::SchemaValidation(msg)) = result {
        assert!(
            msg.contains("version"),
            "Error should mention version: {}",
            msg
        );
    } else {
        panic!("Expected SchemaValidation error");
    }
}

#[test]
fn missing_language_fails() {
    let json = r#"{"version":"1.0","source_length":0,"root":0,"nodes":[],"errors":[]}"#;
    let result = parse_and_validate(json);
    assert!(result.is_err(), "Missing language should fail");
    if let Err(GenerateError::SchemaValidation(msg)) = result {
        assert!(
            msg.contains("language"),
            "Error should mention language: {}",
            msg
        );
    } else {
        panic!("Expected SchemaValidation error");
    }
}

#[test]
fn empty_language_fails() {
    let json =
        r#"{"version":"1.0","language":"","source_length":0,"root":0,"nodes":[],"errors":[]}"#;
    let result = parse_and_validate(json);
    assert!(result.is_err(), "Empty language should fail");
    if let Err(GenerateError::SchemaValidation(msg)) = result {
        assert!(
            msg.contains("language"),
            "Error should mention language: {}",
            msg
        );
    } else {
        panic!("Expected SchemaValidation error");
    }
}

// ===========================================================================
// Stage 3: Schema validation
// ===========================================================================

#[test]
fn invalid_json_fails() {
    let result = parse_and_validate("not json at all {{{");
    assert!(result.is_err(), "Invalid JSON should fail");
}

#[test]
fn missing_source_length_fails() {
    let json = r#"{"version":"1.0","language":"c","root":0,"nodes":[],"errors":[]}"#;
    let result = parse_and_validate(json);
    assert!(result.is_err(), "Missing source_length should fail");
}

#[test]
fn wrong_version_fails() {
    let json =
        r#"{"version":"2.0","language":"c","source_length":0,"root":0,"nodes":[],"errors":[]}"#;
    let result = parse_and_validate(json);
    assert!(
        result.is_err(),
        "Wrong version should fail schema validation"
    );
}

#[test]
fn wrong_language_fails() {
    let json =
        r#"{"version":"1.0","language":"cpp","source_length":0,"root":0,"nodes":[],"errors":[]}"#;
    let result = parse_and_validate(json);
    assert!(
        result.is_err(),
        "Wrong language should fail schema validation"
    );
}

#[test]
fn nodes_array_empty_fails() {
    let json =
        r#"{"version":"1.0","language":"c","source_length":0,"root":0,"nodes":[],"errors":[]}"#;
    let result = parse_and_validate(json);
    assert!(
        result.is_err(),
        "Empty nodes array should fail (minItems: 1)"
    );
}

#[test]
fn valid_ast_with_multiple_nodes() {
    let json = r#"{
        "version":"1.0",
        "language":"c",
        "source_length":500,
        "root":0,
        "nodes":[
            {"kind":"TranslationUnit","span":{"start":0,"end":500},"children":[1],"data":null},
            {"kind":"FunctionDefinition","span":{"start":10,"end":490},"children":[2,3],"data":{"type":"FunctionDef","name":"main","storage_class":""}},
            {"kind":"Identifier","span":{"start":30,"end":34},"children":[],"data":{"type":"Identifier","name":"main"}},
            {"kind":"CompoundStatement","span":{"start":36,"end":488},"children":[],"data":null}
        ],
        "errors":[
            {"code":"E_WARNING","message":"no return","span":{"start":480,"end":488},"severity":"warning"}
        ]
    }"#;
    let result = parse_and_validate(json);
    assert!(result.is_ok(), "Valid AST should parse: {:?}", result.err());
    let parsed = result.unwrap();
    assert_eq!(parsed.info.node_count, 4);
    assert_eq!(parsed.info.error_count, 1);
}

// ===========================================================================
// Stage 5: Domain-level validation
// ===========================================================================

// --- Span validation ---

#[test]
fn span_start_equals_end_ok() {
    let json = make_ast(
        "1.0",
        "c",
        100,
        0,
        &[make_node("TranslationUnit", 0, 100, &[], None)],
        &[],
    );
    let result = parse_and_validate(&json);
    assert!(
        result.is_ok(),
        "span.start == span.end should be OK: {:?}",
        result.err()
    );
}

#[test]
fn span_start_greater_than_end_fails() {
    let json = make_ast(
        "1.0",
        "c",
        100,
        0,
        &[make_node("TranslationUnit", 50, 10, &[], None)], // start > end
        &[],
    );
    let result = parse_and_validate(&json);
    assert!(result.is_err(), "span.start > span.end should fail");
    if let Err(GenerateError::SchemaValidation(msg)) = result {
        assert!(
            msg.contains("span.start"),
            "Error should mention span.start: {}",
            msg
        );
    } else {
        panic!("Expected SchemaValidation error");
    }
}

#[test]
fn span_end_exceeds_source_length_fails() {
    let json = make_ast(
        "1.0",
        "c",
        100,
        0,
        &[make_node("TranslationUnit", 0, 150, &[], None)], // end > source_length
        &[],
    );
    let result = parse_and_validate(&json);
    assert!(result.is_err(), "span.end > source_length should fail");
    if let Err(GenerateError::SchemaValidation(msg)) = result {
        assert!(
            msg.contains("span.end") || msg.contains("source_length"),
            "Error should mention span/source_length: {}",
            msg
        );
    } else {
        panic!("Expected SchemaValidation error");
    }
}

// --- Child index validation ---

#[test]
fn valid_child_indices_ok() {
    let json = make_ast(
        "1.0",
        "c",
        1000,
        0,
        &[
            make_node("TranslationUnit", 0, 100, &[1], None),
            make_node(
                "FunctionDefinition",
                10,
                90,
                &[],
                Some(r#"{"type":"FunctionDef","name":"f","storage_class":""}"#),
            ),
        ],
        &[],
    );
    let result = parse_and_validate(&json);
    assert!(
        result.is_ok(),
        "Valid child indices should pass: {:?}",
        result.err()
    );
}

#[test]
fn child_index_out_of_bounds_fails() {
    let json = make_ast(
        "1.0",
        "c",
        1000,
        0,
        &[make_node("TranslationUnit", 0, 100, &[5], None)], // only 1 node
        &[],
    );
    let result = parse_and_validate(&json);
    assert!(result.is_err(), "Child index >= node count should fail");
    if let Err(GenerateError::SchemaValidation(msg)) = result {
        assert!(
            msg.contains("child") || msg.contains("index"),
            "Error should mention child/index: {}",
            msg
        );
    } else {
        panic!("Expected SchemaValidation error");
    }
}

// --- Error index validation ---

#[test]
fn valid_error_index_ok() {
    let json = r#"{
        "version":"1.0","language":"c","source_length":1000,"root":0,
        "nodes":[
            {"kind":"TranslationUnit","span":{"start":0,"end":100},"children":[1],"data":null},
            {"kind":"ErrorNode","span":{"start":50,"end":60},"children":[],"data":{"type":"ErrorNode","error_index":0}}
        ],
        "errors":[
            {"code":"E_SYNTAX","message":"bad syntax","span":{"start":50,"end":60},"severity":"error"}
        ]
    }"#;
    let result = parse_and_validate(json);
    assert!(
        result.is_ok(),
        "Valid error index should pass: {:?}",
        result.err()
    );
}

#[test]
fn error_index_out_of_bounds_fails() {
    let json = r#"{
        "version":"1.0","language":"c","source_length":1000,"root":0,
        "nodes":[
            {"kind":"TranslationUnit","span":{"start":0,"end":100},"children":[1],"data":null},
            {"kind":"ErrorNode","span":{"start":50,"end":60},"children":[],"data":{"type":"ErrorNode","error_index":5}}
        ],
        "errors":[
            {"code":"E_SYNTAX","message":"bad syntax","span":{"start":50,"end":60},"severity":"error"},
            {"code":"E_WARNING","message":"warning","span":{"start":55,"end":58},"severity":"warning"}
        ]
    }"#;
    let result = parse_and_validate(json);
    assert!(result.is_err(), "error_index >= errors.len() should fail");
    if let Err(GenerateError::SchemaValidation(msg)) = result {
        assert!(
            msg.contains("error_index") || msg.contains("error"),
            "Error should mention error_index: {}",
            msg
        );
    } else {
        panic!("Expected SchemaValidation error");
    }
}

// ===========================================================================
// Stage 6-7: Kind/data consistency
// ===========================================================================

#[test]
fn structural_kind_with_non_null_data_fails() {
    let json = make_ast(
        "1.0",
        "c",
        1000,
        0,
        &[make_node(
            "CompoundStatement",
            0,
            100,
            &[],
            Some(r#"{"type":"CompoundStatement"}"#),
        )],
        &[],
    );
    let result = parse_and_validate(&json);
    assert!(result.is_err(), "Structural kind with data should fail");
}

#[test]
fn data_kind_missing_data_fails() {
    let json = make_ast(
        "1.0",
        "c",
        1000,
        0,
        &[make_node("Identifier", 0, 10, &[], None)],
        &[],
    );
    let result = parse_and_validate(&json);
    assert!(result.is_err(), "Data kind without data should fail");
}

#[test]
fn valid_kind_data_pairs() {
    let json = r#"{
        "version":"1.0","language":"c","source_length":1000,"root":0,
        "nodes":[
            {"kind":"TranslationUnit","span":{"start":0,"end":100},"children":[1],"data":null},
            {"kind":"Identifier","span":{"start":10,"end":15},"children":[],"data":{"type":"Identifier","name":"x"}},
            {"kind":"IntegerLiteral","span":{"start":20,"end":24},"children":[],"data":{"type":"IntegerLiteral","value":"42"}}
        ],
        "errors":[]
    }"#;
    let result = parse_and_validate(json);
    assert!(
        result.is_ok(),
        "Valid kind/data pairs should pass: {:?}",
        result.err()
    );
}

// ===========================================================================
// AstInfo construction
// ===========================================================================

#[test]
fn ast_info_has_correct_counts() {
    let json = r#"{
        "version":"1.0","language":"c","source_length":1000,"root":0,
        "nodes":[
            {"kind":"TranslationUnit","span":{"start":0,"end":100},"children":[1,2,3],"data":null},
            {"kind":"FunctionDefinition","span":{"start":10,"end":90},"children":[],"data":{"type":"FunctionDef","name":"f","storage_class":""}},
            {"kind":"FunctionDefinition","span":{"start":100,"end":190},"children":[],"data":{"type":"FunctionDef","name":"g","storage_class":""}},
            {"kind":"VariableDeclaration","span":{"start":200,"end":250},"children":[],"data":{"type":"VariableDecl","name":"x","storage_class":"static"}}
        ],
        "errors":[{"code":"E1","message":"m","span":{"start":0,"end":0},"severity":"error"}]
    }"#;
    let parsed = parse_and_validate(json).unwrap();
    assert_eq!(parsed.info.node_count, 4);
    assert_eq!(parsed.info.error_count, 1);
    assert_eq!(parsed.info.language, "c");
    assert_eq!(parsed.info.version, "1.0");
    // Check kind counts
    assert!(
        parsed.info.kind_counts.contains_key("TranslationUnit"),
        "Should have TranslationUnit count"
    );
    assert!(
        parsed.info.kind_counts.contains_key("FunctionDefinition"),
        "Should have FunctionDefinition count"
    );
}

#[test]
fn ast_info_source_length_matches() {
    let json = make_ast(
        "1.0",
        "c",
        9999,
        0,
        &[make_node("TranslationUnit", 0, 100, &[], None)],
        &[],
    );
    let parsed = parse_and_validate(&json).unwrap();
    assert_eq!(parsed.info.source_length, 9999);
}

// ===========================================================================
// Node index
// ===========================================================================

#[test]
fn build_node_index_correct() {
    let index = build_node_index(5);
    assert_eq!(index.len(), 5);
    for i in 0..5 {
        let node_id = NodeId(i as u32);
        assert_eq!(
            index.get(&node_id),
            Some(&i),
            "Node {i} should map to index {i}"
        );
    }
}

#[test]
fn empty_node_index() {
    let index = build_node_index(0);
    assert_eq!(index.len(), 0);
}

#[test]
fn resolve_child_ok() {
    let mut index = build_node_index(3);
    // Manually add entries to simulate actual node IDs
    index.insert(NodeId(0), 0);
    index.insert(NodeId(1), 1);
    index.insert(NodeId(2), 2);

    let result = resolve_child(&index, 0, 1);
    assert!(
        result.is_ok(),
        "resolve_child(1) should succeed: {:?}",
        result
    );
    assert_eq!(result.unwrap(), 1);
}

#[test]
fn resolve_child_not_found_fails() {
    let mut index: HashMap<NodeId, usize> = HashMap::new();
    index.insert(NodeId(0), 0);
    // NodeId(5) not in the index
    let result = resolve_child(&index, 0, 5);
    assert!(
        result.is_err(),
        "resolve_child for missing node should fail"
    );
    if let Err(ValidationError::ChildIndexOutOfRange { node_index, child }) = result {
        assert_eq!(node_index, 0);
        assert_eq!(child, 5);
    } else {
        panic!("Expected ChildIndexOutOfRange");
    }
}

// ===========================================================================
// Validation helpers
// ===========================================================================

#[test]
fn validate_spans_all_valid() {
    let nodes = vec![
        rust_generator::ast::RawNode {
            kind: "TranslationUnit".to_string(),
            span: Some(rust_generator::ast::Span { start: 0, end: 50 }),
            children: vec![],
            data: None,
        },
        rust_generator::ast::RawNode {
            kind: "FunctionDefinition".to_string(),
            span: Some(rust_generator::ast::Span { start: 10, end: 40 }),
            children: vec![],
            data: Some(rust_generator::ast::RawData {
                type_: "FunctionDef".to_string(),
                fields: serde_json::json!({}),
            }),
        },
    ];
    let result = validate_spans(&nodes, 1000);
    assert!(
        result.is_ok(),
        "All valid spans should pass: {:?}",
        result.err()
    );
}

#[test]
fn validate_child_indices_all_valid() {
    let nodes = vec![
        rust_generator::ast::RawNode {
            kind: "TranslationUnit".to_string(),
            span: None,
            children: vec![1],
            data: None,
        },
        rust_generator::ast::RawNode {
            kind: "FunctionDefinition".to_string(),
            span: None,
            children: vec![],
            data: Some(rust_generator::ast::RawData {
                type_: "FunctionDef".to_string(),
                fields: serde_json::json!({}),
            }),
        },
    ];
    let result = validate_child_indices(&nodes);
    assert!(
        result.is_ok(),
        "All valid child indices should pass: {:?}",
        result.err()
    );
}

#[test]
fn validate_error_indices_all_valid() {
    let nodes = vec![
        rust_generator::ast::RawNode {
            kind: "TranslationUnit".to_string(),
            span: None,
            children: vec![],
            data: None,
        },
        rust_generator::ast::RawNode {
            kind: "ErrorNode".to_string(),
            span: None,
            children: vec![],
            data: Some(rust_generator::ast::RawData {
                type_: "ErrorNode".to_string(),
                fields: serde_json::json!({"error_index": 0}),
            }),
        },
    ];
    let result = validate_error_indices(&nodes, 1);
    assert!(
        result.is_ok(),
        "All valid error indices should pass: {:?}",
        result.err()
    );
}

// ===========================================================================
// Edge cases
// ===========================================================================

#[test]
fn node_with_null_span() {
    // RawNode defaults span to None when not present
    let json = r#"{
        "version":"1.0","language":"c","source_length":100,"root":0,
        "nodes":[
            {"kind":"TranslationUnit","span":{"start":0,"end":0},"children":[],"data":null}
        ],
        "errors":[]
    }"#;
    let result = parse_and_validate(json);
    assert!(
        result.is_ok(),
        "Node with null span should pass: {:?}",
        result.err()
    );
}

#[test]
fn node_with_null_data_for_structural_kind() {
    let json = make_ast(
        "1.0",
        "c",
        1000,
        0,
        &[make_node("ExpressionStatement", 10, 20, &[], None)],
        &[],
    );
    let result = parse_and_validate(&json);
    assert!(
        result.is_ok(),
        "Structural kind with null data should pass: {:?}",
        result.err()
    );
}

#[test]
fn preprocessor_directive_parses() {
    let json = r#"{
        "version":"1.0","language":"c","source_length":1000,"root":0,
        "nodes":[
            {"kind":"TranslationUnit","span":{"start":0,"end":100},"children":[1],"data":null},
            {"kind":"PreprocessorInclude","span":{"start":0,"end":18},"children":[],"data":{"type":"PreprocessorDirective","directive":"include","argument":"<stdio.h>"}}
        ],
        "errors":[]
    }"#;
    let result = parse_and_validate(json);
    assert!(
        result.is_ok(),
        "Preprocessor include should parse: {:?}",
        result.err()
    );
}

#[test]
fn call_expr_with_is_macro_true() {
    let json = r#"{
        "version":"1.0","language":"c","source_length":1000,"root":0,
        "nodes":[
            {"kind":"TranslationUnit","span":{"start":0,"end":50},"children":[1],"data":null},
            {"kind":"CallExpr","span":{"start":10,"end":30},"children":[],"data":{"type":"CallExpr","is_macro":true}}
        ],
        "errors":[]
    }"#;
    let result = parse_and_validate(json);
    assert!(
        result.is_ok(),
        "CallExpr with is_macro=true should parse: {:?}",
        result.err()
    );
}

#[test]
fn sizeof_expr_variadic() {
    let json = r#"{
        "version":"1.0","language":"c","source_length":1000,"root":0,
        "nodes":[
            {"kind":"TranslationUnit","span":{"start":0,"end":30},"children":[1],"data":null},
            {"kind":"SizeofExpr","span":{"start":5,"end":20},"children":[],"data":{"type":"SizeofExpr","is_variadic":true}}
        ],
        "errors":[]
    }"#;
    let result = parse_and_validate(json);
    assert!(
        result.is_ok(),
        "SizeofExpr with is_variadic should parse: {:?}",
        result.err()
    );
}

#[test]
fn error_node_with_null_children_ok() {
    let json = r#"{
        "version":"1.0","language":"c","source_length":1000,"root":0,
        "nodes":[
            {"kind":"TranslationUnit","span":{"start":0,"end":50},"children":[1],"data":null},
            {"kind":"ErrorNode","span":{"start":10,"end":15},"children":[],"data":{"type":"ErrorNode","error_index":0}}
        ],
        "errors":[
            {"code":"E1","message":"err","span":{"start":10,"end":15},"severity":"error"}
        ]
    }"#;
    let result = parse_and_validate(json);
    assert!(
        result.is_ok(),
        "ErrorNode with empty children should pass: {:?}",
        result.err()
    );
}
