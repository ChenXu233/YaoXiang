//! Range 循环 lowering 的协议消减测试 — SPEC stdlib/range「区间字面量」。
//!
//! 判据：省略 step 的 a..b 恒为正向单位步长，直接生成归纳变量循环；
//! 显式 step 保留通用迭代协议，覆盖正／负及动态 step 的既有语义。

use super::generate_ir;
use crate::middle::ir::ir::{ConstValue, Instruction, Operand};

fn contains_protocol_call(
    instructions: &[Instruction],
    name: &str,
) -> bool {
    instructions.iter().any(|instruction| {
        matches!(
            instruction,
            Instruction::Call {
                func: Operand::Const(ConstValue::String(function)),
                ..
            } if function == name
        )
    })
}

#[test]
fn test_unit_range_loop_skips_iterator_protocol() {
    // Arrange — 省略 step 的单位 Range；规范区间为左闭右开。
    let source = r#"
mut total = 0
for i in 0..5 {
    total = total + i
}
"#;

    // Act
    let instructions = generate_ir(source);

    // Assert — 直接归纳变量循环不得物化 Range 或调用三步协议。
    assert!(
        !instructions
            .iter()
            .any(|i| matches!(i, Instruction::NewRange { .. })),
        "unit range loop should not materialize its Range value: {instructions:?}"
    );
    for name in ["std.range.iter", "std.range.has_next", "std.range.next"] {
        assert!(
            !contains_protocol_call(&instructions, name),
            "unit range loop should not call {name}: {instructions:?}"
        );
    }
    assert!(
        instructions
            .iter()
            .any(|i| matches!(i, Instruction::Lt { .. })),
        "unit range loop should compare the induction variable with its end: {instructions:?}"
    );
}

#[test]
fn test_stepped_range_loop_keeps_iterator_protocol() {
    // Arrange — 显式 step 可能为零或负数，必须保留原协议与错误路径。
    let source = r#"
mut total = 0
for i in 0..10..2 {
    total = total + i
}
"#;

    // Act
    let instructions = generate_ir(source);

    // Assert — 通用 Range 物化及三步协议仍完整存在。
    assert!(
        instructions
            .iter()
            .any(|i| matches!(i, Instruction::NewRange { .. })),
        "stepped range loop should keep materializing its Range value: {instructions:?}"
    );
    for name in ["std.range.iter", "std.range.has_next", "std.range.next"] {
        assert!(
            contains_protocol_call(&instructions, name),
            "stepped range loop should keep calling {name}: {instructions:?}"
        );
    }
}
