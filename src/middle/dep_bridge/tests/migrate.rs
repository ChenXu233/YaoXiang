//! 前端类型到核心的迁移测试 — RFC-011c §5.10
//!
//! 判据：PolyType 的泛化变成隐式 Π；DepFn 激活为 Π；精化谓词由接口提供；
//! 不可表达的类型显式登记 legacy。

use crate::frontend::core::types::const_data::{ConstExpr, ConstKind, ConstVarDef};
use crate::frontend::core::types::mono::{DepParam, MonoType, PolyType};
use crate::frontend::core::types::var::TypeVar;
use crate::middle::dep_bridge::{
    Lowerer, MigrateError, MigrationLedger, NoPredicates, PredicateLowering, Route,
};
use crate::middle::dep_core::check::Kernel;
use crate::middle::dep_core::context::Context;
use crate::middle::dep_core::prelude::{core_prelude, int_type, nat_term};
use crate::middle::dep_core::term::{Binder, FieldType, Term};

/// 测试用谓词编译器：把任意约束编译成 Eq(Int64, a, a)（引用第一个参数）。
struct StubPredicates;

impl PredicateLowering for StubPredicates {
    fn lower_predicate(
        &mut self,
        _constraint: &ConstExpr,
        parameters: &[String],
        outer_depth: usize,
    ) -> Result<Term, MigrateError> {
        let parameter = Term::var((outer_depth + parameters.len()) as u32);
        Ok(Term::apps(
            Term::constant("Eq"),
            vec![int_type(64), parameter.clone(), parameter],
        ))
    }
}

#[test]
fn test_poly_type_generalization_becomes_implicit_pi() {
    // Arrange：forall t0. t0 -> t0
    let signature = core_prelude().expect("前导声明应可构建");
    let variable = TypeVar::new(0);
    let poly = PolyType::new(
        vec![variable],
        MonoType::Fn {
            params: vec![MonoType::TypeVar(variable)],
            return_type: Box::new(MonoType::TypeVar(variable)),
        },
    );
    let mut predicates = NoPredicates;
    let mut lowerer = Lowerer::new(&signature, &mut predicates);

    // Act
    let lowered = lowerer.lower_poly_type(&poly).expect("类型方案应能迁移");

    // Assert
    let expected = Term::pi(
        Binder::named("t0").with_implicit(true),
        Term::sort(0),
        Term::pi(Binder::anonymous(), Term::var(0), Term::var(1)),
    );
    assert_eq!(lowered, expected, "HM 泛化应变成隐式 Π");
    Kernel::new(&signature)
        .expect("签名应合法")
        .infer(&Context::new(), &lowered)
        .expect("迁移产物应通过内核");
}

#[test]
fn test_poly_type_const_binder_becomes_implicit_pi() {
    // Arrange：forall N: Int. Int64
    let signature = core_prelude().expect("前导声明应可构建");
    let poly = PolyType::new_with_const(
        Vec::new(),
        vec![ConstVarDef::new("N".to_string(), ConstKind::Int(None), 0)],
        MonoType::Int(64),
    );
    let mut predicates = NoPredicates;
    let mut lowerer = Lowerer::new(&signature, &mut predicates);

    // Act
    let lowered = lowerer.lower_poly_type(&poly).expect("const 泛化应能迁移");

    // Assert
    let expected = Term::pi(
        Binder::named("N").with_implicit(true),
        int_type(64),
        int_type(64),
    );
    assert_eq!(lowered, expected, "const 泛化应变成隐式 Π");
}

#[test]
fn test_dep_fn_activation_builds_pi_telescope() {
    // Arrange
    let signature = core_prelude().expect("前导声明应可构建");
    let mut predicates = NoPredicates;
    let mut lowerer = Lowerer::new(&signature, &mut predicates);
    let params = vec![
        DepParam {
            name: "a".to_string(),
            ty: MonoType::Int(64),
        },
        DepParam {
            name: "b".to_string(),
            ty: MonoType::Int(64),
        },
    ];

    // Act
    let lowered = lowerer
        .lower_dep_fn(&params, &MonoType::Int(64))
        .expect("DepFn 应能迁移");

    // Assert
    let expected = Term::pi(
        Binder::named("a"),
        int_type(64),
        Term::pi(Binder::named("b"), int_type(64), int_type(64)),
    );
    assert_eq!(lowered, expected, "DepFn 的参数应按序成为 Π 绑定");
}

