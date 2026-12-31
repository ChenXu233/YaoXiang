//! 所有权检查测试 — 基于 RFC-009 + RFC-009a
//!
//! RFC-009  §2.7: 品牌机制
//! RFC-009a §品牌树: 令牌派生关系与冲突检测
//! RFC-009a §系统谓词清单: 5 种命题
//! RFC-009a §用例分析: 线性代码 / if-else / 循环
//!
//! 扩展规范:
//! - Lambda 显式参数: docs/superpowers/specs/2026-06-16-remove-implicit-closure-capture.md
//! - ref 逃逸分析:    docs/superpowers/specs/2026-06-15-ref-escape-analysis-design.md
//! - unsafe 检查:     docs/superpowers/specs/2026-06-15-lifetime-migration-design.md §新增 1
//! - spawn 循环检测:  docs/superpowers/specs/2026-06-15-lifetime-migration-design.md §新增 2

use crate::frontend::core::sema::layers::ownership::{
    emit_double_drop_predicate, emit_drop_predicate, emit_move_predicate, emit_mut_predicate,
    fast_path_check, smt_cut, BrandId, BrandTree, ControlFlowGraph, EdgeKind, FastPathResult,
    ReleasePlan,
};
use crate::frontend::core::sema::proof::verdict::{DisproofKind, ProofFailure, ProofResult};
use crate::frontend::core::types::const_data::{BinOp as CEBinOp, ConstExpr as CE, ConstValue};
use crate::util::span::Span;

// ── BrandId 前缀匹配 ──────────────────────────────────

#[test]
fn test_root_id_extraction() {
    assert_eq!(BrandId::root(42).root_id(), "#42");
    assert_eq!(BrandId::root(42).derive_field("x").root_id(), "#42");
    assert_eq!(
        BrandId::root(42)
            .derive_field("x")
            .derive_field("y")
            .root_id(),
        "#42"
    );
}

// ── 冲突判断（RFC-009a §品牌树） ──────────────────────

#[test]
fn test_write_vs_write_conflict() {
    let mut tree = BrandTree::new();
    let w1 = tree.create_write_token("x".into(), 0, false);
    let w2 = tree.create_write_token("x".into(), 0, false);
    assert!(tree.conflicts(&w1, &w2), "两个 WriteToken 同源应冲突");
}

// ── 级联删除 ──────────────────────────────────────────

#[test]
fn test_remove_cascades_to_children() {
    let mut tree = BrandTree::new();
    let r = tree.create_read_token("x".into(), 0, false);
    let r_field = tree.derive_field(&r, "field", 0).unwrap();
    assert!(tree.get(&r_field).is_some(), "remove 前 r_field 应存在");

    tree.remove(&r);
    assert!(tree.get(&r).is_none(), "remove 后 r 应不存在");
    assert!(
        tree.get(&r_field).is_none(),
        "remove 后子令牌 r_field 应级联删除"
    );
}

// ── 消费者追踪 ────────────────────────────────────────

#[test]
fn test_consumer_tracking() {
    let mut tree = BrandTree::new();
    let r = tree.create_read_token("x".into(), 0, false);
    tree.add_consumer(&r, 3);
    tree.add_consumer(&r, 5);

    let c = tree.consumers(&r);
    assert!(c.contains(&3), "消费者应包含节点 3");
    assert!(c.contains(&5), "消费者应包含节点 5");
    assert_eq!(c.len(), 2);
}

#[test]
fn test_consumer_unknown_token_returns_empty() {
    let tree = BrandTree::new();
    assert!(
        tree.consumers(&BrandId::root(999)).is_empty(),
        "未知令牌应返回空消费者集"
    );
}

// ── conflicting_with ──────────────────────────────────

// ── 快速通道（RFC-009a §用例分析） ──────────────────────

#[test]
fn test_linear_code_read_then_write_no_conflict() {
    // Arrange: data = vec![...]; view = &data; x = view.total_count; data.push(4)
    let mut tree = BrandTree::new();
    let read = tree.create_read_token("data".into(), 0, false);
    tree.add_consumer(&read, 2);

    let mut cfg = ControlFlowGraph::new();
    for _ in 0..4 {
        cfg.add_node(None);
    }
    cfg.add_edge(0, 1, EdgeKind::Normal);
    cfg.add_edge(1, 2, EdgeKind::Normal);
    cfg.add_edge(2, 3, EdgeKind::Normal);

    // Act
    let write = tree.create_write_token("data".into(), 0, false);
    let result = fast_path_check(&tree, &cfg, &write, 3);

    // Assert: view 已在节点 2 被消费 → 写安全
    assert!(
        matches!(result, FastPathResult::Safe),
        "消费者在写之前执行，应返回 Safe"
    );
}

// ── 出生屏障（#290 F1：活性区间 [created_at, last_use] 的 created_at 端点） ──

#[test]
fn test_read_born_after_write_is_not_backtracked() {
    // Arrange: R2 形态——节点 1 写（&mut 令牌出生并消费），节点 3 才取读令牌。
    // 此前无出生屏障：反向 BFS 从读消费者(3)能走回节点 1 → E2018 回溯误报。
    let mut tree = BrandTree::new();
    let write = tree.create_write_token("p".into(), 1, false);
    tree.add_consumer(&write, 1);
    let read = tree.create_read_token("p".into(), 3, false);
    tree.add_consumer(&read, 3);
    tree.add_consumer(&read, 4);

    let mut cfg = ControlFlowGraph::new();
    for _ in 0..5 {
        cfg.add_node(None);
    }
    for i in 0..4 {
        cfg.add_edge(i, i + 1, EdgeKind::Normal);
    }

    // Act
    let result = fast_path_check(&tree, &cfg, &write, 1);

    // Assert: 读令牌出生于节点 3，节点 1 处尚不存在 → Safe
    assert!(
        matches!(result, FastPathResult::Safe),
        "读令牌出生晚于写点，反向 BFS 不得穿越出生屏障，应返回 Safe"
    );
}

// ── 系统谓词（RFC-009a §系统谓词清单） ──────────────────

#[test]
fn test_use_after_move_rejected() {
    let result = emit_move_predicate("x", true, Span::dummy());
    assert!(
        matches!(result, Err(ProofFailure::Disproved { .. })),
        "move 后使用应返回 Disproved"
    );
}

#[test]
fn test_use_after_drop_rejected() {
    let result = emit_drop_predicate("x", true, Span::dummy());
    assert!(
        matches!(result, Err(ProofFailure::Disproved { .. })),
        "drop 后使用应返回 Disproved"
    );
}

#[test]
fn test_double_drop_rejected() {
    let result = emit_double_drop_predicate("x", true, Span::dummy());
    assert!(
        matches!(result, Err(ProofFailure::Disproved { .. })),
        "double drop 应返回 Disproved"
    );
}

#[test]
fn test_mut_violation_rejected() {
    let result = emit_mut_predicate("x", false, Span::dummy());
    assert!(
        matches!(result, Err(ProofFailure::Disproved { .. })),
        "非 mut 变量赋值应返回 Disproved"
    );
}

// ── E2E 集成测试（RFC-009a §用例分析） ──────────────────

use crate::ast::{BinOp, Block, Expr, Literal, Module, Param, PlanId, Stmt, StmtKind};
use crate::frontend::core::sema::environment::TypeEnvironment;
use crate::frontend::core::sema::layers::ownership::OwnershipChecker;

fn make_var(name: &str) -> Expr {
    Expr::Var(name.into(), Span::default())
}

fn make_lit(n: i64) -> Expr {
    Expr::Lit(Literal::Int(n as i128), Span::default())
}

fn make_var_stmt(
    name: &str,
    init: Expr,
) -> Stmt {
    Stmt {
        kind: StmtKind::Assign {
            target: Box::new(Expr::Var(name.into(), Span::default())),
            type_annotation: None,
            value: Some(Box::new(init)),
            is_mut: false,
            span: Span::default(),
        },
        span: Span::default(),
        plan_id: PlanId::UNPLANNED,
    }
}

fn make_mut_var_stmt(
    name: &str,
    init: Expr,
) -> Stmt {
    Stmt {
        kind: StmtKind::Assign {
            target: Box::new(Expr::Var(name.into(), Span::default())),
            type_annotation: None,
            value: Some(Box::new(init)),
            is_mut: true,
            span: Span::default(),
        },
        span: Span::default(),
        plan_id: PlanId::UNPLANNED,
    }
}

fn make_expr_stmt(expr: Expr) -> Stmt {
    Stmt {
        kind: StmtKind::Expr(Box::new(expr)),
        span: Span::default(),
        plan_id: PlanId::UNPLANNED,
    }
}
fn make_binding(
    name: &str,
    params: Vec<String>,
    body: Vec<Stmt>,
) -> Stmt {
    Stmt {
        kind: StmtKind::Assign {
            target: Box::new(Expr::Var(name.into(), Span::default())),
            type_annotation: None,
            value: Some(Box::new(Expr::Lambda {
                params: params
                    .into_iter()
                    .map(|n| Param {
                        name: n,
                        ty: None,
                        is_mut: false,
                        quantity: None,
                        span: Span::default(),
                    })
                    .collect(),
                body: Box::new(Block {
                    stmts: body,
                    span: Span::default(),
                }),
                span: Span::default(),
                plan_id: crate::util::plan_id::PlanId::UNPLANNED,
            })),
            is_mut: false,
            span: Span::default(),
        },
        span: Span::default(),
        plan_id: PlanId::UNPLANNED,
    }
}

fn make_module(items: Vec<Stmt>) -> Module {
    Module {
        items,
        span: Span::default(),
    }
}

fn make_test_env() -> TypeEnvironment {
    TypeEnvironment::new_with_module("test".into())
}

fn make_block(stmts: Vec<Stmt>) -> Block {
    Block {
        stmts,
        span: Span::default(),
    }
}

fn make_call(
    func_name: &str,
    args: Vec<Expr>,
) -> Expr {
    Expr::call(
        Expr::Var(func_name.into(), Span::default()),
        args,
        vec![],
        Span::default(),
        PlanId::UNPLANNED,
    )
}

fn make_bool_lit(b: bool) -> Expr {
    Expr::Lit(Literal::Bool(b), Span::default())
}

fn make_field_access(
    target: &str,
    field: &str,
) -> Expr {
    Expr::FieldAccess {
        expr: Box::new(make_var(target)),
        field: field.to_string(),
        span: Span::default(),
    }
}

// ── E2E 辅助：跑检查 / 造夹具 ────────────────────────────

/// 在全新 checker 上检查一个已构造的模块（返回值同 `check_module`）。
fn run_module(
    module: &Module
) -> (
    Vec<ProofResult>,
    ReleasePlan,
    std::collections::HashSet<String>,
) {
    OwnershipChecker::new().check_module(
        module,
        &make_test_env(),
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
        &Default::default(),
    )
}

