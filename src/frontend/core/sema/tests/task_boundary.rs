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

#[test]
fn test_task_boundary_captures_top_level_lambda_value_reports_e4023() {
    // Arrange: an unannotated top-level lambda is a value binding, not a module function declaration.
    let source = r#"
f = () => 0
main: () -> Void = {
    t = spawn { return f() }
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
        "capturing a top-level lambda value must report E4023: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_boundary_captures_top_level_closure_capturing_local_shared_reports_e4023() {
    // Arrange: f captures shared, so capturing f across a spawn must fail closed as Unproven.
    let source = r#"
use std.ownership
shared = ownership.LocalShared.new(7)
f = () => shared
main: () -> Void = {
    t = spawn { return f() }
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
        "capturing a top-level closure value that captured LocalShared must report E4023: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_boundary_module_function_declaration_is_not_captured() {
    // Arrange: an annotated module function declaration is a global symbol, not a task environment value.
    let source = r#"
helper: () -> Int = () => 0
main: () -> Void = {
    t = spawn { return helper() }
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
        "a declared module function is a global symbol and must not be reported as a capture: {task_safe_errors:?}"
    );
}

#[test]
fn test_task_boundary_nested_field_write_captures_outer_struct_reports_e4001() {
    // Arrange: writing a nested field must infer/record the receiver chain root for capture analysis.
    let source = r#"
use std.ownership
Inner: Type = { n: std.ownership.LocalShared(Int) }
Outer: Type = { inner: Inner }
main: () -> Void = {
    mut outer = Outer(Inner(ownership.LocalShared.new(7)))
    task = spawn {
        outer.inner.n = ownership.LocalShared.new(8)
        return
    }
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
                "nested field write must capture outer and report E4001, got: {:?}",
                result.diagnostics
            )
        });
    assert!(
        diagnostic.message.contains("TaskSafe")
            && (diagnostic.message.contains("LocalShared")
                || diagnostic.help.contains("LocalShared")),
        "E4001 must name TaskSafe and the unsafe LocalShared payload: {:?}",
        diagnostic
    );
    assert!(
        diagnostic.span.is_some_and(|span| span.start.line > 0),
        "nested field write capture must carry a source position: {:?}",
        diagnostic
    );
}

#[test]
fn test_task_boundary_nested_spawn_same_binding_reports_single_e4001() {
    // Arrange: the same outer shared binding is referenced by an outer spawn and its nested spawn.
    let source = r#"
use std.ownership
main: () -> Void = {
    shared = ownership.LocalShared.new(7)
    outer_task = spawn {
        first = shared
        inner_task = spawn {
            used = shared
            return
        }
        return
    }
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    let count = result
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code == "E4001")
        .count();
    assert_eq!(
        count, 1,
        "the same captured binding across nested spawns must report exactly one E4001: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_boundary_distinct_bindings_with_same_name_each_report_e4001() {
    // Arrange: two different local bindings both named shared are captured by separate spawns.
    let source = r#"
use std.ownership
first: () -> Void = {
    shared = ownership.LocalShared.new(1)
    task = spawn {
        used = shared
        return
    }
    return
}
second: () -> Void = {
    shared = ownership.LocalShared.new(2)
    task = spawn {
        used = shared
        return
    }
    return
}
main: () -> Void = { first(); second(); return }
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    let count = result
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code == "E4001")
        .count();
    assert_eq!(
        count, 2,
        "different bindings that share a name must each report their own E4001: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_boundary_spawn_unsafe_result_reports_e4001() {
    // Arrange: the task result itself is a LocalShared value escaping the boundary.
    let source = r#"
use std.ownership
main: () -> Void = {
    task = spawn { return ownership.LocalShared.new(7) }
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
                "a spawn result carrying LocalShared must report E4001, got: {:?}",
                result.diagnostics
            )
        });
    assert!(
        diagnostic.message.contains("TaskSafe") && diagnostic.message.contains("LocalShared"),
        "result E4001 must name TaskSafe and LocalShared: {:?}",
        diagnostic
    );
    assert!(
        diagnostic.span.is_some_and(|span| span.start.line > 0),
        "spawn result diagnostic must carry a source position: {:?}",
        diagnostic
    );
}

#[test]
fn test_task_boundary_spawn_aggregate_unsafe_result_reports_e4001() {
    // Arrange: a tuple result containing LocalShared makes the whole task result unsafe.
    let source = r#"
use std.ownership
main: () -> Void = {
    task = spawn { return (1, ownership.LocalShared.new(7)) }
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
                "a tuple spawn result containing LocalShared must report E4001, got: {:?}",
                result.diagnostics
            )
        });
    assert!(
        (diagnostic.message.contains("LocalShared") || diagnostic.help.contains("LocalShared"))
            && diagnostic.message.contains("TaskSafe"),
        "aggregate result E4001 must retain the task-safe constraint and LocalShared payload: {:?}",
        diagnostic
    );
}

#[test]
fn test_task_boundary_spawn_unproven_result_reports_e4023() {
    // Arrange: a closure-typed result has no closed TaskSafe fact and must fail closed.
    let source = r#"
main: () -> Void = {
    task = spawn { return (x: Int) => x }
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
        .find(|diagnostic| diagnostic.code == "E4023")
        .unwrap_or_else(|| {
            panic!(
                "a spawn result with a closure type must report E4023, got: {:?}",
                result.diagnostics
            )
        });
    assert!(
        diagnostic.message.contains("TaskSafe"),
        "result E4023 must name the TaskSafe constraint: {:?}",
        diagnostic
    );
    assert!(
        diagnostic.span.is_some_and(|span| span.start.line > 0),
        "unproven spawn result diagnostic must carry a source position: {:?}",
        diagnostic
    );
}

#[test]
fn test_task_boundary_spawn_atomic_shared_result_is_allowed() {
    // Arrange: AtomicShared(Int) has a closed TaskSafe payload and read-only access fact.
    let source = r#"
use std.ownership
main: () -> Void = {
    task = spawn { return ownership.AtomicShared.new(7) }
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
        "a TaskSafe spawn result must not report E4001/E4023: {task_safe_errors:?}"
    );
}

#[test]
fn test_task_boundary_spawn_void_result_is_allowed() {
    // Arrange: a task body with no returned value produces Void and must not be a TaskSafe violation.
    let source = r#"
main: () -> Void = {
    task = spawn { return }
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
        "a Void task result must not report E4001/E4023: {task_safe_errors:?}"
    );
}

#[test]
fn test_task_boundary_spawn_for_unsafe_result_reports_e4001() {
    // Arrange: the spawn-for result is a List of LocalShared values escaping the task boundary.
    let source = r#"
use std.ownership
main: () -> Void = {
    items = [1, 2]
    tasks = spawn for item in items { ownership.LocalShared.new(item) }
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
                && (diagnostic.message.contains("LocalShared")
                    || diagnostic.help.contains("LocalShared"))),
        "a spawn-for result containing LocalShared must report E4001: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_boundary_self_referential_module_function_is_not_captured() {
    // Arrange: helper is a declared module function even while its own body is being checked.
    let source = r#"
helper: () -> Int = {
    task = spawn { return helper() }
    return 0
}
main: () -> Void = {
    task = spawn { return helper() }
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
        "a declared module function must not become a task capture in its own body: {task_safe_errors:?}"
    );
}
