//! 对抗测试 — RFC-011c §11.1、§5.7
//!
//! 判据：伪造证明、未登记常量、伪 Γ、同层 Type、Proof 族大消去、燃料耗尽都被拒绝；
//! 合法证明可复现。

use crate::middle::dep_core::check::Kernel;
use crate::middle::dep_core::context::Context;
use crate::middle::dep_core::term::{Binder, Term};
use crate::middle::dep_core::CheckError;

use super::support::{eq_type, named, nat, prelude};

#[test]
fn test_proof_with_free_variable_is_rejected() {
    // Arrange：证书自带一个不在 Γ 里的假设
    let signature = prelude();
    let kernel = Kernel::new(&signature).expect("前导应通过内核校验");
    let empty = Context::new();
    let proposition = eq_type(Term::constant("Nat"), nat(0), nat(0));

    // Act
    let result = kernel.check_proof(&empty, &proposition, &Term::var(0));

    // Assert
    assert!(
        matches!(result, Err(CheckError::UnboundVariable { .. })),
        "证明只能引用真实 Γ 里的变量"
    );
}

#[test]
fn test_proof_of_wrong_proposition_is_rejected() {
    // Arrange：命题是 Eq(Nat,0,0)，证明却是 Eq.refl(Nat,1)
    let signature = prelude();
    let kernel = Kernel::new(&signature).expect("前导应通过内核校验");
    let empty = Context::new();
    let proposition = eq_type(Term::constant("Nat"), nat(0), nat(0));
    let proof = Term::apps(
        Term::constant("Eq.refl"),
        vec![Term::constant("Nat"), nat(1)],
    );

    // Act
    let result = kernel.check_proof(&empty, &proposition, &proof);

    // Assert
    assert!(
        matches!(result, Err(CheckError::TypeMismatch { .. })),
        "证明项类型不符应被拒绝"
    );
}

#[test]
fn test_unregistered_constant_in_proof_is_rejected() {
    // Arrange：证明引用未登记的常量
    let signature = prelude();
    let kernel = Kernel::new(&signature).expect("前导应通过内核校验");
    let empty = Context::new();
    let proposition = eq_type(
        Term::constant("Nat"),
        Term::constant("ghost"),
        Term::constant("ghost"),
    );

    // Act
    let result = kernel.check_proof(&empty, &proposition, &Term::constant("ghost"));

    // Assert
    assert!(
        matches!(result, Err(CheckError::UnboundConstant { .. })),
        "未登记常量不得出现在证明或其命题里"
    );
}

#[test]
fn test_type_in_its_own_universe_is_rejected() {
    // Arrange
    let signature = prelude();
    let kernel = Kernel::new(&signature).expect("前导应通过内核校验");
    let empty = Context::new();

    // Act
    let result = kernel.check(&empty, &Term::sort(0), &Term::sort(0));

    // Assert
    assert!(
        matches!(result, Err(CheckError::TypeMismatch { .. })),
        "Type_0 : Type_0 在同一层应被拒绝"
    );
}

#[test]
fn test_exists_large_elimination_is_rejected() {
    // Arrange：Exists 的 witness 是字段，索引无法恢复；大消去应被拒绝
    let signature = prelude();
    let kernel = Kernel::new(&signature).expect("前导应通过内核校验");
    let predicate = Term::lam(
        named("x"),
        Term::constant("Nat"),
        eq_type(Term::constant("Nat"), Term::var(0), Term::var(0)),
    );
    let family = Term::apps(
        Term::constant("Exists"),
        vec![Term::constant("Nat"), predicate],
    );
    let context = Context::new().push("h", family, false);
    let motive = Term::lam(
        named("T1"),
        Term::sort(0),
        Term::lam(
            named("P1"),
            Term::pi(Binder::anonymous(), Term::var(0), Term::sort(0)),
            Term::lam(
                named("e"),
                Term::apps(Term::constant("Exists"), vec![Term::var(1), Term::var(0)]),
                Term::sort(0),
            ),
        ),
    );
    let recursor = Term::rec("Exists".into(), motive, vec![], Term::var(0));

    // Act
    let result = kernel.infer(&context, &recursor);

    // Assert
    assert!(
        matches!(result, Err(CheckError::EliminationRestriction { .. })),
        "Exists 的 witness 是字段，不得大消去到 Type"
    );
}