/// 解析源码后跑一次所有权检查（unsafe / spawn 用例）。
fn run_source(
    source: &str
) -> (
    Vec<ProofResult>,
    ReleasePlan,
    std::collections::HashSet<String>,
) {
    run_module(&parse_module(source))
}

/// 在 `checker` 上跑一次单函数模块 `name(params) { stmts }` 的所有权检查。
///
/// 返回值与 `OwnershipChecker::check_module` 一致：(证明结果, 释放计划, 逃逸 ref 集合)。
fn run_check_on(
    checker: &mut OwnershipChecker,
    name: &str,
    params: Vec<String>,
    stmts: Vec<Stmt>,
) -> (
    Vec<ProofResult>,
    ReleasePlan,
    std::collections::HashSet<String>,
) {
    checker.check_module(
        &make_module(vec![make_binding(name, params, stmts)]),
        &make_test_env(),
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
        &Default::default(),
    )
}

/// 跑一次 `main`（无参）函数体的所有权检查。
fn run_main(
    stmts: Vec<Stmt>
) -> (
    Vec<ProofResult>,
    ReleasePlan,
    std::collections::HashSet<String>,
) {
    run_check_on(&mut OwnershipChecker::new(), "main", vec![], stmts)
}

/// 跑一次具名函数 `name(params) { stmts }` 的所有权检查。
fn run_fn(
    name: &str,
    params: Vec<String>,
    stmts: Vec<Stmt>,
) -> (
    Vec<ProofResult>,
    ReleasePlan,
    std::collections::HashSet<String>,
) {
    run_check_on(&mut OwnershipChecker::new(), name, params, stmts)
}

/// 结果里所有证伪项（不限反例类型）。
fn disproved(results: &[ProofResult]) -> Vec<&ProofResult> {
    results
        .iter()
        .filter(|r| matches!(r, Err(ProofFailure::Disproved { .. })))
        .collect()
}

/// 结果里反例类型为 `kind` 的证伪项。
fn disproved_of_kind(
    results: &[ProofResult],
    kind: DisproofKind,
) -> Vec<&ProofResult> {
    results
        .iter()
        .filter(|r| matches!(r, Err(ProofFailure::Disproved(model)) if model.kind == kind))
        .collect()
}

/// 释放计划里全部被释放的变量名。
fn released_vars(plan: &ReleasePlan) -> Vec<&String> {
    plan.drops.values().flatten().collect()
}

/// `&name` / `&mut name` 借用表达式。
fn borrow_expr(
    name: &str,
    is_mut: bool,
) -> Expr {
    Expr::Borrow {
        mutable: is_mut,
        expr: Box::new(make_var(name)),
        span: Span::default(),
    }
}

/// `target = &source`（`is_mut` 决定 `&` 还是 `&mut`）语句。
fn borrow_stmt(
    target: &str,
    source: &str,
    is_mut: bool,
) -> Stmt {
    make_var_stmt(target, borrow_expr(source, is_mut))
}

/// `target = ref source` 语句（RFC-009 §ref）。
fn ref_stmt(
    target: &str,
    source: &str,
) -> Stmt {
    make_var_stmt(
        target,
        Expr::Ref {
            expr: Box::new(make_var(source)),
            span: Span::default(),
        },
    )
}

/// `target = value` 赋值语句（`BinOp::Assign`）。
fn assign_stmt(
    target: &str,
    value: Expr,
) -> Stmt {
    make_expr_stmt(Expr::BinOp {
        op: BinOp::Assign,
        left: Box::new(make_var(target)),
        right: Box::new(value),
        span: Span::default(),
    })
}

/// `left <op> right` 二元运算表达式。
fn bin_expr(
    op: BinOp,
    left: Expr,
    right: Expr,
) -> Expr {
    Expr::BinOp {
        op,
        left: Box::new(left),
        right: Box::new(right),
        span: Span::default(),
    }
}

/// `spawn { stmts }` 语句。
fn spawn_stmt(stmts: Vec<Stmt>) -> Stmt {
    make_expr_stmt(Expr::Spawn {
        body: Box::new(make_block(stmts)),
        span: Span::default(),
    })
}

/// `target = receiver.field = value` 语句（ref 间字段赋值，如 `ra.field = rb`）。
fn field_write_stmt(
    target: &str,
    receiver: &str,
    field: &str,
    value: Expr,
) -> Stmt {
    make_var_stmt(
        target,
        bin_expr(BinOp::Assign, make_field_access(receiver, field), value),
    )
}

#[test]
fn test_e2e_use_after_move_detected() {
    // Arrange: { x = 42; y = x; use(x) }
    // x 被 move 给 y 后再次使用 → 应报 Disproved
    let (results, _plan, _escaped) = run_main(vec![
        make_var_stmt("x", make_lit(42)),
        make_var_stmt("y", make_var("x")),
        make_expr_stmt(make_var("x")),
    ]);

    // Assert
    let errors: Vec<_> = results
        .iter()
        .filter(|r| matches!(r, Err(ProofFailure::Disproved { .. })))
        .collect();
    assert!(!errors.is_empty(), "应该检测到 use after move，但结果为空");
}

#[test]
fn test_e2e_valid_move_no_error() {
    // Arrange: { x = 42; y = x }
    // x 被 move 给 y 后不再使用 → 不应有错误
    let (results, _plan, _escaped) = run_main(vec![
        make_var_stmt("x", make_lit(42)),
        make_var_stmt("y", make_var("x")),
    ]);

    // Assert
    let errors: Vec<_> = results
        .iter()
        .filter(|r| matches!(r, Err(ProofFailure::Disproved { .. })))
        .collect();
    assert!(errors.is_empty(), "不应有错误，得: {:?}", errors);
}

#[test]
fn test_e2e_argument_passed_to_function_is_moved() {
    // Arrange: { x = 42; f(x); use(x) }
    // x 作为参数传给 f 后不能再使用
    let (results, _plan, _escaped) = run_main(vec![
        make_var_stmt("x", make_lit(42)),
        make_expr_stmt(Expr::call(
            make_var("f"),
            vec![make_var("x")],
            vec![],
            Span::default(),
            PlanId::UNPLANNED,
        )),
        make_expr_stmt(make_var("x")),
    ]);

    // Assert
    let errors: Vec<_> = results
        .iter()
        .filter(|r| matches!(r, Err(ProofFailure::Disproved { .. })))
        .collect();
    assert!(!errors.is_empty(), "应该检测到 x 被 move 进 f 后再使用");
}

// ── E2E 借用冲突测试 ────────────────────────────────

#[test]
fn test_e2e_borrow_conflict_detected() {
    // Arrange: { mut x = 42; y = &x; z = &mut x }
    // &x 创建 ReadToken(x)，&mut x 创建 WriteToken(x)
    // add_consumer_for_var("x") 在 &mut x 时为 ReadToken 添加消费者 → 反向 BFS 可达

    // Act
    let (results, _plan, _escaped) = run_main(vec![
        make_mut_var_stmt("x", make_lit(42)),
        borrow_stmt("y", "x", false),
        borrow_stmt("z", "x", true),
        make_expr_stmt(make_call("print", vec![make_var("y")])),
    ]);

    // Assert
    let borrow_errors = disproved_of_kind(&results, DisproofKind::BorrowConflict);
    assert!(
        !borrow_errors.is_empty(),
        "应该检测到 &x 和 &mut x 的借用冲突，但结果为空"
    );
}

#[test]
fn test_e2e_unused_read_then_write_no_conflict() {
    // Arrange: { mut x = 42; a = &x; b = &mut x } —— a 创建后从未使用。
    // #290 F2 语义（D5，RFC-009a 区间 [created_at, last_use]）：last_use 停在
    // 创建点，令牌已死 → NLL 语义不冲突。此前靠借用点自我播种误判为冲突。

    // Act
    let (results, _plan, _escaped) = run_main(vec![
        make_mut_var_stmt("x", make_lit(42)),
        borrow_stmt("a", "x", false),
        borrow_stmt("b", "x", true),
    ]);

    // Assert
    let borrow_errors = disproved_of_kind(&results, DisproofKind::BorrowConflict);
    assert!(
        borrow_errors.is_empty(),
        "未使用的读令牌已死亡（区间语义），&mut 不应报冲突，得: {:?}",
        results
    );
}

#[test]
fn test_e2e_write_write_conflict_detected() {
    // Arrange: { mut x = 42; a = &mut x; b = &mut x }

    // Act
    let (results, _plan, _escaped) = run_main(vec![
        make_mut_var_stmt("x", make_lit(42)),
        borrow_stmt("a", "x", true),
        borrow_stmt("b", "x", true),
    ]);

    // Assert
    let borrow_errors = disproved_of_kind(&results, DisproofKind::BorrowConflict);
    assert!(
        !borrow_errors.is_empty(),
        "应该检测到 &mut x 和 &mut x 的借用冲突"
    );
}

#[test]
fn test_e2e_read_read_no_conflict() {
    // Arrange: { x = 42; a = &x; b = &x }
    // 两个 ReadToken 不冲突

    // Act
    let (results, plan, escaped) = run_main(vec![
        make_var_stmt("x", make_lit(42)),
        borrow_stmt("a", "x", false),
        borrow_stmt("b", "x", false),
    ]);

    // Assert — 先证「遍历确实发生」：三条语句都应进释放计划
    // （results 在干净用例下本就为空，只断言它为空等于空断言——B1 评审发现）
    let released = released_vars(&plan);
    for expected in ["a", "x", "b"] {
        assert!(
            released.iter().any(|v| v.as_str() == expected),
            "{expected} 应进入释放计划（证明三条语句被遍历），实际 plan: {:?}",
            plan
        );
    }
    assert!(
        escaped.is_empty(),
        "本例无 spawn，不应有 ref 逃逸，实际: {:?}",
        escaped
    );

    // Assert — 两个 ReadToken 不冲突：不得产出证伪结果
    let errors = disproved(&results);
    assert!(
        errors.is_empty(),
        "两个 &x 不应冲突，但检测到错误: {:?}",
        errors
    );
}

// ── E2E 可变性检查测试 ──────────────────────────────────

#[test]
fn test_e2e_mut_borrow_on_non_mut_var() {
    // Arrange: { x = 42; y = &mut x }
    // x 未声明 mut → &mut 应报 mut_violation

    // Act
    let (results, _plan, _escaped) = run_main(vec![
        make_var_stmt("x", make_lit(42)),
        borrow_stmt("y", "x", true),
    ]);

    // Assert
    let mut_errors = disproved_of_kind(&results, DisproofKind::MutViolation);
    assert!(
        !mut_errors.is_empty(),
        "应该检测到 &mut x 的可变性违规，但结果为空"
    );
}

