//! 内核检查测试 — RFC-011c §5.2、§5.3、§5.4、§5.7
//!
//! 判据来源：§5.2（Π/Σ 规则）、§4.5（宇宙与累积）、§5.3（归纳族/递归子）、
//! §5.4（定义相等）、§5.7（擦除纪律的 Proof 读数）。

use crate::middle::dep_core::check::Kernel;
use crate::middle::dep_core::context::Context;
use crate::middle::dep_core::signature::{Constructor, Inductive, Signature, SpaceRule};
use crate::middle::dep_core::term::{Binder, FieldType, FieldValue, Space, Term, Universe};
use crate::middle::dep_core::CheckError;

use super::support::{eq_type, named, nat, prelude, vec_type};

fn validated_kernel(signature: &Signature) -> Kernel<'_> {
    Kernel::new(signature).unwrap_or_else(|error| panic!("前导应通过内核校验：{}", error))
}

#[test]
fn test_pi_formation_uses_max_universe() {
    // Arrange
    let signature = prelude();
    let kernel = validated_kernel(&signature);
    let empty = Context::new();
    let pi = Term::pi(Binder::named("x"), Term::sort(0), Term::sort(0));

    // Act
    let inferred = kernel.infer(&empty, &pi).expect("Π 类型应能推断");

    // Assert
    assert_eq!(
        inferred,
        Term::sort(1),
        "Π(x : Type_0). Type_0 应位于 Type_1"
    );
}

#[test]
fn test_identity_lambda_checks_against_function_type() {
    // Arrange
    let signature = prelude();
    let kernel = validated_kernel(&signature);
    let empty = Context::new();
    let identity = Term::lam(Binder::named("x"), Term::constant("Nat"), Term::var(0));
    let expected = Term::pi(
        Binder::named("x"),
        Term::constant("Nat"),
        Term::constant("Nat"),
    );

    // Act
    let checked = kernel
        .check(&empty, &identity, &expected)
        .expect("恒等函数应通过检查");

    // Assert
    assert_eq!(checked.ty, expected, "检查结果的类型应是声明的函数类型");
    assert_eq!(
        checked.space,
        Some(Space::Data),
        "Nat -> Nat 的用途读数应是 Data"
    );
}

#[test]
fn test_application_infers_codomain_substitution() {
    // Arrange
    let signature = prelude();
    let kernel = validated_kernel(&signature);
    let empty = Context::new();
    let identity = Term::lam(Binder::named("x"), Term::constant("Nat"), Term::var(0));
    let application = Term::app(identity, Term::constant("zero"));

    // Act
    let inferred = kernel.infer(&empty, &application).expect("应用应能推断");

    // Assert
    assert_eq!(inferred, Term::constant("Nat"), "应用结果应是返回类型 Nat");
    assert!(
        kernel
            .is_defeq(&empty, &application, &Term::constant("zero"))
            .expect("β 归约应可判定"),
        "应用应β归约为 zero"
    );
}

#[test]
fn test_cumulativity_accepts_type_at_higher_universe() {
    // Arrange
    let signature = prelude();
    let kernel = validated_kernel(&signature);
    let empty = Context::new();

    // Act
    let checked = kernel
        .check(&empty, &Term::constant("Nat"), &Term::sort(1))
        .expect("累积性应接受 Type_0 位于 Type_1");

    // Assert
    assert_eq!(checked.ty, Term::sort(1), "检查结果的类型应是 Type_1");
}

#[test]
fn test_type_in_its_own_universe_is_rejected() {
    // Arrange
    let signature = prelude();
    let kernel = validated_kernel(&signature);
    let empty = Context::new();

    // Act
    let result = kernel.check(&empty, &Term::sort(0), &Term::sort(0));

    // Assert
    assert!(
        matches!(result, Err(CheckError::TypeMismatch { .. })),
        "Type_0 : Type_0 应被拒绝"
    );
}