#[test]
fn test_dep_fn_refined_parameter_uses_predicate_lowering() {
    // Arrange：(a: Int64, b: { value: Int64, proof: a = a }) -> Int64
    let signature = core_prelude().expect("前导声明应可构建");
    let mut predicates = StubPredicates;
    let mut lowerer = Lowerer::new(&signature, &mut predicates);
    let params = vec![
        DepParam {
            name: "a".to_string(),
            ty: MonoType::Int(64),
        },
        DepParam {
            name: "b".to_string(),
            ty: MonoType::Refined {
                base: Box::new(MonoType::Int(64)),
                constraint: ConstExpr::NamedVar("a".to_string()),
            },
        },
    ];

    // Act
    let lowered = lowerer
        .lower_dep_fn(&params, &MonoType::Int(64))
        .expect("带精化参数的 DepFn 应能迁移");

    // Assert
    let proof = Term::apps(
        Term::constant("Eq"),
        vec![int_type(64), Term::var(1), Term::var(1)],
    );
    let expected = Term::pi(
        Binder::named("a"),
        int_type(64),
        Term::pi(
            Binder::named("b"),
            Term::record_type(vec![
                FieldType::new("value", int_type(64)),
                FieldType::new("proof", proof),
            ]),
            int_type(64),
        ),
    );
    assert_eq!(lowered, expected, "精化参数应落成 value + proof 的依赖记录");
    Kernel::new(&signature)
        .expect("签名应合法")
        .infer(&Context::new(), &lowered)
        .expect("迁移产物应通过内核");
}

#[test]
fn test_refined_without_predicate_lowering_is_recorded_legacy() {
    // Arrange
    let signature = core_prelude().expect("前导声明应可构建");
    let mut predicates = NoPredicates;
    let mut lowerer = Lowerer::new(&signature, &mut predicates);
    let mut ledger = MigrationLedger::new();
    let ty = MonoType::DepFn {
        params: vec![DepParam {
            name: "b".to_string(),
            ty: MonoType::Refined {
                base: Box::new(MonoType::Int(64)),
                constraint: ConstExpr::NamedVar("a".to_string()),
            },
        }],
        return_type: Box::new(MonoType::Int(64)),
    };

    // Act
    let migrated = lowerer
        .migrate_type("f", &ty, &mut ledger)
        .expect("不可表达的类型应登记 legacy 而不是报错");

    // Assert
    assert_eq!(migrated, None, "未接入谓词编译器时不应产出核心项");
    assert_eq!(ledger.route("f"), Some(Route::Legacy), "应显式登记 legacy");
    assert!(ledger.legacy_reason("f").is_some(), "legacy 登记必须带理由");
    assert_eq!(ledger.core_count(), 0, "没有声明落 core");
    assert_eq!(ledger.legacy_count(), 1, "一个声明落 legacy");
}

#[test]
fn test_migrate_type_records_core_for_supported_type() {
    // Arrange
    let signature = core_prelude().expect("前导声明应可构建");
    let mut predicates = NoPredicates;
    let mut lowerer = Lowerer::new(&signature, &mut predicates);
    let mut ledger = MigrationLedger::new();

    // Act
    let migrated = lowerer
        .migrate_type("n", &MonoType::Int(64), &mut ledger)
        .expect("Int64 应能迁移");

    // Assert
    assert_eq!(
        migrated,
        Some(int_type(64)),
        "Int64 应落成核心的 Int(64) 应用"
    );
    assert_eq!(ledger.route("n"), Some(Route::Core), "应登记为 core");
    ledger
        .require_core("n")
        .expect("core 化的声明应满足验证要求");
}

#[test]
fn test_ledger_rejects_two_routes_for_one_declaration() {
    // Arrange
    let mut ledger = MigrationLedger::new();
    ledger.record_core("x").expect("首次登记应成功");

    // Act
    let result = ledger.record_legacy("x", "类型不可表达");

    // Assert
    assert!(
        matches!(result, Err(MigrateError::RouteConflict { .. })),
        "同一声明不得同时走两条路径"
    );
}

#[test]
fn test_missing_core_constant_is_a_hard_error() {
    // Arrange：空签名，没有 Int/前导
    let signature = crate::middle::dep_core::signature::Signature::new();
    let mut predicates = NoPredicates;
    let mut lowerer = Lowerer::new(&signature, &mut predicates);

    // Act
    let result = lowerer.lower_type(&MonoType::Int(64));

    // Assert
    assert!(
        matches!(result, Err(MigrateError::MissingConstant { .. })),
        "缺少核心常量应报硬错误，而不是静默登记 legacy"
    );
}

#[test]
fn test_int_widths_are_distinct_core_types() {
    // Arrange
    let signature = core_prelude().expect("前导声明应可构建");
    let mut predicates = NoPredicates;
    let mut lowerer = Lowerer::new(&signature, &mut predicates);

    // Act
    let wide = lowerer
        .lower_type(&MonoType::Int(64))
        .expect("Int64 应能迁移");
    let narrow = lowerer
        .lower_type(&MonoType::Int(32))
        .expect("Int32 应能迁移");

    // Assert
    assert_ne!(wide, narrow, "不同宽度应是不同的类型构造子应用");
    assert_eq!(
        wide,
        Term::app(Term::constant("Int"), nat_term(64)),
        "宽度应以 Nat 索引写进类型"
    );
}