#[test]
fn test_e2e_mut_borrow_on_mut_var() {
    // Arrange: { mut x = 42; y = &mut x }
    // x 声明为 mut → &mut 不应报错

    // Act
    let (results, _plan, _escaped) = run_main(vec![
        make_mut_var_stmt("x", make_lit(42)),
        borrow_stmt("y", "x", true),
    ]);

    // Assert
    let errors = disproved(&results);
    assert!(
        errors.is_empty(),
        "mut x 的 &mut 不应报错，但检测到: {:?}",
        errors
    );
}

#[test]
fn test_e2e_assign_to_non_mut_var() {
    // Arrange: { x = 42; x = 43 }
    // x 未声明 mut → 赋值应报 mut_violation

    // Act
    let (results, _plan, _escaped) = run_main(vec![
        make_var_stmt("x", make_lit(42)),
        assign_stmt("x", make_lit(43)),
    ]);

    // Assert
    let mut_errors = disproved_of_kind(&results, DisproofKind::MutViolation);
    assert!(
        !mut_errors.is_empty(),
        "应该检测到 x = 43 的可变性违规（x 非 mut），但结果为空"
    );
}

#[test]
fn test_e2e_assign_to_mut_var() {
    // Arrange: { mut x = 42; x = 43 }
    // x 声明为 mut → 赋值不应报错

    // Act
    let (results, _plan, _escaped) = run_main(vec![
        make_mut_var_stmt("x", make_lit(42)),
        assign_stmt("x", make_lit(43)),
    ]);

    // Assert
    let errors = disproved(&results);
    assert!(
        errors.is_empty(),
        "mut x 的赋值不应报错，但检测到: {:?}",
        errors
    );
}

#[test]
fn test_e2e_non_mut_param_borrow_mut() {
    // Arrange: fn f(x: i32) { &mut x }
    // x 参数未声明 mut → &mut 应报 mut_violation

    // Act
    let (results, _plan, _escaped) =
        run_fn("f", vec!["x".into()], vec![borrow_stmt("y", "x", true)]);

    // Assert
    let mut_errors = disproved_of_kind(&results, DisproofKind::MutViolation);
    assert!(
        !mut_errors.is_empty(),
        "应该检测到对非 mut 参数 x 的 &mut，但结果为空"
    );
}

// ── E2E Drop 语义测试 ──────────────────────────────────

#[test]
fn test_drop_at_scope_exit_via_release_plan() {
    // Arrange: { x = 42; use(x); }
    // x 应在作用域结束时被 Drop
    let (results, plan, _escaped) = run_main(vec![
        make_var_stmt("x", make_lit(42)),
        make_expr_stmt(make_var("x")),
    ]);

    // Assert
    let errors: Vec<_> = results
        .iter()
        .filter(|r| matches!(r, Err(ProofFailure::Disproved { .. })))
        .collect();
    assert!(errors.is_empty(), "不应有错误，得: {:?}", errors);
    // x 应出现在 ReleasePlan 中
    let dropped_vars: Vec<&String> = plan.drops.values().flatten().collect();
    assert!(
        dropped_vars.iter().any(|v| v.as_str() == "x"),
        "x 应该被释放，plan: {:?}",
        plan
    );
}

#[test]
fn test_drop_in_nested_block() {
    // Arrange: { { let x = 42; use(x); } let y = 1; use(y); }
    // x 在内层作用域 Drop，y 在外层作用域 Drop

    // Act
    let (results, plan, _escaped) = run_main(vec![
        make_expr_stmt(Expr::Block(make_block(vec![
            make_var_stmt("x", make_lit(42)),
            make_expr_stmt(make_var("x")),
        ]))),
        make_var_stmt("y", make_lit(1)),
        make_expr_stmt(make_var("y")),
    ]);

    // Assert
    let errors = disproved(&results);
    assert!(errors.is_empty(), "不应有错误，得: {:?}", errors);
    let dropped_vars = released_vars(&plan);
    assert!(
        dropped_vars.iter().any(|v| v.as_str() == "x"),
        "内层 x 应该被释放，plan: {:?}",
        plan
    );
    assert!(
        dropped_vars.iter().any(|v| v.as_str() == "y"),
        "外层 y 应该被释放，plan: {:?}",
        plan
    );
}

// ── E2E Move + Borrow 交互 ───────────────────────────────

#[test]
fn test_e2e_move_then_borrow_rejected() {
    // Arrange: { x = 42; y = x; z = &x }
    // x 被 move 给 y 后，不能再被借用

    // Act
    let (results, _plan, _escaped) = run_main(vec![
        make_var_stmt("x", make_lit(42)),
        make_var_stmt("y", make_var("x")),
        borrow_stmt("z", "x", false),
    ]);

    // Assert: x 已被 move，再借用应报 use after move
    let errors = disproved_of_kind(&results, DisproofKind::UseAfterMove);
    assert!(!errors.is_empty(), "应该检测到 move 后 borrow x 的错误");
}

// ── E2E 控制流借用 ──────────────────────────────────────

#[test]
fn test_e2e_borrow_in_if_both_branches() {
    // Arrange: { mut x = 42; if cond { &mut x } else { &mut x }; use(x) }
    // 注：条件用运行时变量 cond（非字面量）——#264 后字面量条件分支会裁剪，
    // `if true` 的 else 不可达不再报冲突（更正确）；此处保留双分支可达的保守场景。

    // Act
    let (results, _plan, _escaped) = run_main(vec![
        make_mut_var_stmt("x", make_lit(42)),
        make_var_stmt("cond", make_bool_lit(true)),
        make_expr_stmt(Expr::If {
            condition: Box::new(make_var("cond")),
            then_branch: Box::new(make_block(vec![borrow_stmt("y", "x", true)])),
            else_if_branches: vec![],
            else_branch: Some(Box::new(make_block(vec![borrow_stmt("z", "x", true)]))),
            span: Span::default(),
        }),
        make_expr_stmt(make_var("x")),
    ]);

    // Assert: 保守检测到冲突（已知限制）
    let borrow_errors = disproved_of_kind(&results, DisproofKind::BorrowConflict);
    assert!(
        !borrow_errors.is_empty(),
        "保守策略应检测到 if/else 双分支 &mut x 的潜在冲突"
    );
}

#[test]
fn test_e2e_borrow_in_while_body() {
    // Arrange: while 体内借用，每次迭代新作用域
    // { mut x = 42; mut i = 0; while i < 3 { let y = &mut x; use(y); i = i + 1 } }

    // Act
    let (results, _plan, _escaped) = run_main(vec![
        make_mut_var_stmt("x", make_lit(42)),
        make_mut_var_stmt("i", make_lit(0)),
        make_expr_stmt(Expr::While {
            condition: Box::new(bin_expr(BinOp::Lt, make_var("i"), make_lit(3))),
            body: Box::new(make_block(vec![
                borrow_stmt("y", "x", true),
                make_expr_stmt(make_var("y")),
                assign_stmt("i", bin_expr(BinOp::Add, make_var("i"), make_lit(1))),
            ])),
            span: Span::default(),
        }),
    ]);

    // Assert: 每次迭代新作用域，借用不应冲突
    let errors = disproved(&results);
    assert!(
        errors.is_empty(),
        "while 循环体内 &mut x 不应冲突（每次新作用域），但检测到: {:?}",
        errors
    );
}

// ── E2E Drop 排序 ────────────────────────────────────────

#[test]
fn test_e2e_drop_release_plan_multiple_vars() {
    // Arrange: { x = 1; y = 2; use(x); use(y) }
    // x 和 y 都应在同一个 span 释放

    // Act
    let (results, plan, _escaped) = run_main(vec![
        make_var_stmt("x", make_lit(1)),
        make_var_stmt("y", make_lit(2)),
        make_expr_stmt(make_var("x")),
        make_expr_stmt(make_var("y")),
    ]);

    // Assert
    let errors = disproved(&results);
    assert!(errors.is_empty(), "不应有错误，得: {:?}", errors);
    let dropped_vars = released_vars(&plan);
    assert!(
        dropped_vars.iter().any(|v| v.as_str() == "x"),
        "x 应该被释放"
    );
    assert!(
        dropped_vars.iter().any(|v| v.as_str() == "y"),
        "y 应该被释放"
    );
}

// ── E2E 返回值 Move ──────────────────────────────────────

#[test]
fn test_e2e_return_moved_value() {
    // Arrange: fn f() { x = 42; return x }
    // x 被 return 移出，不应报错
    let (results, _plan, _escaped) = run_fn(
        "f",
        vec![],
        vec![
            make_var_stmt("x", make_lit(42)),
            Stmt {
                kind: StmtKind::Return(Some(Box::new(make_var("x")))),
                span: Span::default(),
                plan_id: PlanId::UNPLANNED,
            },
        ],
    );

    // Assert
    let errors: Vec<_> = results
        .iter()
        .filter(|r| matches!(r, Err(ProofFailure::Disproved { .. })))
        .collect();
    assert!(
        errors.is_empty(),
        "return x 不应报错（正常所有权转移），但检测到: {:?}",
        errors
    );
}

#[test]
fn test_e2e_use_after_return_rejected() {
    // Arrange: fn f() { x = 42; return x; use(x) }
    // x 被 return 移走后不能再使用
    let (results, _plan, _escaped) = run_fn(
        "f",
        vec![],
        vec![
            make_var_stmt("x", make_lit(42)),
            Stmt {
                kind: StmtKind::Return(Some(Box::new(make_var("x")))),
                span: Span::default(),
                plan_id: PlanId::UNPLANNED,
            },
            make_expr_stmt(make_var("x")),
        ],
    );

    // Assert
    let errors: Vec<_> = results
        .iter()
        .filter(|r| {
            matches!(r, Err(ProofFailure::Disproved(model))
                if matches!(model.kind, DisproofKind::UseAfterMove))
        })
        .collect();
    assert!(!errors.is_empty(), "应该检测到 return 后使用 x 的错误");
}

// ── E2E 多重借用 ──────────────────────────────────────────

#[test]
fn test_e2e_three_read_borrows_no_conflict() {
    // Arrange: { x = 42; a = &x; b = &x; c = &x }
    // 三个 ReadToken 不冲突

    // Act
    let (results, _plan, _escaped) = run_main(vec![
        make_var_stmt("x", make_lit(42)),
        borrow_stmt("a", "x", false),
        borrow_stmt("b", "x", false),
        borrow_stmt("c", "x", false),
    ]);

    // Assert
    let errors = disproved(&results);
    assert!(
        errors.is_empty(),
        "三个 &x 不应冲突，但检测到: {:?}",
        errors
    );
}

