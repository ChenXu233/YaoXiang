//! 返回借用来源的首切片回归 — RFC-009 §2.2 / RFC-009a §所有者、返回来源与字段访问路径 / SPEC type-system §12.3。
//!
//! 覆盖自由函数单一 `&Int` 返回值：调用方保存结果后，Move 其来源所有者
//! 必须报带位置的 E2018；无关所有者与最后使用之后的 Move 保持通过。

use crate::frontend::core::lexer::tokenize;
use crate::frontend::core::parser::{parse, parse_with_probe};
use crate::frontend::core::sema::checker::TypeChecker;
use crate::frontend::core::sema::probe::{SemanticProbe, TypeLevelNamespace};
use crate::frontend::module::orchestrator;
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

/// 两文件真实路径：库文件走 `extract_module_info` 导出→注册表→入口 use/import。
const CROSS_MODULE_LIB: &str = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
Pair: Type = { x: Int, y: Int }
get: (p: &OwnedPoint) -> &Int = (p) => &p.x
get_pair: (p: &Pair) -> &Int = (p) => &p.x
get_second: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => &b.x
forward: (p: &OwnedPoint) -> &Int = (p) => get(p)
make_owned: (x: Int) -> OwnedPoint = (x) => OwnedPoint(x, [x])
recursive_ref: (p: &OwnedPoint) -> &Int = (p) => recursive_ref(p)
"#;

