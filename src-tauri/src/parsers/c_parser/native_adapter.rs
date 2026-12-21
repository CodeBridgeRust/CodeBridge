//! Адаптер: JSON AST (схема v1.0, плоский пул узлов) → JSON в формате pycparser.
//!
//! Нативный парсер `c-parser` выдаёт AST как плоский пул узлов
//! (`{root, nodes: [{kind, span, children: [NodeId…], data}]}`), а
//! `python_gen` (legacy C → Python) потребляет AST, построенный из
//! pycparser-совместимого JSON (`{"__node__": "<Kind>", …атрибуты…}`)
//! через `ast_converter` + `node_handlers`.
//!
//! Этот модуль переводит одну схему в другую, сохраняя форму узлов,
//! к которой отстроена `python_gen`:
//!
//! | нативный kind           | pycparser `__node__` |
//! |-------------------------|----------------------|
//! | TranslationUnit         | FileAST (`ext`)      |
//! | FunctionDefinition      | FuncDef (`decl`, `body`) |
//! | VariableDeclaration     | Decl (`type`, `init`) |
//! | ParameterDeclaration    | ParamDecl            |
//! | CompoundStatement       | Compound (`block_items`) |
//! | If/While/DoWhile/For…   | If/While/DoWhile/For (`cond`, `iftrue`, …) |
//! | Case/Default            | Case/Default (`expr`, `stmts`) |
//! | Identifier              | ID                   |
//! | Integer/Float/String/CharLiteral | Constant     |
//! | Binary/Unary/Assignment | BinaryOp/UnaryOp/Assignment |
//! | CallExpr                | FuncCall (`name`, `args` ExprList) |
//! | MemberExpr              | StructRef (`is_ptr` для `->`) |
//! | IndexExpr               | ArrayRef             |
//! | CastExpr / TernaryExpr  | Cast / TernaryOp     |
//! | SizeofExpr              | UnaryOp (`op: "sizeof"`) |
//! | InitializerList         | InitList (`exprs`)   |
//! | TypedefDeclaration      | Typedef (`TypeDecl`) |
//! | Struct/Union/Enum       | Struct/Union/Enum (`decls` / `values`) |
//!
//! Типы: `TypeSpecifier` → `IdentifierType {names}`, `PointerType` →
//! `PtrDecl {type}`, `ArrayType` → `ArrayDecl {type, dim}` — ровно та
//! форма, которую разбирают `handle_decl` / `handle_array_decl` /
//! `handle_ptr_decl`.

use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::collections::HashSet;

/// Конвертирует JSON AST схемы v1.0 в pycparser-совместимый JSON-узел
/// (корень `FileAST`), готовый для `AstConverter::convert_json_to_ast`.
pub fn convert(ast_json: &str) -> Result<Value> {
    let doc: Value = serde_json::from_str(ast_json).context("разбор JSON AST")?;
    let nodes = doc
        .get("nodes")
        .and_then(Value::as_array)
        .context("в JSON AST нет массива nodes")?;
    let root = doc
        .get("root")
        .and_then(Value::as_u64)
        .context("в JSON AST нет root")? as usize;

    let mut struct_tags = HashSet::new();
    let mut union_tags = HashSet::new();
    let mut enum_tags = HashSet::new();
    for node in nodes {
        let kind = node.get("kind").and_then(Value::as_str).unwrap_or("");
        let name = node
            .get("data")
            .and_then(|d| d.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("");
        match kind {
            "StructDeclaration" => {
                struct_tags.insert(name.to_string());
            }
            "UnionDeclaration" => {
                union_tags.insert(name.to_string());
            }
            "EnumDeclaration" => {
                enum_tags.insert(name.to_string());
            }
            _ => {}
        }
    }

    let adapter = Adapter {
        nodes,
        struct_tags,
        union_tags,
        enum_tags,
    };
    adapter.build_root(root)
}

struct Adapter<'a> {
    nodes: &'a [Value],
    /// Имена объявленных тегов — по ним ссылка `struct Point x;` в
    /// позиции типа превращается в `Struct {name}`-узел (как делал
    /// pycparser), а не в `IdentifierType`.
    struct_tags: HashSet<String>,
    union_tags: HashSet<String>,
    enum_tags: HashSet<String>,
}