#[test]
fn test_e2e_read_then_write_conflict() {
    // Arrange: { mut x = 42; a = &x; b = &mut x; print(a) }
    // #290 F2 语义：读令牌 a 在 &mut 之后仍被使用 → 活跃期覆盖写点 → 冲突。
    //（a 若在 &mut 前已用完或从未使用 → NLL 语义不冲突，见下条测试）

    // Act
    let (results, _plan, _escaped) = run_main(vec![
        make_mut_var_stmt("x", make_lit(42)),
        borrow_stmt("a", "x", false),
        borrow_stmt("b", "x", true),
        make_expr_stmt(make_call("print", vec![make_var("a")])),
    ]);

    // Assert
    let borrow_errors = disproved_of_kind(&results, DisproofKind::BorrowConflict);
    assert!(
        !borrow_errors.is_empty(),
        "应该检测到 &x 和 &mut x 的借用冲突"
    );
}

// ── E2E 块表达式 ──────────────────────────────────────────

#[test]
fn test_e2e_block_expression_variable_scope() {
    // Arrange: { { let x = 1; use(x); }; let y = 2; use(y); }
    // x 在内层块释放，y 在外层释放
    let (results, plan, _escaped) = run_main(vec![
        make_expr_stmt(Expr::Block(make_block(vec![
            make_var_stmt("x", make_lit(1)),
            make_expr_stmt(make_var("x")),
        ]))),
        make_var_stmt("y", make_lit(2)),
        make_expr_stmt(make_var("y")),
    ]);

    // Assert
    let errors: Vec<_> = results
        .iter()
        .filter(|r| matches!(r, Err(ProofFailure::Disproved { .. })))
        .collect();
    assert!(errors.is_empty(), "不应有错误，得: {:?}", errors);
    let dropped: Vec<&String> = plan.drops.values().flatten().collect();
    assert!(dropped.iter().any(|v| v.as_str() == "x"), "x 应该被释放");
    assert!(dropped.iter().any(|v| v.as_str() == "y"), "y 应该被释放");
}

// ── E2E 连续 Move ────────────────────────────────────────

#[test]
fn test_e2e_sequential_moves() {
    // Arrange: { x = 42; y = x; z = y }
    // x → y, y → z，连续 Move，最终只有 z 可用
    let (results, _plan, _escaped) = run_main(vec![
        make_var_stmt("x", make_lit(42)),
        make_var_stmt("y", make_var("x")),
        make_var_stmt("z", make_var("y")),
    ]);

    // Assert: 无错误（x→y→z，每次都是正常 Move）
    let errors: Vec<_> = results
        .iter()
        .filter(|r| matches!(r, Err(ProofFailure::Disproved { .. })))
        .collect();
    assert!(
        errors.is_empty(),
        "x→y→z 连续 Move 不应报错，但检测到: {:?}",
        errors
    );
}

#[test]
fn test_e2e_double_move_rejected() {
    // Arrange: { x = 42; y = x; z = x }
    // x 被 move 给 y 后，不能再 move 给 z
    let (results, _plan, _escaped) = run_main(vec![
        make_var_stmt("x", make_lit(42)),
        make_var_stmt("y", make_var("x")),
        make_var_stmt("z", make_var("x")),
    ]);

    // Assert
    let errors: Vec<_> = results
        .iter()
        .filter(|r| {
            matches!(r, Err(ProofFailure::Disproved(model))
                if matches!(model.kind, DisproofKind::UseAfterMove))
        })
        .collect();
    assert!(
        !errors.is_empty(),
        "应该检测到 x 被 move 两次（use after move）"
    );
}

// ── E2E 参数所有权 ────────────────────────────────────────

#[test]
fn test_e2e_param_move_and_use_rejected() {
    // Arrange: fn f(x: i32) { y = x; use(x) }
    // x 是参数，被 move 给 y 后不能使用
    let (results, _plan, _escaped) = run_fn(
        "f",
        vec!["x".into()],
        vec![
            make_var_stmt("y", make_var("x")),
            make_expr_stmt(make_var("x")),
        ],
    );

    // Assert
    let errors: Vec<_> = results
        .iter()
        .filter(|r| {
            matches!(r, Err(ProofFailure::Disproved(model))
                if matches!(model.kind, DisproofKind::UseAfterMove))
        })
        .collect();
    assert!(!errors.is_empty(), "应该检测到参数 x 被 move 后使用");
}

#[test]
fn test_e2e_param_not_in_release_plan() {
    // Arrange: fn f(x: i32) { use(x) }
    // 参数不应出现在 ReleasePlan 中（由调用方负责释放）
    let (results, plan, _escaped) =
        run_fn("f", vec!["x".into()], vec![make_expr_stmt(make_var("x"))]);

    // Assert
    let errors: Vec<_> = results
        .iter()
        .filter(|r| matches!(r, Err(ProofFailure::Disproved { .. })))
        .collect();
    assert!(errors.is_empty(), "不应有错误，得: {:?}", errors);
    let dropped: Vec<&String> = plan.drops.values().flatten().collect();
    assert!(
        !dropped.iter().any(|v| v.as_str() == "x"),
        "参数 x 不应出现在 ReleasePlan 中（调用方负责释放），plan: {:?}",
        plan
    );
}

// ── E2E 函数签名查询测试 ──────────────────────────────────

#[test]
fn test_e2e_call_unknown_function_moves_args() {
    // { x = 42; unknown(x); use(x) }
    // 未知函数 → 回退 Move
    let (results, _plan, _escaped) = run_main(vec![
        make_var_stmt("x", make_lit(42)),
        make_expr_stmt(make_call("unknown", vec![make_var("x")])),
        make_expr_stmt(make_var("x")),
    ]);

    let errors: Vec<_> = results
        .iter()
        .filter(|r| {
            matches!(r, Err(ProofFailure::Disproved(model))
                if matches!(model.kind, DisproofKind::UseAfterMove))
        })
        .collect();
    assert!(!errors.is_empty(), "未知函数应回退 Move 语义");
}

#[test]
fn test_e2e_call_ref_param_does_not_move() {
    // { x = 42; print(x); use(x) }
    // print 的参数是 &T → 不应 Move x
    // 注：print 需要被注册到 TypeEnvironment 中才有效。
    // 此测试验证：如果函数签名不可用，回退到 Move（保守行为）。
    // 当 TypeEnvironment 正确注册 print 后，此测试应改为验证 x 仍可用。
    let (results, _plan, _escaped) = run_main(vec![
        make_var_stmt("x", make_lit(42)),
        make_expr_stmt(make_call("print", vec![make_var("x")])),
        make_expr_stmt(make_var("x")),
    ]);

    // 当前：print 未在 test TypeEnvironment 中注册 → 回退 Move → use after move
    // 当 TypeEnvironment 配备函数签名后更新此断言
    let errors: Vec<_> = results
        .iter()
        .filter(|r| {
            matches!(r, Err(ProofFailure::Disproved(model))
                if matches!(model.kind, DisproofKind::UseAfterMove))
        })
        .collect();
    assert!(!errors.is_empty(), "未注册的 print 应回退 Move 语义");
}

// ── E2E ref 逃逸分析测试 ──────────────────────────────────

#[test]
fn test_e2e_ref_no_spawn_no_escape() {
    // Arrange: { x = 42; shared = ref x; use(shared) }——ref 不在 spawn 内使用

    // Act
    let (results, _plan, escaped) = run_main(vec![
        make_var_stmt("x", make_lit(42)),
        ref_stmt("shared", "x"),
        make_expr_stmt(make_var("shared")),
    ]);

    // Assert
    let errors = disproved(&results);
    assert!(errors.is_empty(), "不应有错误，得: {:?}", errors);
    assert!(
        !escaped.contains("shared"),
        "shared 未在 spawn 内使用，不应标记逃逸，得: {:?}",
        escaped
    );
}

#[test]
fn test_e2e_ref_in_spawn_escapes() {
    // Arrange: { x = 42; shared = ref x; spawn { use(shared) } }

    // Act
    let (results, _plan, escaped) = run_main(vec![
        make_var_stmt("x", make_lit(42)),
        ref_stmt("shared", "x"),
        spawn_stmt(vec![make_expr_stmt(make_var("shared"))]),
    ]);

    // Assert
    let errors = disproved(&results);
    assert!(errors.is_empty(), "不应有错误，得: {:?}", errors);
    assert!(
        escaped.contains("shared"),
        "shared 在 spawn 内使用，应标记逃逸，但 escaped_refs: {:?}",
        escaped
    );
}

#[test]
fn test_e2e_non_ref_in_spawn_not_escaped() {
    // { x = 42; spawn { use(x) } }
    // x 不是 ref——不标记逃逸
    let (_results, _plan, escaped) = run_main(vec![
        make_var_stmt("x", make_lit(42)),
        make_expr_stmt(Expr::Spawn {
            body: Box::new(make_block(vec![make_expr_stmt(make_var("x"))])),
            span: Span::default(),
        }),
    ]);

    assert!(
        !escaped.contains("x"),
        "x 不是 ref，不应标记逃逸，得: {:?}",
        escaped
    );
}

#[test]
fn test_e2e_ref_in_nested_spawn_escapes() {
    // Arrange: { x = 42; shared = ref x; spawn { spawn { use(shared) } } }

    // Act
    let (_results, _plan, escaped) = run_main(vec![
        make_var_stmt("x", make_lit(42)),
        ref_stmt("shared", "x"),
        spawn_stmt(vec![spawn_stmt(vec![make_expr_stmt(make_var("shared"))])]),
    ]);

    // Assert
    assert!(
        escaped.contains("shared"),
        "嵌套 spawn 内使用 shared，应标记逃逸"
    );
}

#[test]
fn test_e2e_ref_holds_ref_through_field_assignment() {
    // 测试 ref_holds_ref 功能：ref_a.field = ref_b 应被记录
    // { a = 42; b = 43; ra = ref a; rb = ref b; spawn { ra.field = rb; use(ra); use(rb) } }

    // Act
    let (results, _plan, escaped) = run_main(vec![
        make_var_stmt("a", make_lit(42)),
        make_var_stmt("b", make_lit(43)),
        ref_stmt("ra", "a"),
        ref_stmt("rb", "b"),
        spawn_stmt(vec![
            // ra.field = rb（字段赋值）
            field_write_stmt("temp", "ra", "field", make_var("rb")),
            make_expr_stmt(make_var("ra")),
            make_expr_stmt(make_var("rb")),
        ]),
    ]);

    // Assert: 不应有所有权错误
    let errors = disproved(&results);
    assert!(errors.is_empty(), "不应有错误，得: {:?}", errors);

    // ra 和 rb 都应在 spawn 内逃逸
    assert!(
        escaped.contains("ra"),
        "ra 在 spawn 内使用，应标记逃逸，但 escaped_refs: {:?}",
        escaped
    );
    assert!(
        escaped.contains("rb"),
        "rb 在 spawn 内使用，应标记逃逸，但 escaped_refs: {:?}",
        escaped
    );
}

