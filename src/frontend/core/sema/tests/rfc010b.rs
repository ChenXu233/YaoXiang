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

#[test]
fn test_rfc010b_generic_record_pattern_checks_with_substituted_fields() {
    // Arrange：泛型记录模式（RFC-010b §结构体模式）——`Box { v }` 于 `Box(Int)` 值，
    // 以及嵌套 `Box { v: Box { v } }` 于 `Box(Box(Int))`：字段类型按实参代入后再递归
    let source = r#"
        Box: (T: Type) -> Type = { v: T }

        unbox: (b: Box(Int)) -> Int = {
            match b {
                Box { v } -> v,
            }
        }

        unbox_nested: (b: Box(Box(Int))) -> Int = {
            match b {
                Box { v: Box { v } } -> v,
            }
        }

        main: () -> Void = {
            return
        }
    "#;

    // Act
    let result = check_source(source);

    // Assert：泛型结构体模式通过检查（此前报 E1002 Expected type 'Box'）
    assert!(
        result.diagnostics.is_empty(),
        "generic record patterns should typecheck, got {:?}",
        result.diagnostics
    );
}

#[test]
fn test_rfc010b_record_rest_omits_declared_fields() {
    // Arrange：`Point { x, .. }` 允许省略声明字段（RFC-010b §结构体模式）
    let source = r#"
        Point: Type = { x: Int, y: Int }
        main: () -> Void = {
            p = Point(1, 2)
            v = match p {
                Point { x, .. } -> x,
            }
            return
        }
    "#;

    // Act
    let result = check_source(source);

    // Assert：不再报缺字段（E1034）
    assert!(
        !has_code(&result, "E1034"),
        "rest pattern omits y and must not report E1034, got {:?}",
        result.diagnostics
    );
}

#[test]
fn test_rfc010b_record_without_rest_still_reports_missing_field() {
    // Arrange：无 `..` 时声明字段必须完整覆盖
    let source = r#"
        Point: Type = { x: Int, y: Int }
        main: () -> Void = {
            p = Point(1, 2)
            v = match p {
                Point { x } -> x,
            }
            return
        }
    "#;

    // Act
    let result = check_source(source);

    // Assert：保持 E1034（不放宽既有判据）
    assert!(
        has_code(&result, "E1034"),
        "a record pattern without '..' must fully cover declared fields; expected E1034, got {:?}",
        result.diagnostics
    );
}

#[test]
fn test_rfc010b_record_literal_with_rest_not_exhaustive() {
    // Arrange：`Point { x: 0, .. }` 的字面量字段可驳斥，单臂不构成穷尽
    let source = r#"
        Point: Type = { x: Int, y: Int }
        main: () -> Void = {
            p = Point(1, 2)
            v = match p {
                Point { x: 0, .. } -> 0,
            }
            return
        }
    "#;

    // Act
    let result = check_source(source);

    // Assert：报 E1030
    assert!(
        has_code(&result, "E1030"),
        "a rest pattern with a literal field is refutable; expected E1030, got {:?}",
        result.diagnostics
    );
}

#[test]
fn test_rfc010b_record_rest_binding_arm_is_exhaustive() {
    // Arrange：`Point { x, .. }` 的字段子模式全是绑定 → 不可驳斥，单臂穷尽
    let source = r#"
        Point: Type = { x: Int, y: Int }
        main: () -> Void = {
            p = Point(1, 2)
            v = match p {
                Point { x, .. } -> x,
            }
            return
        }
    "#;

    // Act
    let result = check_source(source);

    // Assert：不报 E1030（省略字段不改变兜底判定）
    assert!(
        !has_code(&result, "E1030"),
        "Point {{ x, .. }} is irrefutable and must not report E1030, got {:?}",
        result.diagnostics
    );
}

#[test]
fn test_rfc010b_record_rest_duplicate_field_reports_e1032() {
    // Arrange：同一字段在 `..` 之前重复出现
    let source = r#"
        Point: Type = { x: Int, y: Int }
        main: () -> Void = {
            p = Point(1, 2)
            v = match p {
                Point { x, x, .. } -> x,
            }
            return
        }
    "#;

    // Act
    let result = check_source(source);

    // Assert：仍报 E1032（与既有口径一致）
    assert!(
        has_code(&result, "E1032"),
        "a repeated field must still report E1032, got {:?}",
        result.diagnostics
    );
}

#[test]
fn test_rfc010b_record_rest_flag_keeps_identical_field_shapes_distinct() {
    // Arrange：两臂字段形状相同、仅 `..` 标志不同——保守判重不把它们算作重复
    let source = r#"
        Point: Type = { x: Int, y: Int }
        main: () -> Void = {
            p = Point(1, 2)
            v = match p {
                Point { x: 0, y: 0, .. } -> 0,
                Point { x: 0, y: 0 } -> 1,
                _ -> 2,
            }
            return
        }
    "#;

    // Act
    let result = check_source(source);

    // Assert：E1031 只在 rest 标志相同且字段形状相同时才成立
    assert!(
        !has_code(&result, "E1031"),
        "a rest and a non-rest arm with the same field shape must not be treated as duplicates, got {:?}",
        result.diagnostics
    );
}

#[test]
fn test_rfc010b_record_identical_rest_shape_reports_e1031() {
    // Arrange：两臂字段形状与 `..` 标志都相同——重复臂
    let source = r#"
        Point: Type = { x: Int, y: Int }
        main: () -> Void = {
            p = Point(1, 2)
            v = match p {
                Point { x: 0, y: 0, .. } -> 0,
                Point { x: 0, y: 0, .. } -> 1,
                _ -> 2,
            }
            return
        }
    "#;

    // Act
    let result = check_source(source);

    // Assert：结构相同（含 rest 标志）的第二臂不可达 E1031
    assert!(
        has_code(&result, "E1031"),
        "two structurally identical rest arms must report E1031, got {:?}",
        result.diagnostics
    );
}
