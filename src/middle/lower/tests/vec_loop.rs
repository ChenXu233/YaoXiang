//! Vec 循环 lowering 的直接索引测试 — SPEC stdlib/list「迭代器协议」。
//!
//! 判据：Vec 循环直接读取当前长度并按索引取值；不构造 Iter，也不调用
//! iter/has_next/next。每轮重新取长度，越界仍由 LoadIndex 的 E6003 契约负责。

use super::{contains_protocol_call, generate_ir};
use crate::middle::ir::ir::Instruction;

#[test]
fn test_vec_loop_uses_direct_indexing() {
    // Arrange — 普通 Vec(Int) 循环；协议语义为从索引 0 逐个读取当前元素。
    let source = r#"
items = [1, 2, 3]
mut total = 0
for n in items {
    total = total + n
}
"#;

    // Act
    let instructions = generate_ir(source);

    // Assert — 直接索引路径存在，三个解释型协议调用全部消失。
    for name in ["std.list.iter", "std.list.has_next", "std.list.next"] {
        assert!(
            !contains_protocol_call(&instructions, name),
            "Vec loop should not call {name}: {instructions:?}"
        );
    }
    assert!(
        instructions
            .iter()
            .any(|i| matches!(i, Instruction::StringLength { .. })),
        "Vec loop should read the current length each iteration: {instructions:?}"
    );
    assert!(
        instructions
            .iter()
            .any(|i| matches!(i, Instruction::LoadIndex { .. })),
        "Vec loop should load its element by the induction index: {instructions:?}"
    );
}