// ── 辅助函数：解析模块 ──────────────────────────────────

/// 辅助函数：解析源码为 AST Module
fn parse_module(source: &str) -> crate::ast::Module {
    use crate::frontend::core::lexer::tokenize;
    use crate::frontend::core::parser::parse;

    let tokens =
        tokenize(source).unwrap_or_else(|e| panic!("源码应可词法分析: {e}\n源码:\n{source}"));
    let result = parse(&tokens);
    assert!(!result.has_errors, "parse failed: {:?}", result.errors);
    result.module
}

// ── unsafe_check 测试 ──────────────────────────────────

#[test]
fn test_deref_in_unsafe_allowed() {
    // unsafe { *ptr } → 应该通过（deref 在 unsafe 内允许）
    // 注：unsafe 不能作为语句开头，需赋值给变量
    let (results, _, _) =
        run_source("test = () => { x = 42; ptr = ref x; result = unsafe { *ptr } }");
    // unsafe 内的 deref 不应产生 UnsafeViolation
    assert!(
        !results.iter().any(|r| {
            matches!(
                r,
                Err(ProofFailure::Disproved(m)) if m.kind == DisproofKind::UnsafeViolation
            )
        }),
        "unsafe 内的 deref 不应报 UnsafeViolation，但检测到: {:?}",
        results
    );
}

#[test]
fn test_deref_outside_unsafe_error() {
    // *ptr → 应该报错（deref 在 unsafe 外不允许）
    let (results, _, _) = run_source("test = () => { x = 42; ptr = ref x; *ptr }");
    // 应该检测到 UnsafeViolation
    assert!(
        results.iter().any(|r| {
            matches!(
                r,
                Err(ProofFailure::Disproved(m)) if m.kind == DisproofKind::UnsafeViolation
            )
        }),
        "应该检测到 deref outside unsafe 的 UnsafeViolation，但结果为空: {:?}",
        results
    );
}

// ── spawn_cycles 测试 ──────────────────────────────────

#[test]
fn test_spawn_ref_cycle_detected() {
    // spawn 内形成 ref 循环 → 应该报错
    // ra.field = rb; rb.field = ra → 循环
    let (results, _, _) = run_source("test = () => { a = 42; b = 43; ra = ref a; rb = ref b; spawn { temp1 = ra.field = rb; temp2 = rb.field = ra } }",);
    // 应该检测到 SpawnCycleViolation
    assert!(
        results.iter().any(|r| {
            matches!(
                r,
                Err(ProofFailure::Disproved(m)) if m.kind == DisproofKind::SpawnCycleViolation
            )
        }),
        "应该检测到 spawn ref 循环的 SpawnCycleViolation，但结果为空: {:?}",
        results
    );
}

#[test]
fn test_spawn_no_cycle_allowed() {
    // spawn 内无 ref 循环 → 应该通过
    // 只有 ra.field = rb，没有 rb.field = ra → 无循环
    let (results, _, _) = run_source(
        "test = () => { a = 42; b = 43; ra = ref a; rb = ref b; spawn { temp = ra.field = rb } }",
    );
    // 不应检测到 SpawnCycleViolation
    assert!(
        !results.iter().any(|r| {
            matches!(
                r,
                Err(ProofFailure::Disproved(m)) if m.kind == DisproofKind::SpawnCycleViolation
            )
        }),
        "spawn 内无循环不应报 SpawnCycleViolation，但检测到: {:?}",
        results
    );
}

// ── E2E 已修复缺陷回归测试 ──────────────────────────────────

#[test]
fn test_e2e_ref_alias_propagates_to_spawn() {
    // ref 别名传播：alias = shared，shared 是 ref → alias 也是 ref
    // spawn 内使用 alias → 逃逸检测
    // 规范: docs/superpowers/specs/2026-06-15-ref-escape-analysis-design.md

    // Act
    let (results, _plan, escaped) = run_main(vec![
        make_var_stmt("x", make_lit(42)),
        ref_stmt("shared", "x"),
        make_var_stmt("alias", make_var("shared")),
        spawn_stmt(vec![make_expr_stmt(make_var("alias"))]),
    ]);

    // Assert
    let errors = disproved(&results);
    assert!(errors.is_empty(), "不应有错误，得: {:?}", errors);
    assert!(
        escaped.contains("alias") || escaped.contains("shared"),
        "ref 别名应触发逃逸检测，escaped: {:?}",
        escaped
    );
}

#[test]
fn test_e2e_ref_dup_copyable() {
    // ref 是 Dup 类型，可多次复制使用
    // 规范: RFC-009 §ref

    // Act
    let (results, _plan, _escaped) = run_main(vec![
        make_var_stmt("x", make_lit(42)),
        ref_stmt("shared", "x"),
        make_var_stmt("a", make_var("shared")),
        make_var_stmt("b", make_var("shared")),
    ]);

    // Assert
    let errors = disproved_of_kind(&results, DisproofKind::UseAfterMove);
    assert!(
        errors.is_empty(),
        "ref 是 Dup，可多次使用，不应报 use after move: {:?}",
        errors
    );
}

#[test]
fn test_e2e_lambda_explicit_param_no_capture() {
    // Arrange: { x = 42; f = (x) => { x + 1 }; f(x) }
    // Lambda 接收显式参数，不捕获外层

    // Act
    let (results, _plan, _escaped) = run_main(vec![
        make_var_stmt("x", make_lit(42)),
        make_binding(
            "f",
            vec!["x".into()],
            vec![make_expr_stmt(bin_expr(
                BinOp::Add,
                make_var("x"),
                make_lit(1),
            ))],
        ),
        make_expr_stmt(make_call("f", vec![make_var("x")])),
    ]);

    // Assert
    let errors = disproved(&results);
    assert!(
        errors.is_empty(),
        "Lambda 显式参数不应有捕获错误，但检测到: {:?}",
        errors
    );
}

#[test]
fn test_e2e_lambda_cannot_access_outer() {
    // Arrange: { x = 42; f = () => { x + 1 } }
    // Lambda 无参数，x 不在作用域内——是类型错误，所有权层不应报错

    // Act
    let (results, _plan, _escaped) = run_main(vec![
        make_var_stmt("x", make_lit(42)),
        make_binding(
            "f",
            vec![],
            vec![make_expr_stmt(bin_expr(
                BinOp::Add,
                make_var("x"),
                make_lit(1),
            ))],
        ),
    ]);

    // Assert
    let errors = disproved(&results);
    assert!(
        errors.is_empty(),
        "所有权检查不应报错（x 不存在是类型错误），但检测到: {:?}",
        errors
    );
}

#[test]
fn test_e2e_spawn_accesses_outer() {
    // { x = 42; spawn { use(x) } }
    // spawn 同帧，可访问外层 x

    // Arrange
    let (results, _plan, _escaped) = run_main(vec![
        make_var_stmt("x", make_lit(42)),
        make_expr_stmt(Expr::Spawn {
            body: Box::new(make_block(vec![make_expr_stmt(make_var("x"))])),
            span: Span::default(),
        }),
    ]);

    // Assert
    let errors: Vec<_> = results
        .iter()
        .filter(|r| matches!(r, Err(ProofFailure::Disproved { .. })))
        .collect();
    assert!(
        errors.is_empty(),
        "spawn 应能访问外层 x，但检测到: {:?}",
        errors
    );
}

// issue #265: 证明管线接线——分支守卫注入假设栈（FlowSensitiveGamma 首个消费者）

use crate::frontend::core::sema::proof::context::ProofContext;

/// 辅助：构造 StmtKind::If 语句
fn make_if_stmt(
    condition: Expr,
    then_stmts: Vec<Stmt>,
    else_stmts: Option<Vec<Stmt>>,
) -> Stmt {
    Stmt {
        kind: StmtKind::If {
            condition: Box::new(condition),
            then_branch: Box::new(make_block(then_stmts)),
            else_if_branches: vec![],
            else_branch: else_stmts.map(|s| Box::new(make_block(s))),
            span: Span::default(),
        },
        span: Span::default(),
        plan_id: PlanId::UNPLANNED,
    }
}

#[test]
fn test_branch_guard_scope_balanced() {
    // Arrange: if c { x = 1 } else { x = 2 }——分支守卫应注入并在退出时移除
    let cond = Expr::Var("c".into(), Span::default());
    let mut checker = OwnershipChecker::new();
    let _ = run_check_on(
        &mut checker,
        "main",
        vec![],
        vec![make_if_stmt(
            cond,
            vec![make_var_stmt("x", make_lit(1))],
            Some(vec![make_var_stmt("x", make_lit(2))]),
        )],
    );

    // Assert: 守卫 enter/inject 与 exit_scope 配对——walk 完后假设栈为空
    assert!(
        checker.gamma().is_empty(),
        "分支守卫应在 if 结束后被 exit_scope 清空（配对正确），实际残留: {:?}",
        checker.gamma().current()
    );
}

/// RFC-009a：返回借用只冻结仍被使用的实际所有者及其重叠路径。
fn returned_borrow_diagnostics(source: &str) -> Vec<crate::util::diagnostic::Diagnostic> {
    let mut checker = crate::frontend::core::sema::checker::TypeChecker::new("borrow_paths");
    let module = parse_module(source);
    checker
        .check_module(
            &module,
            &crate::frontend::core::sema::probe::TypeLevelNamespace::scan_one(&module),
        )
        .diagnostics
}

fn release_plan_for(source: &str) -> ReleasePlan {
    let mut checker = crate::frontend::core::sema::checker::TypeChecker::new("release_plan");
    let module = parse_module(source);
    let result = checker.check_module(
        &module,
        &crate::frontend::core::sema::probe::TypeLevelNamespace::scan_one(&module),
    );
    assert!(
        result.diagnostics.is_empty(),
        "release-plan probe source must typecheck: {:?}",
        result.diagnostics
    );
    result.release_plan
}

#[test]
fn test_returned_borrow_mismatched_branch_origin() {
    // Arrange
    let source = r#"Point: Type = { x: Int, y: Int }
get_x: (p: &Point) -> &Int = (p) => &p.x
probe: (side: Bool) -> Void = {
    mut p = Point(1, 2)
    q = Point(3, 4)
    r = if side { get_x(&p) } else { get_x(&q) }
    p.x = 9
    v = r
    return
}"#;

    // Act
    let result = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        result.iter().any(|d| d.code == "E4023" && d.span.is_some()),
        "a path through p may remain live; expected E4023: {result:?}"
    );
}

