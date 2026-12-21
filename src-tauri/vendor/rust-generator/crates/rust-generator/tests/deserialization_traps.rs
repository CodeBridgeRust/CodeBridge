//! Edge-case tests for AST deserialization.
//!
//! Each test exercises one of the "traps" described in the AST model:
//! - null → None for optional fields
//! - missing key → None via #[serde(default)]
//! - null argument for PreprocessorDirective → deserialization error

use rust_generator::ast::{Node, NodeData, RawData, RawNode};

// ---------------------------------------------------------------------------
// Helper: deserialize a JSON string into a RawNode or Node
// ---------------------------------------------------------------------------

fn parse_raw_node(json: &str) -> RawNode {
    serde_json::from_str(json).expect("Failed to parse RawNode")
}

fn parse_node(json: &str) -> Node {
    serde_json::from_str(json).expect("Failed to parse Node")
}

// ---------------------------------------------------------------------------
// Tests: null/missing key → None for optional fields
// ---------------------------------------------------------------------------

#[test]
fn null_suffix_parses_as_none() {
    let json = r#"{"type":"IntegerLiteral","value":"42","suffix":null}"#;
    let data: NodeData = serde_json::from_str(json).unwrap();
    if let NodeData::IntegerLiteral { suffix, .. } = data {
        assert!(suffix.is_none(), "null suffix should be None");
    } else {
        panic!("expected IntegerLiteral");
    }
}

#[test]
fn missing_suffix_parses_as_none() {
    // No "suffix" key at all — #[serde(default)] + opt_string should handle this.
    let json = r#"{"type":"IntegerLiteral","value":"42"}"#;
    let data: NodeData = serde_json::from_str(json).unwrap();
    if let NodeData::IntegerLiteral { suffix, .. } = data {
        assert!(suffix.is_none(), "missing suffix should be None");
    } else {
        panic!("expected IntegerLiteral");
    }
}

#[test]
fn null_encoding_parses_as_none() {
    let json = r#"{"type":"StringLiteral","value":"hello","encoding":null}"#;
    let data: NodeData = serde_json::from_str(json).unwrap();
    if let NodeData::StringLiteral { encoding, .. } = data {
        assert!(encoding.is_none(), "null encoding should be None");
    } else {
        panic!("expected StringLiteral");
    }
}

#[test]
fn missing_encoding_parses_as_none() {
    let json = r#"{"type":"StringLiteral","value":"hello"}"#;
    let data: NodeData = serde_json::from_str(json).unwrap();
    if let NodeData::StringLiteral { encoding, .. } = data {
        assert!(encoding.is_none(), "missing encoding should be None");
    } else {
        panic!("expected StringLiteral");
    }
}

#[test]
fn null_is_macro_parses_as_none() {
    let json = r#"{"type":"CallExpr","is_macro":null}"#;
    let data: NodeData = serde_json::from_str(json).unwrap();
    if let NodeData::CallExpr { is_macro } = data {
        assert!(is_macro.is_none(), "null is_macro should be None");
    } else {
        panic!("expected CallExpr");
    }
}

#[test]
fn missing_is_macro_parses_as_none() {
    let json = r#"{"type":"CallExpr"}"#;
    let data: NodeData = serde_json::from_str(json).unwrap();
    if let NodeData::CallExpr { is_macro } = data {
        assert!(is_macro.is_none(), "missing is_macro should be None");
    } else {
        panic!("expected CallExpr");
    }
}

#[test]
fn null_struct_def_name_parses_as_none() {
    let json = r#"{"type":"StructDef","name":null}"#;
    let data: NodeData = serde_json::from_str(json).unwrap();
    if let NodeData::StructDef { name } = data {
        assert!(name.is_none(), "null StructDef name should be None");
    } else {
        panic!("expected StructDef");
    }
}

#[test]
fn null_enum_def_name_parses_as_none() {
    let json = r#"{"type":"EnumDef","name":null}"#;
    let data: NodeData = serde_json::from_str(json).unwrap();
    if let NodeData::EnumDef { name } = data {
        assert!(name.is_none(), "null EnumDef name should be None");
    } else {
        panic!("expected EnumDef");
    }
}

#[test]
fn null_union_def_name_parses_as_none() {
    let json = r#"{"type":"UnionDef","name":null}"#;
    let data: NodeData = serde_json::from_str(json).unwrap();
    if let NodeData::UnionDef { name } = data {
        assert!(name.is_none(), "null UnionDef name should be None");
    } else {
        panic!("expected UnionDef");
    }
}

