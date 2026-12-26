//! 方法/关联函数泛型 TaskSafe bounds — RFC-011 §跨任务能力 TaskSafe。
//!
//! 方法绑定 `Type.method: (T: TaskSafe) -> ((self: ..., x: T) -> T)` 同样携带
//! 声明期参数约束；调用点须按声明方法候选判定 Unsafe/Unproven/Safe。

use super::rfc011a::check_source_with_checker;
use crate::frontend::core::lexer::tokenize;
use crate::frontend::core::parser::parse_with_probe;
use crate::frontend::core::sema::checker::TypeChecker;
use crate::frontend::core::sema::probe::{SemanticProbe, TypeLevelNamespace};
use crate::frontend::core::sema::TypeCheckResult;
use crate::frontend::module::orchestrator;

const METHOD_LIB_SOURCE: &str = r#"
Holder: Type = { v: Int }
Holder.id: (T: TaskSafe) -> ((self: &Holder, x: T) -> T) = (self, x) => x
Temp: Type = { v: Int }
Temp.id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
"#;

fn check_entry_with_method_lib(source: &str) -> TypeCheckResult {
    let entry_tokens = tokenize(source).expect("entry source must tokenize");
    let entry = parse_with_probe(&entry_tokens, &SemanticProbe);
    assert!(
        !entry.has_errors,
        "entry source must parse: {:?}",
        entry.errors
    );
    let lib_tokens = tokenize(METHOD_LIB_SOURCE).expect("method lib source must tokenize");
    let lib = parse_with_probe(&lib_tokens, &SemanticProbe);
    assert!(
        !lib.has_errors,
        "method lib source must parse: {:?}",
        lib.errors
    );
    let lib_info = orchestrator::extract_module_info(
        "lib",
        &lib.module,
        &TypeLevelNamespace::scan_one(&lib.module),
    );
    let mut checker = TypeChecker::new("entry");
    let mut registry = checker.env().module_registry.clone();
    registry.register(lib_info);
    checker.env().module_registry = registry.clone();
    checker.env().unit_key = "entry".to_string();
    checker.env().qualify_methods = true;
    checker
        .env()
        .method_bindings
        .extend(registry.all_method_bindings());
    checker
        .env()
        .inject_method_overloads(registry.injectable_method_overloads("entry"));
    checker.check_module_collect_all(&entry.module, &TypeLevelNamespace::scan_one(&entry.module))
}

#[test]
fn test_task_safe_generic_method_rejects_local_shared() {
    // Arrange: Holder.id has method-level generic TaskSafe bound and self receiver.
    let source = r#"
use std.ownership
Holder: Type = { v: Int }
Holder.id: (T: TaskSafe) -> ((self: &Holder, x: T) -> T) = (self, x) => x
main: () -> Void = {
    h = Holder(1)
    y = h.id(ownership.LocalShared.new(7))
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4001" && d.message.contains("TaskSafe")),
        "generic method Holder.id must report E4001 for LocalShared: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_method_accepts_int() {
    // Arrange: Holder.id inferred at Int satisfies method generic T: TaskSafe.
    let source = r#"
Holder: Type = { v: Int }
Holder.id: (T: TaskSafe) -> ((self: &Holder, x: T) -> T) = (self, x) => x
main: () -> Void = {
    h = Holder(1)
    y = h.id(7)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "generic method Holder.id(Int) must pass TaskSafe check: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_generic_method_rejects_local_shared() {
    // Arrange: imported lib.Holder.id carries T: TaskSafe bounds through method_overloads.
    let source = r#"
use lib.{Holder}
use std.ownership
main: () -> Void = {
    h = Holder(1)
    y = h.id(ownership.LocalShared.new(7))
    return
}
main()
"#;

    // Act
    let result = check_entry_with_method_lib(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4001" && d.message.contains("TaskSafe")),
        "imported generic method Holder.id must report E4001 for LocalShared: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_generic_method_accepts_int() {
    // Arrange: imported lib.Holder.id inferred at Int satisfies TaskSafe bound.
    let source = r#"
use lib.{Holder}
main: () -> Void = {
    h = Holder(1)
    y = h.id(7)
    return
}
main()
"#;

    // Act
    let result = check_entry_with_method_lib(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "imported generic method Holder.id(Int) must pass TaskSafe check: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_associated_function_generic_rejects_local_shared() {
    // Arrange: type-space receiver Temp with receiverless generic T: TaskSafe.
    let source = r#"
use std.ownership
Temp: Type = { v: Int }
Temp.id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
main: () -> Void = {
    y = Temp.id(ownership.LocalShared.new(7))
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4001" && d.message.contains("TaskSafe")),
        "receiverless associated generic Temp.id must report E4001: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_associated_function_generic_accepts_int() {
    // Arrange: Temp.id inferred at Int satisfies the declared TaskSafe bound.
    let source = r#"
Temp: Type = { v: Int }
Temp.id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
main: () -> Void = {
    y = Temp.id(7)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "receiverless associated generic Temp.id(Int) must pass: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_associated_generic_rejects_local_shared() {
    // Arrange: imported lib.Temp.id receiverless generic with T: TaskSafe.
    let source = r#"
use lib.{Temp}
use std.ownership
main: () -> Void = {
    y = Temp.id(ownership.LocalShared.new(7))
    return
}
main()
"#;

    // Act
    let result = check_entry_with_method_lib(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4001" && d.message.contains("TaskSafe")),
        "imported receiverless generic Temp.id must report E4001: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_associated_generic_accepts_int() {
    // Arrange: imported lib.Temp.id inferred at Int satisfies TaskSafe bound.
    let source = r#"
use lib.{Temp}
main: () -> Void = {
    y = Temp.id(7)
    return
}
main()
"#;

    // Act
    let result = check_entry_with_method_lib(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "imported receiverless generic Temp.id(Int) must pass: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_associated_non_generic_function_not_checked() {
    // Arrange: non-generic associated function carries no TaskSafe bound.
    let source = r#"
Temp: Type = { v: Int }
Temp.plain: (x: Int) -> Int = (x) => x
main: () -> Void = {
    y = Temp.plain(7)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "non-generic associated function must not trigger TaskSafe validation: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_associated_local_shadow_does_not_inherit_generic_bounds() {
    // Arrange: local value Temp of Other shadows the Temp type-space generic method.
    let source = r#"
Other: Type = { v: Int }
Other.id: (self: &Other, x: Int) -> Int = (self, x) => x
Temp: Type = { v: Int }
Temp.id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
main: () -> Void = {
    Temp = Other(1)
    y = Temp.id(7)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        !result
            .diagnostics
            .iter()
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023")),
        "shadowing type name Temp with a value must not load Temp.id generic bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_associated_unproven_generic_argument_reports_e4023() {
    // Arrange: unconstrained generic caller forwards its unresolved U to Temp.id.
    let source = r#"
Temp: Type = { v: Int }
Temp.id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
forward: (U: Type) -> ((x: U) -> U) = (x) => Temp.id(x)
main: () -> Void = {
    y = forward(7)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4023" && d.message.contains("TaskSafe")),
        "associated Temp.id called with unresolved U must report E4023: {:?}",
        result.diagnostics
    );
}
