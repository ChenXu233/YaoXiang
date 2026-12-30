//! `mod.rs` 的单元测试（自源文件中 `mod tests` 迁出）

use super::*;
use crate::ast::{BinOp as AB, Expr};
use crate::util::span::Span;

fn test_span() -> Span {
    Span::default()
}

fn var(name: &str) -> Expr {
    Expr::Var(name.into(), test_span())
}

fn int(n: i128) -> Expr {
    Expr::Lit(Literal::Int(n), test_span())
}

fn range(
    left: Expr,
    right: Expr,
) -> Expr {
    Expr::BinOp {
        op: AB::Range,
        left: Box::new(left),
        right: Box::new(right),
        span: test_span(),
    }
}

fn in_expr(
    elem: Expr,
    container: Expr,
) -> Expr {
    Expr::In {
        elem: Box::new(elem),
        container: Box::new(container),
        span: test_span(),
    }
}

#[test]
fn in_range_literal_recognized_as_bounds() {
    // x in 1..10 → 界合取（x >= 1 && x < 10）
    let e = in_expr(var("x"), range(int(1), int(10)));
    let ce = convert_expr_to_const_expr(&e);
    assert!(ce.is_some(), "range literal in-proposition must convert");
    let s = format!("{}", ce.unwrap());
    assert!(s.contains(">=") && s.contains("<"), "bounds missing: {s}");
}

#[test]
fn in_range_step_recognized_with_alignment() {
    // x in 0..10..2 → 界合取 + 对齐 (x - 0) % 2 == 0
    let e = in_expr(var("x"), range(range(int(0), int(10)), int(2)));
    let ce = convert_expr_to_const_expr(&e);
    assert!(ce.is_some(), "step form must convert");
    let s = format!("{}", ce.unwrap());
    assert!(
        s.contains("mod") || s.contains("%"),
        "alignment missing: {s}"
    );
}

#[test]
fn in_non_range_container_not_converted() {
    // 变量容器需类型信息判定 Range，语法层不猜 → None（守卫降级，不中断）
    let e = in_expr(var("x"), var("ys"));
    assert!(convert_expr_to_const_expr(&e).is_none());
}

// ── C3 P2：项的自由名替换（substitution ≠ evaluation）──────────────────

/// 值代入：`N-1` 在 `N → Literal{5}` 下变成 `5-1`，**不求值**（仍是一棵 BinOp）。
#[test]
fn test_substitute_term_names_replaces_literal_mapped_names() {
    // Arrange
    use crate::frontend::core::types::const_data::{
        BinOp as CBinOp, ConstExpr as CE, ConstValue as CV,
    };
    let term = CE::BinOp {
        op: CBinOp::Sub,
        left: Box::new(CE::NamedVar("N".into())),
        right: Box::new(CE::Lit(CV::Int(1))),
    };
    let subst = std::collections::HashMap::from([(
        "N".to_string(),
        crate::frontend::core::types::mono::MonoType::Literal {
            name: "5".to_string(),
            base_type: Box::new(crate::frontend::core::types::mono::MonoType::Int(64)),
            value: CV::Int(5),
        },
    )]);

    // Act
    let substituted = substitute_term_names(&term, &subst);

    // Assert：仍是表达式树（代入不是求值），且不再有自由名
    assert!(
        !matches!(substituted, CE::Lit(_)),
        "代入不是求值：结果必须仍是表达式树，不得直接折成字面量"
    );
    let names = const_expr_free_names(&substituted);
    assert!(
        names.is_empty(),
        "代入后不得再有自由名（N 已被换成字面量）；实际: {names:?}"
    );
}

/// 映射目标不是字面量（容器参数仍是 TypeRef/符号名）⇒ **原样保留**该名字。
#[test]
fn test_substitute_term_names_keeps_unmapped_names() {
    // Arrange
    use crate::frontend::core::types::const_data::ConstExpr as CE;
    let term = CE::NamedVar("M".into());
    let subst = std::collections::HashMap::from([(
        "N".to_string(),
        crate::frontend::core::types::mono::MonoType::Int(64),
    )]);

    // Act
    let substituted = substitute_term_names(&term, &subst);

    // Assert
    assert_eq!(
        const_expr_free_names(&substituted),
        vec!["M".to_string()],
        "未映射的名字必须原样保留（留给 normalize 判是否已闭）"
    );
}

/// 改名（C3 P3 的钉住消去）：`k → N`，名字换成名字，不引入值。
#[test]
fn test_rename_term_names_swaps_names_only() {
    // Arrange
    use crate::frontend::core::types::const_data::{
        BinOp as CBinOp, ConstExpr as CE, ConstValue as CV,
    };
    let term = CE::BinOp {
        op: CBinOp::Sub,
        left: Box::new(CE::NamedVar("k".into())),
        right: Box::new(CE::Lit(CV::Int(1))),
    };
    let renames = std::collections::HashMap::from([("k".to_string(), "N".to_string())]);

    // Act
    let renamed = rename_term_names(&term, &renames);

    // Assert
    assert_eq!(
        const_expr_free_names(&renamed),
        vec!["N".to_string()],
        "钉住消去只换名：k 换成 binder 名 N"
    );
}
