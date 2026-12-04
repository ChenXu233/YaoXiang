//! RFC-027 Section 4.2 Phase 2.5 证明函数集成测试
//!
//! 规范来源: RFC-027 §4.2 Phase 2.5 — 证明函数调用（第四级分派）
//!
//! 四级分派路径：
//!   1. Evaluator 直接求值（Phase 1）
//!   2. 假设栈蕴含（Phase 2A）
//!   3. Z3 SMT 求解（Phase 2B）
//!   4. **证明函数调用（Phase 2.5）** ← 本文件覆盖

use crate::frontend::core::sema::test_util::binop;
use std::collections::HashMap;

use crate::frontend::core::sema::layers::predicate::check_predicate;
use crate::frontend::core::sema::proof::context::ProofContext;
use crate::frontend::core::sema::proof::verdict::{
    ProofFailure, ProofFunctionCall, ProofResultExt, UnprovenReason,
};
use crate::frontend::core::sema::TypeEnvironment;
use crate::frontend::core::types::const_data::{BinOp, ConstExpr, ConstValue};
use crate::frontend::core::types::mono::MonoType;

/// `Sorted(42)` 调用的精化布尔类型——Phase 1/2 无法处理，期望 Unproven + proof_calls。
fn sorted_call_refined() -> MonoType {
    MonoType::Refined {
        base: Box::new(MonoType::Bool),
        constraint: ConstExpr::Call {
            func: "Sorted".into(),
            args: vec![ConstExpr::Lit(ConstValue::Int(42))],
        },
    }
}

// --- Section 1: 函数调用识别（第四级） ---
// 规范来源: RFC-027 §4.2 Phase 2.5 — 证明函数调用识别

// Arrange & Act & Assert
#[test]
fn test_call_constraint_produces_proof_fn_call() {
    // Arrange: ConstExpr::Call — Phase 1-2 无法处理
    let refined = sorted_call_refined();
    let env = TypeEnvironment::new();
    let ctx = ProofContext::new(&env);

    // Act
    let result = check_predicate(&ctx, &refined, &HashMap::new());

    // Assert: 应返回 Unproven + proof_calls
    assert!(
        matches!(&result, Err(ProofFailure::Unproven { .. })),
        "期望 Unproven + proof_calls，实际: {result:?}"
    );
    if let Err(ProofFailure::Unproven {
        proof_calls,
        reason,
        ..
    }) = &result
    {
        assert!(
            !proof_calls.is_empty(),
            "ConstExpr::Call 应产生至少一个 ProofFunctionCall，实际: {proof_calls:?}"
        );
        assert_eq!(proof_calls[0].func_name, "Sorted", "函数名应为 Sorted");
        assert_eq!(proof_calls[0].args.len(), 1, "应有一个实参");
        assert!(
            matches!(reason, UnprovenReason::ProofFunctionRequired),
            "原因应为 ProofFunctionRequired，实际: {reason:?}"
        );
    }
}

// Arrange & Act & Assert
#[test]
fn test_non_call_unproven_has_empty_proof_calls() {
    // Arrange: 含未绑定变量 -> eval_expr 失败 -> SMT Unknown -> Unproven
    let refined = MonoType::Refined {
        base: Box::new(MonoType::Int(64)),
        constraint: binop(
            BinOp::Gt,
            ConstExpr::NamedVar("unknown".into()),
            ConstExpr::Lit(ConstValue::Int(0)),
        ),
    };
    let env = TypeEnvironment::new();
    let ctx = ProofContext::new(&env);

    // Act
    let result = check_predicate(&ctx, &refined, &HashMap::new());

    // Assert: 非 Call 形式不产生 proof_calls
    // Z3 可能 Disproved（unknown=0）或 Unproven，但均不应产生 proof_calls
    assert!(
        result.is_proved()
            || matches!(&result, Err(ProofFailure::Disproved { .. }))
            || matches!(&result, Err(ProofFailure::Unproven { proof_calls, .. }) if proof_calls.is_empty()),
        "非 Call 约束不应产生 proof_calls，实际: {result:?}"
    );
}

