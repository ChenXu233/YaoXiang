//! 核心项表示测试 — RFC-011c §5.1
//!
//! 判据来源：§5.1（项、上下文、de Bruijn 作用域）。

use crate::middle::dep_core::term::{Binder, Term};

#[test]
fn test_shift_keeps_bound_variables_unchanged() {
    // Arrange：λ(x : Nat). #0 的 #0 是绑定变量
    let term = Term::lam(Binder::named("x"), Term::constant("Nat"), Term::var(0));

    // Act
    let shifted = term.shift(0, 3);

    // Assert
    assert_eq!(shifted, term, "绑定变量不应被上移");
}

#[test]
fn test_shift_lifts_free_variables_under_binder() {
    // Arrange：λ(x : Nat). #1 的 #1 指向外层自由变量
    let term = Term::lam(Binder::named("x"), Term::constant("Nat"), Term::var(1));

    // Act
    let shifted = term.shift(0, 2);

    // Assert
    assert_eq!(
        shifted,
        Term::lam(Binder::named("x"), Term::constant("Nat"), Term::var(3)),
        "外层自由变量应上移 2 层"
    );
}

#[test]
fn test_subst_top_replaces_innermost_binding() {
    // Arrange：作用域 [外层, x] 里的 #0 #1（#0 是 x）
    let body = Term::app(Term::var(0), Term::var(1));

    // Act
    let substituted = Term::subst_top(&body, &Term::constant("Nat.zero"));

    // Assert
    assert_eq!(
        substituted,
        Term::app(Term::constant("Nat.zero"), Term::var(0)),
        "#0 应替换为实参，外层变量应下移一层"
    );
}

#[test]
fn test_instantiate_replaces_telescope_in_order() {
    // Arrange：望远镜 [x0, x1] 里的 #1 #0
    let body = Term::app(Term::var(1), Term::var(0));

    // Act
    let instantiated = Term::instantiate(&body, &[Term::constant("a"), Term::constant("b")]);

    // Assert
    assert_eq!(
        instantiated,
        Term::app(Term::constant("a"), Term::constant("b")),
        "实参顺序应为望远镜顺序（最外层在前）"
    );
}

#[test]
fn test_free_variables_ignore_bound_ones() {
    // Arrange：λ(x : Nat). (#0 #1)
    let term = Term::lam(
        Binder::named("x"),
        Term::constant("Nat"),
        Term::app(Term::var(0), Term::var(1)),
    );

    // Act
    let variables = term.free_variables();

    // Assert
    assert_eq!(variables, vec![0], "只有 #1 是自由的（相对外层记为 0）");
}