#[test]
fn test_returned_borrow_same_branch_origin() {
    // Arrange
    let source = r#"Point: Type = { x: Int, y: Int }
get_x: (p: &Point) -> &Int = (p) => &p.x
probe: (side: Bool) -> Void = {
    mut p = Point(1, 2)
    q = Point(3, 4)
    r = if side { get_x(&p) } else { get_x(&p) }
    p.x = 9
    v = r
    return
}"#;

    // Act
    let result = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        result.iter().any(|d| d.code == "E2018" && d.span.is_some()),
        "a path through p may remain live; expected E2018: {result:?}"
    );
}

#[test]
fn test_returned_borrow_zero_trip_rebinding() {
    // Arrange
    let source = r#"Point: Type = { x: Int, y: Int }
get_x: (p: &Point) -> &Int = (p) => &p.x
probe: (side: Bool) -> Void = {
    mut p = Point(1, 2)
    q = Point(3, 4)
    mut r = get_x(&p)
    while side { r = get_x(&q); break }
    p.x = 9
    v = r
    return
}"#;

    // Act
    let result = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        result.iter().any(|d| d.code == "E4023" && d.span.is_some()),
        "a path through p may remain live; expected E4023: {result:?}"
    );
}

#[test]
fn test_returned_borrow_conditional_rebinding() {
    // Arrange
    let source = r#"Point: Type = { x: Int, y: Int }
get_x: (p: &Point) -> &Int = (p) => &p.x
probe: (side: Bool) -> Void = {
    mut p = Point(1, 2)
    q = Point(3, 4)
    mut r = get_x(&p)
    if side { r = get_x(&q) }
    p.x = 9
    v = r
    return
}"#;

    // Act
    let result = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        result.iter().any(|d| d.code == "E4023" && d.span.is_some()),
        "a path through p may remain live; expected E4023: {result:?}"
    );
}

/// RFC-009a §活性与 RFC-027 §8：回边守卫不能靠裸求解器结果解除返回借用。
#[test]
fn test_returned_borrow_loop_guard_cannot_reuse_stale_assumptions() {
    // Arrange
    let source = r#"Point: Type = { x: Int, y: Int }
get_x: (p: &Point) -> &Int = (p) => &p.x
probe: () -> Void = {
    mut p = Point(1, 2)
    r = get_x(&p)
    mut i = 0
    while i < 3 {
        v = r
        i = i + 1
        if i == 3 { p.x = 9; i = 0 }
    }
    return
}"#;

    // Act
    let result = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        result
            .iter()
            .any(|d| matches!(d.code.as_str(), "E2018" | "E4023") && d.span.is_some()),
        "the back edge can reuse the borrowed value after the write: {result:?}"
    );
}

/// RFC-009a：仅可达且令牌已出生的路径能使赋值与后继使用冲突。
#[test]
fn test_returned_borrow_branch_returns_before_later_read() {
    // Arrange
    let source = r#"Point: Type = { x: Int, y: Int }
get_x: (p: &Point) -> &Int = (p) => &p.x
probe: (side: Bool) -> Void = {
    mut p = Point(1, 2)
    r = get_x(&p)
    if side { p.x = 9; return }
    v = r
    return
}"#;

    // Act
    let result = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        result.is_empty(),
        "no live borrow on the write path: {result:?}"
    );
}

/// RFC-009a：仅可达且令牌已出生的路径能使赋值与后继使用冲突。
#[test]
fn test_returned_borrow_branch_write_before_own_borrow() {
    // Arrange
    let source = r#"Point: Type = { x: Int, y: Int }
get_x: (p: &Point) -> &Int = (p) => &p.x
probe: (side: Bool) -> Void = {
    mut p = Point(1, 2)
    r = if side { get_x(&p) } else { p.x = 9; get_x(&p) }
    v = r
    return
}"#;

    // Act
    let result = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        result.is_empty(),
        "no live borrow on the write path: {result:?}"
    );
}

#[test]
fn test_returned_borrow_same_field_invalidates() {
    // Arrange
    let source = r#"Point: Type = { x: Int, y: Int }
get_x: (p: &Point) -> &Int = (p) => &p.x
main: () -> Void = {
    mut p = Point(1, 2)
    r = get_x(&p)
    p.x = 9
    v = r
    return
}
main()
"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|d| d.code == "E2018" && d.span.is_some()),
        "overlapping live borrow or escape must be rejected with a location: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_sibling_field_survives() {
    // Arrange
    let source = r#"Point: Type = { x: Int, y: Int }
get_x: (p: &Point) -> &Int = (p) => &p.x
main: () -> Void = {
    mut p = Point(1, 2)
    r = get_x(&p)
    p.y = 9
    v = r
    return
}
main()
"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "a disjoint or dead borrow must not block the write: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_root_overwrite_invalidates() {
    // Arrange
    let source = r#"Point: Type = { x: Int, y: Int }
get_x: (p: &Point) -> &Int = (p) => &p.x
main: () -> Void = {
    mut p = Point(1, 2)
    r = get_x(&p)
    p = Point(3, 4)
    v = r
    return
}
main()
"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|d| d.code == "E2018" && d.span.is_some()),
        "overlapping live borrow or escape must be rejected with a location: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_named_arguments_follow_declaration() {
    // Arrange
    let source = r#"Point: Type = { x: Int, y: Int }
get: (other: &Point, p: &Point) -> &Int = (other, p) => &p.x
main: () -> Void = {
    mut p = Point(1, 2)
    q = Point(4, 5)
    r = get(p = &p, other = &q)
    p.x = 9
    v = r
    return
}
main()
"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|d| d.code == "E2018" && d.span.is_some()),
        "overlapping live borrow or escape must be rejected with a location: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_by_value_parameter_escapes() {
    // Arrange
    let source = r#"Point: Type = { x: Int, y: Int }
get_x: (p: Point) -> &Int = (p) => &p.x
main: () -> Void = { return }
main()
"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|d| d.code == "E2018" && d.span.is_some()),
        "overlapping live borrow or escape must be rejected with a location: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_write_after_last_use_is_legal() {
    // Arrange
    let source = r#"Point: Type = { x: Int, y: Int }
get_x: (p: &Point) -> &Int = (p) => &p.x
main: () -> Void = {
    mut p = Point(1, 2)
    r = get_x(&p)
    val = r
    p.x = 9
    return
}
main()
"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "a disjoint or dead borrow must not block the write: {diagnostics:?}"
    );
}

#[test]
fn test_mutable_returned_borrow_write_after_last_use_is_legal() {
    // Arrange: &mut 返回值来自 &mut 形参字段；别名最后一次使用后写源路径合法。
    let source = r#"Point: Type = { x: Int, y: Int }
get_x: (p: &mut Point) -> &mut Int = (p) => &mut p.x
probe: () -> Void = {
    mut p = Point(1, 2)
    r = get_x(p)
    p.x = 9
    return
}"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "a mutable returned borrow released after its last use must allow the write: {diagnostics:?}"
    );
}

#[test]
fn test_mutable_returned_borrow_invalidates_overlapping_write() {
    // Arrange: &mut 返回值的别名仍被使用时，对同一字段路径写入必须冲突。
    let source = r#"Point: Type = { x: Int, y: Int }
get_x: (p: &mut Point) -> &mut Int = (p) => &mut p.x
probe: () -> Void = {
    mut p = Point(1, 2)
    r = get_x(p)
    p.x = 9
    val = r
    return
}"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|d| d.code == "E2018" && d.span.is_some()),
        "an overlapping write while the mutable returned borrow is live must be rejected: {diagnostics:?}"
    );
}

#[test]
fn test_mutable_returned_borrow_method_invalidates_overlapping_write() {
    // Arrange: 方法形式的 &mut 返回同样要把写令牌绑定到接收者字段路径。
    let source = r#"Point: Type = { x: Int, y: Int }
Point.get_x: (self: &mut Point) -> &mut Int = (self) => &mut self.x
probe: () -> Void = {
    mut p = Point(1, 2)
    r = p.get_x()
    p.x = 9
    val = r
    return
}"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|d| d.code == "E2018" && d.span.is_some()),
        "writing the receiver field while the returned mutable borrow is live must be rejected: {diagnostics:?}"
    );
}

#[test]
fn test_mutable_returned_borrow_rejects_shared_source() {
    // Arrange: &mut 返回不能以共享借用形参为来源。
    let source = r#"Point: Type = { x: Int, y: Int }
bad: (p: &Point) -> &mut Int = (p) => &mut p.x"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|d| d.code == "E4023" && d.span.is_some()),
        "a mutable return must fail closed when its source is shared: {diagnostics:?}"
    );
}

#[test]
fn test_inline_anonymous_method_returned_borrow_invalidates_overlapping_write() {
    // Arrange: 类型体内联匿名方法的返回借用必须导出 self 字段来源，使重叠写入失效。
    let source = r#"Point: Type = { x: Int, get_x: ((self: &Point) -> &Int)[0] = (self) => &self.x, }
probe: () -> Void = {
    mut p = Point(1)
    r = p.get_x()
    p.x = 9
    val = r
    return
}"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|d| d.code == "E2018" && d.span.is_some()),
        "writing a field while its inline-method returned borrow is live must be rejected: {diagnostics:?}"
    );
}

#[test]
fn test_inline_anonymous_method_returned_borrow_write_after_last_use_is_legal() {
    // Arrange: 内联匿名方法导出的返回借用释放后，写回 self 字段应当合法。
    let source = r#"Point: Type = { x: Int, get_x: ((self: &Point) -> &Int)[0] = (self) => &self.x, }
probe: () -> Void = {
    mut p = Point(1)
    r = p.get_x()
    val = r
    p.x = 9
    return
}"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "an inline-method returned borrow must allow a write after its last use: {diagnostics:?}"
    );
}

#[test]
fn test_external_bound_method_returned_borrow_invalidates_overlapping_write() {
    // Arrange: 类型体外绑函数（positions [0]）的接收者来源字段必须映射到方法字段路径。
    let source = r#"Point: Type = { x: Int, get_x = get_impl[0], }
get_impl: (p: &Point) -> &Int = (p) => &p.x
probe: () -> Void = {
    mut p = Point(1)
    r = p.get_x()
    p.x = 9
    val = r
    return
}"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|d| d.code == "E2018" && d.span.is_some()),
        "writing a field while its external-bound returned borrow is live must be rejected: {diagnostics:?}"
    );
}

#[test]
fn test_external_bound_method_returned_borrow_write_after_last_use_is_legal() {
    // Arrange: 外部绑定方法导出的接收者来源在最后使用后写回应合法。
    let source = r#"Point: Type = { x: Int, get_x = get_impl[0], }
get_impl: (p: &Point) -> &Int = (p) => &p.x
probe: () -> Void = {
    mut p = Point(1)
    r = p.get_x()
    val = r
    p.x = 9
    return
}"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "an external-bound returned borrow must allow a write after its last use: {diagnostics:?}"
    );
}

