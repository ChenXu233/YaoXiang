//! 返回借用来源的首切片回归 — RFC-009 §2.2 / RFC-009a §所有者、返回来源与字段访问路径 / SPEC type-system §12.3。
//!
//! 覆盖自由函数单一 `&Int` 返回值：调用方保存结果后，Move 其来源所有者
//! 必须报带位置的 E2018；无关所有者与最后使用之后的 Move 保持通过。

use crate::frontend::core::lexer::tokenize;
use crate::frontend::core::parser::parse;
use crate::frontend::core::sema::checker::TypeChecker;
use crate::frontend::core::sema::probe::TypeLevelNamespace;
use crate::util::diagnostic::Diagnostic;

const OWNED_POINT: &str = "OwnedPoint: Type = { x: Int, keep: Vec(Int) }\n";

fn check_diagnostics(source: &str) -> Vec<Diagnostic> {
    let tokens = tokenize(source).expect("返回借用探针必须可词法分析");
    let parsed = parse(&tokens);
    assert!(
        !parsed.has_errors,
        "返回借用探针必须可解析: {:?}",
        parsed.errors
    );
    let mut checker = TypeChecker::new("borrow-provenance");
    let result = checker.check_module(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    );
    result.diagnostics
}

#[test]
fn test_returned_borrow_rejects_move_of_source_owner() {
    // Arrange: r derives from parameter b; pb is still live after the call.
    let source = format!(
        "{OWNED_POINT}\n\
         get_owned: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => &b.x\n\
         main: () -> Void = {{\n\
             pa: OwnedPoint = OwnedPoint(1, [1])\n\
             pb: OwnedPoint = OwnedPoint(3, [2])\n\
             r: &Int = get_owned(&pa, &pb)\n\
             moved: OwnedPoint = pb\n\
             value: Int = r\n\
             return\n\
         }}\n\
         main()\n"
    );

    // Act
    let diagnostics = check_diagnostics(&source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E2018" && diagnostic.message.contains("pb")),
        "Move 返回借用来源 pb 时必须报 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_allows_move_of_unrelated_owner() {
    // Arrange: r derives only from b, so moving a does not invalidate it.
    let source = format!(
        "{OWNED_POINT}\n\
         get_owned: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => &b.x\n\
         main: () -> Void = {{\n\
             pa: OwnedPoint = OwnedPoint(1, [1])\n\
             pb: OwnedPoint = OwnedPoint(3, [2])\n\
             r: &Int = get_owned(&pa, &pb)\n\
             moved: OwnedPoint = pa\n\
             value: Int = r\n\
             return\n\
         }}\n\
         main()\n"
    );

    // Act
    let diagnostics = check_diagnostics(&source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code != "E2018"),
        "只从 b 返回的借用不得阻塞无关所有者 pa 的 Move，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_allows_owner_move_after_last_use() {
    // Arrange: r's last read precedes pb's Move, so the loan is dead under NLL.
    let source = format!(
        "{OWNED_POINT}\n\
         get_owned: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => &b.x\n\
         main: () -> Void = {{\n\
             pa: OwnedPoint = OwnedPoint(1, [1])\n\
             pb: OwnedPoint = OwnedPoint(3, [2])\n\
             r: &Int = get_owned(&pa, &pb)\n\
             value: Int = r\n\
             moved: OwnedPoint = pb\n\
             return\n\
         }}\n\
         main()\n"
    );

    // Act
    let diagnostics = check_diagnostics(&source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code != "E2018"),
        "r 最后使用后 Move pb 必须按 NLL 放行，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_unknown_return_origin_reports_unproven() {
    // Arrange: forwarding the borrow through another call cannot be closed by the first slice.
    let source = r#"
Point: Type = { x: Int, y: Int }
identity_borrow: (x: &Int) -> &Int = (x) => x
forward: (a: &Point, b: &Point) -> &Int = (a, b) => identity_borrow(&b.x)
main: () -> Void = { return }
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| { diagnostic.code == "E4023" && diagnostic.span.is_some() }),
        "无法闭合的返回借用来源必须报带位置 E4023，实际: {diagnostics:?}"
    );
}

fn line_of(
    source: &str,
    needle: &str,
) -> usize {
    source
        .lines()
        .position(|line| line.contains(needle))
        .expect("探针源码必须包含定位锚点")
        + 1
}

#[test]
fn test_returned_borrow_path_write_invalidates_source() {
    // Arrange: writing the borrowed field while r is still read later is a conflict.
    let source = r#"Pair: Type = { x: Int, y: Int }
get_pair: (a: &Pair, b: &Pair) -> &Int = (a, b) => &b.x
main: () -> Void = {
    pa: Pair = Pair(1, 2)
    mut pb: Pair = Pair(3, 4)
    r: &Int = get_pair(&pa, &pb)
    pb.x = 30
    value: Int = r
    return
}
main()
"#;
    let write_line = line_of(source, "pb.x = 30");

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E2018"
                && diagnostic
                    .span
                    .is_some_and(|span| span.start.line == write_line)
        }),
        "写入 r 的来源路径 pb.x 必须在 `{write_line}` 行报 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_sibling_field_write_remains_allowed() {
    // Arrange: pb.y is disjoint from r's borrowed path pb.x.
    let source = r#"Pair: Type = { x: Int, y: Int }
get_pair: (a: &Pair, b: &Pair) -> &Int = (a, b) => &b.x
main: () -> Void = {
    pa: Pair = Pair(1, 2)
    mut pb: Pair = Pair(3, 4)
    r: &Int = get_pair(&pa, &pb)
    pb.y = 40
    value: Int = r
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code != "E2018"),
        "与 r 的路径 pb.x 不相交的 pb.y 写入不得误报，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_from_local_owner_reports_conflict() {
    // Arrange: local is not a parameter, so returning its projection necessarily escapes.
    let source = r#"Point: Type = { x: Int, y: Int }
dangling: () -> &Int = () => {
    local: Point = Point(1, 2)
    return &local.x
}
main: () -> Void = { return }
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E2018"
                && diagnostic.message.contains("local")
                && diagnostic.span.is_some()
        }),
        "返回局部 local 的字段借用必须报带位置 E2018，实际: {diagnostics:?}"
    );
}