#[test]
fn null_enumerator_value_parses_as_none() {
    let json = r#"{"type":"Enumerator","name":"MY_ENUM","value":null}"#;
    let data: NodeData = serde_json::from_str(json).unwrap();
    if let NodeData::Enumerator { value, .. } = data {
        assert!(value.is_none(), "null enumerator value should be None");
    } else {
        panic!("expected Enumerator");
    }
}

// ---------------------------------------------------------------------------
// Tests: "thin" JSON (no required keys) — #[serde(default)] handles this
// ---------------------------------------------------------------------------

#[test]
fn thin_identifier_no_name_error() {
    // Identifier has `name: String` with #[serde(default)], so missing name
    // should default to "".
    let json = r#"{"type":"Identifier"}"#;
    let data: NodeData = serde_json::from_str(json).unwrap();
    if let NodeData::Identifier { name } = data {
        assert_eq!(name, "", "missing name should default to empty string");
    } else {
        panic!("expected Identifier");
    }
}

#[test]
fn thin_function_def_no_name_or_storage_class() {
    let json = r#"{"type":"FunctionDef"}"#;
    let data: NodeData = serde_json::from_str(json).unwrap();
    if let NodeData::FunctionDef {
        name,
        storage_class,
    } = data
    {
        assert_eq!(name, "", "missing name should default to empty string");
        assert_eq!(
            storage_class, "",
            "missing storage_class should default to empty string"
        );
    } else {
        panic!("expected FunctionDef");
    }
}

#[test]
fn thin_binary_expr_no_op() {
    let json = r#"{"type":"BinaryExpr"}"#;
    let data: NodeData = serde_json::from_str(json).unwrap();
    if let NodeData::BinaryExpr { op } = data {
        assert_eq!(op, "", "missing op should default to empty string");
    } else {
        panic!("expected BinaryExpr");
    }
}

#[test]
fn thin_call_expr_no_fields() {
    let json = r#"{"type":"CallExpr"}"#;
    let data: NodeData = serde_json::from_str(json).unwrap();
    if let NodeData::CallExpr { is_macro } = data {
        assert!(is_macro.is_none(), "missing is_macro should be None");
    } else {
        panic!("expected CallExpr");
    }
}

#[test]
fn thin_struct_def_no_name() {
    let json = r#"{"type":"StructDef"}"#;
    let data: NodeData = serde_json::from_str(json).unwrap();
    if let NodeData::StructDef { name } = data {
        assert!(name.is_none(), "missing StructDef name should be None");
    } else {
        panic!("expected StructDef");
    }
}

// ---------------------------------------------------------------------------
// Tests: PreprocessorDirective.argument — must be String, not null
// ---------------------------------------------------------------------------

#[test]
fn argument_null_fails_deserialization() {
    let json = r#"{"type":"PreprocessorDirective","directive":"include","argument":null}"#;
    let result: Result<NodeData, _> = serde_json::from_str(json);
    assert!(
        result.is_err(),
        "PreprocessorDirective.argument: null should fail deserialization"
    );
}

#[test]
fn argument_missing_defaults_to_empty_string() {
    // argument: String with #[serde(default)] → absent → ""
    let json = r#"{"type":"PreprocessorDirective","directive":"include"}"#;
    let data: NodeData = serde_json::from_str(json).unwrap();
    if let NodeData::PreprocessorDirective { argument, .. } = data {
        assert_eq!(
            argument, "",
            "missing PreprocessorDirective.argument should default to empty string"
        );
    } else {
        panic!("expected PreprocessorDirective");
    }
}

#[test]
fn argument_present_parses_correctly() {
    let json = r#"{"type":"PreprocessorDirective","directive":"include","argument":"<stdio.h>"}"#;
    let data: NodeData = serde_json::from_str(json).unwrap();
    if let NodeData::PreprocessorDirective { argument, .. } = data {
        assert_eq!(argument, "<stdio.h>", "argument should be parsed correctly");
    } else {
        panic!("expected PreprocessorDirective");
    }
}

// ---------------------------------------------------------------------------
// Tests: RawNode / Node — two-step deserialization
// ---------------------------------------------------------------------------

