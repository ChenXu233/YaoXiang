//! RFC-011 §2.4「跨任务能力 TaskSafe」：应用约束必须消费声明绑定和闭包实际捕获，不能把证据缺失当成功。

use super::rfc011a::check_source_with_checker;
use crate::frontend::core::sema::TypeCheckResult;

fn assert_rejected(
    source: &str,
    result: &TypeCheckResult,
    code: &str,
    location: &str,
) {
    let code_span = result
        .diagnostics
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.code.as_str(),
                diagnostic
                    .span
                    .map(|span| &source[span.start.offset..span.end.offset]),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        code_span,
        vec![(code, Some(location))],
        "unexpected TaskSafe diagnostics for {source}: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_spawn_local_capture() {
    // Arrange
    let source = "use std.ownership\nmain: () -> Void = { x = ownership.LocalShared.new(7); y = spawn { x }; return }\nmain()";

    // Act
    let (result, _) = check_source_with_checker(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4001" && d.span.is_some()),
        "the actual captured payload is local-only: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_spawn_atomic_capture() {
    // Arrange
    let source = "use std.ownership\nmain: () -> Void = { x = ownership.AtomicShared.new(7); y = spawn { x }; return }\nmain()";

    // Act
    let (result, _) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "an atomic read-only payload must remain available: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_spawn_loop_capture() {
    // Arrange
    let source = "use std.ownership\nmain: () -> Void = { x = ownership.LocalShared.new(7); y = spawn for i in [1, 2] { x }; return }\nmain()";

    // Act
    let (result, _) = check_source_with_checker(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4001" && d.span.is_some()),
        "the actual captured payload is local-only: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_spawn_loop_capture_payload() {
    // Arrange
    let source = "use std.ownership\nmain: () -> Void = { x = ownership.LocalShared.new(7); y = spawn for item in [x] { item }; return }\nmain()";

    // Act
    let (result, _) = check_source_with_checker(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4001" && d.span.is_some()),
        "the actual captured payload is local-only: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_spawn_rejects_captured_unproved_parameter() {
    // Arrange
    let source = "probe: (V: Type) -> ((x: V) -> Void) = (x) => { y = spawn { x }; return }";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert_rejected(source, &result, "E4023", "x");
}

#[test]
fn test_task_safe_spawn_isolated_containers_check_their_payloads() {
    // Arrange
    let source = "use std.ownership\nmain: () -> Void = { x = ownership.LocalShared.new(1); xs = [x]; worker = spawn { xs }; return }\nmain()";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert_rejected(source, &result, "E4001", "xs");
}

#[test]
fn test_task_safe_isolated_container_does_not_prove_shared_read_access() {
    // Arrange
    let source = "use std.ownership\nmain: () -> Void = { x = ownership.AtomicShared.new([1, 2]); worker = spawn { x }; return }\nmain()";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert_rejected(source, &result, "E4023", "x");
}

#[test]
fn test_task_safe_rejects_borrow_in_annotation() {
    // Arrange
    let source = "Wrap: (T: TaskSafe) -> Type = { value: T }\nuse_it: (arg: Wrap(&Int)) -> Void = { return }\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert_rejected(source, &result, "E4023", "Wrap");
}

#[test]
fn test_task_safe_rejects_borrow_in_definition() {
    // Arrange
    let source =
        "Wrap: (T: TaskSafe) -> Type = { value: T }\nWrapped: Type = { item: Wrap(&Int) }\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert_rejected(source, &result, "E4023", "Wrapped");
}

#[test]
fn test_task_safe_rejects_inferred_borrow() {
    // Arrange
    let source = "check: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }\nprobe: (p: &Int) -> Void = { check(p) }\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert_rejected(source, &result, "E4023", "p");
}

#[test]
fn test_task_safe_forwards_bound_to_captured_parameter() {
    // Arrange
    let source = "check: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }\nforward: (V: TaskSafe) -> ((arg: V) -> Void) = (arg) => { check(() => arg) }\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "expected a proved call, got {:?} for {source}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_forwards_bound_to_annotation() {
    // Arrange
    let source = "Wrap: (T: TaskSafe) -> Type = { value: T }\nforward: (V: TaskSafe) -> ((arg: Wrap(V)) -> Void) = (arg) => { return }\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "expected a proved call, got {:?} for {source}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_forwards_bound_to_type_field() {
    // Arrange
    let source = "Wrap: (T: TaskSafe) -> Type = { value: T }\nOuter: (V: TaskSafe) -> Type = { arg: Wrap(V) }\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "expected a proved call, got {:?} for {source}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_prefers_proven_local_capture() {
    // Arrange
    let source = "use std.ownership.{LocalShared}\ncheck: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }\nprobe: (x: &Int, p: LocalShared(Int)) -> Void = { check(() => { z = x\nreturn p }) }\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert_rejected(source, &result, "E4001", "p");
}

#[test]
fn test_task_safe_alias_keeps_conditional_obligation() {
    // Arrange
    let source = r#"check: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }
ordinary: (U: Type) -> ((v: U) -> Void) = (v) => { return }
probe: (p: &Int, side: Bool) -> Void = {
    mut target = check
    if side { target = ordinary }
    target(p)
}"#;

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert_rejected(source, &result, "E4023", "p");
}

#[test]
fn test_task_safe_alias_excludes_returned_branch() {
    // Arrange
    let source = r#"check: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }
ordinary: (U: Type) -> ((v: U) -> Void) = (v) => { return }
probe: (p: &Int, side: Bool) -> Void = {
    mut target = ordinary
    if side { target = check; return }
    target(p)
}"#;

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "no reachable target is constrained: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_alias_keeps_zero_iteration_obligation() {
    // Arrange
    let source = r#"check: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }
ordinary: (U: Type) -> ((v: U) -> Void) = (v) => { return }
probe: (p: &Int, side: Bool) -> Void = {
    mut target = check
    while side { target = ordinary; break }
    target(p)
}"#;

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert_rejected(source, &result, "E4023", "p");
}

#[test]
fn test_task_safe_alias_drops_replaced_obligation() {
    // Arrange
    let source = r#"check: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }
ordinary: (U: Type) -> ((v: U) -> Void) = (v) => { return }
probe: (p: &Int, side: Bool) -> Void = {
    mut target = check
    if side { target = ordinary } else { target = ordinary }
    target(p)
}"#;

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "no reachable target is constrained: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_checks_reassigned_alias() {
    // Arrange
    let source = "check: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }\nordinary: (U: Type) -> ((v: U) -> Void) = (v) => { return }\nprobe: (p: &Int) -> Void = {\n    mut target = ordinary\n    target = check\n    target(p)\n}\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert_rejected(source, &result, "E4023", "p");
}

#[test]
fn test_task_safe_rejects_missing_argument_binding() {
    // Arrange
    let source = "ignore: (T: TaskSafe) -> ((n: Int) -> Void) = (n) => { return }\nignore(3)\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert_rejected(source, &result, "E4023", "ignore");
}

#[test]
fn test_task_safe_rejects_shadowed_type_parameter() {
    // Arrange
    let source = "V: Type = { field: Int }\ncheck: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }\nforward: (V: Type) -> ((arg: V) -> Void) = (arg) => { check(arg) }\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert_rejected(source, &result, "E4023", "arg");
}

#[test]
fn test_task_safe_keeps_lexical_parameter_separate() {
    // Arrange
    let source = "check: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }\nprobe: (p: &Int) -> Void = { check((p: Int) => p) }\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "expected a proved call, got {:?} for {source}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_checks_imported_explicit() {
    // Arrange
    let source = "use lib.{check as demand}\nPayload: Type = { held: &Int }\ndemand(Payload)\n";

    // Act
    let result = check_import(source);

    // Assert
    assert_rejected(source, &result, "E4023", "Payload");
}

#[test]
fn test_task_safe_uses_actual_inferred_value() {
    // Arrange
    let source = "pair: (T: TaskSafe, U: Type) -> ((other: U, value: T) -> Void) = (other, value) => { return }\nprobe: (p: &Int) -> Void = { pair(3, p) }\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert_rejected(source, &result, "E4023", "p");
}

#[test]
fn test_task_safe_accepts_safe_sharing() {
    // Arrange
    let source = "use std.ownership.{AtomicShared}\ncheck: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }\nprobe: (p: AtomicShared(Int)) -> Void = { check(() => p) }\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "expected a proved call, got {:?} for {source}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_checks_direct_nested_capture() {
    // Arrange
    let source = "check: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }\nprobe: (p: &Int) -> Void = { check(() => () => p) }\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert_rejected(source, &result, "E4023", "p");
}

#[test]
fn test_task_safe_does_not_check_unconstrained_lambdas() {
    // Arrange
    let source = "ordinary: (T: Type) -> ((value: T) -> Void) = (value) => { return }\nprobe: (p: &Int) -> Void = { ordinary(() => p) }\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "expected a proved call, got {:?} for {source}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_rejects_explicit_unproved_payload() {
    // Arrange
    let source = "check: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }\nPayload: Type = { p: &Int }\ncheck(Payload)\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert_rejected(source, &result, "E4023", "Payload");
}

#[test]
fn test_task_safe_accepts_explicit_and_inferred_primitives() {
    // Arrange
    let source = "check: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }\ncheck(Int)(9)\ncheck(42)\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "expected a proved call, got {:?} for {source}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_checks_named_slots_by_declaration() {
    // Arrange
    let source = "pair: (T: TaskSafe, U: Type) -> ((other: U, value: T) -> Void) = (other, value) => { return }\nprobe: (p: &Int) -> Void = { pair(value = p, other = 3) }\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert_rejected(source, &result, "E4023", "p");
}

#[test]
fn test_task_safe_allows_unconstrained_first_slot() {
    // Arrange
    let source = "pair: (T: TaskSafe, U: Type) -> ((other: U, value: T) -> Void) = (other, value) => { return }\nprobe: (p: &Int) -> Void = { pair(p, 3) }\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "expected a proved call, got {:?} for {source}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_checks_immutable_alias() {
    // Arrange
    let source = "check: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }\nprobe: (p: &Int) -> Void = {\n    alias = check\n    alias(p)\n}\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert_rejected(source, &result, "E4023", "p");
}

#[test]
fn test_task_safe_rejects_unproved_capture() {
    // Arrange
    let source = "check: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }\nprobe: (p: &Int) -> Void = { check(() => p) }\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert_rejected(source, &result, "E4023", "p");
}

#[test]
fn test_task_safe_accepts_scalar_capture() {
    // Arrange
    let source = "check: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }\nprobe: (n: Int) -> Void = { check(() => n) }\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "expected a proved call, got {:?} for {source}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_rejects_unknown_callable() {
    // Arrange
    let source = "check: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }\nprobe: (cb: () -> Int) -> Void = { check(cb) }\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert_rejected(source, &result, "E4023", "cb");
}

fn check_import(source: &str) -> TypeCheckResult {
    use super::qualified_call_evidence::{check_entry_with_modules, module_from_source};
    let module = module_from_source("lib", "check: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }\npair: (T: TaskSafe, U: Type) -> ((other: U, value: T) -> Void) = (other, value) => { return }\n");
    check_entry_with_modules(source, vec![module])
}

#[test]
fn test_task_safe_checks_imported_item_alias() {
    // Arrange
    let source = "use lib.{check as demand}\nprobe: (p: &Int) -> Void = { demand(p) }\n";

    // Act
    let result = check_import(source);

    // Assert
    assert_rejected(source, &result, "E4023", "p");
}

#[test]
fn test_task_safe_checks_module_alias() {
    // Arrange
    let source = "use lib as bridge\nprobe: (p: &Int) -> Void = { bridge.check(p) }\n";

    // Act
    let result = check_import(source);

    // Assert
    assert_rejected(source, &result, "E4023", "p");
}

#[test]
fn test_task_safe_checks_named_import() {
    // Arrange
    let source =
        "use lib as bridge\nprobe: (p: &Int) -> Void = { bridge.pair(value = p, other = 3) }\n";

    // Act
    let result = check_import(source);

    // Assert
    assert_rejected(source, &result, "E4023", "p");
}

#[test]
fn test_task_safe_accepts_imported_safe_args() {
    // Arrange
    let source = "use lib as bridge\nbridge.check(3)\n";

    // Act
    let result = check_import(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "expected a proved call, got {:?} for {source}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_allows_named_unconstrained_slot() {
    // Arrange
    let source = "pair: (T: TaskSafe, U: Type) -> ((other: U, value: T) -> Void) = (other, value) => { return }\nprobe: (p: &Int) -> Void = { pair(value = 3, other = p) }\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "expected a proved call, got {:?} for {source}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_rejects_unsafe_capture() {
    // Arrange
    let source = "use std.ownership.{LocalShared}\ncheck: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }\nprobe: (p: LocalShared(Int)) -> Void = { check(() => p) }\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert_rejected(source, &result, "E4001", "p");
}

#[test]
fn test_task_safe_rejects_unsafe_application() {
    // Arrange
    let source = "use std.ownership.{LocalShared}\ncheck: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }\nprobe: (p: LocalShared(Int)) -> Void = { check(p) }\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert_rejected(source, &result, "E4001", "p");
}

#[test]
fn test_task_safe_accepts_forwarded_constraint() {
    // Arrange
    let source = "check: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }\nforward: (V: TaskSafe) -> ((arg: V) -> Void) = (arg) => { check(arg) }\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "expected a proved call, got {:?} for {source}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_rejects_unconstrained_forward() {
    // Arrange
    let source = "check: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }\nforward: (V: Type) -> ((arg: V) -> Void) = (arg) => { check(arg) }\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert_rejected(source, &result, "E4023", "arg");
}

#[test]
fn test_task_safe_accepts_genuinely_noncapturing_lambda() {
    // Arrange
    let source = "check: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }\ncheck((p: &Int) => p)\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "expected a proved call, got {:?} for {source}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_checks_named_function_body() {
    // Arrange
    let source = "check: (T: TaskSafe) -> ((value: T) -> Void) = (value) => { return }\np: &Int = &3\nf = () => p\ncheck(f)\n";

    // Act
    let result = check_source_with_checker(source).0;

    // Assert
    assert_rejected(source, &result, "E4023", "p");
}