impl<'a> Adapter<'a> {
    fn node(&self, idx: usize) -> Result<&'a Value> {
        self.nodes
            .get(idx)
            .with_context(|| format!("узел AST с индексом {idx} не найден"))
    }

    fn kind(&self, idx: usize) -> Result<&'a str> {
        self.node(idx)?
            .get("kind")
            .and_then(Value::as_str)
            .with_context(|| format!("узел {idx} без поля kind"))
    }

    fn data(&self, idx: usize) -> Option<&'a Value> {
        self.node(idx).ok()?.get("data").filter(|d| !d.is_null())
    }

    /// Строковое поле `data` (например `name`, `op`, `value`).
    fn data_str(&self, idx: usize, field: &str) -> Option<String> {
        self.data(idx)?
            .get(field)
            .and_then(Value::as_str)
            .map(String::from)
    }

    fn children(&self, idx: usize) -> &'a [Value] {
        self.node(idx)
            .ok()
            .and_then(|n| n.get("children"))
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Индексы детей (children — массив NodeId).
    fn child_ids(&self, idx: usize) -> Vec<usize> {
        self.children(idx)
            .iter()
            .filter_map(Value::as_u64)
            .map(|v| v as usize)
            .collect()
    }

    // -- классификация --------------------------------------------------------

    fn is_type_kind(&self, idx: usize) -> bool {
        matches!(
            self.kind(idx).ok().unwrap_or(""),
            "TypeSpecifier"
                | "PointerType"
                | "ArrayType"
                | "FunctionType"
                | "ParenExpr"
                | "StructDeclaration"
                | "UnionDeclaration"
                | "EnumDeclaration"
        )
    }

    /// Первый ребёнок, играющий роль типа (включая именованный тип —
    /// `Identifier` в позиции типа, например `mytype x;`).
    fn type_child(&self, idx: usize) -> Option<usize> {
        self.child_ids(idx).into_iter().find(|&c| {
            let kind = self.kind(c).unwrap_or("");
            self.is_type_kind(c) || kind == "Identifier"
        })
    }

    // -- построение ------------------------------------------------------------

    fn build_root(&self, root: usize) -> Result<Value> {
        let ext: Vec<Value> = self
            .child_ids(root)
            .into_iter()
            .filter(|&c| self.kind(c).ok() != Some("ErrorNode"))
            .map(|c| self.node_json(c))
            .collect::<Result<_>>()?;
        Ok(json!({
            "__node__": "FileAST",
            "ext": ext,
        }))
    }

    /// Узел целиком: выражения, литералы, объявления, определения.
    fn node_json(&self, idx: usize) -> Result<Value> {
        let mut value = self.node_json_inner(idx)?;
        // Координата нужна `ast_converter` для дедупликации детей: без неё
        // одноимённые узлы (два `ID`, две константы) считаются дубликатами.
        if let (Value::Object(map), Some(coord)) = (&mut value, self.coord_str(idx)) {
            map.insert("coord".to_string(), json!(coord));
        }
        Ok(value)
    }

    /// Строка-координата по span'у нативного узла (`start` — символьное
    /// смещение в исходнике).
    fn coord_str(&self, idx: usize) -> Option<String> {
        let start = self.node(idx).ok()?.get("span")?.get("start")?.as_u64()?;
        Some(format!("input.c:{start}"))
    }

    fn node_json_inner(&self, idx: usize) -> Result<Value> {
        match self.kind(idx)? {
            "TranslationUnit" => self.build_root(idx),
            "FunctionDefinition" => self.func_def_json(idx),
            "VariableDeclaration" => self.decl_json(idx),
            "TypedefDeclaration" => self.typedef_json(idx),
            "StructDeclaration" => self.struct_like_json(idx, "Struct"),
            "UnionDeclaration" => self.struct_like_json(idx, "Union"),
            "EnumDeclaration" => self.enum_json(idx),
            "ParameterDeclaration" => self.param_decl_json(idx),

            "CompoundStatement" => {
                let items: Vec<Value> = self
                    .child_ids(idx)
                    .into_iter()
                    .map(|c| self.stmt_json(c))
                    .collect::<Result<_>>()?;
                Ok(json!({
                    "__node__": "Compound",
                    "block_items": items,
                }))
            }

            "IfStatement" => self.keyword_node(idx, "If", &["cond", "iftrue", "iffalse"]),
            "WhileStatement" => self.keyword_node(idx, "While", &["cond", "stmt"]),
            "DoWhileStatement" => self.keyword_node(idx, "DoWhile", &["stmt", "cond"]),
            "ForStatement" => self.for_json(idx),
            "SwitchStatement" => {
                // [cond, body] — тело (Compound) содержит Case/Default-узлы,
                // владеющие только меткой: statements-хвост каждого case —
                // его соседи до следующего Case/Default. Группируем здесь.
                let kids = self.child_ids(idx);
                let mut map = json!({ "__node__": "Switch" });
                if let Some(&cond) = kids.first() {
                    map["cond"] = self.node_json(cond)?;
                }
                if let Some(&body) = kids.get(1) {
                    map["stmt"] = self.switch_body_json(body)?;
                }
                Ok(map)
            }
            "CaseStatement" => {
                let kids = self.child_ids(idx);
                let mut map = json!({ "__node__": "Case" });
                if let Some(expr) = kids.first() {
                    map["expr"] = self.node_json(*expr)?;
                }
                let stmts: Vec<Value> = kids
                    .iter()
                    .skip(1)
                    .map(|&c| self.stmt_json(c))
                    .collect::<Result<_>>()?;
                map["stmts"] = Value::Array(stmts);
                Ok(map)
            }
            "DefaultStatement" => {
                let stmts: Vec<Value> = self
                    .child_ids(idx)
                    .into_iter()
                    .map(|c| self.stmt_json(c))
                    .collect::<Result<_>>()?;
                Ok(json!({ "__node__": "Default", "stmts": stmts }))
            }

            "ReturnStatement" => {
                let kids = self.child_ids(idx);
                let mut map = json!({ "__node__": "Return" });
                if let Some(expr) = kids.first() {
                    map["expr"] = self.node_json(*expr)?;
                }
                Ok(map)
            }
            "BreakStatement" => Ok(json!({ "__node__": "Break" })),
            "ContinueStatement" => Ok(json!({ "__node__": "Continue" })),
            "NullStatement" => Ok(json!({ "__node__": "Null" })),
            "GotoStatement" => {
                let name = self
                    .child_ids(idx)
                    .first()
                    .and_then(|&c| self.data_str(c, "name"))
                    .unwrap_or_default();
                Ok(json!({ "__node__": "Goto", "name": name }))
            }
            // Метка поглощает следующий оператор (`end: return x;`);
            // сам label python_gen не понимает — пропускаем его,
            // сохраняя тело.
            "LabelStatement" => {
                let stmt = self
                    .child_ids(idx)
                    .into_iter()
                    .find(|&c| self.kind(c).ok() != Some("Identifier"));
                match stmt {
                    Some(c) => self.node_json(c),
                    None => Ok(json!({ "__node__": "Null" })),
                }
            }

            "ExpressionStatement" => {
                let kids = self.child_ids(idx);
                match kids.first() {
                    Some(&c) => self.node_json(c),
                    None => Ok(json!({ "__node__": "Null" })),
                }
            }
            "ParenExpr" => {
                let kids = self.child_ids(idx);
                match kids.first() {
                    Some(&c) => self.node_json(c),
                    None => Ok(json!({ "__node__": "Null" })),
                }
            }

            "Identifier" => {
                let name = self.data_str(idx, "name").unwrap_or_default();
                Ok(json!({ "__node__": "ID", "name": name }))
            }
            "IntegerLiteral" => {
                let value = self.data_str(idx, "value").unwrap_or_default();
                Ok(json!({ "__node__": "Constant", "value": value }))
            }
            "FloatLiteral" => {
                let value = self.data_str(idx, "value").unwrap_or_default();
                let suffix = self.data_str(idx, "suffix").unwrap_or_default();
                let ty = if suffix == "f" { "float" } else { "double" };
                Ok(json!({
                    "__node__": "Constant",
                    "value": format!("{value}{suffix}"),
                    "type": ty,
                }))
            }
            "StringLiteral" => {
                // pycparser хранит строковый литерал вместе с кавычками.
                let value = self.data_str(idx, "value").unwrap_or_default();
                Ok(json!({
                    "__node__": "Constant",
                    "value": format!("\"{value}\""),
                    "type": "char[]",
                }))
            }
            "CharLiteral" => {
                // Нативный парсер хранит значение уже в кавычках (`'A'`),
                // как и pycparser; на случай голого символа — кавычим.
                let value = self.data_str(idx, "value").unwrap_or_default();
                let quoted = if value.starts_with('\'') && value.ends_with('\'') {
                    value
                } else {
                    format!("'{value}'")
                };
                Ok(json!({
                    "__node__": "Constant",
                    "value": quoted,
                    "type": "char",
                }))
            }

            "BinaryExpr" => {
                let op = self.data_str(idx, "op").unwrap_or_default();
                let kids = self.child_ids(idx);
                Ok(json!({
                    "__node__": "BinaryOp",
                    "op": op,
                    "left": kids.first().map(|&c| self.node_json(c)).transpose()?,
                    "right": kids.get(1).map(|&c| self.node_json(c)).transpose()?,
                })
                .with_dropped_nulls())
            }
            "UnaryExpr" => {
                let op = self.data_str(idx, "op").unwrap_or_default();
                let kids = self.child_ids(idx);
                let mut map = json!({ "__node__": "UnaryOp", "op": op });
                if let Some(&c) = kids.first() {
                    map["expr"] = self.node_json(c)?;
                }
                Ok(map)
            }
            "AssignmentExpr" => {
                let op = self.data_str(idx, "op").unwrap_or_default();
                let kids = self.child_ids(idx);
                let mut map = json!({ "__node__": "Assignment", "op": op });
                if let Some(&c) = kids.first() {
                    map["lvalue"] = self.node_json(c)?;
                }
                if let Some(&c) = kids.get(1) {
                    map["rvalue"] = self.node_json(c)?;
                }
                Ok(map)
            }
            "CallExpr" => {
                let kids = self.child_ids(idx);
                let mut map = json!({ "__node__": "FuncCall" });
                if let Some(&callee) = kids.first() {
                    // pycparser хранит имя вызова как ID-узел; для вызова
                    // через указатель/складываем выражение как есть.
                    if self.kind(callee).ok() == Some("Identifier") {
                        let name = self.data_str(callee, "name").unwrap_or_default();
                        map["name"] = json!({ "__node__": "ID", "name": name });
                    } else {
                        map["name"] = self.node_json(callee)?;
                    }
                }
                let args: Vec<Value> = kids
                    .iter()
                    .skip(1)
                    .map(|&c| self.node_json(c))
                    .collect::<Result<_>>()?;
                map["args"] = json!({ "__node__": "ExprList", "exprs": args });
                Ok(map)
            }
            "MemberExpr" => {
                let op = self.data_str(idx, "op").unwrap_or_default();
                let kids = self.child_ids(idx);
                let mut map = json!({
                    "__node__": "StructRef",
                    "is_ptr": op == "->",
                });
                if let Some(&obj) = kids.first() {
                    map["name"] = self.node_json(obj)?;
                }
                if let Some(&field) = kids.get(1) {
                    let name = self
                        .kind(field)
                        .ok()
                        .filter(|k| *k == "Identifier")
                        .and_then(|_| self.data_str(field, "name"))
                        .unwrap_or_default();
                    map["field"] = json!({ "__node__": "ID", "name": name });
                }
                Ok(map)
            }
            "IndexExpr" => {
                let kids = self.child_ids(idx);
                let mut map = json!({ "__node__": "ArrayRef" });
                if let Some(&base) = kids.first() {
                    map["name"] = self.node_json(base)?;
                }
                if let Some(&index) = kids.get(1) {
                    map["subscript"] = self.node_json(index)?;
                }
                Ok(map)
            }
            "CastExpr" => {
                let kids = self.child_ids(idx);
                let mut map = json!({ "__node__": "Cast" });
                if let Some(&ty) = kids.first().filter(|&&c| self.is_type_kind(c)) {
                    map["to_type"] = self.type_json(ty)?;
                }
                if let Some(&expr) = kids.get(1).or_else(|| {
                    kids.first().filter(|&&c| !self.is_type_kind(c))
                }) {
                    map["expr"] = self.node_json(expr)?;
                }
                Ok(map)
            }
            "TernaryExpr" => {
                let kids = self.child_ids(idx);
                let mut map = json!({ "__node__": "TernaryOp" });
                for (i, key) in ["cond", "iftrue", "iffalse"].iter().enumerate() {
                    if let Some(&c) = kids.get(i) {
                        map[*key] = self.node_json(c)?;
                    }
                }
                Ok(map)
            }
            "SizeofExpr" => {
                // pycparser: sizeof(x) / sizeof(T) — UnaryOp(op = "sizeof").
                let kids = self.child_ids(idx);
                let mut map = json!({ "__node__": "UnaryOp", "op": "sizeof" });
                if let Some(&c) = kids.first() {
                    map["expr"] = if self.is_type_kind(c) {
                        self.type_json(c)?
                    } else {
                        self.node_json(c)?
                    };
                }
                Ok(map)
            }

            "InitializerList" => {
                let exprs: Vec<Value> = self
                    .child_ids(idx)
                    .into_iter()
                    .map(|c| self.node_json(c))
                    .collect::<Result<_>>()?;
                Ok(json!({ "__node__": "InitList", "exprs": exprs }))
            }

            "Enumerator" => {
                let name = self.data_str(idx, "name").unwrap_or_default();
                let mut map = json!({ "__node__": "Enumerator", "name": name });
                if let Some(value) = self.data_str(idx, "value") {
                    map["value"] = json!({ "__node__": "Constant", "value": value });
                }
                Ok(map)
            }

            // Типы в выражении / прочее — через общий разбор типов.
            "TypeSpecifier" | "PointerType" | "ArrayType" | "FunctionType" => {
                self.type_json(idx)
            }

            _ => {
                // ErrorNode и прочие неизвестные — нейтральный узел.
                Ok(json!({ "__node__": "Unsupported" }))
            }
        }
    }

    /// Statement-позиция: ExpressionStatement разворачивается в выражение.
    fn stmt_json(&self, idx: usize) -> Result<Value> {
        if self.kind(idx)? == "ExpressionStatement" {
            let kids = self.child_ids(idx);
            return match kids.first() {
                Some(&c) => self.node_json(c),
                None => Ok(json!({ "__node__": "Null" })),
            };
        }
        self.node_json(idx)
    }

    /// Узел с позиционными именованными слотами (If / While / DoWhile).
    fn keyword_node(&self, idx: usize, node_name: &str, slots: &[&str]) -> Result<Value> {
        let kids = self.child_ids(idx);
        let mut map = json!({ "__node__": node_name });
        for (i, key) in slots.iter().enumerate() {
            if let Some(&c) = kids.get(i) {
                if self.kind(c)? == "NullStatement" {
                    continue;
                }
                map[*key] = self.node_json(c)?;
            }
        }
        Ok(map)
    }

    /// Тело `switch`: Case/Default собираются с последующими операторами
    /// (до следующего Case/Default) в узлы `Case {expr, stmts}` /
    /// `Default {stmts}` — форму, которую разбирает `handle_case`.
    fn switch_body_json(&self, body: usize) -> Result<Value> {
        let mut items: Vec<Value> = Vec::new();
        let ids = self.child_ids(body);
        let mut i = 0;
        while i < ids.len() {
            let kind = self.kind(ids[i])?;
            match kind {
                "CaseStatement" | "DefaultStatement" => {
                    let is_case = kind == "CaseStatement";
                    let mut node = if is_case {
                        json!({ "__node__": "Case" })
                    } else {
                        json!({ "__node__": "Default" })
                    };
                    if is_case {
                        if let Some(&expr) = self.child_ids(ids[i]).first() {
                            node["expr"] = self.node_json(expr)?;
                        }
                    }
                    i += 1;
                    let mut stmts = Vec::new();
                    while i < ids.len() {
                        let k = self.kind(ids[i])?;
                        if k == "CaseStatement" || k == "DefaultStatement" {
                            break;
                        }
                        stmts.push(self.stmt_json(ids[i])?);
                        i += 1;
                    }
                    node["stmts"] = Value::Array(stmts);
                    items.push(node);
                }
                _ => {
                    items.push(self.stmt_json(ids[i])?);
                    i += 1;
                }
            }
        }
        Ok(json!({ "__node__": "Compound", "block_items": items }))
    }

    /// func: [ret-type*, ParameterDeclaration*, body]
    fn func_def_json(&self, idx: usize) -> Result<Value> {
        let name = self.data_str(idx, "name").unwrap_or_default();
        let mut params = Vec::new();
        let mut body: Option<Value> = None;
        for &c in &self.child_ids(idx) {
            match self.kind(c)? {
                "ParameterDeclaration" => params.push(self.param_decl_json(c)?),
                "CompoundStatement" => body = Some(self.node_json(c)?),
                _ => {}
            }
        }
        let func_decl = json!({
            "__node__": "FuncDecl",
            "name": name,
            "type": {
                "__node__": "FunctionType",
                "args": { "__node__": "ParamList", "params": params },
            },
        });
        let mut out = json!({
            "__node__": "FuncDef",
            "name": name,
            "decl": func_decl,
        });
        if let Some(body) = body {
            out["body"] = body;
        }
        Ok(out)
    }

    /// Ссылка на `enum`-тег в позиции объявления оборачивается в
    /// `TypeDecl {type: Enum{name}}` — та же форма, что выдавал
    /// pycparser: без обёртки `handle_decl` положил бы `Enum`-узел в
    /// дети `Decl`, и `python_gen` сгенерировал бы заново класс enum
    /// вместо переменной (`Color.RED.value`).
    fn wrap_tag_type(&self, ty: Value) -> Value {
        if ty.get("__node__").and_then(Value::as_str) == Some("Enum") {
            json!({
                "__node__": "TypeDecl",
                "type": ty,
            })
        } else {
            ty
        }
    }

    /// variable: [type?, init?]
    fn decl_json(&self, idx: usize) -> Result<Value> {
        let name = self.data_str(idx, "name").unwrap_or_default();
        let type_child = self.type_child(idx);
        let init = self
            .child_ids(idx)
            .into_iter()
            .find(|&c| type_child != Some(c) && !self.is_type_kind(c))
            .filter(|&c| self.kind(c).ok() != Some("ErrorNode"));

        let mut out = json!({ "__node__": "Decl", "name": name });
        if let Some(t) = type_child {
            out["type"] = self.wrap_tag_type(self.type_json(t)?);
        }
        if let Some(i) = init {
            out["init"] = self.node_json(i)?;
        }
        Ok(out)
    }

    /// param: [type?, …]
    fn param_decl_json(&self, idx: usize) -> Result<Value> {
        let name = self.data_str(idx, "name").unwrap_or_default();
        let mut out = json!({ "__node__": "ParamDecl", "name": name });
        if let Some(t) = self.type_child(idx) {
            out["type"] = self.wrap_tag_type(self.type_json(t)?);
        }
        Ok(out)
    }

    /// typedef: [type]
    fn typedef_json(&self, idx: usize) -> Result<Value> {
        let name = self.data_str(idx, "name").unwrap_or_default();
        let mut out = json!({ "__node__": "Typedef", "name": name });
        if let Some(t) = self.type_child(idx) {
            out["type"] = json!({
                "__node__": "TypeDecl",
                "declname": name,
                "type": self.type_json(t)?,
            });
        }
        Ok(out)
    }

    /// struct/union: [field-decl*]
    fn struct_like_json(&self, idx: usize, node_name: &str) -> Result<Value> {
        let mut out = json!({ "__node__": node_name });
        if let Some(name) = self.data_str(idx, "name") {
            out["name"] = json!(name);
        }
        let decls: Vec<Value> = self
            .child_ids(idx)
            .into_iter()
            .map(|c| self.decl_json(c))
            .collect::<Result<_>>()?;
        out["decls"] = Value::Array(decls);
        Ok(out)
    }

    /// enum: [enumerator*]
    fn enum_json(&self, idx: usize) -> Result<Value> {
        let mut out = json!({ "__node__": "Enum" });
        if let Some(name) = self.data_str(idx, "name") {
            out["name"] = json!(name);
        }
        let values: Vec<Value> = self
            .child_ids(idx)
            .into_iter()
            .map(|c| self.node_json(c))
            .collect::<Result<_>>()?;
        out["values"] = Value::Array(values);
        Ok(out)
    }

    /// Узел `for`: [init, cond, next, stmt], пропуски — `NullStatement`.
    fn for_json(&self, idx: usize) -> Result<Value> {
        let kids = self.child_ids(idx);
        let mut map = json!({ "__node__": "For" });
        let slots = ["init", "cond", "next", "stmt"];
        for (i, key) in slots.iter().enumerate() {
            let Some(&c) = kids.get(i) else { continue };
            if self.kind(c)? == "NullStatement" {
                continue;
            }
            let value = match *key {
                "init" => {
                    // Объявление в init — DeclList (как в pycparser).
                    if self.kind(c)? == "VariableDeclaration" {
                        json!({
                            "__node__": "DeclList",
                            "decls": [self.decl_json(c)?],
                        })
                    } else {
                        self.stmt_json(c)?
                    }
                }
                _ => self.node_json(c)?,
            };
            map[*key] = value;
        }
        Ok(map)
    }

    // -- типы ------------------------------------------------------------------

    /// Тип → pycparser-узел: IdentifierType / PtrDecl / ArrayDecl / Struct…
    fn type_json(&self, idx: usize) -> Result<Value> {
        match self.kind(idx)? {
            "TypeSpecifier" => {
                let names: Vec<String> = self
                    .child_ids(idx)
                    .iter()
                    .filter(|&&c| self.kind(c).ok() == Some("Identifier"))
                    .filter_map(|&c| self.data_str(c, "name"))
                    .collect();
                // Анонимная структура/объединение в позиции типа: тело
                // парсер не сохраняет — оставляем безымянный `Struct`,
                // чтобы `python_gen` сгенерировал вложенный класс.
                if names.is_empty() {
                    return Ok(json!({ "__node__": "Struct" }));
                }
                // Ссылка на тег (`struct Point x;` — ключевое слово
                // `struct` парсер отбрасывает): восстанавливаем форму
                // pycparser'а — `Struct {name}` / `Union {name}` / `Enum`.
                if names.len() == 1 {
                    let n = names[0].as_str();
                    if self.struct_tags.contains(n) {
                        return Ok(json!({ "__node__": "Struct", "name": n }));
                    }
                    if self.union_tags.contains(n) {
                        return Ok(json!({ "__node__": "Union", "name": n }));
                    }
                    if self.enum_tags.contains(n) {
                        return Ok(json!({ "__node__": "Enum", "name": n }));
                    }
                }
                Ok(json!({ "__node__": "IdentifierType", "names": names }))
            }
            "PointerType" => {
                let inner = self.type_child(idx);
                let mut map = json!({ "__node__": "PtrDecl", "quals": [] });
                if let Some(t) = inner {
                    map["type"] = self.type_json(t)?;
                }
                Ok(map)
            }
            "ArrayType" => {
                let kids = self.child_ids(idx);
                let mut map = json!({ "__node__": "ArrayDecl" });
                if let Some(&t) = kids.first().filter(|&&c| self.is_type_kind(c)) {
                    map["type"] = self.type_json(t)?;
                }
                if let Some(&dim) = kids.get(1) {
                    // Размер — константное выражение; pycparser хранит его
                    // как Constant.
                    map["dim"] = if self.kind(dim)? == "IntegerLiteral" {
                        let value = self.data_str(dim, "value").unwrap_or_default();
                        json!({ "__node__": "Constant", "value": value })
                    } else {
                        self.node_json(dim)?
                    };
                }
                Ok(map)
            }
            "FunctionType" => {
                let mut params = Vec::new();
                for &c in &self.child_ids(idx) {
                    if self.kind(c)? == "ParameterDeclaration" {
                        params.push(self.param_decl_json(c)?);
                    }
                }
                let mut map = json!({
                    "__node__": "FunctionType",
                    "args": { "__node__": "ParamList", "params": params },
                });
                if let Some(t) = self.type_child(idx) {
                    map["ret"] = self.type_json(t)?;
                }
                Ok(map)
            }
            // Прозрачная обёртка `(type)`.
            "ParenExpr" => {
                let inner = self
                    .child_ids(idx)
                    .into_iter()
                    .find(|&c| self.is_type_kind(c));
                match inner {
                    Some(c) => self.type_json(c),
                    None => Ok(json!({ "__node__": "IdentifierType", "names": [] })),
                }
            }
            // Именованный тип (typedef / тег struct): `mytype x;`
            "Identifier" => {
                let name = self.data_str(idx, "name").unwrap_or_default();
                Ok(json!({ "__node__": "IdentifierType", "names": [name] }))
            }
            "StructDeclaration" | "UnionDeclaration" | "EnumDeclaration" => {
                self.node_json(idx)
            }
            _ => Ok(json!({ "__node__": "IdentifierType", "names": [] })),
        }
    }
}

/// Убирает поля со значением `null` из объекта (pycparser их не эмитит).
trait DropNulls {
    fn with_dropped_nulls(self) -> Value;
}

impl DropNulls for Value {
    fn with_dropped_nulls(self) -> Value {
        match self {
            Value::Object(map) => {
                let mut out = serde_json::Map::new();
                for (k, v) in map {
                    if !v.is_null() {
                        out.insert(k, v);
                    }
                }
                Value::Object(out)
            }
            other => other,
        }
    }
}