// Arrange & Act & Assert
#[test]
fn test_call_with_named_var_args() {
    // Arrange: Sorted(arr) 其中 arr 是已绑定变量
    let call_expr = ConstExpr::Call {
        func: "Sorted".into(),
        args: vec![ConstExpr::NamedVar("arr".into())],
    };
    let refined = MonoType::Refined {
        base: Box::new(MonoType::Bool),
        constraint: call_expr,
    };
    let mut bindings = HashMap::new();
    bindings.insert("arr".into(), ConstValue::Int(1));
    let env = TypeEnvironment::new();
    let ctx = ProofContext::new(&env);

    // Act
    let result = check_predicate(&ctx, &refined, &bindings);

    // Assert: 应返回 Unproven + proof_calls
    assert!(
        matches!(&result, Err(ProofFailure::Unproven { proof_calls, .. }) if !proof_calls.is_empty()),
        "Call + NamedVar 应产生 ProofFunctionCall，实际: {result:?}"
    );
}

// --- Section 2: 证明执行管线单元测试 ---
// 规范来源: RFC-027 §4.2 Phase 2.5 — 证明函数执行管线
// （3.20.22/#537 起执行器带嵌套义务工作台，单元面走管线入口 execute_proof_calls
// 断言「无错误诊断 = 证明通过」，与生产消费面同一契约）

use crate::ast::{
    BinOp as AstBinOp, Block, Expr, Literal, Module, Param, PlanId, Stmt, StmtKind, Type as AstType,
};
use crate::frontend::core::sema::TypeCheckResult;
use crate::frontend::proof_execution::execute_proof_calls;
use crate::util::span::Span;

/// 内建类型在 AST 里的唯一写法：Name（WBS 6.3 删除了 Int/Float/… 专用变体）。
fn builtin_ty(name: &str) -> AstType {
    AstType::Name {
        name: name.to_string(),
        span: Span::dummy(),
    }
}

/// 构造一个最小的 Module AST，包含一个简单的证明函数。
///
/// 生成的 AST 结构：
/// ```text
/// fn_name: (x: Int) -> Type = {
///     return body_expr
/// }
/// ```
///
/// body_expr 通过 return 语句返回 Bool。
fn make_proof_fn_module(
    fn_name: &str,
    body_expr: Expr,
) -> Module {
    let param = Param {
        name: "x".to_string(),
        ty: Some(builtin_ty("Int64")),
        is_mut: false,
        quantity: None,
        span: Span::dummy(),
    };

    let return_type = AstType::Fn {
        params: vec![Param::from_type(builtin_ty("Int64"))],
        return_type: Box::new(AstType::MetaType {
            name_span: Span::dummy(),
            args: vec![],
        }),
    };

    let binding = Stmt {
        kind: StmtKind::Assign {
            target: Box::new(Expr::Var(fn_name.into(), Span::dummy())),
            type_annotation: Some(return_type),
            value: Some(Box::new(Expr::Lambda {
                params: vec![param],
                body: Box::new(Block {
                    stmts: vec![Stmt {
                        kind: StmtKind::Return(Some(Box::new(body_expr))),
                        span: Span::dummy(),
                        plan_id: PlanId::UNPLANNED,
                    }],
                    span: Span::dummy(),
                }),
                span: Span::dummy(),
                plan_id: PlanId::UNPLANNED,
            })),
            is_mut: false,
            span: Span::dummy(),
        },
        span: Span::dummy(),
        plan_id: PlanId::UNPLANNED,
    };

    Module {
        items: vec![binding],
        span: Span::dummy(),
    }
}

/// 辅助：构造二元表达式 Binary { op, left: Var(x), right: Lit(n) }
fn var_gt_literal(n: i128) -> Expr {
    Expr::BinOp {
        op: AstBinOp::Gt,
        left: Box::new(Expr::Var("x".into(), Span::dummy())),
        right: Box::new(Expr::Lit(Literal::Int(n), Span::dummy())),
        span: Span::dummy(),
    }
}

