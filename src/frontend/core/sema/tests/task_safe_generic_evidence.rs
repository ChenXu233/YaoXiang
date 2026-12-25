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
