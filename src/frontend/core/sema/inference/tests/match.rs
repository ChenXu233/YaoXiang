//! 限定变体模式推断测试 — RFC-010b 与模块规范 §2.2。
//!
//! `use path.{Type as Alias}` 与 `use path as alias` 只改变写名，不改变
//! 类型身份；模式限定必须经同一导入面还原后再与 scrutinee 比较。

use crate::frontend::core::lexer::tokenize;
use crate::frontend::core::parser::parse;
use crate::frontend::core::sema::checker::TypeChecker;
use crate::frontend::core::sema::probe::TypeLevelNamespace;
use crate::frontend::core::sema::types::TypeCheckResult;

fn check_source(source: &str) -> TypeCheckResult {
    let tokens = tokenize(source).unwrap_or_else(|error| panic!("探针词法失败: {error:?}"));
    let parsed = parse(&tokens);
    assert!(!parsed.has_errors, "探针解析失败: {:?}", parsed.errors);
    let mut checker = TypeChecker::new("qualified-variant-alias");
    checker.check_module_collect_all(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    )
}

/// 模块规范 §2.2：花括号导入别名 R 与 Result 是同一身份。
#[test]
fn test_qualified_variant_type_alias_matches_result_identity() {
    // Arrange
    let source = "use std.result.{Result as R}\n\
                  use std.string\n\
                  main: () -> Int = {\n\
                  r = string.parse_int(\"42\")\n\
                  return match r { R.ok(v) -> v, R.err(_) -> -1 }\n\
                  }\n";

    // Act
    let result = check_source(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "Result as R 的限定变体应按身份匹配，实际: {:?}",
        result.diagnostics
    );
}

/// 模块规范 §2.2：命名空间别名 res 仍解析到 std.result。
#[test]
fn test_qualified_variant_module_alias_matches_result_identity() {
    // Arrange
    let source = "use std.result as res\n\
                  use std.string\n\
                  main: () -> Int = {\n\
                  r = string.parse_int(\"42\")\n\
                  return match r {\n\
                  res.Result.ok(v) -> v,\n\
                  res.Result.err(_) -> -1,\n\
                  }\n\
                  }\n";

    // Act
    let result = check_source(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "模块别名后的 Result 限定变体应保持可用，实际: {:?}",
        result.diagnostics
    );
}
