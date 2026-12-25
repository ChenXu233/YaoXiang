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
use crate::frontend::core::types::MonoType;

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

#[test]
fn test_native_weak_identity_separates_ownership_from_legacy_weak() {
    // Arrange: ownership downgrade and legacy std.weak.new both spell their result "Weak" in source-facing signatures.
    let mut checker = TypeChecker::new("native-weak-identity-probe");
    let ownership = checker
        .env()
        .get_native_signature("std.ownership.LocalShared.downgrade")
        .cloned()
        .expect("ownership downgrade signature must be registered");
    let legacy = checker
        .env()
        .get_native_signature("std.weak.new")
        .cloned()
        .expect("legacy weak constructor signature must be registered");

    // Act
    let result_type = |signature: &MonoType| match signature {
        MonoType::Fn { return_type, .. } => (**return_type).clone(),
        other => panic!("native Weak operation must be a function: {other:?}"),
    };
    let ownership_weak = result_type(&ownership);
    let legacy_weak = result_type(&legacy);

    // Assert
    let MonoType::Generic { name, args } = &ownership_weak else {
        panic!("ownership downgrade must return generic Weak: {ownership_weak:?}");
    };
    assert_eq!(
        name.module(),
        "std.ownership",
        "ownership Weak must carry its defining module identity"
    );
    assert_eq!(
        name.bare(),
        "Weak",
        "qualified ownership Weak keeps its declared bare name"
    );
    assert!(
        matches!(args.as_slice(), [MonoType::Generic { name, .. }] if name.module() == "std.ownership" && name.bare() == "LocalShared"),
        "ownership Weak's strong source argument must also carry std.ownership identity: {args:?}"
    );
    let MonoType::Generic {
        name: legacy_name, ..
    } = &legacy_weak
    else {
        panic!("legacy weak constructor must still return generic Weak: {legacy_weak:?}");
    };
    assert!(
        legacy_name.module().is_empty() && legacy_name.bare() == "Weak",
        "legacy std.weak.Weak must remain the independent flat type, got {}",
        legacy_name.project()
    );
}

#[test]
fn test_qualified_shared_annotations_accept_matching_module_identity() {
    // Arrange: return, local, and nested type annotations use canonical module-qualified spelling while values come from alias calls.
    let source = "use std.ownership\nmake: () -> std.ownership.LocalShared(Int) = () => { return ownership.LocalShared.new(5) }\nmain: () -> Void = { held: std.ownership.LocalShared(Int) = make(); weak: std.ownership.Weak(std.ownership.LocalShared(Int)) = ownership.LocalShared.downgrade(held); return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "canonical std.ownership.LocalShared(Int) annotations must typecheck against native results: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_qualified_shared_annotation_rejects_different_module_type() {
    // Arrange: a qualified annotation must be enforced, not silently treated as an opaque proof expression.
    let source = "use std.ownership\nmain: () -> Void = { held: std.ownership.AtomicShared(Int) = ownership.LocalShared.new(5); return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E1002"),
        "binding LocalShared to a different qualified shared type must report E1002: {:?}",
        result.diagnostics
    );
}
