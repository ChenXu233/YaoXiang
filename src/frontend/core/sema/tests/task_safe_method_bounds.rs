//! 方法/关联函数泛型 TaskSafe bounds — RFC-011 §跨任务能力 TaskSafe。
//!
//! 方法绑定 `Type.method: (T: TaskSafe) -> ((self: ..., x: T) -> T)` 同样携带
//! 声明期参数约束；调用点须按声明方法候选判定 Unsafe/Unproven/Safe。

use super::rfc011a::check_source_with_checker;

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