#[test]
fn test_le_large_elimination_is_rejected() {
    // Arrange：Le 有两个构造子，不满足单例消去判据
    let signature = prelude();
    let kernel = Kernel::new(&signature).expect("前导应通过内核校验");
    let context = Context::new().push(
        "h",
        Term::apps(
            Term::constant("Le"),
            vec![Term::constant("Nat"), Term::constant("Nat")],
        ),
        false,
    );
    let motive = Term::lam(
        named("a"),
        Term::constant("Nat"),
        Term::lam(
            named("b"),
            Term::constant("Nat"),
            Term::lam(
                named("l"),
                Term::apps(Term::constant("Le"), vec![Term::var(1), Term::var(0)]),
                Term::sort(0),
            ),
        ),
    );
    let recursor = Term::rec("Le".into(), motive, vec![], Term::var(0));

    // Act
    let result = kernel.infer(&context, &recursor);

    // Assert
    assert!(
        matches!(result, Err(CheckError::EliminationRestriction { .. })),
        "Le 有两个构造子，不得大消去到 Type"
    );
}

#[test]
fn test_never_large_elimination_is_allowed() {
    // Arrange：Never 没有构造子，大消去是空真
    let signature = prelude();
    let kernel = Kernel::new(&signature).expect("前导应通过内核校验");
    let context = Context::new().push("h", Term::constant("Never"), false);
    let motive = Term::lam(Binder::anonymous(), Term::constant("Never"), Term::sort(0));
    let recursor = Term::rec("Never".into(), motive, vec![], Term::var(0));

    // Act
    let inferred = kernel.infer(&context, &recursor);

    // Assert
    let ty = inferred.expect("Never 的消去应通过内核");
    assert!(
        kernel
            .is_defeq(&context, &ty, &Term::sort(0))
            .expect("结果类型应可比较"),
        "Never 的消去应得到动机结果 Type_0"
    );
}

#[test]
fn test_proof_irrelevance_does_not_identify_data_types() {
    // Arrange：Nat 与 Bool 都是数据类型，不能被证明无关折叠
    let signature = prelude();
    let kernel = Kernel::new(&signature).expect("前导应通过内核校验");
    let empty = Context::new();

    // Act
    let equal = kernel
        .is_defeq(&empty, &Term::constant("Nat"), &Term::constant("Bool"))
        .expect("定义相等应可判定");

    // Assert
    assert!(
        !equal,
        "证明无关只作用于 Proof 读数，不能把 Nat 与 Bool 判等"
    );
}

#[test]
fn test_fuel_exhaustion_reports_failure() {
    // Arrange：燃料只够几步，add(10,10) 的归约必须耗尽
    let signature = prelude();
    let kernel = Kernel::with_fuel(&signature, 5).expect("签名应通过校验");
    let empty = Context::new();
    let left = Term::apps(Term::constant("add"), vec![nat(10), nat(10)]);

    // Act
    let result = kernel.is_defeq(&empty, &left, &nat(20));

    // Assert
    assert!(
        matches!(result, Err(CheckError::FuelExhausted)),
        "燃料耗尽必须报失败，不能静默判否或判等"
    );
}

#[test]
fn test_valid_proof_is_reproducible_across_kernels() {
    // Arrange
    let signature = prelude();
    let empty = Context::new();
    let proposition = eq_type(Term::constant("Nat"), nat(0), nat(0));
    let proof = Term::apps(
        Term::constant("Eq.refl"),
        vec![Term::constant("Nat"), nat(0)],
    );

    // Act
    let first = Kernel::new(&signature)
        .expect("前导应通过内核校验")
        .check_proof(&empty, &proposition, &proof)
        .expect("合法证明应被接受");
    let second = Kernel::new(&signature)
        .expect("前导应通过内核校验")
        .check_proof(&empty, &proposition, &proof)
        .expect("合法证明应被接受");

    // Assert
    assert_eq!(first, second, "同一证明的检查结果应可复现");
}
