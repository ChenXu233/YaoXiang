//! `backends::common::ownership::native` 单元测试 — RFC-009 §3.2/§3.3。
//!
//! 证明门：句柄 ID 在回绕前必须失败，任何插入冲突都不得覆盖存活句柄。

use super::super::native::{allocate_handle_id, insert_vacant};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
fn test_handle_id_allocation_near_overflow_fails_before_wrap() {
    // Arrange：只使用局部计数器，绝不改并行测试共享的 NEXT_HANDLE_ID。
    let next = AtomicUsize::new(usize::MAX - 1);

    // Act
    let last = allocate_handle_id(&next).expect("回绕前最后一个安全 ID 必须可分配");
    let exhausted = allocate_handle_id(&next);

    // Assert
    assert_eq!(last, usize::MAX - 1, "必须分配预期近上限 ID");
    assert!(exhausted.is_err(), "继续分配必须在 wrap 前失败");
    assert_eq!(
        next.load(Ordering::Relaxed),
        usize::MAX,
        "失败后计数器不得回绕"
    );
}

#[test]
fn test_handle_insert_vacant_does_not_replace_live_entry() {
    // Arrange
    let mut storage = HashMap::from([(7usize, "live")]);

    // Act
    let conflict = insert_vacant(&mut storage, 7, "replacement");

    // Assert
    assert!(conflict.is_err(), "占用 ID 冲突必须显式拒绝");
    assert_eq!(storage.get(&7), Some(&"live"), "冲突不得覆盖存活项");
}
