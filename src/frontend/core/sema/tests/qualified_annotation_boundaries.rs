//! 限定写名注解的类型名校验与元数边界（SPEC type-system §2.3 / §4.1）。
//!
//! SPEC type-system §2.3：从未声明的名字不是类型身份；写在类型位置的未知名字报未知类型。
//! SPEC type-system §4.1：`GenericType ::= Identifier '(' TypeArgList ')'`，
//! 类型实参逐位参与校验，元数不符报 E1060。
//!
//! 病史门：限定调用路径的 `Call.args` 是 `Expr`，只校验外层头会让实参里的未知类型名与
//! 嵌套元数错误静默通过；纯限定已声明类型又被命名空间错名判定误报 E1003。
//! 两条行为分别由 E1003（未知类型）与 E1060（类型参数数量不匹配）诊断锁定。

use crate::frontend::core::lexer::tokenize;
use crate::frontend::core::parser::parse_with_probe;
use crate::frontend::core::sema::checker::TypeChecker;
use crate::frontend::core::sema::probe::{SemanticProbe, TypeLevelNamespace};
use crate::frontend::core::sema::types::TypeCheckResult;

/// 走真实入口（解析 + 三遍检查）检查一个夹具单元。
fn check_probe_unit(source: &str) -> TypeCheckResult {
    let tokens =
        tokenize(source).unwrap_or_else(|error| panic!("源码必须可词法分析: {error:?}\n{source}"));
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "限定注解边界夹具必须可解析: {:?}\n{source}",
        parsed.errors
    );
    let mut checker = TypeChecker::new("qualified-annotation-boundaries");
    checker.check_module(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    )
}

/// 诊断里是否至少有一条指定码且消息点名指定名字的记录。
fn has_diagnostic(
    result: &TypeCheckResult,
    code: &str,
    needle: &str,
) -> bool {
    result
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.code == code && diagnostic.message.contains(needle))
}

/// 诊断里是否至少有一条指定码的记录（E1060 文案不含类型名）。
fn has_code(
    result: &TypeCheckResult,
    code: &str,
) -> bool {
    result
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.code == code)
}

#[test]
fn test_qualified_call_argument_unknown_type_reports_e1003() {
    // Arrange
    let source = "use std.ownership\nf: (x: std.ownership.LocalShared(Bogus)) -> Int = (x: std.ownership.LocalShared(Bogus)) => 0\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        has_diagnostic(&result, "E1003", "Bogus"),
        "限定调用实参内的未知类型 Bogus 应报 E1003，实际: {:#?}",
        result.diagnostics
    );
}

#[test]
fn test_nested_qualified_call_unknown_head_reports_e1003() {
    // Arrange
    let source = "use std.ownership\nbad: (x: Weak(std.ownership.Bogus(Int))) -> Int = 0\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        has_diagnostic(&result, "E1003", "Bogus"),
        "嵌套在类型实参里的未知限定类型头 std.ownership.Bogus 应报 E1003，实际: {:#?}",
        result.diagnostics
    );
}

#[test]
fn test_nested_qualified_call_extra_type_arguments_reports_e1060() {
    // Arrange
    let source = "use std.ownership\nbad: (x: Weak(std.ownership.LocalShared(Int, String))) -> Int = 0\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        has_code(&result, "E1060"),
        "嵌套限定调用 LocalShared 多给类型实参应报 E1060，实际: {:#?}",
        result.diagnostics
    );
}

#[test]
fn test_expression_nested_qualified_call_unknown_head_reports_e1003() {
    // Arrange
    let source = "use std.ownership\nbad: (x: std.ownership.Weak(std.ownership.Bogus(Int))) -> Int = 0\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        has_diagnostic(&result, "E1003", "Bogus"),
        "限定调用的 Expr 实参内未知类型头 std.ownership.Bogus 应报 E1003，实际: {:#?}",
        result.diagnostics
    );
}

#[test]
fn test_expression_nested_qualified_call_extra_type_arguments_reports_e1060() {
    // Arrange
    let source = "use std.ownership\nbad: (x: std.ownership.Weak(std.ownership.LocalShared(Int, String))) -> Int = 0\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        has_code(&result, "E1060"),
        "限定调用的 Expr 实参内 LocalShared 多给类型实参应报 E1060，实际: {:#?}",
        result.diagnostics
    );
}

#[test]
fn test_expression_nested_qualified_call_missing_type_arguments_reports_e1060() {
    // Arrange
    let source = "use std.ownership\nbad: (x: std.ownership.Weak(std.ownership.LocalShared)) -> Int = 0\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        has_code(&result, "E1060"),
        "限定调用的 Expr 实参内裸路径 LocalShared 缺类型实参应报 E1060，实际: {:#?}",
        result.diagnostics
    );
}

#[test]
fn test_qualified_call_argument_nested_generic_unknown_type_reports_e1003() {
    // Arrange
    let source = "use std.ownership\nbad: (x: std.ownership.LocalShared(List(Bogus))) -> Int = 0\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        has_diagnostic(&result, "E1003", "Bogus"),
        "限定调用实参内 List(Bogus) 的未知类型应报 E1003，实际: {:#?}",
        result.diagnostics
    );
}

#[test]
fn test_qualified_call_accepts_nested_legal_type_arguments() {
    // Arrange
    let source = "use std.ownership\nuse std.json\nHolder: Type = {\n    listed: std.ownership.LocalShared(List(Int)),\n    tuple: std.ownership.LocalShared(Tuple(Int, String)),\n    json: std.ownership.LocalShared(std.json.Json),\n}\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "合法嵌套类型实参 List(Int) / Tuple(Int, String) / std.json.Json 不得被误报诊断（含 E1003/E1060），实际: {:#?}",
        result.diagnostics
    );
}

#[test]
fn test_qualified_declared_non_generic_type_is_accepted() {
    // Arrange
    let source = "use std.json\ntake: (x: std.json.Json) -> Void = (x) => { return }\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        !result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E1003"),
        "已声明非泛型限定类型 std.json.Json 不得被误报 E1003，实际: {:#?}",
        result.diagnostics
    );
}

#[test]
fn test_aliased_qualified_declared_non_generic_type_is_accepted() {
    // Arrange
    let source = "use std.json as j\ntake: (x: j.Json) -> Void = (x) => { return }\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        !result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E1003"),
        "别名限定已声明非泛型类型 j.Json 不得被误报 E1003，实际: {:#?}",
        result.diagnostics
    );
}

#[test]
fn test_qualified_bare_native_type_missing_arguments_still_reports_e1060() {
    // Arrange
    let source = "use std.ownership\nbad: (x: std.ownership.LocalShared) -> Int = 0\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        has_code(&result, "E1060"),
        "原生限定类型省略实参的既有 E1060 分支不得被 resolves_type_name 吞掉，实际: {:#?}",
        result.diagnostics
    );
}

#[test]
fn test_qualified_unknown_type_name_still_reports_e1003() {
    // Arrange
    let source = "use std.ownership\nbad: (x: std.ownership.LocalShred) -> Int = 0\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        has_diagnostic(&result, "E1003", "LocalShred"),
        "限定命名空间下的错名 std.ownership.LocalShred 仍应报 E1003，实际: {:#?}",
        result.diagnostics
    );
}

#[test]
fn test_legacy_weak_qualified_type_still_reports_e1003() {
    // Arrange
    let source =
        "use std.weak\nbad: (x: std.weak.Weak) -> Int = 0\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        has_diagnostic(&result, "E1003", "Weak"),
        "旧 std.weak.Weak 没有限定类型身份，仍应报 E1003，实际: {:#?}",
        result.diagnostics
    );
}