#[test]
fn test_lambda_domain_mismatch_is_rejected() {
    // Arrange
    let signature = prelude();
    let kernel = validated_kernel(&signature);
    let empty = Context::new();
    let identity = Term::lam(Binder::named("x"), Term::constant("Nat"), Term::var(0));
    let expected = Term::pi(Binder::named("x"), Term::sort(0), Term::sort(0));

    // Act
    let result = kernel.check(&empty, &identity, &expected);

    // Assert
    assert!(
        matches!(result, Err(CheckError::TypeMismatch { .. })),
        "形参类型 Nat 与期望 Type_0 不符应被拒绝"
    );
}

#[test]
fn test_record_projection_substitutes_previous_fields() {
    // Arrange：{ n : Nat, v : Vec(Nat, n) } 的值与投影
    let signature = prelude();
    let kernel = validated_kernel(&signature);
    let empty = Context::new();
    let record_type = Term::record_type(vec![
        FieldType::new("n", Term::constant("Nat")),
        FieldType::new("v", vec_type(Term::constant("Nat"), Term::var(0))),
    ]);
    let context = empty.push("r", record_type, false);

    // Act
    let inferred = kernel
        .infer(&context, &Term::proj(Term::var(0), 1))
        .expect("投影应能推断");

    // Assert
    assert_eq!(
        inferred,
        vec_type(Term::constant("Nat"), Term::proj(Term::var(0), 0)),
        "v 的类型应把 n 替换为对同一记录的投影"
    );
}

#[test]
fn test_record_rejects_wrong_field_type() {
    // Arrange
    let signature = prelude();
    let kernel = validated_kernel(&signature);
    let empty = Context::new();
    let record_type = Term::record_type(vec![FieldType::new("n", Term::constant("Nat"))]);
    let value = Term::record(vec![FieldValue::new("n", Term::constant("Nat"))]);

    // Act
    let result = kernel.check(&empty, &value, &record_type);

    // Assert
    assert!(
        matches!(result, Err(CheckError::TypeMismatch { .. })),
        "把类型 Nat 当成值应被拒绝"
    );
}

#[test]
fn test_proof_irrelevance_identifies_same_proposition() {
    // Arrange：上下文里有两个同命题的证明
    let signature = prelude();
    let kernel = validated_kernel(&signature);
    let proposition = eq_type(
        Term::constant("Nat"),
        Term::constant("zero"),
        Term::constant("zero"),
    );
    let context =
        Context::new()
            .push("h1", proposition.clone(), false)
            .push("h2", proposition, false);

    // Act
    let equal = kernel
        .is_defeq(&context, &Term::var(1), &Term::var(0))
        .expect("证明无关应可判定");

    // Assert
    assert!(equal, "同一命题的两个证明应定义相等");
}

#[test]
fn test_check_proof_accepts_hypothesis() {
    // Arrange
    let signature = prelude();
    let kernel = validated_kernel(&signature);
    let proposition = eq_type(
        Term::constant("Nat"),
        Term::constant("zero"),
        Term::constant("zero"),
    );
    let context = Context::new().push("h", proposition.clone(), false);

    // Act
    let proof = kernel
        .check_proof(&context, &proposition, &Term::var(0))
        .expect("上下文里的假设应能作证明");

    // Assert
    assert_eq!(proof.proposition, proposition, "证明应记录被证明的命题");
    assert_eq!(
        proof.proof.space,
        Some(Space::Proof),
        "证明项的用途读数应是 Proof"
    );
}

#[test]
fn test_check_proof_rejects_data_type() {
    // Arrange
    let signature = prelude();
    let kernel = validated_kernel(&signature);
    let empty = Context::new();

    // Act
    let result = kernel.check_proof(&empty, &Term::constant("Nat"), &Term::constant("zero"));

    // Assert
    assert!(
        matches!(result, Err(CheckError::NotAProposition { .. })),
        "Nat 是数据读数，不能作为命题"
    );
}

#[test]
fn test_recursor_reduces_addition() {
    // Arrange
    let signature = prelude();
    let kernel = validated_kernel(&signature);
    let empty = Context::new();
    let sum = Term::apps(Term::constant("add"), vec![nat(2), nat(3)]);

    // Act
    let equal = kernel
        .is_defeq(&empty, &sum, &nat(5))
        .expect("add 的归约应可判定");

    // Assert
    assert!(equal, "add(2, 3) 应ι归约为 5");
}

