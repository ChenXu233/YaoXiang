//! TaskSafe 泛型调用证据与词法绑定 — RFC-011 §跨任务能力 TaskSafe、
//! RFC-024 §2.1 捕获环境，以及 docs/src/dev/design/shared-ownership-and-structured-concurrency.md §7。

use super::rfc011a::check_source_with_checker;

#[test]
fn test_task_safe_generic_transfer_keeps_declared_task_safe_bound() {
    // Arrange: f declares T: TaskSafe and forwards its value parameter to generic id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
f: (T: TaskSafe) -> ((x: T) -> T) = (x) => id(x)
main: () -> Void = {
    y = f(7)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "forwarding T: TaskSafe through id(x) must keep its declared TaskSafe fact: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_local_lambda_shadowing_does_not_inherit_module_bounds() {
    // Arrange: a local lambda binding named id shadows the module generic id in main.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
main: () -> Void = {
    id = (x: Int) => x + 1
    y = id(7)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "calling a local lambda named id must not apply the module generic id TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_alias_same_module_rejects_local_shared() {
    // Arrange: local alias g captures the generic module function id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
main: () -> Void = {
    g = id
    y = g(ownership.LocalShared.new(7))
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
        "calling alias g=id with LocalShared must keep id's TaskSafe bound: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_alias_same_module_accepts_explicit_int() {
    // Arrange: local alias g captures id and supplies explicit TaskSafe type Int.
    let source = r#"
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
main: () -> Void = {
    g = id
    y = g(Int)(7)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "calling alias g=id with explicit Int must satisfy id's TaskSafe bound: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_alias_local_lambda_shadow_does_not_inherit_module_bounds() {
    // Arrange: local lambda id shadows module id before g captures it.
    let source = r#"
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
main: () -> Void = {
    id = (x: Int) => x + 1
    g = id
    y = g(7)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "alias g of local lambda id must not inherit module id TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_alias_reassignment_to_unconstrained_generic_does_not_report_task_safe() {
    // Arrange: mut g first captures TaskSafe id, then is reassigned to unconstrained any_id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
main: () -> Void = {
    mut g = id
    g = any_id
    y = g(ownership.LocalShared.new(7))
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
        "last assignment to unconstrained any_id must not keep id's TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_alias_reassignment_to_plain_function_does_not_report_task_safe() {
    // Arrange: mut g starts as TaskSafe alias then is reassigned to ordinary plain function.
    let source = r#"
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
plain: (x: Int) -> Int = (x) => x
main: () -> Void = {
    mut g = id
    g = plain
    y = g(7)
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
        "last assignment to plain function must clear stale TaskSafe alias bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_alias_branch_merge_does_not_keep_tentative_target() {
    // Arrange: g is unconstrained before an if; only the then branch tentatively assigns id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
main: () -> Void = {
    mut g = any_id
    if true {
        g = id
    }
    y = g(ownership.LocalShared.new(7))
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
        "tentative branch assignment to id must not apply TaskSafe bounds after merge: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_alias_reassignment_to_task_safe_generic_reports_e4001() {
    // Arrange: mut g starts unconstrained, then last assignment captures TaskSafe id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
main: () -> Void = {
    mut g = any_id
    g = id
    y = g(ownership.LocalShared.new(7))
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
        "last assignment to TaskSafe id must apply id's bounds at call: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_alias_if_same_branch_target_reports_e4001() {
    // Arrange: both if branches evaluate to the same TaskSafe generic function id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
main: () -> Void = {
    g = if true { id } else { id }
    y = g(ownership.LocalShared.new(7))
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
        "if with identical id targets must keep TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_alias_if_same_branch_target_accepts_explicit_int() {
    // Arrange: both if branches evaluate to id and explicit Int satisfies its bound.
    let source = r#"
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
main: () -> Void = {
    g = if true { id } else { id }
    y = g(Int)(7)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "if with identical id targets must accept explicit Int: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_alias_block_tail_reports_e4001() {
    // Arrange: block tail expression evaluates to TaskSafe generic id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
main: () -> Void = {
    g = { id }
    y = g(ownership.LocalShared.new(7))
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
        "block tail id must keep TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_alias_block_tail_accepts_explicit_int() {
    // Arrange: block tail expression evaluates to id and explicit Int satisfies bound.
    let source = r#"
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
main: () -> Void = {
    g = { id }
    y = g(Int)(7)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "block tail id must accept explicit Int: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_alias_if_else_both_assign_same_target_reports_e4001() {
    // Arrange: both if/else branches reassign g to the same TaskSafe target id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
main: () -> Void = {
    mut g = any_id
    if true {
        g = id
    } else {
        g = id
    }
    y = g(ownership.LocalShared.new(7))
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
        "all branches assigning same id target must preserve TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_alias_if_else_both_assign_same_target_accepts_explicit_int() {
    // Arrange: both branches assign g=id; explicit Int satisfies the merged target.
    let source = r#"
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
main: () -> Void = {
    mut g = any_id
    if true {
        g = id
    } else {
        g = id
    }
    y = g(Int)(7)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "merged id target from identical branches must accept explicit Int: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_alias_lambda_wrapper_does_not_propagate_target() {
    // Arrange: lambda wrapper returns id when called; wrapper itself is not id.
    let source = r#"
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
main: () -> Void = {
    g = () => id
    y = g()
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
        "lambda wrapper must not inherit id TaskSafe target: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_alias_if_then_returns_keeps_else_target() {
    // Arrange: then branch terminates; only else continues and assigns g=id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
main: () -> Void = {
    mut g = any_id
    if true {
        return
    } else {
        g = id
    }
    y = g(ownership.LocalShared.new(7))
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
        "if-then return must let continuing else g=id target apply TaskSafe: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_alias_if_else_returns_keeps_then_target() {
    // Arrange: else branch terminates; only then continues and assigns g=id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
main: () -> Void = {
    mut g = any_id
    if true {
        g = id
    } else {
        return
    }
    y = g(ownership.LocalShared.new(7))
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
        "if-else return must let continuing then g=id target apply TaskSafe: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_alias_if_terminating_branch_write_does_not_leak() {
    // Arrange: then writes g=id then returns; continuing else keeps baseline any_id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
main: () -> Void = {
    mut g = any_id
    if true {
        g = id
        return
    } else {
    }
    y = g(ownership.LocalShared.new(7))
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
        "terminated then-branch write g=id must not leak TaskSafe target to continuing else: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_alias_match_terminating_arm_keeps_assigning_arm_target() {
    // Arrange: true arm returns; false arm continues and assigns g=id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
main: () -> Void = {
    mut g = any_id
    match true {
        true -> { return }
        false -> { g = id }
    }
    y = g(ownership.LocalShared.new(7))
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
        "terminating match arm must not erase continuing arm's g=id target: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_alias_if_infinite_while_keeps_else_target() {
    // Arrange: then never falls through (while true {}); else assigns g=id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
main: () -> Void = {
    mut g = any_id
    if true {
        while true {
        }
    } else {
        g = id
    }
    y = g(ownership.LocalShared.new(7))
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
        "infinite while true branch must let else g=id target apply TaskSafe: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_alias_if_nested_loop_break_keeps_outer_termination_target() {
    // Arrange: inner break exits inner loop only; outer while true never falls through.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
main: () -> Void = {
    mut g = any_id
    if true {
        while true {
            while true {
                break
            }
        }
    } else {
        g = id
    }
    y = g(ownership.LocalShared.new(7))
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
        "break targeting nested loop must not make outer while true fall through: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_alias_if_dynamic_while_does_not_keep_else_target() {
    // Arrange: while condition is a runtime variable, so then may fall through.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
main: () -> Void = {
    mut g = any_id
    cond = false
    if true {
        while cond {
        }
    } else {
        g = id
    }
    y = g(ownership.LocalShared.new(7))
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
        "dynamic while condition must not be treated as stable infinite loop: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_alias_if_while_with_break_does_not_keep_else_target() {
    // Arrange: while true body has a break targeting the loop, so it may fall through.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
main: () -> Void = {
    mut g = any_id
    if true {
        while true {
            break
        }
    } else {
        g = id
    }
    y = g(ownership.LocalShared.new(7))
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
        "while true with reachable break may fall through and must clear merge: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_return_unannotated_lambda_rejects_local_shared() {
    // Arrange: unannotated get_id infers its returned generic function from id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
get_id = () => id
main: () -> Void = {
    g = get_id()
    y = g(ownership.LocalShared.new(7))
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
        "unannotated get_id returning id must propagate TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_return_unannotated_lambda_accepts_int() {
    // Arrange: returned generic id called at Int satisfies TaskSafe.
    let source = r#"
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
get_id = () => id
main: () -> Void = {
    g = get_id()
    y = g(7)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "unannotated get_id returning id called at Int must pass: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_return_block_return_id_rejects_local_shared() {
    // Arrange: unannotated lambda with block return id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
make_id = () => { return id }
main: () -> Void = {
    g = make_id()
    y = g(ownership.LocalShared.new(7))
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
        "block-return lambda returning id must propagate TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_return_inline_chain_rejects_local_shared() {
    // Arrange: get_id() result invoked immediately with LocalShared.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
get_id = () => id
main: () -> Void = {
    y = get_id()(ownership.LocalShared.new(7))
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
        "inline get_id()(LocalShared) must propagate TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_return_alias_getter_rejects_local_shared() {
    // Arrange: alias_get = get_id carries the returned generic function target.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
get_id = () => id
alias_get = get_id
main: () -> Void = {
    g = alias_get()
    y = g(ownership.LocalShared.new(7))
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
        "alias getter must keep returned TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_return_non_generic_target_not_checked() {
    // Arrange: plain_get returns a non-generic function, not id.
    let source = r#"
plain_fn: (x: Int) -> Int = (x) => x + 1
plain_get = () => plain_fn
main: () -> Void = {
    g = plain_get()
    y = g(7)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "non-generic returned function must not acquire TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_return_dynamic_parameter_not_checked() {
    // Arrange: pass-through returns a parameter; no generic TaskSafe target is proven.
    let source = r#"
passthrough = (f: (Int) -> Int) => f
main: () -> Void = {
    g = passthrough((x: Int) => x + 1)
    y = g(7)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "dynamically returned parameter must not inherit TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_return_condition_early_return_rejects_local_shared() {
    // Arrange: condition block always returns TaskSafe id before branches return any_id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
getter = () => if { return id; true } { any_id } else { any_id }
main: () -> Void = {
    y = getter()(ownership.LocalShared.new(7))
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
        "condition early return of id must retain TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_return_condition_early_return_unconstrained_not_reported() {
    // Arrange: mirror; condition block always returns unconstrained any_id before branches return id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
getter = () => if { return any_id; true } { id } else { id }
main: () -> Void = {
    g = getter()
    y = g(ownership.LocalShared.new(7))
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
        "condition early return of any_id must not report TaskSafe: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_return_literal_if_same_target_rejects_local_shared() {
    // Arrange: no condition early return; both reachable branches return TaskSafe id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
getter = () => if true { id } else { id }
main: () -> Void = {
    g = getter()
    y = g(ownership.LocalShared.new(7))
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
        "same-target literal if must retain TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_return_parameter_condition_same_target_rejects_local_shared() {
    // Arrange: non-returning parameter condition; both branches return TaskSafe id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
getter = (cond: Bool) => if cond { id } else { id }
main: () -> Void = {
    g = getter(true)
    y = g(ownership.LocalShared.new(7))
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
        "same-target parameter-conditioned if must retain TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_return_nested_condition_mixed_exit_conservatively_rejects() {
    // Arrange: condition may return unconstrained any_id, while branches return bounded id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
getter = () => if {
    if true { return any_id }
    true
} { id } else { id }
main: () -> Void = {
    g = getter()
    y = g(ownership.LocalShared.new(7))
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
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023") && d.message.contains("TaskSafe")),
        "mixed possible exits retaining bounded id must conservatively reject: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_return_dynamic_flag_true_mixed_exit_rejects_local_shared() {
    // Arrange: flag=true path returns bounded id while static other path is unconstrained.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
getter = (flag: Bool) => if {
    if flag { return id }
    true
} { any_id } else { any_id }
main: () -> Void = {
    y = getter(true)(ownership.LocalShared.new(7))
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
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023") && d.message.contains("TaskSafe")),
        "flag=true mixed path returning bounded id must reject LocalShared: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_return_dynamic_flag_false_mixed_exit_conservatively_rejects() {
    // Arrange: flag=false path would take any_id, but static analysis must not claim safe.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
getter = (flag: Bool) => if {
    if flag { return id }
    true
} { any_id } else { any_id }
main: () -> Void = {
    y = getter(false)(ownership.LocalShared.new(7))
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
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023") && d.message.contains("TaskSafe")),
        "flag=false mixed path must stay conservative and report TaskSafe uncertainty: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_return_dynamic_flag_all_unconstrained_passes() {
    // Arrange: every reachable path returns unconstrained any_id, never bounded id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
getter = (flag: Bool) => if {
    if flag { return any_id }
    true
} { any_id } else { any_id }
main: () -> Void = {
    y = getter(true)(ownership.LocalShared.new(7))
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
        "all-unconstrained mixed exits must not report TaskSafe: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_mutable_probe_direct_alias_same_target() {
    // Arrange
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
main: () -> Void = {
    mut g = id
    g = id
    y = g(ownership.LocalShared.new(7))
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
        "probe mutable direct alias same target must reject LocalShared: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_mutable_probe_getter_result_same_target() {
    // Arrange
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
get_id = () => id
main: () -> Void = {
    mut g = get_id()
    g = get_id()
    y = g(ownership.LocalShared.new(7))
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
        "probe mutable getter result same target must reject LocalShared: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_mutable_probe_getter_function_same_target() {
    // Arrange
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
get_id = () => id
main: () -> Void = {
    mut maker = get_id
    maker = get_id
    g = maker()
    y = g(ownership.LocalShared.new(7))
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
        "probe mutable getter function same target must reject LocalShared: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_mutable_probe_getter_function_branch_same_target() {
    // Arrange
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
get_id = () => id
main: () -> Void = {
    mut maker = get_id
    if true {
        maker = get_id
    } else {
        maker = get_id
    }
    g = maker()
    y = g(ownership.LocalShared.new(7))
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
        "probe mutable getter function branch same target must reject LocalShared: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_mutable_getter_function_reassigned_unconstrained_not_checked() {
    // Arrange: mutable getter binding is reassigned to a getter returning unconstrained any_id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
get_id = () => id
get_any = () => any_id
main: () -> Void = {
    mut maker = get_id
    maker = get_any
    g = maker()
    y = g(ownership.LocalShared.new(7))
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
        "mutable getter reassigned to unconstrained target must not keep TaskSafe: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_mutable_getter_function_branch_mixed_target_not_checked() {
    // Arrange: one branch writes TaskSafe-returning getter, other writes unconstrained-returning getter.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
get_id = () => id
get_any = () => any_id
main: () -> Void = {
    mut maker = get_any
    if true {
        maker = get_id
    } else {
        maker = get_any
    }
    g = maker()
    y = g(ownership.LocalShared.new(7))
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
        "mixed getter-target branches must clear return target: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_mutable_getter_alias_chain_same_target_rejects_local_shared() {
    // Arrange: mutable getter alias receives the same returned target through alias chains.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
get_id = () => id
get_alias = get_id
main: () -> Void = {
    mut maker = get_alias
    maker = get_alias
    g = maker()
    y = g(ownership.LocalShared.new(7))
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
        "mutable getter alias chain with identical returned target must reject LocalShared: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_if_dynamic_mixed_branches_conservatively_rejects_local_shared() {
    // Arrange
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
main: () -> Void = {
    getter = (flag: Bool) => if flag { id } else { any_id }
    y = getter(true)(ownership.LocalShared.new(7))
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
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023") && d.message.contains("TaskSafe")),
        "dynamic if with bounded id branch must conservatively reject LocalShared: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_if_dynamic_mixed_branches_false_flag_still_conservative() {
    // Arrange
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
main: () -> Void = {
    getter = (flag: Bool) => if flag { id } else { any_id }
    y = getter(false)(ownership.LocalShared.new(7))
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
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023") && d.message.contains("TaskSafe")),
        "dynamic if false branch must not drop possible bounded target: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_if_literal_true_mixed_branches_conservatively_rejects_local_shared() {
    // Arrange
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
main: () -> Void = {
    getter = () => if true { id } else { any_id }
    y = getter()(ownership.LocalShared.new(7))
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
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023") && d.message.contains("TaskSafe")),
        "literal true mixed if must keep bounded id branch: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_if_literal_false_mixed_branches_conservatively_rejects_local_shared() {
    // Arrange
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
main: () -> Void = {
    getter = () => if false { any_id } else { id }
    y = getter()(ownership.LocalShared.new(7))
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
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023") && d.message.contains("TaskSafe")),
        "literal false mixed if must keep bounded id branch: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_if_literal_true_all_unbound_branches_passes() {
    // Arrange
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
main: () -> Void = {
    getter = () => if true { any_id } else { any_id }
    y = getter()(ownership.LocalShared.new(7))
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
        "all-unbound literal if must not report TaskSafe: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_mutable_global_wrapper_other_then_id_rejects_local_shared() {
    // Arrange: wrapper caches initial unconstrained target, then mutable getter becomes TaskSafe id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
mut getter = () => any_id
f = () => getter()
main: () -> Void = {
    getter = () => id
    y = f()(ownership.LocalShared.new(7))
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
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023") && d.message.contains("TaskSafe")),
        "wrapper reading mutable getter later changed to id must reject LocalShared: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_mutable_global_wrapper_id_then_other_stays_conservative() {
    // Arrange: wrapper defined while mutable getter returns id; later reassigned unconstrained.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
mut getter = () => id
f = () => getter()
main: () -> Void = {
    getter = () => any_id
    y = f()(ownership.LocalShared.new(7))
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
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023") && d.message.contains("TaskSafe")),
        "wrapper that may have observed bounded id must stay conservative: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_local_mutable_wrapper_all_unbound_is_not_checked() {
    // Arrange: local mutable getter and wrapper never produce constrained TaskSafe target.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
main: () -> Void = {
    mut getter = () => any_id
    f = () => getter()
    y = f()(ownership.LocalShared.new(7))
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
        "local mutable wrapper with only unbound target must not report TaskSafe: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_transitive_alias_wrapper_mutable_getter_rejects_local_shared() {
    // Arrange: f reads alias, alias reads mutable getter; later getter becomes TaskSafe id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
mut getter = () => any_id
alias = getter
f = () => alias()
main: () -> Void = {
    getter = () => id
    y = f()(ownership.LocalShared.new(7))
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
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023") && d.message.contains("TaskSafe")),
        "alias wrapper over mutated mutable getter must reject LocalShared: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_transitive_two_wrapper_mutable_getter_rejects_local_shared() {
    // Arrange: f reads wrapper g, g reads mutable getter; later getter becomes TaskSafe id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
mut getter = () => any_id
g = () => getter()
f = () => g()
main: () -> Void = {
    getter = () => id
    y = f()(ownership.LocalShared.new(7))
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
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023") && d.message.contains("TaskSafe")),
        "two-level wrapper over mutated mutable getter must reject LocalShared: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_transitive_three_wrapper_mutable_getter_rejects_local_shared() {
    // Arrange: three nested wrappers transitively depend on mutable getter changed to TaskSafe id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
mut getter = () => any_id
f = () => getter()
g = () => f()
h = () => g()
main: () -> Void = {
    getter = () => id
    y = h()(ownership.LocalShared.new(7))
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
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023") && d.message.contains("TaskSafe")),
        "three-level wrapper over mutated getter must reject LocalShared: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_transitive_alias_chain_mutable_getter_rejects_local_shared() {
    // Arrange: f reads second alias; alias graph reaches mutable getter changed to id.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
mut getter = () => any_id
alias = getter
alias2 = alias
f = () => alias2()
main: () -> Void = {
    getter = () => id
    y = f()(ownership.LocalShared.new(7))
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
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023") && d.message.contains("TaskSafe")),
        "transitive alias chain over mutated getter must reject LocalShared: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_transitive_alias_all_unbound_without_mutation_passes() {
    // Arrange: alias and wrapper read mutable getter that never receives bounded TaskSafe target.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
mut getter = () => any_id
alias = getter
f = () => alias()
main: () -> Void = {
    y = f()(ownership.LocalShared.new(7))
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
        "unmutated transitive wrapper over unbound getter must not report TaskSafe: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_transitive_two_wrapper_id_then_unbound_stays_conservative() {
    // Arrange: wrappers observe bounded id initially; getter later reassigned unbound.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
mut getter = () => id
f = () => getter()
g = () => f()
main: () -> Void = {
    getter = () => any_id
    y = g()(ownership.LocalShared.new(7))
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
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023") && d.message.contains("TaskSafe")),
        "two-level wrapper that may have seen bounded id must stay conservative: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_container_static_array_index_rejects_local_shared() {
    // Arrange: static literal array holds TaskSafe generic id; index selects it.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
main: () -> Void = {
    arr = [id]
    g = arr[0]
    y = g(ownership.LocalShared.new(7))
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
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023") && d.message.contains("TaskSafe")),
        "array element TaskSafe target must propagate through static index: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_container_dynamic_array_index_conservatively_rejects_local_shared() {
    // Arrange: dynamic index into array containing TaskSafe id cannot prove selected element.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
main: () -> Void = {
    arr = [id, any_id]
    idx = 1
    g = arr[idx]
    y = g(ownership.LocalShared.new(7))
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
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023") && d.message.contains("TaskSafe")),
        "dynamic array index with possible TaskSafe element must conservatively reject: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_container_unbound_array_index_not_checked() {
    // Arrange: static literal array holds only unconstrained generic function.
    let source = r#"
use std.ownership
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
main: () -> Void = {
    arr = [any_id]
    g = arr[0]
    y = g(ownership.LocalShared.new(7))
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
        "unbound array element must not report TaskSafe: {:?}",
        result.diagnostics
    );
}