fn check_cross_module_diagnostics(entry_source: &str) -> Vec<Diagnostic> {
    let lib_tokens = tokenize(CROSS_MODULE_LIB).expect("跨模块库探针必须可词法分析");
    let lib_parsed = parse_with_probe(&lib_tokens, &SemanticProbe);
    assert!(
        !lib_parsed.has_errors,
        "跨模块库探针必须可解析: {:?}",
        lib_parsed.errors
    );
    let lib_info = orchestrator::extract_module_info(
        "lib",
        &lib_parsed.module,
        &TypeLevelNamespace::scan_one(&lib_parsed.module),
    );
    let entry_tokens = tokenize(entry_source).expect("跨模块入口探针必须可词法分析");
    let entry_parsed = parse_with_probe(&entry_tokens, &SemanticProbe);
    assert!(
        !entry_parsed.has_errors,
        "跨模块入口探针必须可解析: {:?}",
        entry_parsed.errors
    );
    let mut checker = TypeChecker::new("entry");
    checker.env().module_registry.register(lib_info);
    let result = checker.check_module(
        &entry_parsed.module,
        &TypeLevelNamespace::scan_one(&entry_parsed.module),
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
fn test_returned_borrow_cross_module_direct_import_rejects_owner_move() {
    // Arrange: lib exports get's summary; entry imports only the function and type.
    let source = r#"use lib.{OwnedPoint, get}
main: () -> Void = {
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = get(&pb)
    moved: OwnedPoint = pb
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_module_diagnostics(source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pb") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "导入 get 后返回借用必须触发源所有者 Move 的 E2018(pb)，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_direct_import_allows_unrelated_owner_move() {
    // Arrange: imported get derives only from pb; pa is not part of the call.
    let source = r#"use lib.{OwnedPoint, get}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = get(&pb)
    moved: OwnedPoint = pa
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_module_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "跨模块 get 只绑定 pb，无关 pa 的 Move 应零诊断，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_direct_import_allows_nll_move_after_use() {
    // Arrange: imported result's last use precedes moving the actual owner pb.
    let source = r#"use lib.{OwnedPoint, get}
main: () -> Void = {
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = get(&pb)
    value: Bool = r == 3
    moved: OwnedPoint = pb
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_module_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "跨模块结果最后使用后 Move pb 应按 NLL 零诊断，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_path_write_invalidates() {
    // Arrange: exported Pair/get_pair summary preserves the .x access path across files.
    let source = r#"use lib.{Pair, get_pair}
main: () -> Void = {
    mut pb: Pair = Pair(3, 4)
    r: &Int = get_pair(&pb)
    pb.x = 30
    value: Bool = r == 3
    return
}
main()
"#;
    let write_line = line_of(source, "pb.x = 30");

    // Act
    let diagnostics = check_cross_module_diagnostics(source);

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
        "跨模块 get_pair 的返回路径 pb.x 写入应在 `{write_line}` 行报 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_sibling_path_write_allowed() {
    // Arrange: pb.y is disjoint from imported get_pair's .x provenance path.
    let source = r#"use lib.{Pair, get_pair}
main: () -> Void = {
    mut pb: Pair = Pair(3, 4)
    r: &Int = get_pair(&pb)
    pb.y = 40
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_module_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "跨模块返回路径为 .x 时，兄弟 .y 写应零诊断，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_inline_alias_rejects_owner_move() {
    // Arrange: import get under inline alias fetch; summary follows binding name, not spelling.
    let source = r#"use lib.{OwnedPoint, get as fetch}
main: () -> Void = {
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = fetch(&pb)
    moved: OwnedPoint = pb
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_module_diagnostics(source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pb") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "导入别名 fetch 调用必须继承 get 的来源摘要并报 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_qualified_alias_rejects_owner_move() {
    // Arrange: module alias l qualifier resolves l.get/l.make_owned; constructors avoid type import.
    let source = r#"use lib as l
main: () -> Void = {
    pb = l.make_owned(3)
    r: &Int = l.get(&pb)
    moved = pb
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_module_diagnostics(source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pb") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "限定别名 l.get 必须继承导出摘要并拒绝 Move pb，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_named_argument_rejects_owner_move() {
    // Arrange: imported get is called with formal p named; summary still maps to pb.
    let source = r#"use lib.{OwnedPoint, get}
main: () -> Void = {
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = get(p = &pb)
    moved: OwnedPoint = pb
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_module_diagnostics(source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pb") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "导入函数具名实参 p=&pb 必须映射真所有者并报 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_reordered_named_arguments_select_bound_source() {
    // Arrange: get_second's formal b is supplied first by name from caller pb.
    let source = r#"use lib.{OwnedPoint, get_second}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = get_second(b = &pb, a = &pa)
    moved: OwnedPoint = pb
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_module_diagnostics(source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pb") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "跨模块具名乱序 get_second(b=&pb,a=&pa) 必须归实参 pb，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_reordered_named_allows_unrelated_move() {
    // Arrange: only pb (formal b) is the returned source, so moving pa is unrelated.
    let source = r#"use lib.{OwnedPoint, get_second}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = get_second(b = &pb, a = &pa)
    moved: OwnedPoint = pa
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_module_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "具名乱序绑定 b=&pb 后 return 来源不含 pa，Move pa 应零诊断，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_call_alias_resolves_true_owner() {
    // Arrange: xp is an entry-frame reference alias to pb passed to imported get.
    let source = r#"use lib.{OwnedPoint, get}
main: () -> Void = {
    pb: OwnedPoint = OwnedPoint(3, [2])
    xp: &OwnedPoint = &pb
    r: &Int = get(xp)
    moved: OwnedPoint = pb
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_module_diagnostics(source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pb") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "入口别名 xp 传给导入 get 后必须归底层 pb 并报 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_library_forwarding_chain_exported() {
    // Arrange: library forward(p)=>get(p) must be closed by library fixed point before export.
    let source = r#"use lib.{OwnedPoint, forward}
main: () -> Void = {
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = forward(&pb)
    moved: OwnedPoint = pb
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_module_diagnostics(source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pb") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "库内 forward→get 固定点摘要应随 forward 导出并跨文件拒绝 Move pb，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_unproven_import_reports_e4023() {
    // Arrange: library recursive_ref has no finite summary and must not degrade to silent allow.
    let source = r#"use lib.{OwnedPoint, recursive_ref}
main: () -> Void = {
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = recursive_ref(&pb)
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_module_diagnostics(source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| { diagnostic.code == "E4023" && diagnostic.span.is_some() })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "导入递归/Unproven 返回借用 callee 必须在调用点报 E4023，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_unaliased_qualified_rejects_owner_move() {
    // Arrange: `use lib` exposes namespace prefix lib; call is written lib.get(&pb).
    let source = r#"use lib
main: () -> Void = {
    pb = lib.make_owned(3)
    r: &Int = lib.get(&pb)
    moved = pb
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_module_diagnostics(source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pb") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "无限定别名 lib.get 必须继承导出摘要并拒绝 Move pb，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_inline_alias_allows_unrelated_owner_move() {
    // Arrange: fetch is bound to lib.get(p); the returned borrow only covers pb, not pa.
    let source = r#"use lib.{OwnedPoint, get as fetch}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = fetch(&pb)
    moved: OwnedPoint = pa
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_module_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "导入别名 fetch 只由 pb 派生，无关 pa 的 Move 应零诊断，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_qualified_alias_allows_unrelated_owner_move() {
    // Arrange: l.get(&pb) binds pb; pa is an independently constructed unrelated owner.
    let source = r#"use lib as l
main: () -> Void = {
    pa = l.make_owned(1)
    pb = l.make_owned(3)
    r: &Int = l.get(&pb)
    moved = pa
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_module_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "限定别名 l.get 只由 pb 派生，无关 pa 的 Move 应零诊断，实际: {diagnostics:?}"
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
    // Arrange: pick is a higher-order parameter, so its body is not a statically known free-function summary.
    let source = r#"
Point: Type = { x: Int, y: Int }
forward: (a: &Point, b: &Point, pick: (x: &Point) -> &Int) -> &Int = (a, b, pick) => pick(b)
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
    // Arrange: one branch is a direct projection; the other invokes an unknown function-valued parameter.
    let source = r#"Point: Type = { x: Int, y: Int }
partial: (c: Bool, p: &Point, pick: (x: &Point) -> &Int) -> &Int = (c, p, pick) => {
    if c {
        return &p.x
    }
    return pick(p)
}
main: () -> Void = { return }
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

#[test]
fn test_returned_borrow_forwarded_call_rejects_move_of_bound_source() {
    // Arrange: forward returns get's borrowing of its second parameter b.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
get: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => &b.x
forward: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => get(a, b)
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = forward(&pa, &pb)
    moved: OwnedPoint = pb
    value: Bool = r == 3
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
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pb") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "forward(a,b) 必须把 get 的返回来源替换为 forward 的 Param(b)/.x，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_forwarded_call_allows_move_of_unrelated_owner() {
    // Arrange: composition maps the result only to b, so moving a is unrelated.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
get: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => &b.x
forward: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => get(a, b)
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = forward(&pa, &pb)
    moved: OwnedPoint = pa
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
        "组合后的返回来源只属于形参 b，无关 pa 的 Move 必须允许，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_forwarded_call_keeps_path_write_check() {
    // Arrange: forward preserves the .x access path appended by get.
    let source = r#"Pair: Type = { x: Int, y: Int }
get: (a: &Pair, b: &Pair) -> &Int = (a, b) => &b.x
forward: (a: &Pair, b: &Pair) -> &Int = (a, b) => get(a, b)
main: () -> Void = {
    pa: Pair = Pair(1, 2)
    mut pb: Pair = Pair(3, 4)
    r: &Int = forward(&pa, &pb)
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
        "转发返回借用的路径写仍须在 `{write_line}` 行报 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_forwarded_call_allows_owner_move_after_last_use() {
    // Arrange: the result's last use precedes moving the underlying owner b.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
get: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => &b.x
forward: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => get(a, b)
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = forward(&pa, &pb)
    value: Bool = r == 3
    moved: OwnedPoint = pb
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "组合来源 r 最后使用后，Move 真所有者 pb 必须按 NLL 允许，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_forwarded_call_maps_swapped_arguments_by_position() {
    // Arrange: get(b, a) returns from get's formal b, which receives caller argument a.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
get: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => &b.x
swap_forward: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => get(b, a)
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = swap_forward(&pa, &pb)
    moved: OwnedPoint = pa
    value: Bool = r == 3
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
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pa") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "swap_forward 的结果应归实参交换后的 Param(a)/.x，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_forwarded_call_swapped_ignores_unrelated_owner() {
    // Arrange: swap_forward derives only from caller argument a, not b.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
get: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => &b.x
swap_forward: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => get(b, a)
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = swap_forward(&pa, &pb)
    moved: OwnedPoint = pb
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
        "实参交换后来源只属于 pa，无关 pb 的 Move 必须允许，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_forwarded_named_call_maps_reordered_arguments() {
    // Arrange: get's formal b is fed by caller a under named-argument spelling.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
get: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => &b.x
named_forward: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => get(b = a, a = b)
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = named_forward(&pa, &pb)
    moved: OwnedPoint = pa
    value: Bool = r == 3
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
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pa") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "具名转发 get(b=a, a=b) 的返回必须归调用者 a，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_forwarding_chain_resolves_before_definition() {
    // Arrange: reverse definition order requires fixed-point composition across two forwarding calls.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
outer: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => middle(a, b)
middle: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => get(a, b)
get: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => &b.x
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = outer(&pa, &pb)
    moved: OwnedPoint = pb
    value: Bool = r == 3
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
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pb") })
            && diagnostics
                .iter()
                .all(|diagnostic| diagnostic.code != "E4023"),
        "逆序定义的两级转发必须组合到最终 Param(b)/.x 并拒绝 Move pb，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_recursive_forwarding_reports_unproven() {
    // Arrange: a self-call has no finite acyclic summary to substitute.
    let source = r#"Pair: Type = { x: Int, y: Int }
recursive_forward: (a: &Pair, b: &Pair) -> &Int = (a, b) => recursive_forward(a, b)
main: () -> Void = { return }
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
        "递归转发的返回来源必须保守报 E4023，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_statement_if_condition_different_source_reports_unproven() {
    // Arrange: the condition can return q.x before the branches return p.x; both origins must join.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
stmt_choose: (p: &OwnedPoint, q: &OwnedPoint) -> &Int = (p, q) => {
    if { return &q.x; true } {
        return &p.x
    } else {
        return &p.x
    }
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = stmt_choose(&pa, &pb)
    moved: OwnedPoint = pb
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
            diagnostic.code == "E4023" && diagnostic.message.contains("disagree")
        }) && diagnostics.iter().all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "语句 if 条件返回 q.x 与分支 p.x 异源必须 E4023，不得误判为 p 或漏报，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_expression_if_condition_different_source_reports_unproven() {
    // Arrange: expression-position if lives under arrow return and its condition may also return q.x.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
expr_choose: (p: &OwnedPoint, q: &OwnedPoint) -> &Int = (p, q) => if { return &q.x; true } { &p.x } else { &p.x }
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = expr_choose(&pa, &pb)
    moved: OwnedPoint = pb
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
            diagnostic.code == "E4023" && diagnostic.message.contains("disagree")
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "表达式 if 条件返回 q.x 与分支 p.x 异源必须 E4023，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_statement_if_condition_same_source_invalidates_owner() {
    // Arrange: condition and both branches all return p.x, so composition is uniquely Param(p)/.x.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
stmt_same: (p: &OwnedPoint, q: &OwnedPoint) -> &Int = (p, q) => {
    if { return &p.x; true } {
        return &p.x
    } else {
        return &p.x
    }
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = stmt_same(&pa, &pb)
    moved: OwnedPoint = pa
    value: Bool = r == 3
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
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pa") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "语句 if 条件与分支同源 p.x 必须拒绝 Move pa 且保留 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_expression_if_condition_same_source_invalidates_owner() {
    // Arrange: expression if condition and both branch values all derive from p.x.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
expr_same: (p: &OwnedPoint, q: &OwnedPoint) -> &Int = (p, q) => if { return &p.x; true } { &p.x } else { &p.x }
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = expr_same(&pa, &pb)
    moved: OwnedPoint = pa
    value: Bool = r == 3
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
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pa") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "表达式 if 条件与分支同源 p.x 必须保留 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_normal_condition_expression_preserves_nll() {
    // Arrange: an ordinary Bool condition has no early exits and expression-if branches share p.x.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
normal_expr: (pick: Bool, p: &OwnedPoint, q: &OwnedPoint) -> &Int = (pick, p, q) => if pick { &p.x } else { &p.x }
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = normal_expr(false, &pa, &pb)
    value: Bool = r == 3
    moved: OwnedPoint = pa
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "普通 Bool 条件不得误拒；同源表达式分支在 r 最后使用后应允许 Move pa，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_else_if_condition_return_joins_origins() {
    // Arrange: the second condition may return q.x while every branch value returns p.x.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
elif_choose: (flag: Bool, p: &OwnedPoint, q: &OwnedPoint) -> &Int = (flag, p, q) => {
    if flag {
        return &p.x
    } else if { return &q.x; true } {
        return &p.x
    } else {
        return &p.x
    }
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = elif_choose(false, &pa, &pb)
    moved: OwnedPoint = pb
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
            diagnostic.code == "E4023" && diagnostic.message.contains("disagree")
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "else-if 条件返回 q.x 与分支 p.x 异源必须 E4023，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_match_same_origin_rejects_owner_move() {
    // Arrange: both Bool literal arms return the same parameter path p.x.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
choose_match: (flag: Bool, p: &OwnedPoint) -> &Int = (flag, p) => match flag {
    true -> &p.x,
    false -> &p.x
}
main: () -> Void = {
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = choose_match(true, &pb)
    moved: OwnedPoint = pb
    value: Bool = r == 3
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
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pb") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "Bool 两 arm 同源 p.x 必须合并并拒绝 Move pb，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_match_literal_wildcard_same_origin_invalidates() {
    // Arrange: Int literal arm plus unguarded wildcard both return p.x.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
choose_level: (level: Int, p: &OwnedPoint) -> &Int = (level, p) => match level {
    0 -> &p.x,
    _ -> &p.x
}
main: () -> Void = {
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = choose_level(0, &pb)
    moved: OwnedPoint = pb
    value: Bool = r == 3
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
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pb") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "Int 字面量/通配 arm 同源 p.x 必须拒绝 Move pb，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_match_same_origin_keeps_path_write_check() {
    // Arrange: the merged match result still carries the .x access path.
    let source = r#"Pair: Type = { x: Int, y: Int }
match_ref: (flag: Bool, p: &Pair) -> &Int = (flag, p) => match flag {
    true -> &p.x,
    false -> &p.x
}
main: () -> Void = {
    mut pb: Pair = Pair(3, 4)
    r: &Int = match_ref(true, &pb)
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
        "match 合并结果的路径写仍须在 `{write_line}` 行报 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_match_same_origin_allows_owner_move_after_last_use() {
    // Arrange: the merged result's last use precedes moving p; NLL must be unchanged.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
choose_match: (flag: Bool, p: &OwnedPoint) -> &Int = (flag, p) => match flag {
    true -> &p.x,
    false -> &p.x
}
main: () -> Void = {
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = choose_match(false, &pb)
    value: Bool = r == 3
    moved: OwnedPoint = pb
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "match 合并来源 r 最后使用后应允许 Move pb，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_match_arm_explicit_return_same_origin_invalidates() {
    // Arrange: one arm exits the function explicitly, the other yields the same p.x as tail value.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
returning_match: (flag: Bool, p: &OwnedPoint) -> &Int = (flag, p) => match flag {
    true -> { return &p.x },
    false -> &p.x
}
main: () -> Void = {
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = returning_match(true, &pb)
    moved: OwnedPoint = pb
    value: Bool = r == 3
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
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pb") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "arm 内显式 return &p.x 与另一 arm 裸尾 &p.x 同源必须 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_match_different_arm_owners_report_unproven() {
    // Arrange: two arms derive from different parameters and cannot select one owner.
    let source = r#"Pair: Type = { x: Int, y: Int }
match_owner: (flag: Bool, a: &Pair, b: &Pair) -> &Int = (flag, a, b) => match flag {
    true -> &a.x,
    false -> &b.x
}
main: () -> Void = {
    pa: Pair = Pair(1, 2)
    pb: Pair = Pair(3, 4)
    r: &Int = match_owner(true, &pa, &pb)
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
            diagnostic.code == "E4023" && diagnostic.message.contains("disagree")
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "match 不同 arm 所有者必须 E4023(disagree)，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_match_different_arm_paths_report_unproven() {
    // Arrange: same owner parameter but arms borrow disjoint fields x and y.
    let source = r#"Pair: Type = { x: Int, y: Int }
match_path: (flag: Bool, p: &Pair) -> &Int = (flag, p) => match flag {
    true -> &p.x,
    false -> &p.y
}
main: () -> Void = {
    mut p: Pair = Pair(1, 2)
    r: &Int = match_path(true, &p)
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
            diagnostic.code == "E4023" && diagnostic.message.contains("disagree")
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "match 不同 arm 字段路径必须 E4023(disagree)，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_match_partially_unknown_arm_reports_unproven() {
    // Arrange: one arm is direct p.x, the other calls an unknown function-valued parameter.
    let source = r#"Pair: Type = { x: Int, y: Int }
partial_match: (flag: Bool, p: &Pair, pick: (v: &Int) -> &Int) -> &Int = (flag, p, pick) => match flag {
    true -> &p.x,
    false -> pick(&p.x)
}
main: () -> Void = { return }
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
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "部分 arm 来源未知时不得只信已知 arm，必须 E4023，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_match_guard_early_return_different_source_reports_unproven() {
    // Arrange: evaluating a guard condition may return q.x before the arms return p.x.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
guard_choose: (n: Int, p: &OwnedPoint, q: &OwnedPoint) -> &Int = (n, p, q) => match n {
    0 if { return &q.x; true } -> &p.x,
    _ -> &p.x
}
main: () -> Void = { return }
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
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "guard 条件提前返回 q.x 与 arm p.x 异源必须保守 E4023，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_match_normal_guard_same_origin_invalidates() {
    // Arrange: a pure Bool guard has no early exit; both potential arm results are p.x.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
guard_same: (n: Int, p: &OwnedPoint) -> &Int = (n, p) => match n {
    0 if n > 0 -> &p.x,
    _ -> &p.x
}
main: () -> Void = {
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = guard_same(0, &pb)
    moved: OwnedPoint = pb
    value: Bool = r == 3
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
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pb") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "正常 Bool guard 无提前退出时同源 p.x 应可证明并拒绝 Move pb，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_match_scrutinee_early_return_different_source_reports_unproven() {
    // Arrange: evaluating match scrutinee may return q.x, while both arms return p.x.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
scrutinee_choose: (p: &OwnedPoint, q: &OwnedPoint) -> &Int = (p, q) => match { return &q.x; true } {
    true -> &p.x,
    false -> &p.x
}
main: () -> Void = { return }
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E4023" && diagnostic.message.contains("disagree")
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "scrutinee 提前返回 q.x 与 arm p.x 异源必须 E4023(disagree)，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_short_circuit_or_dead_local_exit_ignored() {
    // Arrange: true or RHS is never evaluated, so its local return cannot escape.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
dead_or_local: (p: &OwnedPoint) -> &Int = (p) => {
    if true or { local: OwnedPoint = OwnedPoint(1, [1]); return &local.x; false } {
        return &p.x
    } else {
        return &p.x
    }
}
main: () -> Void = {
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = dead_or_local(&pb)
    moved: OwnedPoint = pb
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
            diagnostic.code == "E2018" && diagnostic.message.contains("pb")
        }) && diagnostics.iter().all(|diagnostic| {
            !diagnostic.message.contains("local")
                && !matches!(diagnostic.code.as_str(), "E1002" | "E4023")
        }),
        "true or 死 RHS 的局部 return 不得污染摘要；真来源 p.x 应拒绝 Move pb，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_short_circuit_or_dead_argument_exit_ignored() {
    // Arrange: true or RHS could return q.x but is dead; only both arms p.x remain.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
dead_or_other: (p: &OwnedPoint, q: &OwnedPoint) -> &Int = (p, q) => {
    if true or { return &q.x; false } {
        return &p.x
    } else {
        return &p.x
    }
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = dead_or_other(&pa, &pb)
    moved: OwnedPoint = pa
    value: Bool = r == 3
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
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pa") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "true or 死 RHS 的 q.x return 不得造成异源；真来源 pa 必须 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_short_circuit_and_dead_local_exit_ignored() {
    // Arrange: false and RHS is never evaluated, so its local return is unreachable.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
dead_and_local: (p: &OwnedPoint) -> &Int = (p) => {
    if false and { local: OwnedPoint = OwnedPoint(1, [1]); return &local.x; true } {
        return &p.x
    } else {
        return &p.x
    }
}
main: () -> Void = {
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = dead_and_local(&pb)
    moved: OwnedPoint = pb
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
            diagnostic.code == "E2018" && diagnostic.message.contains("pb")
        }) && diagnostics.iter().all(|diagnostic| {
            !diagnostic.message.contains("local")
                && !matches!(diagnostic.code.as_str(), "E1002" | "E4023")
        }),
        "false and 死 RHS 的局部 return 不得污染摘要；真来源 p.x 应拒绝 Move pb，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_short_circuit_and_dead_argument_exit_ignored() {
    // Arrange: false and RHS would return q.x but is dead; p.x is the only live origin.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
dead_and_other: (p: &OwnedPoint, q: &OwnedPoint) -> &Int = (p, q) => {
    if false and { return &q.x; true } {
        return &p.x
    } else {
        return &p.x
    }
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = dead_and_other(&pa, &pb)
    moved: OwnedPoint = pa
    value: Bool = r == 3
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
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pa") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "false and 死 RHS 的 q.x return 不得造成异源；真来源 pa 必须 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_dynamic_lhs_rhs_exit_still_joined() {
    // Arrange: a runtime Bool LHS may be false, so RHS return q.x is live and must join.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
live_dynamic_or: (flag: Bool, p: &OwnedPoint, q: &OwnedPoint) -> &Int = (flag, p, q) => {
    if flag or { return &q.x; false } {
        return &p.x
    } else {
        return &p.x
    }
}
main: () -> Void = { return }
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E4023" && diagnostic.message.contains("disagree")
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "非静态 LHS 的 RHS 提前返回仍必须并入并报异源 E4023，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_true_and_rhs_exit_still_joined() {
    // Arrange: true and evaluates RHS, so its return q.x differs from arm p.x.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
live_true_and: (p: &OwnedPoint, q: &OwnedPoint) -> &Int = (p, q) => {
    if true and { return &q.x; true } {
        return &p.x
    } else {
        return &p.x
    }
}
main: () -> Void = { return }
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E4023" && diagnostic.message.contains("disagree")
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "true and 的活 RHS 返回必须并入并报异源 E4023，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_false_or_rhs_exit_still_joined() {
    // Arrange: false or evaluates RHS, so its return q.x differs from arm p.x.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
live_false_or: (p: &OwnedPoint, q: &OwnedPoint) -> &Int = (p, q) => {
    if false or { return &q.x; false } {
        return &p.x
    } else {
        return &p.x
    }
}
main: () -> Void = { return }
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E4023" && diagnostic.message.contains("disagree")
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "false or 的活 RHS 返回必须并入并报异源 E4023，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_refutable_guard_exit_keeps_fallthrough_live_for_false_call() {
    // Arrange: true arm guard returns q.x only when pattern b=true matches; false falls through to p.x.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
get: (b: Bool, p: &OwnedPoint, q: &OwnedPoint) -> &Int = (b, p, q) => {
    match b {
        true if { return &q.x; true } -> { return &p.x },
        _ -> { &p.x }
    };
    return &p.x
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = get(false, &pa, &pb)
    moved: OwnedPoint = pa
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
            diagnostic.code == "E4023" && diagnostic.message.contains("disagree")
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "可反驳 b=true 的 guard 恒退出不得截断 b=false 的 p.x 出口；混合 q.x/p.x 应保守 E4023，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_refutable_guard_exit_keeps_fallthrough_live_for_true_call() {
    // Arrange: true call returns q.x from guard; the function still has live p.x fallthrough for false.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
get: (b: Bool, p: &OwnedPoint, q: &OwnedPoint) -> &Int = (b, p, q) => {
    match b {
        true if { return &q.x; true } -> { return &p.x },
        _ -> { &p.x }
    };
    return &p.x
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = get(true, &pa, &pb)
    value: Bool = r == 3
    moved: OwnedPoint = pb
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E4023" && diagnostic.message.contains("disagree")
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "守卫分支 q.x 与可继续到 p.x 的 fallthrough 异源，不得只摘 q.x 而误报 Move pb E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_match_dead_false_guard_local_body_ignored() {
    // Arrange: `_ if false` can never select its arm, so its local return escape is dead.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
dead_guard_local: (p: &OwnedPoint) -> &Int = (p) => match true {
    _ if false -> { local: OwnedPoint = OwnedPoint(1, [1]); return &local.x },
    _ -> { return &p.x }
}
main: () -> Void = {
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = dead_guard_local(&pb)
    moved: OwnedPoint = pb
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
            diagnostic.code == "E2018" && diagnostic.message.contains("pb")
        }) && diagnostics.iter().all(|diagnostic| {
            !diagnostic.message.contains("local")
                && !matches!(diagnostic.code.as_str(), "E1002" | "E4023")
        }),
        "static false guard 的死 arm body 不得污染摘要；真来源 p.x 应拒绝 Move pb，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_match_dead_false_guard_other_origin_ignored() {
    // Arrange: the dead guarded arm would return q.x, but only the unguarded p.x arm is live.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
dead_guard_other: (p: &OwnedPoint, q: &OwnedPoint) -> &Int = (p, q) => match true {
    _ if false -> { return &q.x },
    _ -> { return &p.x }
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = dead_guard_other(&pa, &pb)
    moved: OwnedPoint = pa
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
            diagnostic.code == "E2018" && diagnostic.message.contains("pa")
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "static false guard 的死 q.x 出口不得导致异源；真来源 pa 应拒绝 Move，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_match_always_returning_guard_skips_body_and_later_arms() {
    // Arrange: wildcard guard always returns p.x; its own body q.x and later q.x arms are unreachable.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
guard_total_return: (p: &OwnedPoint, q: &OwnedPoint) -> &Int = (p, q) => match true {
    _ if { return &p.x; true } -> { return &q.x },
    _ -> { return &q.x }
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = guard_total_return(&pa, &pb)
    moved: OwnedPoint = pa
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
            diagnostic.code == "E2018" && diagnostic.message.contains("pa")
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "守护条件恒提前返回 p.x 时，arm body 与后续 arm 的 q.x 均不可达；应只拒 Move pa，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_match_dynamic_guard_other_body_still_joined() {
    // Arrange: a runtime Bool guard may fail or pass, so q.x body and guarded fallthrough p.x are both live.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
dynamic_guard_other: (flag: Bool, p: &OwnedPoint, q: &OwnedPoint) -> &Int = (flag, p, q) => match true {
    _ if flag -> { return &q.x },
    _ -> { return &p.x }
}
main: () -> Void = { return }
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E4023" && diagnostic.message.contains("disagree")
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "动态 Bool guard 的 body q.x 与 fallthrough p.x 都须并入并报异源 E4023，实际: {diagnostics:?}"
    );
}
