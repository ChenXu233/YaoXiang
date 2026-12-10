//! Vec 追加调用 lowering 测试 — SPEC stdlib/list「拷贝与增长」。
//!
//! 判据：list.push/list.append 按值消费 Vec 并返回追加后的同一缓冲；
//! 位置与命名实参经既有重排后，都可直接生成末尾 StoreIndex，不再进解释型函数。

use super::{contains_protocol_call, generate_ir};
use crate::middle::ir::ir::Instruction;

#[test]
fn test_vec_append_calls_lower_to_direct_store() {
    // Arrange — push 与 append 是同一追加语义的公开入口。
    let source = r#"
use std.list
mut items = [1]
items = list.push(items, 2)
items = list.append(items, 3)
"#;

    // Act
    let instructions = generate_ir(source);

    // Assert — 两次追加都读取当前长度并写末尾，不再发起函数调用。
    for name in ["std.list.push", "std.list.append"] {
        assert!(
            !contains_protocol_call(&instructions, name),
            "Vec append should not call {name}: {instructions:?}"
        );
    }
    assert_eq!(
        instructions
            .iter()
            .filter(|i| matches!(i, Instruction::StringLength { .. }))
            .count(),
        2,
        "each append should read the current Vec length: {instructions:?}"
    );
    assert!(
        instructions
            .iter()
            .filter(|i| matches!(i, Instruction::StoreIndex { .. }))
            .count()
            >= 2,
        "each append should store its item at the current length: {instructions:?}"
    );
}

#[test]
fn test_vec_append_named_args_keep_direct_store() {
    // Arrange — 命名实参故意交换书写顺序，验证先重排再直接 lowering。
    let source = r#"
use std.list
mut items = [1]
items = list.push(item = 2, list = items)
"#;

    // Act
    let instructions = generate_ir(source);

    // Assert — 命名实参仍命中同一路径，不退回解释型 push。
    assert!(
        !contains_protocol_call(&instructions, "std.list.push"),
        "named Vec append should not call std.list.push: {instructions:?}"
    );
    assert!(
        instructions
            .iter()
            .any(|i| matches!(i, Instruction::StringLength { .. })),
        "named Vec append should read the current length: {instructions:?}"
    );
    assert!(
        instructions
            .iter()
            .any(|i| matches!(i, Instruction::StoreIndex { .. })),
        "named Vec append should store after argument reordering: {instructions:?}"
    );
}
