//! 前导声明测试 — RFC-011c §4.4、§4.6、§5.1
//!
//! 前导是 TCB-1 的登记面：每条声明都要过内核校验，用途读数要与登记一致。

use crate::middle::dep_core::check::Kernel;
use crate::middle::dep_core::context::Context;
use crate::middle::dep_core::prelude::{core_prelude, int_type, nat_term, nat_type_term};
use crate::middle::dep_core::term::{Space, Term};

#[test]
fn test_prelude_declarations_pass_kernel_validation() {
    // Arrange
    let signature = core_prelude().expect("前导声明应可构建");

    // Act
    let kernel = Kernel::new(&signature);

    // Assert
    assert!(
        kernel.is_ok(),
        "前导全部声明应通过内核校验：{:?}",
        kernel.err()
    );
}

#[test]
fn test_prelude_reports_expected_spaces() {
    // Arrange
    let signature = core_prelude().expect("前导声明应可构建");
    let kernel = Kernel::new(&signature).expect("前导应通过内核校验");
    let empty = Context::new();

    // Act
    let nat_space = kernel
        .space_of(&empty, &nat_type_term())
        .expect("Nat 的读数应可算");
    let int_space = kernel
        .space_of(&empty, &int_type(64))
        .expect("Int(64) 的读数应可算");
    let eq_space = kernel
        .space_of(
            &empty,
            &Term::apps(
                Term::constant("Eq"),
                vec![nat_type_term(), nat_term(0), nat_term(0)],
            ),
        )
        .expect("Eq(Nat, 0, 0) 的读数应可算");

    // Assert
    assert_eq!(nat_space, Some(Space::Data), "Nat 是数据族");
    assert_eq!(int_space, Some(Space::Data), "Int(64) 的居民是数据");
    assert_eq!(eq_space, Some(Space::Proof), "Eq 的居民是证明");
}