#[test]
fn test_external_binding_position_one_maps_origin_to_receiver() {
    // Arrange: positions [1] 的被绑函数把接收者放在第 1 位，来源必须重映射到方法接收者。
    let source = r#"Point: Type = { x: Int, get_x = get_impl[1], }
get_impl: (tag: Int, p: &Point) -> &Int = (tag, p) => &p.x
probe: () -> Void = {
    mut p = Point(1)
    r = p.get_x(0)
    p.x = 9
    val = r
    return
}"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|d| d.code == "E2018" && d.span.is_some()),
        "position-one external binding must still invalidate the overlapping write: {diagnostics:?}"
    );
}

#[test]
fn test_external_binding_position_one_write_after_last_use_is_legal() {
    // Arrange: 单位置绑定的来源重映射后，释放后写回仍应合法。
    let source = r#"Point: Type = { x: Int, get_x = get_impl[1], }
get_impl: (tag: Int, p: &Point) -> &Int = (tag, p) => &p.x
probe: () -> Void = {
    mut p = Point(1)
    r = p.get_x(0)
    val = r
    p.x = 9
    return
}"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "position-one external binding must allow a write after its last use: {diagnostics:?}"
    );
}

#[test]
fn test_overloaded_methods_with_identical_borrow_summary_invalidate_write() {
    // Arrange: 同名重载候选的归还来源与形式参名完全一致时，可以共享同一份借用摘要。
    let source = r#"Point: Type = { x: Int, y: Int }
Point.get_x: (self: &Point, scale: Int) -> &Int = (self, scale) => &self.x
Point.get_x: (self: &Point, scale: Float) -> &Int = (self, scale) => &self.x
probe: () -> Void = {
    mut p = Point(1, 2)
    r = p.get_x(1)
    p.x = 9
    val = r
    return
}"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|d| d.code == "E2018" && d.span.is_some()),
        "identical overload summaries must still invalidate an overlapping write: {diagnostics:?}"
    );
}

#[test]
fn test_overloaded_methods_with_different_borrow_summaries_stay_unproven() {
    // Arrange: 同名重载候选若返回不同字段来源，仍必须按 Unproven 失败关闭。
    let source = r#"Point: Type = { x: Int, y: Int }
Point.get: (self: &Point, use_y: Bool) -> &Int = (self, use_y) => &self.x
Point.get: (self: &Point, mode: Int) -> &Int = (self, mode) => &self.y
probe: () -> Void = {
    p = Point(1, 2)
    r = p.get(true)
    return
}"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|d| d.code == "E4023" && d.span.is_some()),
        "different overload summaries must remain fail-closed: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_parent_overwrite_invalidates() {
    // Arrange
    let source = r#"Pair: Type = { a: Int, b: Int }
Outer: Type = { tag: Int, inner: Pair }
get_x: (p: &Pair) -> &Int = (p) => &p.a
main: () -> Void = {
    mut p = Outer(0, Pair(1, 2))
    r = get_x(&p.inner)
    p.inner = Pair(3, 4)
    v = r
    return
}
main()
"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|d| d.code == "E2018" && d.span.is_some()),
        "overlapping live borrow or escape must be rejected with a location: {diagnostics:?}"
    );
}

#[test]
fn test_method_returned_borrow_self_field_invalidates_after_write() {
    // Arrange
    let source = r#"Point: Type = { x: Int, y: Int }
Point.get_x: (self: &Point) -> &Int = (self) => &self.x
main: () -> Void = {
    mut p = Point(1, 2)
    r = p.get_x()
    p.x = 9
    v = r
    return
}
main()
"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|d| {
            d.code == "E2018" && d.span.is_some_and(|span| !span.is_dummy())
        }),
        "a method returned borrow must be invalidated by a write to the borrowed field: {diagnostics:?}"
    );
}

#[test]
fn test_method_returned_borrow_local_escape_rejected() {
    // Arrange
    let source = r#"Point: Type = { x: Int }
Point.get_x: (self: &Point) -> &Int = (self) => {
    local = 7
    return &local
}
main: () -> Void = { return }
main()
"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|d| {
            matches!(d.code.as_str(), "E4023" | "E2018")
                && d.span.is_some_and(|span| !span.is_dummy())
        }),
        "a method returned borrow of a local must fail closed with a location: {diagnostics:?}"
    );
}

#[test]
fn test_method_local_owned_value_registers_typed_drop() {
    // Arrange
    let source = r#"
        ProbeHandle: Type = {
            value: Int,
            Dup(ProbeHandle),
            Drop(ProbeHandle),
            dup = self,
            drop = self,
        }
        ProbeHandle.dup: (self: &ProbeHandle) -> ProbeHandle = (self) => {
            return ProbeHandle(self.value)
        }
        ProbeHandle.drop: (self: ProbeHandle) -> Void = (self) => { return }
        Point: Type = { x: Int }
        Point.make: (self: &Point) -> Void = (self) => {
            h = ProbeHandle(1)
            return
        }
        main: () -> Void = { return }
    "#;

    // Act
    let plan = release_plan_for(source);
    let drops: Vec<_> = plan
        .typed_drops
        .values()
        .flatten()
        .filter(|drop| drop.var == "h" && drop.ty.type_name() == "ProbeHandle")
        .collect();

    // Assert
    assert_eq!(
        drops.len(),
        1,
        "a local owned value in a method body must register one typed Drop: {:?}",
        plan.typed_drops
    );
}

#[test]
fn test_method_returned_borrow_temporary_receiver_fails_closed() {
    // Arrange
    let source = r#"Point: Type = { x: Int }
Point.get_x: (self: &Point) -> &Int = (self) => &self.x
main: () -> Void = {
    r = Point(1).get_x()
    v = r
    return
}
main()
"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|d| {
            matches!(d.code.as_str(), "E4023" | "E2018")
                && d.span.is_some_and(|span| !span.is_dummy())
        }),
        "a method returned borrow on a temporary receiver must fail closed with a location: {diagnostics:?}"
    );
}

#[test]
fn test_method_returned_borrow_index_receiver_fails_closed() {
    // Arrange
    let source = r#"Point: Type = { x: Int }
Point.get_x: (self: &Point) -> &Int = (self) => &self.x
main: () -> Void = {
    arr = [Point(1)]
    r = arr[0].get_x()
    v = r
    return
}
main()
"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|d| {
            matches!(d.code.as_str(), "E4023" | "E2018")
                && d.span.is_some_and(|span| !span.is_dummy())
        }),
        "a method returned borrow on an indexed receiver must fail closed with a location: {diagnostics:?}"
    );
}

#[test]
fn test_method_non_borrow_result_on_temporary_receiver_accepted() {
    // Arrange
    let source = r#"Point: Type = { x: Int }
Point.get: (self: &Point) -> Int = (self) => self.x
main: () -> Void = {
    v = Point(1).get()
    return
}
main()
"#;

    // Act
    let diagnostics = returned_borrow_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "a non-Ref method result on a temporary receiver must not be rejected: {diagnostics:?}"
    );
}

#[test]
fn test_typed_drop_bound_calldyn_local_registered() {
    // Arrange: 局部 lambda 的 CallDyn 结果绑定给具名局部 kept，所有权层应为其作用域出口登记类型化 Drop 事实。
    // 条款：RFC-009 §3.2「Drop 与释放」——拥有资源的值在其作用域正常结束时执行一次 Drop（含动态调用产生的值）。
    fn plan_for(source: &str) -> crate::frontend::core::sema::layers::ownership::ReleasePlan {
        let tokens = crate::frontend::core::lexer::tokenize(source)
            .expect("typed Drop probe source must tokenize");
        let parsed = crate::frontend::core::parser::parse_with_probe(
            &tokens,
            &crate::frontend::core::sema::probe::SemanticProbe,
        );
        assert!(
            !parsed.has_errors,
            "typed Drop probe source must parse: {:?}",
            parsed.errors
        );
        let mut checker =
            crate::frontend::core::sema::checker::TypeChecker::new("typed_drop_calldyn_owner");
        let result = checker.check_module(
            &parsed.module,
            &crate::frontend::core::sema::probe::TypeLevelNamespace::scan_one(&parsed.module),
        );
        assert!(
            result.diagnostics.is_empty(),
            "typed Drop probe source must typecheck: {:?}",
            result.diagnostics
        );
        result.release_plan
    }

    let source = r#"
        ProbeHandle: Type = {
            value: Int,
            Dup(ProbeHandle),
            Drop(ProbeHandle),
            dup = self,
            drop = self,
        }
        ProbeHandle.dup: (self: &ProbeHandle) -> ProbeHandle = { return ProbeHandle(self.value) }
        ProbeHandle.drop: (self: ProbeHandle) -> Void = { return }
        main: () -> Void = {
            make_fn = () => { return ProbeHandle(1) }
            kept = make_fn()
            return
        }
    "#;

    // Act
    let plan = plan_for(source);
    let kept_drops: Vec<&crate::frontend::core::sema::layers::ownership::TypedDrop> = plan
        .typed_drops
        .values()
        .flatten()
        .filter(|drop| drop.var == "kept")
        .collect();

    // Assert
    assert_eq!(
        kept_drops.len(),
        1,
        "typed_drops must register exactly one typed Drop for local kept: typed={:?}, generic={:?}",
        plan.typed_drops,
        plan.drops
    );
    assert_eq!(
        kept_drops[0].ty.type_name(),
        "ProbeHandle",
        "typed Drop fact for kept must carry concrete result type ProbeHandle: {:?}",
        kept_drops[0].ty
    );
    assert!(
        !crate::frontend::core::types::substitute::contains_type_vars(&kept_drops[0].ty),
        "typed Drop fact for kept must not contain unresolved TypeVars: {:?}",
        kept_drops[0].ty
    );
}

#[test]
fn test_inline_anonymous_method_local_owned_value_registers_typed_drop() {
    // Arrange: 类型体内联匿名方法体中的局部资源必须进入释放计划。
    let source = r#"
            ProbeHandle: Type = {
                value: Int,
                Dup(ProbeHandle),
                Drop(ProbeHandle),
                dup = self,
                drop = self,
            }
            ProbeHandle.dup: (self: &ProbeHandle) -> ProbeHandle = (self) => {
                return ProbeHandle(self.value)
            }
            ProbeHandle.drop: (self: ProbeHandle) -> Void = (self) => { return }
            Point: Type = {
                x: Int,
                make: ((self: &Point) -> Void)[0] = (self) => {
                    h = ProbeHandle(1)
                    return
                },
            }
            main: () -> Void = { return }
        "#;

    // Act
    let plan = release_plan_for(source);
    let drops: Vec<_> = plan
        .typed_drops
        .values()
        .flatten()
        .filter(|drop| drop.var == "h" && drop.ty.type_name() == "ProbeHandle")
        .collect();

    // Assert
    assert_eq!(
        drops.len(),
        1,
        "a local owned value in an inline anonymous method body must register one typed Drop: {:?}",
        plan.typed_drops
    );
}

