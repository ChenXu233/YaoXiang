//! 双向 elaboration / 元变量 / 隐式参数测试 — RFC-011c §5.6
//!
//! 判据来源：§5.6（双向检查、隐式参数、索引统一）。

use crate::middle::dep_core::context::Context;
use crate::middle::dep_core::elaborate::Elaborator;
use crate::middle::dep_core::signature::Signature;
use crate::middle::dep_core::term::{Binder, Term};
use crate::middle::dep_core::CheckError;

use super::support::{implicit, named, nat, prelude, vec_type};

fn implicit_identity() -> Term {
    Term::pi(
        implicit("T"),
        Term::sort(0),
        Term::pi(named("x"), Term::var(0), Term::var(1)),
    )
}

fn signature_with_identity() -> Signature {
    let mut signature = prelude();
    signature
        .declare_axiom("id", implicit_identity(), None)
        .expect("id 公理应能登记");
    signature
}

#[test]
fn test_implicit_type_argument_inferred_from_argument() {
    // Arrange
    let signature = signature_with_identity();
    let mut elaborator = Elaborator::new(&signature).expect("elaborator 应能建立");
    let empty = Context::new();
    let application = Term::app(Term::constant("id"), Term::constant("Nat.zero"));

    // Act
    let (term, ty) = elaborator
        .infer(&empty, &application)
        .expect("应能推断 id(zero)");
    let term = elaborator
        .finish(empty.len(), &term)
        .expect("不应留下元变量");
    let ty = elaborator.finish(empty.len(), &ty).expect("不应留下元变量");

    // Assert
    assert_eq!(
        term,
        Term::apps(
            Term::constant("id"),
            vec![Term::constant("Nat"), Term::constant("Nat.zero")]
        ),
        "隐式 T 应由实参推断为 Nat"
    );
    assert_eq!(ty, Term::constant("Nat"), "结果类型应是 Nat");
}

#[test]
fn test_implicit_binder_wrapped_in_check_mode() {
    // Arrange：在包装后的作用域里，λ(x : T). x
    let signature = signature_with_identity();
    let mut elaborator = Elaborator::new(&signature).expect("elaborator 应能建立");
    let empty = Context::new();
    let body = Term::lam(Binder::named("x"), Term::var(0), Term::var(0));

    // Act
    let elaborated = elaborator
        .check(&empty, &body, &implicit_identity())
        .expect("应能按隐式 Π 检查 lambda");
    let elaborated = elaborator
        .finish(empty.len(), &elaborated)
        .expect("不应留下元变量");

    // Assert
    let expected = Term::lam(
        implicit("T"),
        Term::sort(0),
        Term::lam(Binder::named("x"), Term::var(0), Term::var(0)),
    );
    assert_eq!(elaborated, expected, "应补出隐式 T 的 lambda");
    elaborator
        .kernel()
        .check(&empty, &elaborated, &implicit_identity())
        .expect("内核应接受补全后的项");
}

#[test]
fn test_constructor_index_inferred_from_expected_type() {
    // Arrange
    let signature = prelude();
    let mut elaborator = Elaborator::new(&signature).expect("elaborator 应能建立");
    let empty = Context::new();
    let expected = vec_type(Term::constant("Nat"), Term::constant("Nat.zero"));

    // Act
    let elaborated = elaborator
        .check(&empty, &Term::constant("Vec.nil"), &expected)
        .expect("应能从期望类型推断空向量的元素类型");
    let elaborated = elaborator
        .finish(empty.len(), &elaborated)
        .expect("不应留下元变量");

    // Assert
    assert_eq!(
        elaborated,
        Term::app(Term::constant("Vec.nil"), Term::constant("Nat")),
        "隐式 T 应被推断为 Nat"
    );
}

#[test]
fn test_constructor_indices_inferred_for_cons() {
    // Arrange
    let signature = prelude();
    let mut elaborator = Elaborator::new(&signature).expect("elaborator 应能建立");
    let empty = Context::new();
    let expected = vec_type(Term::constant("Nat"), nat(1));
    let term = Term::apps(
        Term::constant("Vec.cons"),
        vec![nat(0), Term::constant("Vec.nil")],
    );

    // Act
    let elaborated = elaborator
        .check(&empty, &term, &expected)
        .expect("应能从尾向量与期望类型推出 k 与 T");
    let elaborated = elaborator
        .finish(empty.len(), &elaborated)
        .expect("不应留下元变量");

    // Assert
    assert_eq!(
        elaborated,
        Term::apps(
            Term::constant("Vec.cons"),
            vec![
                Term::constant("Nat"),
                nat(0),
                nat(0),
                Term::app(Term::constant("Vec.nil"), Term::constant("Nat")),
            ]
        ),
        "T 应为 Nat、k 应为 0"
    );
}

#[test]
fn test_unsolved_implicit_argument_is_rejected() {
    // Arrange：phantom : (T : Type 隐式) -> Nat，T 不出现在结果里
    let mut signature = prelude();
    signature
        .declare_axiom(
            "phantom",
            Term::pi(implicit("T"), Term::sort(0), Term::constant("Nat")),
            None,
        )
        .expect("phantom 公理应能登记");
    let mut elaborator = Elaborator::new(&signature).expect("elaborator 应能建立");
    let empty = Context::new();

    // Act
    let elaborated = elaborator
        .check(&empty, &Term::constant("phantom"), &Term::constant("Nat"))
        .expect("检查本身应通过");
    let result = elaborator.finish(empty.len(), &elaborated);

    // Assert
    assert!(
        matches!(result, Err(CheckError::UnsolvedMetavariable { .. })),
        "无法推断的隐式参数应在收口时报错"
    );
}

#[test]
fn test_index_mismatch_is_rejected() {
    // Arrange
    let signature = prelude();
    let mut elaborator = Elaborator::new(&signature).expect("elaborator 应能建立");
    let empty = Context::new();
    let expected = vec_type(Term::constant("Nat"), nat(1));

    // Act
    let result = elaborator.check(&empty, &Term::constant("Vec.nil"), &expected);

    // Assert
    assert!(
        matches!(result, Err(CheckError::TypeMismatch { .. })),
        "nil 的索引 0 与期望 1 不一致应报类型不匹配"
    );
}

#[test]
fn test_recursor_elaboration_checks_cases() {
    // Arrange
    let signature = prelude();
    let mut elaborator = Elaborator::new(&signature).expect("elaborator 应能建立");
    let empty = Context::new();
    let recursor = Term::rec(
        "Nat".into(),
        Term::lam(
            Binder::anonymous(),
            Term::constant("Nat"),
            Term::constant("Nat"),
        ),
        vec![
            Term::constant("Nat.zero"),
            Term::lam(
                Binder::named("pred"),
                Term::constant("Nat"),
                Term::lam(
                    Binder::named("ih"),
                    Term::constant("Nat"),
                    Term::app(Term::constant("Nat.succ"), Term::var(0)),
                ),
            ),
        ],
        Term::constant("Nat.zero"),
    );

    // Act
    let (term, ty) = elaborator.infer(&empty, &recursor).expect("递归子应能推断");
    let term = elaborator
        .finish(empty.len(), &term)
        .expect("不应留下元变量");
    let ty = elaborator.finish(empty.len(), &ty).expect("不应留下元变量");

    // Assert
    assert!(
        elaborator
            .kernel()
            .is_defeq(&empty, &ty, &Term::constant("Nat"))
            .expect("结果类型应可比较"),
        "递归子的结果类型应归约为 Nat"
    );
    elaborator
        .kernel()
        .check(&empty, &term, &ty)
        .expect("内核应接受 elaboration 产出的递归子项");
}
