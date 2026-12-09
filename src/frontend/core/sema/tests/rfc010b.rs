//! RFC-010b 穷尽性与可达性测试
//!
//! 规范来源：
//! - RFC-010b: docs/src/rfc/accepted/010b-pattern-matching-completeness.md
//!   §穷尽性与可达性
//! - SPEC: docs/src/reference/language-spec/syntax.md §2.8（模式匹配）
//!
//! 覆盖：可驳斥子模式（字面量载荷/字段）不得计入兜底与变体完整覆盖；
//! 或模式臂只要有一个备选可达即可达。

use super::rfc011a::check_source_with_checker;
use crate::frontend::core::sema::types::TypeCheckResult;

fn check_source(source: &str) -> TypeCheckResult {
    check_source_with_checker(source).0
}

fn has_code(
    result: &TypeCheckResult,
    code: &str,
) -> bool {
    result
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.code.as_str() == code)
}

const MAYBE: &str = r#"
    Maybe: (T: Type) -> Type = {
        just: (T) -> Maybe(T),
        nothing: () -> Maybe(T),
    }
"#;

fn with_maybe(body: &str) -> String {
    format!("{MAYBE}\n{body}")
}

#[test]
fn test_rfc010b_record_literal_pattern_not_exhaustive() {
    // Arrange
    let source = r#"
        Point: Type = { x: Int, y: Int }
        main: () -> Void = {
            p = Point(1, 2)
            v = match p {
                Point { x: 0, y: 0 } -> 0,
            }
            return
        }
    "#;

    // Act
    let result = check_source(source);

    // Assert
    assert!(
        has_code(&result, "E1030"),
        "a record pattern with literal fields must not count as a catch-all; expected E1030, got {:?}",
        result.diagnostics
    );
}

#[test]
fn test_rfc010b_union_literal_payload_not_exhaustive() {
    // Arrange
    let source = with_maybe(
        r#"
        main: () -> Void = {
            m = Maybe(Int).just(7)
            v = match m {
                just(5) -> 5,
                nothing() -> 0,
            }
            return
        }
    "#,
    );

    // Act
    let result = check_source(&source);

    // Assert
    let diagnostic = result
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code.as_str() == "E1030")
        .unwrap_or_else(|| panic!("expected E1030, got {:?}", result.diagnostics));
    assert!(
        diagnostic.message.contains("just"),
        "E1030 must name the uncovered variant `just`, got: {}",
        diagnostic.message
    );
}

#[test]
fn test_rfc010b_union_literal_then_general_arm_is_reachable() {
    // Arrange
    let source = with_maybe(
        r#"
        main: () -> Void = {
            m = Maybe(Int).just(7)
            v = match m {
                just(5) -> 5,
                just(n) -> n,
                nothing() -> 0,
            }
            return
        }
    "#,
    );

    // Act
    let result = check_source(&source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "a literal payload must not make the following general arm unreachable; got {:?}",
        result.diagnostics
    );
}

#[test]
fn test_rfc010b_record_literal_then_general_arm_is_reachable() {
    // Arrange
    let source = r#"
        Point: Type = { x: Int, y: Int }
        main: () -> Void = {
            p = Point(1, 2)
            v = match p {
                Point { x: 0, y: 0 } -> 0,
                Point { x, y } -> x + y,
            }
            return
        }
    "#;

    // Act
    let result = check_source(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "a record pattern with literal fields must not make the following binding arm unreachable; got {:?}",
        result.diagnostics
    );
}

#[test]
fn test_rfc010b_tuple_literal_pattern_not_exhaustive() {
    // Arrange
    let source = r#"
        main: () -> Void = {
            t = (1, 2)
            v = match t {
                (0, 0) -> 0,
            }
            return
        }
    "#;

    // Act
    let result = check_source(source);

    // Assert
    assert!(
        has_code(&result, "E1030"),
        "a tuple pattern with literal elements must not count as a catch-all; expected E1030, got {:?}",
        result.diagnostics
    );
}

#[test]
fn test_rfc010b_duplicate_union_literal_pattern_reports_e1031() {
    // Arrange
    let source = with_maybe(
        r#"
        main: () -> Void = {
            m = Maybe(Int).just(5)
            v = match m {
                just(5) -> 5,
                just(5) -> 6,
                nothing() -> 0,
            }
            return
        }
    "#,
    );

    // Act
    let result = check_source(&source);

    // Assert
    assert!(
        has_code(&result, "E1031"),
        "two structurally identical variant arms must still report E1031; got {:?}",
        result.diagnostics
    );
}

#[test]
fn test_rfc010b_or_arm_with_reachable_alternative_not_unreachable() {
    // Arrange
    let source = with_maybe(
        r#"
        main: () -> Void = {
            m = Maybe(Int).just(7)
            v = match m {
                just(n) -> n,
                just(5) | nothing() -> 0,
            }
            return
        }
    "#,
    );

    // Act
    let result = check_source(&source);

    // Assert
    assert!(
        !has_code(&result, "E1031"),
        "an or-pattern arm with one reachable alternative must stay reachable; got {:?}",
        result.diagnostics
    );
    assert!(
        !has_code(&result, "E1030"),
        "just(n) plus nothing() covers every variant; got {:?}",
        result.diagnostics
    );
}

#[test]
fn test_rfc010b_or_arm_all_alternatives_unreachable_reports_e1031() {
    // Arrange
    let source = with_maybe(
        r#"
        main: () -> Void = {
            m = Maybe(Int).just(7)
            v = match m {
                just(n) -> n,
                nothing() -> 0,
                just(5) | nothing() -> 0,
            }
            return
        }
    "#,
    );

    // Act
    let result = check_source(&source);

    // Assert
    assert!(
        has_code(&result, "E1031"),
        "an or-pattern arm whose every alternative is covered must report E1031; got {:?}",
        result.diagnostics
    );
}

#[test]
fn test_rfc010b_record_binding_pattern_still_catch_all() {
    // Arrange
    let source = r#"
        Point: Type = { x: Int, y: Int }
        main: () -> Void = {
            p = Point(1, 2)
            v = match p {
                Point { x, y } -> 0,
                _ -> 1,
            }
            return
        }
    "#;

    // Act
    let result = check_source(source);

    // Assert
    assert!(
        has_code(&result, "E1031"),
        "a record binding pattern still matches every value; the following arm must be unreachable; got {:?}",
        result.diagnostics
    );
}

#[test]
fn test_rfc010b_union_binding_payload_covers_variant() {
    // Arrange
    let source = with_maybe(
        r#"
        main: () -> Void = {
            m = Maybe(Int).just(7)
            v = match m {
                just(n) -> n,
                nothing() -> 0,
            }
            return
        }
    "#,
    );

    // Act
    let result = check_source(&source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "a binding payload must still fully cover its variant; got {:?}",
        result.diagnostics
    );
}
