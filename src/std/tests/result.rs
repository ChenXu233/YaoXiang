//! `std.result` API 测试 — `docs/src/reference/stdlib/result.md` §取值/unwrap。
//!
//! 病史门（PR #638）：yx 方法曾因自行 `assert(false)` 丢失 E6007 通道及
//! Err 载荷的原始码与描述。方法必须复用模块函数的 native 诊断路径。

use crate::backends::ExecutorError;

/// 走真实编译与解释器入口执行一种 unwrap 调用形态，返回其 E6007 消息。
fn unwrap_runtime_message(call: &str) -> String {
    let source = format!(
        "use std.result\nuse std.string\nmain: () -> Void = {{\nr = string.parse_int(\"not-an-int\")\n{call}\n}}\nmain()\n"
    );
    let error = crate::run(&source)
        .err()
        .unwrap_or_else(|| panic!("{call} 必须在 Err 上失败\n源码:\n{source}"));
    match error.downcast::<ExecutorError>() {
        Ok(ExecutorError::Runtime(message, _)) => message,
        Ok(other) => panic!("{call} 必须走 E6007 Runtime 通道，实际: {other:?}"),
        Err(other) => panic!("{call} 必须返回 ExecutorError，实际: {other:#}"),
    }
}

/// 方法与模块函数都抛出 E6007（Runtime 变体），且保留 E6010 和 parse_int
/// 原始描述；错误消息逐字相同证明没有第二套诊断构造。
#[test]
fn test_result_unwrap_method_preserves_native_error_details() {
    // Arrange
    let expected = "unwrap called on Err value (E6010: parse_int: invalid digit found in string)";

    // Act
    let method = unwrap_runtime_message("r.unwrap()");
    let module = unwrap_runtime_message("result.unwrap(r)");

    // Assert
    assert_eq!(method, expected, "方法必须保留原始 Err 详情");
    assert_eq!(module, expected, "模块函数是方法应对齐的既有契约");
}
