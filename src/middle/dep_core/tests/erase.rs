//! 擦除测试 — RFC-011c §5.7
//!
//! 判据：类型/索引/证明在运行期擦除；数据字段保留；投影序号按擦除后的记录重排。
//! 空间未知时保守保留（不丢运行期数据）。

use std::rc::Rc;

use crate::middle::dep_core::check::Kernel;
use crate::middle::dep_core::context::Context;
use crate::middle::dep_core::erase::{erase, ErasedField, ErasedTerm};
use crate::middle::dep_core::signature::Signature;
use crate::middle::dep_core::term::{Binder, FieldType, FieldValue, Space, Term};
use crate::middle::dep_core::CheckError;

use super::support::{eq_type, implicit, named, nat, prelude};

fn validated(signature: &Signature) -> Kernel<'_> {
    Kernel::new(signature).unwrap_or_else(|error| panic!("前导应通过内核校验：{}", error))
}

#[test]
fn test_proof_lambda_erases_to_nothing() {
    // Arrange
    let signature = prelude();
    let kernel = validated(&signature);
    let empty = Context::new();
    let proposition = eq_type(Term::constant("Nat"), nat(0), nat(0));
    let ty = Term::pi(named("h"), proposition.clone(), proposition.clone());
    let term = Term::lam(named("h"), proposition, Term::var(0));

    // Act
    let erased = erase(&kernel, &empty, &term, &ty).expect("擦除应可判定");

    // Assert
    assert_eq!(erased, None, "Proof 空间的 lambda 应整体擦除");
}

#[test]
fn test_record_drops_proof_field_and_keeps_data() {
    // Arrange
    let signature = prelude();
    let kernel = validated(&signature);
    let empty = Context::new();
    let proposition = eq_type(Term::constant("Nat"), nat(0), nat(0));
    let ty = Term::record_type(vec![
        FieldType::new("proof", proposition),
        FieldType::new("payload", Term::constant("Nat")),
    ]);
    let term = Term::record(vec![
        FieldValue::new("proof", Term::constant("Eq.refl")),
        FieldValue::new("payload", nat(0)),
    ]);

    // Act
    let erased = erase(&kernel, &empty, &term, &ty)
        .expect("擦除应可判定")
        .expect("记录里有数据字段，应保留");

    // Assert
    assert_eq!(
        erased,
        ErasedTerm::Record(vec![ErasedField {
            name: "payload".to_string(),
            value: ErasedTerm::Const("Nat.zero".into()),
        }]),
        "证明字段应擦除，数据字段应保留"
    );
}

#[test]
fn test_proof_argument_is_dropped_from_application() {
    // Arrange：f : (h : Eq(Nat,0,0)) -> Nat
    let mut signature = prelude();
    let proposition = eq_type(Term::constant("Nat"), nat(0), nat(0));
    let function_ty = Term::pi(named("h"), proposition.clone(), Term::constant("Nat"));
    signature
        .declare_axiom("f", function_ty, Some(Space::Data))
        .expect("f 公理应能登记");
    let kernel = validated(&signature);
    let empty = Context::new();
    let term = Term::app(Term::constant("f"), Term::constant("Eq.refl"));

    // Act
    let erased = erase(&kernel, &empty, &term, &Term::constant("Nat"))
        .expect("擦除应可判定")
        .expect("结果是数据，应保留");

    // Assert
    assert_eq!(
        erased,
        ErasedTerm::Const("f".into()),
        "Proof 实参应从应用里去掉"
    );
}

#[test]
fn test_projection_index_is_remapped_after_erasure() {
    // Arrange：r : { proof : Eq(Nat,0,0), x : Nat, y : Nat }；投影 r.y
    let signature = prelude();
    let kernel = validated(&signature);
    let proposition = eq_type(Term::constant("Nat"), nat(0), nat(0));
    let record_ty = Term::record_type(vec![
        FieldType::new("proof", proposition),
        FieldType::new("x", Term::constant("Nat")),
        FieldType::new("y", Term::constant("Nat")),
    ]);
    let context = Context::new().push("r", record_ty, false);
    let term = Term::proj(Term::var(0), 2);

    // Act
    let erased = erase(&kernel, &context, &term, &Term::constant("Nat"))
        .expect("擦除应可判定")
        .expect("投影结果是数据，应保留");

    // Assert
    assert_eq!(
        erased,
        ErasedTerm::Proj(Rc::new(ErasedTerm::Var(0)), 1),
        "证明字段擦除后，y 的位置应从 2 变成 1"
    );
}

