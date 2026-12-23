#[test]
fn dump_ast_probe() {
    let src = std::env::var("DUMP_AST_SRC").unwrap_or_default();
    if src.is_empty() { return; }
    let code = std::fs::read_to_string(&src).unwrap();
    let parsed = codebridge_lib::parsers::c_native::CNativeParser::parse(&code).unwrap();
    let v: serde_json::Value = serde_json::from_str(&parsed.ast_json).unwrap();
    println!("{}", serde_json::to_string_pretty(&v).unwrap());
}
