//! 任务边界捕获的 TaskSafe 失败关闭 — RFC-011 §跨任务能力 TaskSafe、
//! RFC-024 §2.1 类型化捕获环境，以及
//! docs/src/dev/design/shared-ownership-and-structured-concurrency.md §7。

use super::rfc011a::check_source_with_checker;

#[test]
fn test_task_boundary_capture_local_shared_reports_e4001() {
    // Arrange: the spawn body reads an outer LocalShared binding.
    let source = r#"
use std.ownership
main: () -> Void = {
    shared = ownership.LocalShared.new(7)
    result = spawn { return shared }
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    let diagnostic = result
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "E4001")
        .unwrap_or_else(|| {
            panic!(
                "capturing LocalShared across spawn must report E4001, got: {:?}",
                result.diagnostics
            )
        });
    assert!(
        diagnostic.message.contains("TaskSafe") && diagnostic.message.contains("LocalShared"),
        "E4001 must name the captured type and TaskSafe constraint: {:?}",
        diagnostic
    );
    assert!(
        diagnostic.help.contains("shared") || diagnostic.help.contains("capture"),
        "E4001 help must locate the captured binding: {:?}",
        diagnostic
    );
    assert!(
        diagnostic.span.is_some_and(|span| span.start.line > 0),
        "capture diagnostic must carry a source position: {:?}",
        diagnostic
    );
}

#[test]
fn test_task_boundary_capture_tuple_with_local_shared_reports_e4001() {
    // Arrange: a tuple containing LocalShared is captured as one task environment field.
    let source = r#"
use std.ownership
main: () -> Void = {
    payload = (1, ownership.LocalShared.new(7))
    result = spawn { return payload }
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    let diagnostic = result
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "E4001")
        .unwrap_or_else(|| {
            panic!(
                "capturing a tuple containing LocalShared must report E4001, got: {:?}",
                result.diagnostics
            )
        });
    assert!(
        diagnostic.help.contains("$[1]") && diagnostic.help.contains("LocalShared"),
        "E4001 must include the tuple element path and type: {:?}",
        diagnostic
    );
}

#[test]
fn test_task_boundary_capture_struct_with_local_shared_reports_e4001() {
    // Arrange: a struct field contains LocalShared and the struct binding is captured.
    let source = r#"
use std.ownership
Holder: Type = { value: std.ownership.LocalShared(Int), tag: Int }
main: () -> Void = {
    bundle = Holder(ownership.LocalShared.new(7), 1)
    result = spawn { return bundle }
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    let diagnostic = result
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "E4001")
        .unwrap_or_else(|| {
            panic!(
                "capturing a struct with a LocalShared field must report E4001, got: {:?}",
                result.diagnostics
            )
        });
    assert!(
        diagnostic.help.contains("value") || diagnostic.help.contains("LocalShared"),
        "E4001 must include the struct field path and offending type: {:?}",
        diagnostic
    );
}

