//! 原生共享所有权类型的模块命名空间解析（RFC-009 §3.2/§3.3、RFC-011 §生命周期契约）。
//!
//! `std.ownership` 的值宇宙导出用 `LocalShared.new` / `AtomicShared.new` 这类
//! 点式原生名登记。模块别名访问必须按类型名分组后再查方法，不能把整条点式
//! 导出名当成一个不可分字段；叶子方法保留真实 native 签名供调用点推断。

use crate::frontend::core::lexer::tokenize;
use crate::frontend::core::parser::parse_with_probe;
use crate::frontend::core::sema::checker::TypeChecker;
use crate::frontend::core::sema::probe::{SemanticProbe, TypeLevelNamespace};
use crate::frontend::core::sema::types::TypeCheckResult;

fn check_probe_unit(source: &str) -> TypeCheckResult {
    let tokens =
        tokenize(source).unwrap_or_else(|error| panic!("源码必须可词法分析: {error:?}\n{source}"));
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "共享所有权类型命名空间夹具必须可解析: {:?}\n{source}",
        parsed.errors
    );
    let mut checker = TypeChecker::new("ownership-namespace-probe");
    checker.check_module(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    )
}

#[test]
fn test_std_ownership_namespace_exposes_type_grouped_native_constructors() {
    // Arrange: 两个类型构造器都借模块别名的点式原生名调用，旧实现会把 LocalShared.new 当整字段而报 E1043。
    let source = "use std.ownership\nmain: () -> Void = { local = ownership.LocalShared.new(1); atomic = ownership.AtomicShared.new(2); return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "std.ownership 应按 LocalShared/AtomicShared 命名空间暴露原生构造器: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_std_grouped_import_preserves_shared_type_namespaces() {
    // Arrange: 分组导入走表达式推断的模块字段构造路径，与整模块导入必须同形。
    let source = "use std.{ownership}\nmain: () -> Void = { weakFactory = ownership.Weak.upgrade; return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "分组导入 std.ownership 后应可读取 Weak 命名空间的原生成员: {:?}",
        result.diagnostics
    );
}
