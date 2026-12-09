//! 归约与定义相等测试 — RFC-011c §5.4
//!
//! 判据来源：§5.4（β/δ/ι/η/证明无关）。

use crate::middle::dep_core::check::Kernel;
use crate::middle::dep_core::context::Context;
use crate::middle::dep_core::signature::{Signature, Transparency};
use crate::middle::dep_core::term::{Binder, Term};

use super::support::{nat, prelude};

fn validated_kernel(signature: &Signature) -> Kernel<'_> {
    Kernel::new(signature).unwrap_or_else(|error| panic!("前导应通过内核校验：{}", error))
}

#[test]
fn test_eta_equivalence_identifies_function_with_expansion() {
    // Arrange：上下文里有 f : Nat -> Nat，比较 f 与 λ(x : Nat). f x
    let signature = prelude();
    let kernel = validated_kernel(&signature);
    let context = Context::new().push(
        "f",
        Term::pi(
            Binder::named("x"),
            Term::constant("Nat"),
            Term::constant("Nat"),
        ),
        false,
    );
    let eta_expansion = Term::lam(
        Binder::named("x"),
        Term::constant("Nat"),
        Term::app(Term::var(1), Term::var(0)),
    );

    // Act
    let equal = kernel
        .is_defeq(&context, &Term::var(0), &eta_expansion)
        .expect("η 等价应可判定");

    // Assert
    assert!(equal, "f 应与其 η 展开定义相等");
}

#[test]
fn test_transparent_definition_unfolds() {
    // Arrange：two : Nat = succ(zero)（transparent）
    let mut signature = prelude();
    signature
        .declare_definition(
            "two",
            Term::constant("Nat"),
            nat(2),
            Transparency::Transparent,
        )
        .expect("transparent 定义应能登记");
    let kernel = validated_kernel(&signature);
    let empty = Context::new();

    // Act
    let equal = kernel
        .is_defeq(&empty, &Term::constant("two"), &nat(2))
        .expect("δ 展开应可判定");

    // Assert
    assert!(equal, "transparent 定义应参与 δ 展开");
}

#[test]
fn test_opaque_definition_does_not_unfold() {
    // Arrange：secret : Nat = succ(zero)（opaque）
    let mut signature = prelude();
    signature
        .declare_definition(
            "secret",
            Term::constant("Nat"),
            nat(2),
            Transparency::Opaque,
        )
        .expect("opaque 定义应能登记");
    let kernel = validated_kernel(&signature);
    let empty = Context::new();

    // Act
    let equal = kernel
        .is_defeq(&empty, &Term::constant("secret"), &nat(2))
        .expect("δ 展开应可判定");

    // Assert
    assert!(!equal, "opaque 定义不应参与 δ 展开");
}

#[test]
fn test_normalize_computes_addition() {
    // Arrange
    let signature = prelude();
    let kernel = validated_kernel(&signature);
    let sum = Term::apps(Term::constant("add"), vec![nat(2), nat(3)]);

    // Act
    let normalized =
        crate::middle::dep_core::reduce::normalize(&kernel, &sum).expect("强规范化应成功");

    // Assert
    assert_eq!(normalized, nat(5), "add(2, 3) 的范式应是 5");
}

#[test]
fn test_transparent_cycle_is_rejected() {
    // Arrange：a 引用 b、b 引用 a，且都是 transparent
    let mut signature = Signature::new();
    signature
        .declare_axiom("Nat", Term::sort(0), None)
        .expect("Nat 公理应能登记");
    signature
        .declare_definition(
            "a",
            Term::constant("Nat"),
            Term::constant("b"),
            Transparency::Transparent,
        )
        .expect("a 应能登记");
    signature
        .declare_definition(
            "b",
            Term::constant("Nat"),
            Term::constant("a"),
            Transparency::Transparent,
        )
        .expect("b 应能登记");

    // Act
    let result = Kernel::new(&signature);

    // Assert
    assert!(result.is_err(), "transparent 定义之间的循环应被拒绝");
}