#[test]
fn test_task_boundary_capture_local_weak_reports_e4001() {
    // Arrange: a local Weak handle points at LocalShared and is captured.
    let source = r#"
use std.ownership
main: () -> Void = {
    holder = ownership.LocalShared.new(7)
    weak = ownership.LocalShared.downgrade(holder)
    result = spawn { return weak }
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
            .any(|diagnostic| diagnostic.code == "E4001"
                && diagnostic.message.contains("TaskSafe")
                && diagnostic.message.contains("Weak")),
        "capturing local Weak must report E4001 with its type: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_boundary_capture_atomic_shared_int_is_allowed() {
    // Arrange: AtomicShared(Int) has both a TaskSafe payload and read-only access.
    let source = r#"
use std.ownership
main: () -> Void = {
    shared = ownership.AtomicShared.new(7)
    result = spawn { return shared }
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "AtomicShared(Int) capture must pass TaskSafe: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_boundary_internal_local_shared_binding_is_not_captured() {
    // Arrange: an unrelated outer LocalShared is not referenced; the task builds its own.
    let source = r#"
use std.ownership
main: () -> Void = {
    unrelated = ownership.LocalShared.new(1)
    result = spawn {
        local = ownership.LocalShared.new(2)
        return 0
    }
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "task-local and unreferenced outer LocalShared bindings must not be captures: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_boundary_shadowing_parameter_hides_outer_local_shared() {
    // Arrange: the lambda parameter x shadows the outer LocalShared binding x.
    let source = r#"
use std.ownership
main: () -> Void = {
    x = ownership.LocalShared.new(1)
    result = spawn {
        f: (x: Int) -> Int = (x) => x
        return f(2)
    }
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "a shadowed outer LocalShared must not be counted as a task capture: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_boundary_capture_closure_environment_reports_e4023() {
    // Arrange: a task captures a local function value with no closed capture-environment fact.
    let source = r#"
use std.ownership
main: () -> Void = {
    f: (value: Int) -> Int = (value) => value
    result = spawn { return f(1) }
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
            .any(|diagnostic| diagnostic.code == "E4023"
                && diagnostic.message.contains("TaskSafe")),
        "a closure-typed capture without environment facts must report E4023: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_boundary_mutating_outer_local_shared_reports_e4001() {
    // Arrange: the spawn body only writes an outer mutable LocalShared binding.
    let source = r#"
use std.ownership
main: () -> Void = {
    mut shared = ownership.LocalShared.new(7)
    result = spawn {
        shared = ownership.LocalShared.new(8)
        return
    }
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
            .any(|diagnostic| diagnostic.code == "E4001"
                && diagnostic.message.contains("TaskSafe")
                && diagnostic.message.contains("LocalShared")),
        "writing an outer LocalShared binding from a task must report E4001: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_boundary_spawn_for_capture_reports_e4001() {
    // Arrange: a spawn-for task body reads an outer LocalShared binding.
    let source = r#"
use std.ownership
main: () -> Void = {
    shared = ownership.LocalShared.new(7)
    items = [1, 2]
    result = spawn for item in items {
        shared
    }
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
            .any(|diagnostic| diagnostic.code == "E4001"
                && diagnostic.message.contains("TaskSafe")
                && diagnostic.message.contains("LocalShared")),
        "a spawn-for body capturing LocalShared must report E4001: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_boundary_spawn_for_internal_binding_and_iterable_are_not_captured() {
    // Arrange: the parent-side iterable and task-local binding are not task captures.
    let source = r#"
use std.ownership
main: () -> Void = {
    items = [1, 2]
    result = spawn for item in items {
        local = ownership.LocalShared.new(item)
        0
    }
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "spawn-for iterable and task-local LocalShared bindings must not be captures: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_boundary_spawn_for_capture_atomic_shared_int_is_allowed() {
    // Arrange: AtomicShared(Int) captured by every spawn-for task remains TaskSafe.
    let source = r#"
use std.ownership
main: () -> Void = {
    shared = ownership.AtomicShared.new(7)
    items = [1, 2]
    result = spawn for item in items {
        shared
    }
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "spawn-for capturing AtomicShared(Int) must satisfy TaskSafe: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_boundary_capture_list_with_local_shared_reports_e4001() {
    // Arrange: a builtin Vec payload containing LocalShared makes the whole captured container unsafe.
    let source = r#"
use std.ownership
main: () -> Void = {
    items = [ownership.LocalShared.new(7)]
    result = spawn { return items[0] }
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    let diagnostic = result
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "E4001")
        .unwrap_or_else(|| {
            panic!(
                "capturing Vec(LocalShared(Int)) must report E4001, got: {:?}",
                result.diagnostics
            )
        });
    assert!(
        diagnostic.help.contains("LocalShared") && diagnostic.help.contains("items"),
        "container rejection must retain the captured binding and unsafe payload: {:?}",
        diagnostic
    );
}

#[test]
fn test_task_boundary_capture_builtin_safe_containers_are_allowed() {
    // Arrange: List/Dict payloads of primitives are recursively TaskSafe at the task boundary.
    let source = r#"
main: () -> Void = {
    items = [1, 2, 3]
    entries = { "a": 10, "b": 20 }
    result = spawn { return items[1] + entries["a"] }
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    let task_safe_errors: Vec<_> = result
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code == "E4001" || diagnostic.code == "E4023")
        .collect();
    assert!(
        task_safe_errors.is_empty(),
        "capturing primitive Vec and Dict payloads must not report TaskSafe errors: {task_safe_errors:?}"
    );
}
