//! All node kinds from the AST JSON schema.
//!
//! Each variant matches the `NodeKind` enum values in the JSON schema exactly.
//! Structural kinds (no payload) are distinguished from data-carrying kinds
//! via `is_structural()`.

use serde::Deserialize;

/// All AST node kinds, matching the `NodeKind` JSON schema enum.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum NodeKind {
    // --- Translational unit ---
    TranslationUnit,

    // --- Declarations and definitions ---
    FunctionDefinition,
    VariableDeclaration,
    ParameterDeclaration,
    TypedefDeclaration,
    StructDeclaration,
    UnionDeclaration,
    EnumDeclaration,
    Enumerator,

    // --- Statements (structural, no payload) ---
    CompoundStatement,
    IfStatement,
    WhileStatement,
    DoWhileStatement,
    ForStatement,
    SwitchStatement,
    CaseStatement,
    DefaultStatement,
    ReturnStatement,
    BreakStatement,
    ContinueStatement,
    GotoStatement,
    LabelStatement,
    ExpressionStatement,
    NullStatement,

    // --- Expressions ---
    Identifier,
    IntegerLiteral,
    FloatLiteral,
    StringLiteral,
    CharLiteral,
    BinaryExpr,
    UnaryExpr,
    AssignmentExpr,
    CallExpr,
    MemberExpr,
    IndexExpr,
    CastExpr,
    TernaryExpr,
    SizeofExpr,
    ParenExpr,

    // --- Type specifiers (structural, no payload) ---
    TypeSpecifier,
    PointerType,
    ArrayType,
    FunctionType,
    InitializerList,

    // --- Preprocessor ---
    PreprocessorInclude,
    PreprocessorDefine,
    PreprocessorUndef,
    PreprocessorIf,
    PreprocessorIfdef,
    PreprocessorIfndef,
    PreprocessorElse,
    PreprocessorElif,
    PreprocessorEndif,
    PreprocessorPragma,
    PreprocessorLine,
    PreprocessorError,
    PreprocessorWarning,

    // --- Error recovery ---
    ErrorNode,
}

impl NodeKind {
    /// Returns `true for kinds that carry no payload (`data` must be null/absent).
    ///
    /// Mirrors the structural-kinds oneOf branch from the JSON schema.
    pub fn is_structural(&self) -> bool {
        matches!(
            self,
            NodeKind::TranslationUnit
                | NodeKind::CompoundStatement
                | NodeKind::IfStatement
                | NodeKind::WhileStatement
                | NodeKind::DoWhileStatement
                | NodeKind::ForStatement
                | NodeKind::SwitchStatement
                | NodeKind::CaseStatement
                | NodeKind::DefaultStatement
                | NodeKind::ReturnStatement
                | NodeKind::BreakStatement
                | NodeKind::ContinueStatement
                | NodeKind::GotoStatement
                | NodeKind::LabelStatement
                | NodeKind::ExpressionStatement
                | NodeKind::NullStatement
                | NodeKind::ParenExpr
                | NodeKind::TypeSpecifier
                | NodeKind::PointerType
                | NodeKind::ArrayType
                | NodeKind::FunctionType
                | NodeKind::InitializerList
        )
    }
}

impl std::str::FromStr for NodeKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "TranslationUnit" => NodeKind::TranslationUnit,
            "FunctionDefinition" => NodeKind::FunctionDefinition,
            "VariableDeclaration" => NodeKind::VariableDeclaration,
            "ParameterDeclaration" => NodeKind::ParameterDeclaration,
            "TypedefDeclaration" => NodeKind::TypedefDeclaration,
            "StructDeclaration" => NodeKind::StructDeclaration,
            "UnionDeclaration" => NodeKind::UnionDeclaration,
            "EnumDeclaration" => NodeKind::EnumDeclaration,
            "Enumerator" => NodeKind::Enumerator,
            "CompoundStatement" => NodeKind::CompoundStatement,
            "IfStatement" => NodeKind::IfStatement,
            "WhileStatement" => NodeKind::WhileStatement,
            "DoWhileStatement" => NodeKind::DoWhileStatement,
            "ForStatement" => NodeKind::ForStatement,
            "SwitchStatement" => NodeKind::SwitchStatement,
            "CaseStatement" => NodeKind::CaseStatement,
            "DefaultStatement" => NodeKind::DefaultStatement,
            "ReturnStatement" => NodeKind::ReturnStatement,
            "BreakStatement" => NodeKind::BreakStatement,
            "ContinueStatement" => NodeKind::ContinueStatement,
            "GotoStatement" => NodeKind::GotoStatement,
            "LabelStatement" => NodeKind::LabelStatement,
            "ExpressionStatement" => NodeKind::ExpressionStatement,
            "NullStatement" => NodeKind::NullStatement,
            "Identifier" => NodeKind::Identifier,
            "IntegerLiteral" => NodeKind::IntegerLiteral,
            "FloatLiteral" => NodeKind::FloatLiteral,
            "StringLiteral" => NodeKind::StringLiteral,
            "CharLiteral" => NodeKind::CharLiteral,
            "BinaryExpr" => NodeKind::BinaryExpr,
            "UnaryExpr" => NodeKind::UnaryExpr,
            "AssignmentExpr" => NodeKind::AssignmentExpr,
            "CallExpr" => NodeKind::CallExpr,
            "MemberExpr" => NodeKind::MemberExpr,
            "IndexExpr" => NodeKind::IndexExpr,
            "CastExpr" => NodeKind::CastExpr,
            "TernaryExpr" => NodeKind::TernaryExpr,
            "SizeofExpr" => NodeKind::SizeofExpr,
            "ParenExpr" => NodeKind::ParenExpr,
            "TypeSpecifier" => NodeKind::TypeSpecifier,
            "PointerType" => NodeKind::PointerType,
            "ArrayType" => NodeKind::ArrayType,
            "FunctionType" => NodeKind::FunctionType,
            "InitializerList" => NodeKind::InitializerList,
            "PreprocessorInclude" => NodeKind::PreprocessorInclude,
            "PreprocessorDefine" => NodeKind::PreprocessorDefine,
            "PreprocessorUndef" => NodeKind::PreprocessorUndef,
            "PreprocessorIf" => NodeKind::PreprocessorIf,
            "PreprocessorIfdef" => NodeKind::PreprocessorIfdef,
            "PreprocessorIfndef" => NodeKind::PreprocessorIfndef,
            "PreprocessorElse" => NodeKind::PreprocessorElse,
            "PreprocessorElif" => NodeKind::PreprocessorElif,
            "PreprocessorEndif" => NodeKind::PreprocessorEndif,
            "PreprocessorPragma" => NodeKind::PreprocessorPragma,
            "PreprocessorLine" => NodeKind::PreprocessorLine,
            "PreprocessorError" => NodeKind::PreprocessorError,
            "PreprocessorWarning" => NodeKind::PreprocessorWarning,
            "ErrorNode" => NodeKind::ErrorNode,
            _ => return Err(format!("Unknown node kind: {}", s)),
        })
    }
}