#[test]
fn test_recursor_reduces_multiplication() {
    // Arrange
    let signature = prelude();
    let kernel = validated_kernel(&signature);
    let empty = Context::new();
    let product = Term::apps(Term::constant("mul"), vec![nat(2), nat(3)]);

    // Act
    let equal = kernel
        .is_defeq(&empty, &product, &nat(6))
        .expect("mul 的归约应可判定");

    // Assert
    assert!(equal, "mul(2, 3) 应ι归约为 6");
}

#[test]
fn test_recursor_requires_every_constructor_case() {
    // Arrange：Nat 有两个构造子，只给一个 case
    let signature = prelude();
    let kernel = validated_kernel(&signature);
    let empty = Context::new();
    let recursor = Term::rec(
        "Nat".into(),
        Term::lam(
            Binder::anonymous(),
            Term::constant("Nat"),
            Term::constant("Nat"),
        ),
        vec![Term::constant("zero")],
        Term::constant("zero"),
    );

    // Act
    let result = kernel.infer(&empty, &recursor);

    // Assert
    assert!(
        matches!(result, Err(CheckError::RecursorShape { .. })),
        "缺少构造子 case 应被拒绝"
    );
}

#[test]
fn test_family_application_space_uses_family_rule() {
    // Arrange
    let signature = prelude();
    let kernel = validated_kernel(&signature);
    let empty = Context::new();

    // Act
    let applied = kernel
        .space_of(
            &empty,
            &vec_type(Term::constant("Nat"), Term::constant("zero")),
        )
        .expect("家族应用的读数应可判定");
    let constructor = kernel
        .space_of(&empty, &Term::constant("Vec"))
        .expect("未应用的家族读数应可判定");

    // Assert
    assert_eq!(applied, Some(Space::Data), "Vec(Nat, 0) 的居民应是数据");
    assert_eq!(
        constructor,
        Some(Space::TypeLevel),
        "未应用的 Vec 是类型构造子，读数应是 TypeLevel"
    );
}

#[test]
fn test_universe_space_is_type_level() {
    // Arrange
    let signature = prelude();
    let kernel = validated_kernel(&signature);
    let empty = Context::new();

    // Act
    let space = kernel
        .space_of(&empty, &Term::sort(0))
        .expect("宇宙的读数应可判定");

    // Assert
    assert_eq!(
        space,
        Some(Space::TypeLevel),
        "宇宙的居民是类型，读数应是 TypeLevel"
    );
}

#[test]
fn test_space_join_over_type_arguments() {
    // Arrange：登记 And 形态的族，读数是实参 space 的 join
    let mut signature = prelude();
    let and = Inductive::new(
        "And",
        vec![named("P"), named("Q")],
        vec![Term::sort(0), Term::sort(0)],
        Universe::ZERO,
        vec![Constructor::new(
            "pair",
            vec![
                Binder::named("P").with_implicit(true),
                Binder::named("Q").with_implicit(true),
            ],
            vec![Term::sort(0), Term::sort(0)],
            vec![named("p"), named("q")],
            vec![Term::var(1), Term::var(1)],
            vec![Term::var(3), Term::var(2)],
        )],
        SpaceRule::JoinArgs(vec![0, 1]),
    );
    signature
        .declare_inductive(and)
        .expect("And 形态的族应能登记");
    let kernel = validated_kernel(&signature);
    let empty = Context::new();
    let proposition = eq_type(
        Term::constant("Nat"),
        Term::constant("zero"),
        Term::constant("zero"),
    );
    let proof_pair = Term::apps(
        Term::constant("And"),
        vec![proposition.clone(), proposition],
    );

    // Act
    let proof_space = kernel
        .space_of(&empty, &proof_pair)
        .expect("用途读数应可判定");

    // Assert
    assert_eq!(
        proof_space,
        Some(Space::Proof),
        "两个 Proof 实参的 And 应是 Proof"
    );
}