#[test]
fn raw_node_parses_all_fields() {
    let json = r#"{"kind":"FunctionDefinition","span":{"start":0,"end":100},"children":[],"data":{"type":"FunctionDef","name":"main","storage_class":"static"}}"#;
    let raw = parse_raw_node(json);
    assert_eq!(raw.kind, "FunctionDefinition");
    assert_eq!(raw.children.len(), 0);
    assert!(raw.span.is_some());
    let span = raw.span.unwrap();
    assert_eq!(span.start, 0);
    assert_eq!(span.end, 100);
    assert!(raw.data.is_some());
    let data = raw.data.unwrap();
    assert_eq!(data.type_, "FunctionDef");
}

#[test]
fn raw_node_structural_kind_has_null_data() {
    // CompoundStatement is a structural kind — data should be null/absent.
    let json =
        r#"{"kind":"CompoundStatement","span":{"start":0,"end":50},"children":[],"data":null}"#;
    let raw = parse_raw_node(json);
    assert_eq!(raw.kind, "CompoundStatement");
    assert!(raw.data.is_none(), "structural kind data should be None");
}

#[test]
fn raw_node_missing_span_defaults_to_none() {
    let json = r#"{"kind":"ReturnStatement","children":[],"data":null}"#;
    let raw = parse_raw_node(json);
    assert!(raw.span.is_none(), "missing span should default to None");
}

#[test]
fn raw_node_missing_children_defaults_to_empty() {
    let json = r#"{"kind":"BreakStatement","span":{"start":0,"end":10},"data":null}"#;
    let raw = parse_raw_node(json);
    assert_eq!(
        raw.children.len(),
        0,
        "missing children should default to empty vec"
    );
}

#[test]
fn raw_node_missing_data_defaults_to_none() {
    // "data" absent → #[serde(default)] → None
    let json = r#"{"kind":"BreakStatement","span":{"start":0,"end":10},"children":[]}"#;
    let raw = parse_raw_node(json);
    assert!(raw.data.is_none(), "missing data should be None");
}

#[test]
fn node_parses_root_ast() {
    let json = r#"{
        "language":"c",
        "ast_version":"1.0",
        "nodes":[
            {
                "kind":"TranslationUnit",
                "span":{"start":0,"end":500},
                "children":[1],
                "data":null
            },
            {
                "kind":"FunctionDefinition",
                "span":{"start":10,"end":490},
                "children":[],
                "data":{"type":"FunctionDef","name":"main","storage_class":""}
            }
        ]
    }"#;
    let node = parse_node(json);
    assert_eq!(node.language, "c");
    assert_eq!(node.ast_version, "1.0");
    assert_eq!(node.nodes.len(), 2);
}

#[test]
fn raw_data_preserves_payload_fields() {
    // RawData expects {"type":"...","fields":{...}} when deserialized directly.
    let json = r#"{"type":"IntegerLiteral","fields":{"value":"42","suffix":"ull"}}"#;
    let raw: RawData = serde_json::from_str(json).unwrap();
    assert_eq!(raw.type_, "IntegerLiteral");
    assert_eq!(raw.fields.get("value").unwrap().as_str().unwrap(), "42");
    assert_eq!(raw.fields.get("suffix").unwrap().as_str().unwrap(), "ull");
}

#[test]
fn raw_data_excludes_type_from_fields() {
    let json = r#"{"type":"Identifier","fields":{"name":"foo"}}"#;
    let raw: RawData = serde_json::from_str(json).unwrap();
    assert_eq!(raw.type_, "Identifier");
    assert!(
        raw.fields.get("type").is_none(),
        "'type' should be excluded from fields"
    );
    assert_eq!(raw.fields.get("name").unwrap().as_str().unwrap(), "foo");
}

#[test]
fn raw_data_parse_via_opt_raw_data_in_raw_node() {
    // Verify RawData works correctly when used as part of RawNode.
    let json = r#"{"kind":"FunctionDefinition","children":[],"data":{"type":"FunctionDef","name":"main","storage_class":"static"}}"#;
    let raw: RawNode = serde_json::from_str(json).unwrap();
    let data = raw.data.expect("data should be Some");
    assert_eq!(data.type_, "FunctionDef");
    assert_eq!(data.fields.get("name").unwrap().as_str().unwrap(), "main");
    assert_eq!(
        data.fields.get("storage_class").unwrap().as_str().unwrap(),
        "static"
    );
    assert!(
        data.fields.get("type").is_none(),
        "'type' should be excluded from fields"
    );
}
