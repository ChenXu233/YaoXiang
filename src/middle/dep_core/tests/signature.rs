//! 签名与声明校验测试 — RFC-011c §5.3、§5.11
//!
//! 判据来源：§5.3（归纳族合法性）、§5.11（TCB-1 声明登记）。

use crate::middle::dep_core::check::Kernel;
use crate::middle::dep_core::signature::{Constructor, Inductive, Signature, SpaceRule};
use crate::middle::dep_core::term::{Binder, ConstId, Space, Term, Universe};
use crate::middle::dep_core::CheckError;

#[test]
fn test_prelude_passes_kernel_validation() {
    // Arrange
    let signature = super::support::prelude();

    // Act
    let result = Kernel::new(&signature);

    // Assert
    assert!(
        result.is_ok(),
        "前导签名应通过内核校验：{}",
        result
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default()
    );
}

#[test]
fn test_declare_nat_registers_constructors_in_order() {
    // Arrange
    let signature = super::support::prelude();
    let nat = ConstId::new("Nat");
    let succ = ConstId::new("Nat.succ");

    // Act
    let inductive = signature.inductive(&nat).expect("Nat 应已登记");

    // Assert
    assert_eq!(inductive.ctors.len(), 2, "Nat 应有两个构造子");
    assert_eq!(
        inductive.ctors[0].name.as_str(),
        "Nat.zero",
        "zero 应是第 0 个构造子"
    );
    assert_eq!(
        inductive.ctors[1].name.as_str(),
        "Nat.succ",
        "succ 应是第 1 个构造子"
    );
    assert_eq!(
        signature.ctor_index(&succ),
        Some(1),
        "succ 的 case 下标应为 1"
    );
}

#[test]
fn test_duplicate_constant_declaration_is_rejected() {
    // Arrange
    let mut signature = Signature::new();
    signature
        .declare_axiom("A", Term::sort(0), None)
        .expect("首次登记应成功");

    // Act
    let result = signature.declare_axiom("A", Term::sort(0), None);

    // Assert
    assert!(
        matches!(result, Err(CheckError::DuplicateDeclaration { .. })),
        "同名常量应被拒绝"
    );
}

#[test]
fn test_negative_occurrence_is_rejected() {
    // Arrange：构造子字段是 Bad -> Nat（负位置）
    let mut signature = Signature::new();
    signature
        .declare_axiom("Nat", Term::sort(0), None)
        .expect("Nat 公理应能登记");
    let bad = Inductive::new(
        "Bad",
        vec![],
        vec![],
        Universe::ZERO,
        vec![Constructor::new(
            "mk",
            vec![],
            vec![],
            vec![Binder::named("f")],
            vec![Term::pi(
                Binder::anonymous(),
                Term::constant("Bad"),
                Term::constant("Nat"),
            )],
            vec![],
        )],
        SpaceRule::Constant(Space::Data),
    );
    signature.declare_inductive(bad).expect("声明应能登记");

    // Act
    let result = Kernel::new(&signature);

    // Assert
    assert!(
        matches!(result, Err(CheckError::PositiveOccurrence { .. })),
        "负位置应被严格正性检查拒绝"
    );
}

#[test]
fn test_constructor_index_type_mismatch_is_rejected() {
    // Arrange：Q : (T : Type) -> Type，构造子的索引却写成了 Nat 值 zero
    let mut signature = Signature::new();
    signature
        .declare_axiom("Nat", Term::sort(0), None)
        .expect("Nat 公理应能登记");
    signature
        .declare_axiom("Nat.zero", Term::constant("Nat"), None)
        .expect("zero 公理应能登记");
    let q = Inductive::new(
        "Q",
        vec![Binder::named("T")],
        vec![Term::sort(0)],
        Universe::ZERO,
        vec![Constructor::new(
            "mk",
            vec![],
            vec![],
            vec![],
            vec![],
            vec![Term::constant("Nat.zero")],
        )],
        SpaceRule::Constant(Space::Data),
    );
    signature.declare_inductive(q).expect("声明应能登记");

    // Act
    let result = Kernel::new(&signature);

    // Assert
    assert!(
        matches!(result, Err(CheckError::ConstructorIndexMismatch { .. })),
        "索引类型不符应被拒绝"
    );
}
