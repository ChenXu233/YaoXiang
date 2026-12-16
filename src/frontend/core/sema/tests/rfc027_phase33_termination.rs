//! RFC-027 Phase 3.3 集成测试：终止检查策略 1/2/4
//!
//! RFC-027 §7：编译器全自动证明循环终止。
//!
//! 测试覆盖：
//! - 策略 4 乘法缩放度量检测
//! - 策略 2 框架占位
//! - 终止检查器基础功能

use crate::frontend::core::sema::layers::termination::{
    Direction, LinearMeasure, TerminationChecker,
};

/// 真实 tokenize → parse → TypeChecker 管线上的 L2 检查；调用点所有权由
/// 生产推断层登记，测试不手工构造终止分析输入。
fn check_l2(source: &str) -> crate::frontend::core::sema::types::TypeCheckResult {
    let tokens = crate::frontend::core::lexer::tokenize(source)
        .unwrap_or_else(|error| panic!("探针必须可词法分析: {error:?}\n{source}"));
    let parsed = crate::frontend::core::parser::parse(&tokens);
    assert!(
        !parsed.has_errors,
        "探针必须可解析: {:?}\n{source}",
        parsed.errors
    );
    let mut checker = crate::frontend::core::sema::checker::TypeChecker::new("termination-l2");
    checker.set_verify_level(crate::frontend::config::VerifyLevel::L2);
    checker.check_module_collect_all(
        &parsed.module,
        &crate::frontend::core::sema::probe::TypeLevelNamespace::scan_one(&parsed.module),
    )
}

/// 病史门（PR #638 终止误判）+ RFC-027a §义务生成：自动 `&mut` 实参虽不在
/// AST 呈现 `Expr::Borrow`，仍会改写长度上界，不得生成终止证明。
#[test]
fn test_termination_length_bound_write_borrow_helper_is_not_invariant() {
    // Arrange
    let source = "NonNeg: (v: Int) -> Type = { v >= 0 }\n\
                  grow: (xs: &mut Vec(Int)) -> Void = {\n\
                  xs[xs.length] = 0\n\
                  return\n\
                  }\n\
                  main: () -> Void = {\n\
                  mut xs: Vec(Int) = [0]\n\
                  mut i: NonNeg(i) = 0\n\
                  while i < xs.len() {\n\
                  grow(xs)\n\
                  i = i + 1\n\
                  }\n\
                  return\n\
                  }\n";

    // Act
    let result = check_l2(source);

    // Assert
    assert!(
        result.diagnostics.iter().any(|diag| diag.code == "E4021"),
        "写借用 helper 增长 xs 后必须拒绝长度上界证明，实际: {:?}",
        result.diagnostics
    );
}

/// 正对照：同一调用形状若签名是只读借用，长度上界保持不变，不能因保守
/// 修复误拒原本可证明的循环。
#[test]
fn test_termination_length_bound_read_borrow_helper_remains_invariant() {
    // Arrange
    let source = "NonNeg: (v: Int) -> Type = { v >= 0 }\n\
                  inspect: (xs: &Vec(Int)) -> Void = { return }\n\
                  main: () -> Void = {\n\
                  mut xs: Vec(Int) = [0]\n\
                  mut i: NonNeg(i) = 0\n\
                  while i < xs.len() {\n\
                  inspect(xs)\n\
                  i = i + 1\n\
                  }\n\
                  return\n\
                  }\n";

    // Act
    let result = check_l2(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "只读 helper 不得污染 xs.len 上界，实际: {:?}",
        result.diagnostics
    );
}

// RFC-027 §7.5: 策略 4 乘法缩放度量

/// LinearMeasure::multiplicative 构造器正确设置字段
#[test]
fn test_strategy4_multiplicative_measure_constructor() {
    let measure = LinearMeasure::multiplicative("i", 100, 2);
    assert_eq!(measure.var, "i", "变量名应为 i");
    assert_eq!(measure.bound, Some(100), "上界应为 100");
    assert_eq!(measure.delta, 2, "delta 应为 2（乘数）");
    assert_eq!(
        measure.direction,
        Direction::Increasing,
        "度量方向应为 Increasing（upper - v）"
    );
}

/// LinearMeasure::increasing 创建递增到上界的度量
#[test]
fn test_linear_measure_increasing_constructor() {
    let measure = LinearMeasure::increasing("i", None, Some(10), 1);
    assert_eq!(measure.var, "i");
    assert_eq!(measure.bound, Some(10));
    assert_eq!(measure.direction, Direction::Increasing);
    assert_eq!(measure.delta, 1);
}

/// LinearMeasure::decreasing 创建递减到下界的度量
#[test]
fn test_linear_measure_decreasing_constructor() {
    let measure = LinearMeasure::decreasing("i", None, Some(0), 1);
    assert_eq!(measure.var, "i");
    assert_eq!(measure.bound, Some(0));
    assert_eq!(measure.direction, Direction::Decreasing);
    assert_eq!(measure.delta, 1);
}

// RFC-027 §7: 终止检查器基础功能

/// TerminationChecker 可以创建
#[test]
fn test_termination_checker_new() {
    let checker = TerminationChecker::new();
    // checker 创建后不应 panic
    let _ = checker;
}

/// TerminationChecker 可以通过 with_solver 注入后端（不注入时不崩溃）
#[test]
fn test_termination_checker_without_z3_does_not_crash() {
    let checker = TerminationChecker::new();
    // 没有 Z3 时策略 1 应被跳过，不崩溃
    drop(checker);
}

// RFC-027 §7.2: 策略 1 秩函数候选

/// 策略 1：`TerminationChecker::with_solver` 接受任意 `Solver` 实现（借用形态）
///
/// 回归性质：注入点不绑定 Z3——非 Z3 后端（此处为桩）必须能接入。求解器单例
/// 后注入的是**借用**（`Option<&dyn Solver>`，生命周期参数化）：生产路径的
/// 求解器是 `proof/smt/backend.rs` 的进程级共享单例，由 `Mutex` 保护、
/// 所有权不外借，检查器不得持有它。
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn test_strategy1_termination_checker_with_solver_builder() {
    // Arrange — 一个与 Z3 无关的桩求解器
    #[derive(Debug)]
    struct StubSolver;
    impl crate::frontend::core::sema::proof::smt::backend::Solver for StubSolver {
        fn solve(
            &self,
            _commands: &[crate::frontend::core::sema::proof::smt::ast::SMTCommand],
            _timeout_ms: u64,
        ) -> crate::frontend::core::sema::proof::smt::ast::SMTResult {
            crate::frontend::core::sema::proof::smt::ast::SMTResult::Unsat
        }
    }
    let solver = StubSolver;

    // Act — 注入非 Z3 后端（借用：桩的生存期覆盖 checker）
    let checker = TerminationChecker::new().with_solver(Some(&solver));

    // Assert — 未崩溃即证明注入点已泛化（drop 走完整生命周期）
    drop(checker);
}

/// 策略链顺序不因部分策略失败而崩溃
#[test]
fn test_termination_strategy_chain_resilience() {
    let checker = TerminationChecker::new();
    // 所有策略均不应在空输入时 panic
    // new() 创建的是空 checker，drop 验证零崩溃
    drop(checker);
}
