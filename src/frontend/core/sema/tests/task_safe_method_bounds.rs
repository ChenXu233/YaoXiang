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

#[test]
fn test_task_safe_generic_method_explicit_int_accepts() {
    // Arrange: explicit type application supplies Int for Holder.id's T.
    let source = r#"
Holder: Type = { v: Int }
Holder.id: (T: TaskSafe) -> ((self: &Holder, x: T) -> T) = (self, x) => x
main: () -> Void = {
    h = Holder(1)
    y = h.id(Int)(7)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "explicit generic method h.id(Int)(7) must pass TaskSafe: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_method_explicit_local_shared_rejects() {
    // Arrange: explicit type application supplies unsafe SharedAlias for T.
    let source = r#"
use std.ownership
Holder: Type = { v: Int }
Holder.id: (T: TaskSafe) -> ((self: &Holder, x: T) -> T) = (self, x) => x
SharedAlias: Type = ownership.LocalShared(Int)
main: () -> Void = {
    h = Holder(1)
    shared = ownership.LocalShared.new(7)
    y = h.id(SharedAlias)(shared)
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
        "explicit generic method h.id(SharedAlias)(shared) must report E4001: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_associated_explicit_int_accepts() {
    // Arrange: explicit type application supplies Int for Temp.id's T.
    let source = r#"
Temp: Type = { v: Int }
Temp.id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
main: () -> Void = {
    y = Temp.id(Int)(7)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "explicit associated Temp.id(Int)(7) must pass TaskSafe: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_associated_explicit_local_shared_rejects() {
    // Arrange: explicit type application supplies unsafe SharedAlias for T.
    let source = r#"
use std.ownership
Temp: Type = { v: Int }
Temp.id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
SharedAlias: Type = ownership.LocalShared(Int)
main: () -> Void = {
    shared = ownership.LocalShared.new(7)
    y = Temp.id(SharedAlias)(shared)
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
        "explicit associated Temp.id(SharedAlias)(shared) must report E4001: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_method_multi_explicit_unsafe_second_rejects() {
    // Arrange: two generic params (A unconstrained, B TaskSafe), explicit Int/SharedAlias.
    let source = r#"
use std.ownership
Multi: Type = { v: Int }
Multi.pick: (A: Type, B: TaskSafe) -> ((self: &Multi, a: A, b: B) -> B) = (self, a, b) => b
SharedAlias: Type = ownership.LocalShared(Int)
main: () -> Void = {
    m = Multi(1)
    shared = ownership.LocalShared.new(7)
    y = m.pick(Int, SharedAlias)(7, shared)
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
        "multi-generic method explicit unsafe second arg must report E4001: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_method_multi_explicit_safe_accepts() {
    // Arrange: two generic params with explicit Int/Int satisfy TaskSafe.
    let source = r#"
Multi: Type = { v: Int }
Multi.pick: (A: Type, B: TaskSafe) -> ((self: &Multi, a: A, b: B) -> B) = (self, a, b) => b
main: () -> Void = {
    m = Multi(1)
    y = m.pick(Int, Int)(7, 9)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "multi-generic method explicit Int/Int must pass TaskSafe: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_method_multi_explicit_partial_missing_task_safe_reports_e4023() {
    // Arrange: only first unconstrained A is explicit; TaskSafe B stays missing.
    let source = r#"
Multi: Type = { v: Int }
Multi.pick: (A: Type, B: TaskSafe) -> ((self: &Multi, a: A, b: B) -> B) = (self, a, b) => b
main: () -> Void = {
    m = Multi(1)
    y = m.pick(Int)(7, 7)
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
        "partial explicit type args missing TaskSafe B must report E4023: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_method_multi_explicit_order_unsafe_first_rejects() {
    // Arrange: TaskSafe is the first generic parameter; SharedAlias is bound to it.
    let source = r#"
use std.ownership
Ordered: Type = { v: Int }
Ordered.pick: (T: TaskSafe, U: Type) -> ((self: &Ordered, t: T, u: U) -> U) = (self, t, u) => u
SharedAlias: Type = ownership.LocalShared(Int)
main: () -> Void = {
    o = Ordered(1)
    shared = ownership.LocalShared.new(7)
    y = o.pick(SharedAlias, Int)(shared, 7)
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
        "TaskSafe first generic parameter bound to SharedAlias must report E4001: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_method_multi_explicit_order_safe_first_accepts() {
    // Arrange: TaskSafe first gets Int; unconstrained U gets unsafe SharedAlias.
    let source = r#"
use std.ownership
Ordered: Type = { v: Int }
Ordered.pick: (T: TaskSafe, U: Type) -> ((self: &Ordered, t: T, u: U) -> U) = (self, t, u) => u
SharedAlias: Type = ownership.LocalShared(Int)
main: () -> Void = {
    o = Ordered(1)
    shared = ownership.LocalShared.new(7)
    y = o.pick(Int, SharedAlias)(7, shared)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "TaskSafe first Int must pass while unconstrained U may be SharedAlias: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_associated_explicit_unproven_type_param_reports_e4023() {
    // Arrange: explicit T is the caller's unconstrained lexical type parameter U.
    let source = r#"
Temp: Type = { v: Int }
Temp.id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
forward: (U: Type) -> ((x: U) -> U) = (x) => Temp.id(U)(x)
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
        "explicit associated Temp.id(U) with unconstrained U must report E4023: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_method_explicit_missing_unused_task_safe_param_reports_e4023() {
    // Arrange: B: TaskSafe is declared but absent from the value signature.
    let source = r#"
Multi: Type = { v: Int }
Multi.keep: (A: Type, B: TaskSafe) -> ((self: &Multi, a: A) -> A) = (self, a) => a
main: () -> Void = {
    m = Multi(1)
    y = m.keep(Int)(7)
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
        "unused TaskSafe B absent from candidate signature must report E4023: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_generic_method_explicit_int_accepts() {
    // Arrange: imported lib.Holder.id with explicit Int type argument.
    let source = r#"
use lib.{Holder}
main: () -> Void = {
    h = Holder(1)
    y = h.id(Int)(7)
    return
}
main()
"#;

    // Act
    let result = check_entry_with_method_lib(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "imported generic method explicit Int must pass: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_generic_method_explicit_local_shared_rejects() {
    // Arrange: imported lib.Holder.id with explicit unsafe SharedAlias.
    let source = r#"
use lib.{Holder}
use std.ownership
SharedAlias: Type = ownership.LocalShared(Int)
main: () -> Void = {
    h = Holder(1)
    shared = ownership.LocalShared.new(7)
    y = h.id(SharedAlias)(shared)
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
        "imported generic method explicit SharedAlias must report E4001: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_associated_explicit_int_accepts() {
    // Arrange: imported lib.Temp.id receiverless with explicit Int type argument.
    let source = r#"
use lib.{Temp}
main: () -> Void = {
    y = Temp.id(Int)(7)
    return
}
main()
"#;

    // Act
    let result = check_entry_with_method_lib(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "imported associated explicit Int must pass: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_associated_explicit_local_shared_rejects() {
    // Arrange: imported lib.Temp.id receiverless with explicit unsafe SharedAlias.
    let source = r#"
use lib.{Temp}
use std.ownership
SharedAlias: Type = ownership.LocalShared(Int)
main: () -> Void = {
    shared = ownership.LocalShared.new(7)
    y = Temp.id(SharedAlias)(shared)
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
        "imported associated explicit SharedAlias must report E4001: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_method_unused_leading_generic_explicit_unsafe_second_rejects() {
    // Arrange: A is unconstrained and absent from the signature; B: TaskSafe is used.
    let source = r#"
use std.ownership
Multi: Type = { v: Int }
Multi.keep: (A: Type, B: TaskSafe) -> ((self: &Multi, b: B) -> B) = (self, b) => b
SharedAlias: Type = ownership.LocalShared(Int)
main: () -> Void = {
    m = Multi(1)
    shared = ownership.LocalShared.new(7)
    y = m.keep(Int, SharedAlias)(shared)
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
        "unused A must not shift explicit B=SharedAlias off the TaskSafe bound: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_method_unused_leading_generic_explicit_safe_accepts() {
    // Arrange: explicit (Int, Int) supplies Int for B despite unused A.
    let source = r#"
Multi: Type = { v: Int }
Multi.keep: (A: Type, B: TaskSafe) -> ((self: &Multi, b: B) -> B) = (self, b) => b
main: () -> Void = {
    m = Multi(1)
    y = m.keep(Int, Int)(7)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "unused A with explicit Int for B must satisfy TaskSafe: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_method_unused_leading_partial_missing_task_safe_reports_e4023() {
    // Arrange: only unconstrained unused A=Int is explicit; B: TaskSafe is missing.
    let source = r#"
Multi: Type = { v: Int }
Multi.keep: (A: Type, B: TaskSafe) -> ((self: &Multi, b: B) -> B) = (self, b) => b
main: () -> Void = {
    m = Multi(1)
    y = m.keep(Int)(7)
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
        "partial explicit with missing TaskSafe B must report E4023: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_method_unused_leading_partial_unconstrained_unsafe_missing_reports_e4023() {
    // Arrange: explicit SharedAlias targets unconstrained A; TaskSafe B is missing.
    let source = r#"
use std.ownership
Multi: Type = { v: Int }
Multi.keep: (A: Type, B: TaskSafe) -> ((self: &Multi, b: B) -> B) = (self, b) => b
SharedAlias: Type = ownership.LocalShared(Int)
main: () -> Void = {
    m = Multi(1)
    shared = ownership.LocalShared.new(7)
    y = m.keep(SharedAlias)(shared)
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
            .any(|d| d.code == "E4023" && d.message.contains("TaskSafe"))
            && !result.diagnostics.iter().any(|d| d.code == "E4001"),
        "SharedAlias on unconstrained A must not satisfy missing TaskSafe B: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_associated_unused_leading_generic_explicit_unsafe_rejects() {
    // Arrange: receiverless association with unused A and explicit B=SharedAlias.
    let source = r#"
use std.ownership
Temp: Type = { v: Int }
Temp.keep: (A: Type, B: TaskSafe) -> ((b: B) -> B) = (b) => b
SharedAlias: Type = ownership.LocalShared(Int)
main: () -> Void = {
    shared = ownership.LocalShared.new(7)
    y = Temp.keep(Int, SharedAlias)(shared)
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
        "associated unused A must bind explicit B=SharedAlias to TaskSafe: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_associated_unused_leading_generic_explicit_safe_accepts() {
    // Arrange: receiverless association explicit (Int, Int) satisfies TaskSafe B.
    let source = r#"
Temp: Type = { v: Int }
Temp.keep: (A: Type, B: TaskSafe) -> ((b: B) -> B) = (b) => b
main: () -> Void = {
    y = Temp.keep(Int, Int)(7)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "associated explicit Int for B must pass TaskSafe: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_associated_unused_leading_partial_missing_reports_e4023() {
    // Arrange: receiverless association supplies only unused A; B: TaskSafe missing.
    let source = r#"
Temp: Type = { v: Int }
Temp.keep: (A: Type, B: TaskSafe) -> ((b: B) -> B) = (b) => b
main: () -> Void = {
    y = Temp.keep(Int)(7)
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
        "associated partial explicit missing TaskSafe B must report E4023: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_method_type_value_argument_does_not_supply_phantom_type_param() {
    // Arrange: T: TaskSafe is phantom; ty: Type is a value parameter receiving Int.
    let source = r#"
Holder: Type = { v: Int }
Holder.log: (T: TaskSafe) -> ((self: &Holder, ty: Type) -> Int) = (self, ty) => 1
main: () -> Void = {
    h = Holder(1)
    y = h.log(Int)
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
        "runtime Type value argument must not prove phantom T: TaskSafe: {:?}",
        result.diagnostics
    );
}