#[test]
fn test_vector_constructor_keeps_only_data_arguments() {
    // Arrange：Vec(Nat,1).cons(Nat, 0, zero, Vec.nil(Nat))
    let signature = prelude();
    let kernel = validated(&signature);
    let empty = Context::new();
    let nil = Term::apps(Term::constant("Vec.nil"), vec![Term::constant("Nat")]);
    let term = Term::apps(
        Term::constant("Vec.cons"),
        vec![Term::constant("Nat"), nat(0), nat(0), nil],
    );
    let ty = Term::apps(Term::constant("Vec"), vec![Term::constant("Nat"), nat(1)]);

    // Act
    let erased = erase(&kernel, &empty, &term, &ty)
        .expect("擦除应可判定")
        .expect("Vec 的居民是数据，应保留");

    // Assert
    let expected = ErasedTerm::App(
        Rc::new(ErasedTerm::App(
            Rc::new(ErasedTerm::Const("Vec.cons".into())),
            Rc::new(ErasedTerm::Const("Nat.zero".into())),
        )),
        Rc::new(ErasedTerm::Const("Vec.nil".into())),
    );
    assert_eq!(
        erased, expected,
        "类型参数 T 与长度索引 k 应擦除，head 与 tail 应保留"
    );
}

#[test]
fn test_type_argument_is_dropped_from_polymorphic_application() {
    // Arrange：id : (T : Type 隐式) -> (x : T) -> T；id(Nat)(zero)
    let mut signature = prelude();
    let id_ty = Term::pi(
        implicit("T"),
        Term::sort(0),
        Term::pi(named("x"), Term::var(0), Term::var(1)),
    );
    signature
        .declare_axiom("id", id_ty, Some(Space::Data))
        .expect("id 公理应能登记");
    let kernel = validated(&signature);
    let empty = Context::new();
    let term = Term::app(
        Term::apps(Term::constant("id"), vec![Term::constant("Nat")]),
        nat(0),
    );

    // Act
    let erased = erase(&kernel, &empty, &term, &Term::constant("Nat"))
        .expect("擦除应可判定")
        .expect("结果是数据，应保留");

    // Assert
    assert_eq!(
        erased,
        ErasedTerm::App(
            Rc::new(ErasedTerm::Const("id".into())),
            Rc::new(ErasedTerm::Const("Nat.zero".into())),
        ),
        "隐式类型实参应擦除，数据实参应保留"
    );
}

#[test]
fn test_unknown_space_is_conservatively_kept() {
    // Arrange：Γ = (T : Type), (x : T)
    let signature = prelude();
    let kernel = validated(&signature);
    let context = Context::new()
        .push("T", Term::sort(0), true)
        .push("x", Term::var(0), false);

    // Act
    let erased =
        erase(&kernel, &context, &Term::var(0), &Term::var(1)).expect("读数未知时应保守保留");

    // Assert
    assert_eq!(
        erased,
        Some(ErasedTerm::Var(0)),
        "类型变量没有登记读数，不能丢数据"
    );
}

#[test]
fn test_type_constructor_erases_to_nothing() {
    // Arrange
    let signature = prelude();
    let kernel = validated(&signature);
    let empty = Context::new();
    let family_ty = kernel
        .infer(&empty, &Term::constant("Vec"))
        .expect("Vec 的类型应能推断");

    // Act
    let erased = erase(&kernel, &empty, &Term::constant("Vec"), &family_ty).expect("擦除应可判定");

    // Assert
    assert_eq!(erased, None, "类型构造子整体擦除");
}

#[test]
fn test_erasure_rejects_dropped_binder_used_as_data() {
    // Arrange：λ (k : Nat 隐式). k；隐式索引若被运行期数据引用，不能静默擦除
    let signature = prelude();
    let kernel = validated(&signature);
    let empty = Context::new();
    let ty = Term::pi(implicit("k"), Term::constant("Nat"), Term::constant("Nat"));
    let term = Term::lam(implicit("k"), Term::constant("Nat"), Term::var(0));

    // Act
    let result = erase(&kernel, &empty, &term, &ty);

    // Assert
    assert!(
        matches!(result, Err(CheckError::ErasureRestriction { .. })),
        "被擦除的绑定仍被数据引用时应保守拒绝，而不是留下悬空变量"
    );
}

#[test]
fn test_proof_family_eliminated_into_data_is_rejected() {
    // Arrange：Void 消去到 Nat；Void 是 Proof 族，运行期没有可消去的值
    let signature = prelude();
    let kernel = validated(&signature);
    let empty = Context::new();
    let motive = Term::lam(
        Binder::anonymous(),
        Term::constant("Void"),
        Term::constant("Nat"),
    );
    let term = Term::rec(
        "Void".into(),
        motive,
        vec![Term::constant("Nat.zero")],
        Term::constant("Void.unit"),
    );

    // Act
    let result = erase(&kernel, &empty, &term, &Term::constant("Nat"));

    // Assert
    assert!(
        matches!(result, Err(CheckError::ErasureRestriction { .. })),
        "Proof 族消去到数据应保守拒绝，而不是静默丢掉运行期值"
    );
}
