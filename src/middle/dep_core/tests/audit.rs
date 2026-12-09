//! opaque 审计、终止与索引正性测试 — RFC-011c §5.5、§5.7、§5.11
//!
//! 判据：证明项只能引用已审计的 opaque 常量；transparent 定义不得自引用；
//! 族不得出现在自己的索引参数类型或构造子的自由索引变量类型里。

use crate::middle::dep_core::check::Kernel;
use crate::middle::dep_core::context::Context;
use crate::middle::dep_core::signature::{
    opaque_fingerprint, Constructor, Inductive, SpaceRule, Transparency,
};
use crate::middle::dep_core::term::{ConstId, Space, Term, Universe};
use crate::middle::dep_core::CheckError;

use super::support::{eq_type, implicit, named, nat, prelude};

#[test]
fn test_opaque_reference_in_proof_requires_audit() {
    // Arrange
    let mut signature = prelude();
    signature
        .declare_definition(
            "secret",
            Term::constant("Nat"),
            nat(0),
            Transparency::Opaque,
        )
        .expect("opaque 定义应能登记");
    let proposition = eq_type(
        Term::constant("Nat"),
        Term::constant("secret"),
        Term::constant("secret"),
    );
    let proof = Term::apps(
        Term::constant("Eq.refl"),
        vec![Term::constant("Nat"), Term::constant("secret")],
    );
    let empty = Context::new();

    // Act
    let kernel = Kernel::new(&signature).expect("签名应合法");
    let result = kernel.check_proof(&empty, &proposition, &proof);

    // Assert
    assert!(
        matches!(result, Err(CheckError::UnregisteredOpaque { .. })),
        "未审计的 opaque 常量不得进入证明"
    );
}

#[test]
fn test_audited_opaque_reference_is_accepted() {
    // Arrange
    let mut signature = prelude();
    signature
        .declare_definition(
            "secret",
            Term::constant("Nat"),
            nat(0),
            Transparency::Opaque,
        )
        .expect("opaque 定义应能登记");
    signature
        .audit_opaque(&ConstId::new("secret"))
        .expect("opaque 审计应成功");
    let proposition = eq_type(
        Term::constant("Nat"),
        Term::constant("secret"),
        Term::constant("secret"),
    );
    let proof = Term::apps(
        Term::constant("Eq.refl"),
        vec![Term::constant("Nat"), Term::constant("secret")],
    );
    let empty = Context::new();

    // Act
    let kernel = Kernel::new(&signature).expect("审计后签名应合法");
    let checked = kernel
        .check_proof(&empty, &proposition, &proof)
        .expect("已审计的 opaque 引用应被接受");

    // Assert
    assert_eq!(
        checked.proof.space,
        Some(Space::Proof),
        "证明项应记录 Proof 读数"
    );
}

#[test]
fn test_opaque_reference_through_transparent_definition_requires_audit() {
    // Arrange：via : Nat = secret（transparent），证明引用 via
    let mut signature = prelude();
    signature
        .declare_definition(
            "secret",
            Term::constant("Nat"),
            nat(0),
            Transparency::Opaque,
        )
        .expect("opaque 定义应能登记");
    signature
        .declare_definition(
            "via",
            Term::constant("Nat"),
            Term::constant("secret"),
            Transparency::Transparent,
        )
        .expect("transparent 定义应能登记");
    let proposition = eq_type(
        Term::constant("Nat"),
        Term::constant("via"),
        Term::constant("via"),
    );
    let proof = Term::apps(
        Term::constant("Eq.refl"),
        vec![Term::constant("Nat"), Term::constant("via")],
    );
    let empty = Context::new();
    let kernel = Kernel::new(&signature).expect("签名应合法");

    // Act
    let result = kernel.check_proof(&empty, &proposition, &proof);

    // Assert
    assert!(
        matches!(result, Err(CheckError::UnregisteredOpaque { .. })),
        "经 transparent 定义转引用的 opaque 也必须先审计"
    );
}

#[test]
fn test_opaque_fingerprint_changes_with_body() {
    // Arrange
    let name = ConstId::new("secret");
    let ty = Term::constant("Nat");

    // Act
    let first = opaque_fingerprint(&name, &ty, &nat(0));
    let second = opaque_fingerprint(&name, &ty, &nat(1));
    let repeated = opaque_fingerprint(&name, &ty, &nat(0));

    // Assert
    assert_ne!(first, second, "改写 opaque 的体应改变审计指纹");
    assert_eq!(first, repeated, "同一声明应得到同一指纹");
}

#[test]
fn test_self_referential_transparent_definition_is_rejected() {
    // Arrange：loop : Nat -> Nat = loop(0)
    let mut signature = prelude();
    signature
        .declare_definition(
            "loop",
            Term::pi(named("n"), Term::constant("Nat"), Term::constant("Nat")),
            Term::app(Term::constant("loop"), nat(0)),
            Transparency::Transparent,
        )
        .expect("定义应能登记");

    // Act
    let result = Kernel::new(&signature);

    // Assert
    assert!(
        matches!(result, Err(CheckError::InvalidDeclaration { .. })),
        "transparent 定义不得自引用；结构递归只能用递归子"
    );
}

#[test]
fn test_family_in_own_index_parameter_type_is_rejected() {
    // Arrange：Bad : (self : Bad) -> Type
    let mut signature = crate::middle::dep_core::signature::Signature::new();
    let bad = Inductive::new(
        "Bad",
        vec![named("self")],
        vec![Term::constant("Bad")],
        Universe::ZERO,
        vec![],
        SpaceRule::Constant(Space::Data),
    );
    signature.declare_inductive(bad).expect("声明应能登记");

    // Act
    let result = Kernel::new(&signature);

    // Assert
    assert!(
        matches!(result, Err(CheckError::PositiveOccurrence { .. })),
        "族不得出现在自己的索引参数类型里"
    );
}

#[test]
fn test_family_in_constructor_index_binder_type_is_rejected() {
    // Arrange：D : (T : Type) -> Type = { c: (k : D(Nat)) -> D(Nat) }
    let mut signature = prelude();
    let d = Inductive::new(
        "D",
        vec![named("T")],
        vec![Term::sort(0)],
        Universe::ZERO,
        vec![Constructor::new(
            "D.c",
            vec![implicit("k")],
            vec![Term::apps(Term::constant("D"), vec![Term::constant("Nat")])],
            vec![],
            vec![],
            vec![Term::constant("Nat")],
        )],
        SpaceRule::Constant(Space::Data),
    );
    signature.declare_inductive(d).expect("声明应能登记");

    // Act
    let result = Kernel::new(&signature);

    // Assert
    assert!(
        matches!(result, Err(CheckError::PositiveOccurrence { .. })),
        "族不得出现在自由索引变量的类型里"
    );
}
