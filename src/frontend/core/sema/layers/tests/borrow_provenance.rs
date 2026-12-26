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
             value: Bool = r == 3\n\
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
             value: Bool = r == 3\n\
             return\n\
         }}\n\
         main()\n"
    );

    // Act
    let diagnostics = check_diagnostics(&source);

    // Assert
    assert!(
        diagnostics.is_empty(),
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
             value: Bool = r == 3\n\
             moved: OwnedPoint = pb\n\
             return\n\
         }}\n\
         main()\n"
    );

    // Act
    let diagnostics = check_diagnostics(&source);

    // Assert
    assert!(
        diagnostics.is_empty(),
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
    value: Bool = r == 3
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
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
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

#[test]
fn test_returned_borrow_bare_tail_block_invalidates_source() {
    // Arrange: a block-bodied free function returns its bare tail borrow without a `return` keyword.
    let source = format!(
        "{OWNED_POINT}\n\
         get_tail: (p: &OwnedPoint) -> &Int = {{\n\
             &p.x\n\
         }}\n\
         main: () -> Void = {{\n\
             pa: OwnedPoint = OwnedPoint(1, [1])\n\
             pb: OwnedPoint = OwnedPoint(3, [2])\n\
             r: &Int = get_tail(&pb)\n\
             moved: OwnedPoint = pb\n\
             value: Bool = r == 3\n\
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
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pb") })
            && diagnostics
                .iter()
                .all(|diagnostic| diagnostic.code != "E4023"),
        "裸尾 &p.x 必须解析为来源并拒绝 pb 的 Move，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_lambda_tail_block_allows_last_use_move() {
    // Arrange: lambda block tail is valid and follows the same NLL as explicit return.
    let source = format!(
        "{OWNED_POINT}\n\
         get_tail: (p: &OwnedPoint) -> &Int = (p) => {{\n\
             &p.x\n\
         }}\n\
         main: () -> Void = {{\n\
             pa: OwnedPoint = OwnedPoint(1, [1])\n\
             pb: OwnedPoint = OwnedPoint(3, [2])\n\
             r: &Int = get_tail(&pb)\n\
             value: Bool = r == 3\n\
             moved: OwnedPoint = pb\n\
             return\n\
         }}\n\
         main()\n"
    );

    // Act
    let diagnostics = check_diagnostics(&source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "箭头块裸尾 &p.x 在 r 最后使用后应允许 Move pb，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_same_origin_early_returns_invalidate_source() {
    // Arrange: the early branch and final return share parameter p and path .x.
    let source = format!(
        "{OWNED_POINT}\n\
         get_picky: (c: Bool, p: &OwnedPoint) -> &Int = (c, p) => {{\n\
             if c {{\n\
                 return &p.x\n\
             }}\n\
             return &p.x\n\
         }}\n\
         main: () -> Void = {{\n\
             pa: OwnedPoint = OwnedPoint(1, [1])\n\
             pb: OwnedPoint = OwnedPoint(3, [2])\n\
             r: &Int = get_picky(true, &pb)\n\
             moved: OwnedPoint = pb\n\
             value: Bool = r == 3\n\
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
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pb") })
            && diagnostics
                .iter()
                .all(|diagnostic| diagnostic.code != "E4023"),
        "同一来源的两个返回点必须合并为 Param(p)/.x 并拒绝 Move pb，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_same_origin_early_returns_allow_nll_move_after_use() {
    // Arrange: both return paths close to the same p.x, so NLL is unchanged.
    let source = format!(
        "{OWNED_POINT}\n\
         get_picky: (c: Bool, p: &OwnedPoint) -> &Int = (c, p) => {{\n\
             if c {{\n\
                 return &p.x\n\
             }}\n\
             return &p.x\n\
         }}\n\
         main: () -> Void = {{\n\
             pa: OwnedPoint = OwnedPoint(1, [1])\n\
             pb: OwnedPoint = OwnedPoint(3, [2])\n\
             r: &Int = get_picky(false, &pb)\n\
             value: Bool = r == 3\n\
             moved: OwnedPoint = pb\n\
             return\n\
         }}\n\
         main()\n"
    );

    // Act
    let diagnostics = check_diagnostics(&source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "同源早返回不得破坏 r 最后使用后 Move pb 的 NLL，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_same_origin_early_returns_keep_path_write_check() {
    // Arrange: r still derives p.x even though the callee has an early return.
    let source = r#"Pair: Type = { x: Int, y: Int }
get_picky: (c: Bool, p: &Pair) -> &Int = (c, p) => {
    if c {
        return &p.x
    }
    return &p.x
}
main: () -> Void = {
    mut pb: Pair = Pair(3, 4)
    r: &Int = get_picky(true, &pb)
    pb.x = 30
    value: Bool = r == 3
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
        "多返回同源令牌的路径写仍须在 `{write_line}` 行报 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_different_return_parameters_report_unproven() {
    // Arrange: different branch parameters must not be collapsed into one owner.
    let source = r#"Point: Type = { x: Int, y: Int }
choose_param: (c: Bool, a: &Point, b: &Point) -> &Int = (c, a, b) => {
    if c {
        return &a.x
    }
    return &b.x
}
main: () -> Void = {
    pa: Point = Point(1, 2)
    pb: Point = Point(3, 4)
    r: &Int = choose_param(true, &pa, &pb)
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E4023"
                && diagnostic.span.is_some()
                && diagnostic.message.contains("disagree")
        }) && diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code != "E2018"),
        "不同参数返回必须保留为 E4023 而不是任选一个所有者，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_different_return_paths_report_unproven() {
    // Arrange: x and y are disjoint paths in one owner and cannot be joined.
    let source = r#"Point: Type = { x: Int, y: Int }
choose_path: (c: Bool, p: &Point) -> &Int = (c, p) => {
    if c {
        return &p.x
    }
    return &p.y
}
main: () -> Void = {
    mut p: Point = Point(1, 2)
    r: &Int = choose_path(true, &p)
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E4023"
                && diagnostic.span.is_some()
                && diagnostic.message.contains("disagree")
        }) && diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code != "E2018"),
        "同参数不同路径返回必须保留为 E4023，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_partially_unknown_branch_reports_unproven() {
    // Arrange: one branch is a direct projection, the other forwards through a call.
    let source = r#"Point: Type = { x: Int, y: Int }
fallback: (p: &Point) -> &Int = (p) => &p.x
partial: (c: Bool, p: &Point) -> &Int = (c, p) => {
    if c {
        return &p.x
    }
    return fallback(p)
}
main: () -> Void = {
    p: Point = Point(1, 2)
    r: &Int = partial(true, &p)
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E4023"
                && diagnostic.span.is_some()
                && !diagnostic.message.contains("disagree")
        }) && diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code != "E2018"),
        "部分返回来源未知时不得只采信已闭合分支，必须 E4023，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_through_ref_alias_invalidates_true_owner() {
    // Arrange: xp is only a reference alias; the returned borrow still belongs to pb.
    let source = format!(
        "{OWNED_POINT}\n\
         get_owned: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => &b.x\n\
         main: () -> Void = {{\n\
             pa: OwnedPoint = OwnedPoint(1, [1])\n\
             pb: OwnedPoint = OwnedPoint(3, [2])\n\
             xp: &OwnedPoint = &pb\n\
             r: &Int = get_owned(&pa, xp)\n\
             observed: Int = xp.x\n\
             moved: OwnedPoint = pb\n\
             value: Bool = r == 3\n\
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
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pb") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "经引用别名 xp 传入的返回借用必须归底层的 pb 并拒绝其 Move，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_through_ref_alias_keeps_path_write_check() {
    // Arrange: resolving xp through its borrow token must preserve pb.x as the returned path.
    let source = r#"Pair: Type = { x: Int, y: Int }
get_pair: (a: &Pair, b: &Pair) -> &Int = (a, b) => &b.x
main: () -> Void = {
    pa: Pair = Pair(1, 2)
    mut pb: Pair = Pair(3, 4)
    xp: &Pair = &pb
    r: &Int = get_pair(&pa, xp)
    pb.x = 30
    value: Bool = r == 3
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
        }) && diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code != "E4023"),
        "经别名 xp 返回的借用仍须把 pb.x 的写入报在 `{write_line}` 行，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_through_ref_alias_allows_owner_move_after_last_use() {
    // Arrange: both xp and r have their last uses before pb is moved.
    let source = format!(
        "{OWNED_POINT}\n\
         get_owned: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => &b.x\n\
         main: () -> Void = {{\n\
             pa: OwnedPoint = OwnedPoint(1, [1])\n\
             pb: OwnedPoint = OwnedPoint(3, [2])\n\
             xp: &OwnedPoint = &pb\n\
             r: &Int = get_owned(&pa, xp)\n\
             observed: Int = xp.x\n\
             value: Bool = r == 3\n\
             moved: OwnedPoint = pb\n\
             return\n\
         }}\n\
         main()\n"
    );

    // Act
    let diagnostics = check_diagnostics(&source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "别名 xp 与返回借用 r 均最后使用后，Move 真所有者 pb 必须按 NLL 放行，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_unknown_ref_parameter_source_reports_unproven() {
    // Arrange: b is a reference parameter with no owner binding in this frame.
    let source = r#"Pair: Type = { x: Int, y: Int }
get_pair: (a: &Pair, b: &Pair) -> &Int = (a, b) => &b.x
probe: (a: &Pair, b: &Pair) -> Bool = (a, b) => {
    r: &Int = get_pair(a, b)
    return r == 3
}
main: () -> Void = {
    pa: Pair = Pair(1, 2)
    value: Bool = probe(&pa, &pa)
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
            .any(|diagnostic| { diagnostic.code == "E4023" && diagnostic.span.is_some() })
            && diagnostics
                .iter()
                .all(|diagnostic| diagnostic.code != "E2018"),
        "引用形参 b 没有本帧可解析所有者，必须保守报 E4023，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_named_arguments_invalidate_bound_source() {
    // Arrange: b is supplied by name and truthfully remains the key of the returned borrow.
    let source = format!(
        "{OWNED_POINT}\n\
         get_owned: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => &b.x\n\
         main: () -> Void = {{\n\
             pa: OwnedPoint = OwnedPoint(1, [1])\n\
             pb: OwnedPoint = OwnedPoint(3, [2])\n\
             r: &Int = get_owned(a = &pa, b = &pb)\n\
             moved: OwnedPoint = pb\n\
             value: Bool = r == 3\n\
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
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pb") })
            && diagnostics
                .iter()
                .all(|diagnostic| diagnostic.code != "E4023"),
        "具名实参 b=&pb 必须解析到形参 b 并拒绝 pb 的 Move，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_reordered_named_arguments_ignore_unrelated_owner() {
    // Arrange: b is named first; formal index one would wrongly select a=&pa.
    let source = format!(
        "{OWNED_POINT}\n\
         get_owned: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => &b.x\n\
         main: () -> Void = {{\n\
             pa: OwnedPoint = OwnedPoint(1, [1])\n\
             pb: OwnedPoint = OwnedPoint(3, [2])\n\
             r: &Int = get_owned(b = &pb, a = &pa)\n\
             moved: OwnedPoint = pa\n\
             value: Bool = r == 3\n\
             return\n\
         }}\n\
         main()\n"
    );

    // Act
    let diagnostics = check_diagnostics(&source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "乱序具名实参只绑定形参 b=&pb，不得把返回借用误挂到无关 pa，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_reordered_named_arguments_follow_nll() {
    // Arrange: named b=&pb is the real source; after r's last use pb can move.
    let source = format!(
        "{OWNED_POINT}\n\
         get_owned: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => &b.x\n\
         main: () -> Void = {{\n\
             pa: OwnedPoint = OwnedPoint(1, [1])\n\
             pb: OwnedPoint = OwnedPoint(3, [2])\n\
             r: &Int = get_owned(b = &pb, a = &pa)\n\
             value: Bool = r == 3\n\
             moved: OwnedPoint = pb\n\
             return\n\
         }}\n\
         main()\n"
    );

    // Act
    let diagnostics = check_diagnostics(&source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "乱序具名实参绑定 b=&pb 后，r 最后使用后应允许 Move pb，实际: {diagnostics:?}"
    );
}