#[test]
fn test_check_ownership_entry_proves_valid_module() {
    // Arrange: 带 if 的合法模块——经证明管线入口 check_ownership 检查
    let cond = Expr::Var("c".into(), Span::default());
    let module = make_module(vec![make_binding(
        "main",
        vec![],
        vec![make_if_stmt(
            cond,
            vec![make_var_stmt("x", make_lit(1))],
            None,
        )],
    )]);
    let env = make_test_env();
    let mut ctx = ProofContext::new(&env);

    // Act: 经真入口（而非直调 OwnershipChecker::new）
    let (results, _plan, _escaped) =
        crate::frontend::core::sema::layers::ownership::check_ownership(
            &mut ctx,
            &module,
            &env,
            &std::collections::HashMap::new(),
            &std::collections::HashMap::new(),
            &Default::default(),
        );

    // Assert: 合法模块经管线入口不应产出所有权违例
    assert!(
        results
            .iter()
            .all(|r| !matches!(r, Err(ProofFailure::Disproved { .. }))),
        "合法模块不应有所有权违例，实际: {:?}",
        results
    );
}

#[test]
fn test_check_ownership_entry_shares_guards_cleared() {
    // Arrange: 带 if 的模块——分支守卫应注入检查器共享的 ctx.assumptions
    let cond = Expr::Var("c".into(), Span::default());
    let module = make_module(vec![make_binding(
        "main",
        vec![],
        vec![make_if_stmt(
            cond,
            vec![make_var_stmt("x", make_lit(1))],
            None,
        )],
    )]);
    let env = make_test_env();
    let mut ctx = ProofContext::new(&env);

    // Act: 经真入口，守卫经 ctx.assumptions 进入并在分支退出后清空
    let _results = crate::frontend::core::sema::layers::ownership::check_ownership(
        &mut ctx,
        &module,
        &env,
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
        &Default::default(),
    );

    // Assert: 共享假设栈 walk 完后回到空（守卫进出配对）
    assert!(
        ctx.assumptions.is_empty(),
        "共享假设栈应在 walk 完后清空（守卫进出配对），实际残留: {:?}",
        ctx.assumptions.current()
    );
}

// ── #264 CFG 数据流 move 分析回归 ────────────────────────
// 场景：不可达分支裁剪 / 汇合保守 meet / 循环不动点 / 分支内新变量不泄漏

#[test]
fn test_e2e_move_not_leak_from_unreachable_branch() {
    // Arrange: { p = Point(1,2); if false { q = p }; use(p.y) }
    // #264：`if false` 分支不可达 → then 内 move 不污染 p → use(p) 合法

    // Act
    let (results, _plan, _escaped) = run_main(vec![
        make_var_stmt("p", make_call("Point", vec![make_lit(1), make_lit(2)])),
        make_expr_stmt(Expr::If {
            condition: Box::new(make_bool_lit(false)),
            then_branch: Box::new(make_block(vec![make_var_stmt("q", make_var("p"))])),
            else_if_branches: vec![],
            else_branch: None,
            span: Span::default(),
        }),
        make_expr_stmt(make_field_access("p", "y")),
    ]);

    // Assert: 不可达分支的 move 不泄漏，无 UseAfterMove
    let move_errors = disproved_of_kind(&results, DisproofKind::UseAfterMove);
    assert!(
        move_errors.is_empty(),
        "if false 分支的 move 不应泄漏，得: {:?}",
        move_errors
    );
}

#[test]
fn test_e2e_move_conservative_at_merge() {
    // Arrange: { p = Point(1,2); if cond { q = p } else { r = p }; use(p.y) }
    // #264：两分支都 move p → 汇合 meet = Moved → use(p) 报 UseAfterMove（保守正确）

    // Act
    let (results, _plan, _escaped) = run_main(vec![
        make_var_stmt("p", make_call("Point", vec![make_lit(1), make_lit(2)])),
        make_var_stmt("cond", make_bool_lit(true)),
        make_expr_stmt(Expr::If {
            condition: Box::new(make_var("cond")),
            then_branch: Box::new(make_block(vec![make_var_stmt("q", make_var("p"))])),
            else_if_branches: vec![],
            else_branch: Some(Box::new(make_block(vec![make_var_stmt(
                "r",
                make_var("p"),
            )]))),
            span: Span::default(),
        }),
        make_expr_stmt(make_field_access("p", "y")),
    ]);

    // Assert: 任意分支可达的 move → 汇合后 p 仍视为 Moved
    let move_errors = disproved_of_kind(&results, DisproofKind::UseAfterMove);
    assert!(
        !move_errors.is_empty(),
        "双分支 move 后汇合使用应报 UseAfterMove，得: {:?}",
        results
    );
}

#[test]
fn test_e2e_for_loop_var_rebound_each_iteration_no_stale_move() {
    // Arrange: for v in [[1],[2]] { w = v }——容器元素按 Move 语义传给 w。
    // SPEC syntax §3.9.1：每次迭代创建**新绑定**，故第 2 轮不得沿用第 1 轮的
    // Moved 状态（修前 Declare 在循环之前只执行一次，第 2 轮起误报 E2014）。
    let (results, _plan, _escaped) = run_source(concat!(
        "main: () -> Void = {\n",
        "    for v in [[1], [2]] {\n",
        "        w = v\n",
        "    }\n",
        "}\n",
        "main()\n",
    ));

    // Assert
    let move_errors = disproved_of_kind(&results, DisproofKind::UseAfterMove);
    assert!(
        move_errors.is_empty(),
        "循环变量每轮重新绑定，不得跨迭代报 UseAfterMove，得: {move_errors:?}"
    );
}

#[test]
fn test_e2e_move_across_statements_still_rejected() {
    // Arrange: 阴性对照——同作用域内 move 后继续读仍须报 UseAfterMove，
    // 证明「循环变量逐迭代重置」没有把 move 分析整体放松
    let (results, _plan, _escaped) = run_source(concat!(
        "main: () -> Void = {\n",
        "    a = [1]\n",
        "    b = a\n",
        "    c = a\n",
        "}\n",
        "main()\n",
    ));

    // Assert
    let move_errors = disproved_of_kind(&results, DisproofKind::UseAfterMove);
    assert!(
        !move_errors.is_empty(),
        "同作用域内 move 后读取必须仍报 UseAfterMove，得: {results:?}"
    );
}

#[test]
fn test_e2e_move_in_loop_body_persists() {
    // Arrange: { p = Point(1,2); while cond { q = p }; use(p.y) }
    // #264：循环体 move p → 不动点收敛后 p = Moved（循环可能执行）→ 报 UseAfterMove

    // Act
    let (results, _plan, _escaped) = run_main(vec![
        make_var_stmt("p", make_call("Point", vec![make_lit(1), make_lit(2)])),
        make_var_stmt("cond", make_bool_lit(true)),
        make_expr_stmt(Expr::While {
            condition: Box::new(make_var("cond")),
            body: Box::new(make_block(vec![make_var_stmt("q", make_var("p"))])),
            span: Span::default(),
        }),
        make_expr_stmt(make_field_access("p", "y")),
    ]);

    // Assert: 循环体 move 影响循环后使用
    let move_errors = disproved_of_kind(&results, DisproofKind::UseAfterMove);
    assert!(
        !move_errors.is_empty(),
        "循环体 move 后循环外使用应报 UseAfterMove，得: {:?}",
        results
    );
}

#[test]
fn test_e2e_branch_local_var_dropped_at_merge() {
    // Arrange: { if cond { q = 1 } else { q = 2 }; use(q) }
    // #264：分支内新声明 q 汇合后保持 Dropped（作用域外不可见）→ 读 q 报 UseAfterDrop

    // Act
    let (results, _plan, _escaped) = run_main(vec![
        make_var_stmt("cond", make_bool_lit(true)),
        make_expr_stmt(Expr::If {
            condition: Box::new(make_var("cond")),
            then_branch: Box::new(make_block(vec![make_var_stmt("q", make_lit(1))])),
            else_if_branches: vec![],
            else_branch: Some(Box::new(make_block(vec![make_var_stmt("q", make_lit(2))]))),
            span: Span::default(),
        }),
        make_expr_stmt(make_var("q")),
    ]);

    // Assert: 分支内声明 q 在汇合后 Dropped → 使用报 UseAfterDrop
    let drop_errors = disproved_of_kind(&results, DisproofKind::UseAfterDrop);
    assert!(
        !drop_errors.is_empty(),
        "分支内声明变量汇合后使用应报 UseAfterDrop，得: {:?}",
        results
    );
}

// ── #312: smt_cut 真实路径条件查询 ─────────────────────
// RFC-009a §证明策略：SMT 是精度层非 soundness 依赖。
// 查询 `写节点路径条件 ⇒ !loop_cond`：Unsat = 蕴含成立 = 切断；否则穿越（保守拒绝）。
// 此前用 NamedVar 占位符 + 假设其为真 → 恒 Unsat → 恒切断 → 循环内借用写静默放行。

/// 构造 `name < n` 比较谓词
fn lt_const(
    name: &str,
    n: i128,
) -> CE {
    CE::BinOp {
        op: CEBinOp::Lt,
        left: Box::new(CE::NamedVar(name.to_string())),
        right: Box::new(CE::Lit(ConstValue::Int(n))),
    }
}

/// 构造 `name == n` 等值谓词
fn eq_const(
    name: &str,
    n: i128,
) -> CE {
    CE::BinOp {
        op: CEBinOp::Eq,
        left: Box::new(CE::NamedVar(name.to_string())),
        right: Box::new(CE::Lit(ConstValue::Int(n))),
    }
}

/// RFC-009a §while：SMT 逻辑切断用例——写节点守卫 `i == 3` 与循环条件 `i < 3`
/// 不相容 → 蕴含成立 → Unsat → 逻辑切断
#[test]
fn test_smt_cut_guarded_write_proves_loop_exit() {
    // Arrange
    let path_cond = eq_const("i", 3);
    let loop_cond = lt_const("i", 3);

    // Act
    let cut = smt_cut(&path_cond, &loop_cond);

    // Assert
    assert!(
        cut,
        "i == 3 蕴含 !(i < 3)，回边应被逻辑切断（RFC-009a while 用例）"
    );
}