// Arrange & Act & Assert
#[test]
fn test_execute_proof_fn_returns_true_for_valid_input() {
    // Arrange: IsPositive(5) with body x > 0
    let body = var_gt_literal(0);
    let ast = make_proof_fn_module("IsPositive", body);
    let type_result = TypeCheckResult::default();
    let call = ProofFunctionCall {
        func_name: "IsPositive".to_string(),
        args: vec![ConstValue::Int(5)],
    };

    // Act
    let errors = execute_proof_calls(
        std::slice::from_ref(&call),
        &[crate::frontend::proof_execution::ProofDefinitions {
            ast: &ast,
            type_result: &type_result,
        }],
    );

    // Assert: IsPositive(5) = 5>0 应证明通过（无错误诊断）
    assert!(
        errors.is_empty(),
        "IsPositive(5) = 5>0 应证明通过，实际诊断: {:?}",
        errors.iter().map(|d| d.message.clone()).collect::<Vec<_>>()
    );
}

// --- Section 3: E2E Compiler 全流程 ---
// 规范来源: RFC-027 §4.2 Phase 2.5 — 证明函数编译器集成

use crate::frontend::Compiler;

// Arrange & Act & Assert
#[test]
fn test_e2e_proof_fn_compilation_succeeds() {
    // Arrange: IsPositive(5) 在编译期返回 true
    let source = r#"
        IsPositive: (x: Int) -> Type = { x > 0 }
        main = () => {
            val: IsPositive(5) = 5
        }
    "#;
    let mut compiler = Compiler::new();

    // Act
    let result = compiler.compile_with_source("test.yao", source);

    // Assert: 编译应通过
    assert!(result.is_ok(), "期望编译通过，但失败: {:?}", result);
}

// Arrange & Act & Assert
#[test]
fn test_e2e_proof_fn_compilation_fails_on_false() {
    // #324：这些 API 生产上运行于类型检查 walk 内（guard 覆盖），单测直调需模拟 walk 上下文
    let _walk_guard = crate::util::diagnostic::push_current_span(crate::util::span::Span::dummy());
    // Arrange: IsPositive(-1) 在编译期应返回 false
    let source = r#"
        IsPositive: (x: Int) -> Type = { x > 0 }
        main = () => {
            val: IsPositive(-1) = -1
        }
    "#;
    let mut compiler = Compiler::new();

    // Act
    let result = compiler.compile_with_source("test.yao", source);

    // Assert: 编译应失败——证明不通过
    assert!(
        result.is_err(),
        "期望编译失败（IsPositive(-1) 不成立），但编译通过了: {:?}",
        result
    );
}

// Arrange & Act & Assert
#[test]
fn test_e2e_proof_fn_expression_form_succeeds() {
    // Arrange: 表达式形式 = x > 0（RFC-007 表达式简写）
    let source = r#"
        IsPositive: (x: Int) -> Type = x > 0
        main = () => {
            val: IsPositive(5) = 5
        }
    "#;
    let mut compiler = Compiler::new();

    // Act
    let result = compiler.compile_with_source("test.yao", source);

    // Assert: 编译应通过
    assert!(result.is_ok(), "期望编译通过，但失败: {:?}", result);
}

// Arrange & Act & Assert
#[test]
fn test_e2e_proof_fn_expression_form_fails_on_false() {
    // #324：这些 API 生产上运行于类型检查 walk 内（guard 覆盖），单测直调需模拟 walk 上下文
    let _walk_guard = crate::util::diagnostic::push_current_span(crate::util::span::Span::dummy());
    // Arrange: 表达式形式，IsPositive(-1) 应失败
    let source = r#"
        IsPositive: (x: Int) -> Type = x > 0
        main = () => {
            val: IsPositive(-1) = -1
        }
    "#;
    let mut compiler = Compiler::new();

    // Act
    let result = compiler.compile_with_source("test.yao", source);

    // Assert: 编译应失败
    assert!(
        result.is_err(),
        "期望编译失败（IsPositive(-1) 不成立），但编译通过了: {:?}",
        result
    );
}
