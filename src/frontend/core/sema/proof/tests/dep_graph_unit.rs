//! `dep_graph.rs` 的单元测试（自源文件中 `mod tests` 迁出）

use super::*;
use crate::frontend::core::types::const_data::ConstValue;

fn refined_of(expr: ConstExpr) -> MonoType {
    MonoType::Refined {
        base: Box::new(MonoType::Int(64)),
        constraint: expr,
    }
}

#[test]
fn register_stores_constraint_and_edges() {
    // s: { s == n * 2 } → 约束入图，边 n → s（跳过自身）
    let refined = refined_of(ConstExpr::BinOp {
        op: crate::frontend::core::types::const_data::BinOp::Eq,
        left: Box::new(ConstExpr::NamedVar("s".into())),
        right: Box::new(ConstExpr::BinOp {
            op: crate::frontend::core::types::const_data::BinOp::Mul,
            left: Box::new(ConstExpr::NamedVar("n".into())),
            right: Box::new(ConstExpr::Lit(ConstValue::Int(2))),
        }),
    });
    let mut graph = TypeDepGraph::new();
    graph.register_refined("s", &refined);

    assert_eq!(graph.affected_by("n"), vec!["s"]);
    assert!(graph.affected_by("s").is_empty(), "不自依赖");
    assert!(graph.constraint_of("s").is_some());
}

#[test]
fn register_ignores_non_refined() {
    let mut graph = TypeDepGraph::new();
    graph.register_refined("x", &MonoType::Int(64));
    assert!(graph.constraint_of("x").is_none());
    assert!(graph.affected_by("x").is_empty());
}

#[test]
fn register_ignores_terminates_measure() {
    // Terminates(m) 是终止测度，不是数据约束
    let measure = refined_of(ConstExpr::Call {
        func: TERMINATES_PREDICATE.into(),
        args: vec![ConstExpr::NamedVar("i".into())],
    });
    let mut graph = TypeDepGraph::new();
    graph.register_refined("m", &measure);
    assert!(graph.constraint_of("m").is_none());
    assert!(graph.affected_by("i").is_empty());
}

#[test]
fn remove_dependant_clears_edges_and_constraint() {
    let refined = refined_of(ConstExpr::NamedVar("n".into()));
    let mut graph = TypeDepGraph::new();
    graph.register_refined("s", &refined);
    assert_eq!(graph.affected_by("n"), vec!["s"]);

    graph.remove_dependant("s");
    assert!(graph.affected_by("n").is_empty());
    assert!(graph.constraint_of("s").is_none());
}

#[test]
fn free_vars_cover_if_and_range() {
    // If/Range 子表达式同样含变量引用（旧实现漏收集）
    let refined = refined_of(ConstExpr::If {
        condition: Box::new(ConstExpr::NamedVar("c".into())),
        then_branch: Box::new(ConstExpr::Range {
            start: Box::new(ConstExpr::NamedVar("a".into())),
            end: Box::new(ConstExpr::Lit(ConstValue::Int(9))),
        }),
        else_branch: Box::new(ConstExpr::Lit(ConstValue::Bool(true))),
    });
    let mut vars = refined_free_vars(&refined);
    vars.sort();
    assert_eq!(vars, vec!["a", "c"]);
}
