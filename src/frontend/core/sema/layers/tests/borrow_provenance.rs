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
get_multi: (b: Bool, p: &OwnedPoint, q: &OwnedPoint) -> &Int = (b, p, q) => { if b { return &q.x } else { return &p.x } }
make_owned: (x: Int) -> OwnedPoint = (x) => OwnedPoint(x, [x])
recursive_ref: (p: &OwnedPoint) -> &Int = (p) => recursive_ref(p)
"#;

/// 真实方法库：声明用户类型与实例方法，走正式 extract_module_info 导出面。
const CROSS_MODULE_METHOD_LIB: &str = r#"MethodOwned: Type = { x: Int, y: Int, keep: Vec(Int) }
MethodOwned.get: (self: &MethodOwned) -> &Int = (self) => &self.x
MethodOwned.get_choice: (self: &MethodOwned) -> &Int = (self) => if self.x > self.y { &self.x } else { &self.y }
MethodOwned.pick: (self: &MethodOwned, other: &MethodOwned) -> &Int = (self, other) => {
    if self.x > other.x {
        return &self.x
    } else {
        return &other.x
    }
}
MethodOwned.recursive: (self: &MethodOwned) -> &Int = (self) => self.recursive()
make_method_owned: (x: Int) -> MethodOwned = (x) => MethodOwned(x, 4, [5])
"#;

/// 真实跨模块泛型方法库：类型构造器 Box(T) 与借用 receiver 字段的泛型方法。
const CROSS_MODULE_GENERIC_METHOD_LIB: &str = r#"Box: (T: Type) -> Type = { x: Int, v: T }
Box.borrow_x: (T: Type) -> ((self: &Box(T)) -> &Int) = (self) => &self.x
Box.pick_x: (T: Type) -> ((self: &Box(T), other: &Box(T)) -> &Int) = (self, other) => {
    if self.x > other.x {
        return &self.x
    } else {
        return &other.x
    }
}
Box.recursive_x: (T: Type) -> ((self: &Box(T)) -> &Int) = (self) => self.recursive_x()
"#;

fn check_cross_modules_diagnostics(
    libraries: &[(&str, &str)],
    entry_source: &str,
) -> Vec<Diagnostic> {
    let mut module_infos = Vec::with_capacity(libraries.len());
    for (module_key, source) in libraries {
        let tokens = tokenize(source)
            .unwrap_or_else(|error| panic!("模块 {module_key} 必须可词法分析: {error:?}"));
        let parsed = parse_with_probe(&tokens, &SemanticProbe);
        assert!(
            !parsed.has_errors,
            "模块 {module_key} 必须可解析: {:?}",
            parsed.errors
        );
        module_infos.push(orchestrator::extract_module_info(
            module_key,
            &parsed.module,
            &TypeLevelNamespace::scan_one(&parsed.module),
        ));
    }
    let entry_tokens = tokenize(entry_source).expect("跨模块入口探针必须可词法分析");
    let entry_parsed = parse_with_probe(&entry_tokens, &SemanticProbe);
    assert!(
        !entry_parsed.has_errors,
        "跨模块入口探针必须可解析: {:?}",
        entry_parsed.errors
    );
    let mut checker = TypeChecker::new("entry");
    for info in module_infos {
        checker.env().module_registry.register(info);
    }
    // 与生产 driver 多文件入口同口径：注册完用户模块后，把同一 registry 的
    // 方法绑定快照装回 checker（TypeChecker::new 只预载当时已有 std 方法）。
    let registry = checker.env().module_registry.clone();
    checker.env().unit_key = "entry".to_string();
    checker.env().qualify_methods = true;
    checker.env().method_bindings = registry.all_method_bindings();
    checker
        .env()
        .inject_method_overloads(registry.injectable_method_overloads("entry"));
    let result = checker.check_module(
        &entry_parsed.module,
        &TypeLevelNamespace::scan_one(&entry_parsed.module),
    );
    result.diagnostics
}

fn check_cross_module_diagnostics(entry_source: &str) -> Vec<Diagnostic> {
    check_cross_modules_diagnostics(&[("lib", CROSS_MODULE_LIB)], entry_source)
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
fn test_returned_borrow_different_return_parameters_invalidate_possible_owner() {
    // Arrange: different branch parameters {a.x,b.x} are both live possible owners.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
choose_param: (c: Bool, a: &OwnedPoint, b: &OwnedPoint) -> &Int = (c, a, b) => {
    if c {
        return &a.x
    }
    return &b.x
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = choose_param(true, &pa, &pb)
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
        "不同参数返回 [a.x,b.x] 必须保留两所有者并拒绝 Move pa(E2018)，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_different_return_paths_reject_possible_owner_move() {
    // Arrange: x and y are distinct returned paths in one owner; both stay live on r.
    let source = r#"Triple: Type = { x: Int, y: Int, z: Int, keep: Vec(Int) }
choose_path: (c: Bool, p: &Triple) -> &Int = (c, p) => {
    if c {
        return &p.x
    }
    return &p.y
}
main: () -> Void = {
    mut p: Triple = Triple(1, 2, 3, [4])
    r: &Int = choose_path(true, &p)
    moved: Triple = p
    value: Bool = r == 1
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
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("p") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "同参数多路径 [p.x,p.y] 的根 Move p 应 E2018，实际: {diagnostics:?}"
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
fn test_returned_borrow_statement_if_condition_different_source_invalidates_possible_owner() {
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
            diagnostic.code == "E2018" && diagnostic.message.contains("pb")
        }) && diagnostics.iter().all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "语句 if 条件返回 q.x 与分支 p.x 均保留可能来源，r 存活时 Move pb 应 E2018(pb)，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_expression_if_condition_different_source_invalidates_possible_owner() {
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
            diagnostic.code == "E2018" && diagnostic.message.contains("pb")
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "表达式 if 条件返回 q.x 与分支 p.x 均保留可能来源，r 存活时 Move pb 应 E2018，实际: {diagnostics:?}"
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
fn test_returned_borrow_else_if_condition_return_joins_possible_owners() {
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
            diagnostic.code == "E2018" && diagnostic.message.contains("pb")
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "else-if 条件返回 q.x 与分支 p.x 均保留可能来源，r 存活时 Move pb 应 E2018，实际: {diagnostics:?}"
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
fn test_returned_borrow_match_different_arm_owners_invalidate_possible_owner() {
    // Arrange: two arms derive from different parameters; both are live possible owners.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
match_owner: (flag: Bool, a: &OwnedPoint, b: &OwnedPoint) -> &Int = (flag, a, b) => match flag {
    true -> &a.x,
    false -> &b.x
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = match_owner(true, &pa, &pb)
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
        "match 不同 arm 所有者形成 [a.x,b.x] 集合，Move pa 必须 E2018(pa)，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_match_different_arm_paths_reject_overlapping_write() {
    // Arrange: same owner arms return .x/.y; both paths are live while r remains used.
    let source = r#"Triple: Type = { x: Int, y: Int, z: Int }
match_path: (flag: Bool, p: &Triple) -> &Int = (flag, p) => match flag {
    true -> &p.x,
    false -> &p.y
}
main: () -> Void = {
    mut p: Triple = Triple(1, 2, 3)
    r: &Int = match_path(true, &p)
    p.x = 10
    value: Bool = r == 1
    return
}
main()
"#;
    let write_line = line_of(source, "p.x = 10");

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
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "match 多路径 [p.x,p.y] 活在 r 期间写 p.x 应在 `{write_line}` 行 E2018，实际: {diagnostics:?}"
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
fn test_returned_borrow_match_guard_early_return_preserves_possible_owner() {
    // Arrange: guard condition may return q.x while its arm/fallback return p.x; both stay live.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
guard_choose: (n: Int, p: &OwnedPoint, q: &OwnedPoint) -> &Int = (n, p, q) => match n {
    0 if { return &q.x; true } -> &p.x,
    _ -> &p.x
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = guard_choose(0, &pb, &pa)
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
        "guard 条件提前返回 q.x 与 arm p.x 都保留为可能来源，r 存活时 Move pa(q) 应 E2018，实际: {diagnostics:?}"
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
fn test_returned_borrow_match_scrutinee_early_return_preserves_possible_owner() {
    // Arrange: scrutinee may return q.x while arms return p.x; both owners must stay live.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
scrutinee_choose: (p: &OwnedPoint, q: &OwnedPoint) -> &Int = (p, q) => match { return &q.x; true } {
    true -> &p.x,
    false -> &p.x
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = scrutinee_choose(&pb, &pa)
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
        "scrutinee 提前返回 q.x 与 arm p.x 都保留为可能来源，r 存活时 Move pa(q) 应 E2018，实际: {diagnostics:?}"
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
fn test_returned_borrow_dynamic_lhs_rhs_exit_joins_possible_owner() {
    // Arrange: runtime LHS may be false, so RHS q.x and branch p.x are both possible sources.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
live_dynamic_or: (flag: Bool, p: &OwnedPoint, q: &OwnedPoint) -> &Int = (flag, p, q) => {
    if flag or { return &q.x; false } {
        return &p.x
    } else {
        return &p.x
    }
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = live_dynamic_or(true, &pa, &pb)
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
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "非静态 LHS 的活 RHS q.x 与分支 p.x 均保留为可能来源，Move pb(q) 应 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_true_and_rhs_exit_joins_possible_owner() {
    // Arrange: true-and evaluates RHS return q.x; branch p.x remains the other collected origin.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
live_true_and: (p: &OwnedPoint, q: &OwnedPoint) -> &Int = (p, q) => {
    if true and { return &q.x; true } {
        return &p.x
    } else {
        return &p.x
    }
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = live_true_and(&pa, &pb)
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
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "true and 的活 RHS q.x 与分支 p.x 均保留为可能来源，Move pb(q) 应 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_false_or_rhs_exit_joins_possible_owner() {
    // Arrange: false-or evaluates RHS return q.x; branch p.x remains the other collected origin.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
live_false_or: (p: &OwnedPoint, q: &OwnedPoint) -> &Int = (p, q) => {
    if false or { return &q.x; false } {
        return &p.x
    } else {
        return &p.x
    }
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = live_false_or(&pa, &pb)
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
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "false or 的活 RHS q.x 与分支 p.x 均保留为可能来源，Move pb(q) 应 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_refutable_guard_exit_false_call_rejects_possible_owner_move() {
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
            diagnostic.code == "E2018" && diagnostic.message.contains("pa")
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "可反驳 b=true guard 恒退出不得截断 b=false 的 p.x 出口；多来源含 pa，Move pa 应 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_refutable_guard_exit_true_call_rejects_possible_owner_move() {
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
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "守卫 q.x 与可继续到 p.x 的 fallthrough 都保留；多来源含 pb，Move pb 应 E2018，实际: {diagnostics:?}"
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
fn test_returned_borrow_match_dynamic_guard_other_body_joins_possible_owner() {
    // Arrange: a runtime Bool guard may fail or pass, so q.x body and fallthrough p.x are both live.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
dynamic_guard_other: (flag: Bool, p: &OwnedPoint, q: &OwnedPoint) -> &Int = (flag, p, q) => match true {
    _ if flag -> { return &q.x },
    _ -> { return &p.x }
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = dynamic_guard_other(true, &pa, &pb)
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
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "动态 Bool guard 的 body q.x 与 fallthrough p.x 都保留可能来源，Move pb 应 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_multi_origin_if_rejects_move_of_first_owner() {
    // Arrange: returned origin may be q.x or p.x; moving pa (= p) while r is live must fail.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
get: (b: Bool, p: &OwnedPoint, q: &OwnedPoint) -> &Int = (b, p, q) => {
    if b {
        return &q.x
    } else {
        return &p.x
    }
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = get(true, &pa, &pb)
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
        "If 多来源含 p.x：r 存活时 Move pa 必须 E2018(pa)，不得 E4023，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_multi_origin_if_rejects_move_of_second_owner() {
    // Arrange: same get; pb (= q) is also a possible live origin and cannot be moved.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
get: (b: Bool, p: &OwnedPoint, q: &OwnedPoint) -> &Int = (b, p, q) => {
    if b {
        return &q.x
    } else {
        return &p.x
    }
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = get(false, &pa, &pb)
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
        "If 多来源含 q.x：r 存活时 Move pb 必须 E2018(pb)，不得 E4023，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_multi_origin_if_allows_unrelated_owner_move() {
    // Arrange: r may borrow pa or pb; pc is a third owner outside the returned set.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
get: (b: Bool, p: &OwnedPoint, q: &OwnedPoint) -> &Int = (b, p, q) => {
    if b { return &q.x } else { return &p.x }
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    pc: OwnedPoint = OwnedPoint(5, [3])
    r: &Int = get(true, &pa, &pb)
    moved: OwnedPoint = pc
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
        "多来源仅含 pa/pb，第三所有者 pc 的 Move 应零诊断，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_multi_origin_if_allows_both_moves_after_last_use() {
    // Arrange: r is last read at value; afterwards both possible owners may move under NLL.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
get: (b: Bool, p: &OwnedPoint, q: &OwnedPoint) -> &Int = (b, p, q) => {
    if b { return &q.x } else { return &p.x }
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = get(true, &pa, &pb)
    value: Bool = r == 3
    moved_a: OwnedPoint = pa
    moved_b: OwnedPoint = pb
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "多来源令牌在 r 最后使用后应全部过期，Move pa 与 pb 都应允许，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_multi_origin_same_owner_paths_reject_write_x() {
    // Arrange: branches return p.x and p.y of the same owner; writing .x while r lives conflicts.
    let source = r#"Triple: Type = { x: Int, y: Int, z: Int }
choose_path: (c: Bool, p: &Triple) -> &Int = (c, p) => {
    if c { return &p.x } else { return &p.y }
}
main: () -> Void = {
    mut p: Triple = Triple(3, 4, 5)
    r: &Int = choose_path(true, &p)
    p.x = 30
    value: Bool = r == 3
    return
}
main()
"#;
    let write_line = line_of(source, "p.x = 30");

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
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "同 owner 多路径集合含 .x：活在 r 期间写 p.x 应在 `{write_line}` 行报 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_multi_origin_same_owner_paths_reject_write_y() {
    // Arrange: same choose_path set {p.x,p.y}; writing .y must likewise conflict.
    let source = r#"Triple: Type = { x: Int, y: Int, z: Int }
choose_path: (c: Bool, p: &Triple) -> &Int = (c, p) => {
    if c { return &p.x } else { return &p.y }
}
main: () -> Void = {
    mut p: Triple = Triple(3, 4, 5)
    r: &Int = choose_path(false, &p)
    p.y = 40
    value: Bool = r == 3
    return
}
main()
"#;
    let write_line = line_of(source, "p.y = 40");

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
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "同 owner 多路径集合含 .y：活在 r 期间写 p.y 应在 `{write_line}` 行报 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_multi_origin_same_owner_paths_allow_unrelated_field_write() {
    // Arrange: returned paths are only .x/.y; sibling .z of the same owner is disjoint.
    let source = r#"Triple: Type = { x: Int, y: Int, z: Int }
choose_path: (c: Bool, p: &Triple) -> &Int = (c, p) => {
    if c { return &p.x } else { return &p.y }
}
main: () -> Void = {
    mut p: Triple = Triple(3, 4, 5)
    r: &Int = choose_path(true, &p)
    p.z = 50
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
        "多路径只借 .x/.y，同 owner 的完全无关字段 .z 写应零诊断，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_multi_origin_match_rejects_move_of_first_owner() {
    // Arrange: Bool match arms borrow a.x and b.x; moving caller pa (= a) while r lives fails.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
match_owner: (flag: Bool, a: &OwnedPoint, b: &OwnedPoint) -> &Int = (flag, a, b) => match flag {
    true -> &a.x,
    false -> &b.x
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = match_owner(true, &pa, &pb)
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
        "Match 多来源含 pa.x：Move pa 必须 E2018(pa)，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_multi_origin_match_rejects_move_of_second_owner() {
    // Arrange: same match set {a.x,b.x}; moving caller pb (= b) while r lives also fails.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
match_owner: (flag: Bool, a: &OwnedPoint, b: &OwnedPoint) -> &Int = (flag, a, b) => match flag {
    true -> &a.x,
    false -> &b.x
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = match_owner(false, &pa, &pb)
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
        "Match 多来源含 pb.x：Move pb 必须 E2018(pb)，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_static_true_if_excludes_dead_else_origin() {
    // Arrange: condition true makes else unreachable; only p.x (actual pb) may be returned.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
static_if: (p: &OwnedPoint, q: &OwnedPoint) -> &Int = (p, q) => if true { &p.x } else { &q.x }
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = static_if(&pb, &pa)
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
        "if true 的 else q.x 为静态死分支，摘要只含 p.x并拒绝 Move pb，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_static_match_excludes_dead_literal_arm_origin() {
    // Arrange: match scrutinee true selects literal true arm p.x; wildcard q.x arm is dead.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
static_match: (p: &OwnedPoint, q: &OwnedPoint) -> &Int = (p, q) => match true {
    true -> &p.x,
    _ -> &q.x
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = static_match(&pb, &pa)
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
        "match true 的 q.x 字面量死 arm 不得贡献来源，摘要只含 p.x，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_multi_origin_forwarding_maps_swapped_owner_paths() {
    // Arrange: get_pair_choice returns p.x or q.y; relay swaps actual q,p so caller gets p.y or q.x.
    let source = r#"Pair: Type = { x: Int, y: Int }
get_pair_choice: (b: Bool, p: &Pair, q: &Pair) -> &Int = (b, p, q) => {
    if b { return &p.x } else { return &q.y }
}
relay_pair: (b: Bool, p: &Pair, q: &Pair) -> &Int = (b, p, q) => get_pair_choice(b, q, p)
main: () -> Void = {
    mut pa: Pair = Pair(1, 2)
    mut pb: Pair = Pair(3, 4)
    r: &Int = relay_pair(true, &pa, &pb)
    pa.y = 20
    value: Bool = r == 2
    return
}
main()
"#;
    let write_line = line_of(source, "pa.y = 20");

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
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "多来源转发映射后包含 caller p.y；写 pa.y 应 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_multi_origin_forwarding_allows_unrelated_mapped_sibling() {
    // Arrange: relay_pair set after mapping is {caller p.y, caller q.x}; p.x is disjoint.
    let source = r#"Pair: Type = { x: Int, y: Int }
get_pair_choice: (b: Bool, p: &Pair, q: &Pair) -> &Int = (b, p, q) => {
    if b { return &p.x } else { return &q.y }
}
relay_pair: (b: Bool, p: &Pair, q: &Pair) -> &Int = (b, p, q) => get_pair_choice(b, q, p)
main: () -> Void = {
    mut pa: Pair = Pair(1, 2)
    mut pb: Pair = Pair(3, 4)
    r: &Int = relay_pair(false, &pa, &pb)
    pa.x = 10
    value: Bool = r == 4
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "正确映射后 pa 只借 .y，写无关 pa.x 应零诊断，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_multi_origin_rejects_move_of_first_owner() {
    // Arrange: imported get_multi exports both q.x and p.x origins; pa is a possible live owner.
    let source = r#"use lib.{OwnedPoint, get_multi}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = get_multi(true, &pa, &pb)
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
        diagnostics
            .iter()
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pa") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "跨模块多来源 get_multi 导出/导入后 Move pa 必须 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_multi_origin_rejects_move_of_second_owner() {
    // Arrange: same imported set; pb is also a possible live owner until r last use.
    let source = r#"use lib.{OwnedPoint, get_multi}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = get_multi(false, &pa, &pb)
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
        "跨模块多来源 get_multi 导出/导入后 Move pb 必须 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_multi_origin_allows_unrelated_owner_move() {
    // Arrange: imported get_multi only borrows pa/pb; third owner pc is unrelated.
    let source = r#"use lib.{OwnedPoint, get_multi}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    pc: OwnedPoint = OwnedPoint(5, [3])
    r: &Int = get_multi(true, &pa, &pb)
    moved: OwnedPoint = pc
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
        "跨模块多来源仅含 pa/pb，无关 pc 的 Move 应零诊断，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_multi_origin_wildcard_guard_keeps_earlier_arm_and_tail_sources() {
    // Arrange: leading true arm can complete the match normally; later wildcard guard returns q.x,
    // while match completion reaches tail return p.x. Both possible owners must stay live.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
match_after_complete: (b: Bool, p: &OwnedPoint, q: &OwnedPoint) -> &Int = (b, p, q) => {
    match b {
        true -> { &p.x },
        _ if { return &q.x; true } -> { return &p.x },
        _ -> { &p.x }
    };
    return &p.x
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = match_after_complete(true, &pa, &pb)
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
        "前arm可完成时wildcard恒退guard不得把尾返p.x当死；集合含p.x/q.x，Move pa应E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_multi_origin_copied_alias_keeps_first_owner_live() {
    // Arrange: view copies r's full token set; moving pa before view's last read conflicts.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
get: (b: Bool, p: &OwnedPoint, q: &OwnedPoint) -> &Int = (b, p, q) => {
    if b { return &q.x } else { return &p.x }
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = get(true, &pa, &pb)
    view: &Int = r
    moved: OwnedPoint = pa
    value: Bool = view == 3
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
        "复制别名 view 的后续读取使多来源令牌保持活跃，Move pa 应 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_multi_origin_copied_alias_keeps_second_owner_live() {
    // Arrange: same copied alias also carries pb's possible origin; Move pb while view lives fails.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
get: (b: Bool, p: &OwnedPoint, q: &OwnedPoint) -> &Int = (b, p, q) => {
    if b { return &q.x } else { return &p.x }
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = get(true, &pa, &pb)
    view: &Int = r
    moved: OwnedPoint = pb
    value: Bool = view == 3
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
        "复制别名 view 的后续读取使多来源令牌保持活跃，Move pb 应 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_multi_origin_copied_alias_nll_expires_all_sources() {
    // Arrange: last use moves to copied alias view; after that all possible owners may move.
    let source = r#"OwnedPoint: Type = { x: Int, keep: Vec(Int) }
get: (b: Bool, p: &OwnedPoint, q: &OwnedPoint) -> &Int = (b, p, q) => {
    if b { return &q.x } else { return &p.x }
}
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, [1])
    pb: OwnedPoint = OwnedPoint(3, [2])
    r: &Int = get(false, &pa, &pb)
    view: &Int = r
    value: Bool = view == 3
    moved_a: OwnedPoint = pa
    moved_b: OwnedPoint = pb
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "复制别名 view 最后使用后全部多来源令牌应过期，Move pa/pb 均允许，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_method_receiver_rejects_move_while_result_live() {
    // Arrange: instance method get borrows its &self receiver; moving pb while r lives conflicts.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
Owned.get: (self: &Owned) -> &Int = (self) => &self.x
main: () -> Void = {
    pa: Owned = Owned(1, 2, [3])
    pb: Owned = Owned(3, 4, [5])
    r: &Int = pb.get()
    moved: Owned = pb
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
        "用户实例方法 pb.get() 返回 &self.x，live 期间 Move pb 必须 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_method_receiver_allows_unrelated_owner_move() {
    // Arrange: pb.get() derives only from receiver pb; pa is unrelated.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
Owned.get: (self: &Owned) -> &Int = (self) => &self.x
main: () -> Void = {
    pa: Owned = Owned(1, 2, [3])
    pb: Owned = Owned(3, 4, [5])
    r: &Int = pb.get()
    moved: Owned = pa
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
        "方法结果只引用接收者 pb，无关 pa 的 Move 应零诊断，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_method_receiver_allows_nll_move_after_last_use() {
    // Arrange: r last used at value before moving receiver pb.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
Owned.get: (self: &Owned) -> &Int = (self) => &self.x
main: () -> Void = {
    pb: Owned = Owned(3, 4, [5])
    r: &Int = pb.get()
    value: Bool = r == 3
    moved: Owned = pb
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "方法结果最后使用后再 Move 接收者 pb 应零诊断（NLL），实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_method_receiver_path_write_invalidates() {
    // Arrange: get borrows .x of receiver; writing pb.x while r lives overlaps.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
Owned.get: (self: &Owned) -> &Int = (self) => &self.x
main: () -> Void = {
    mut pb: Owned = Owned(3, 4, [5])
    r: &Int = pb.get()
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
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "方法结果路径 pb.x 活在 r 期间写 pb.x 应在 `{write_line}` 行 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_method_receiver_sibling_write_allowed() {
    // Arrange: get borrows only .x; sibling .y of the same receiver is disjoint.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
Owned.get: (self: &Owned) -> &Int = (self) => &self.x
main: () -> Void = {
    mut pb: Owned = Owned(3, 4, [5])
    r: &Int = pb.get()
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
        "方法结果只借 .x，写兄弟字段 pb.y 应零诊断，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_method_explicit_type_qualified_call_rejected_by_arity() {
    // Arrange: Owned.get(&pb) parses as Call(FieldAccess) but typechecker treats get as an instance
    // method with implicit self and zero explicit params, so the extra argument is rejected E1010.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
Owned.get: (self: &Owned) -> &Int = (self) => &self.x
main: () -> Void = {
    pb: Owned = Owned(3, 4, [5])
    r: &Int = Owned.get(&pb)
    moved: Owned = pb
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
            diagnostic.code == "E1010"
                && diagnostic.message.contains("expected 0 arguments")
                && diagnostic.message.contains("found 1")
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018" | "E4023")),
        "Owned.get(&pb) 当前由typechecker按实例方法零显式参数拒绝 E1010，方法来源绑定不得误报E2018/E4023，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_method_multi_origin_maps_receiver_and_explicit_argument() {
    // Arrange: method returns self.x or other.x; pa is implicit receiver, pb explicit argument.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
Owned.pick: (self: &Owned, other: &Owned) -> &Int = (self, other) => {
    if self.x > other.x {
        return &self.x
    } else {
        return &other.x
    }
}
main: () -> Void = {
    pa: Owned = Owned(1, 2, [3])
    pb: Owned = Owned(3, 4, [5])
    r: &Int = pa.pick(&pb)
    moved: Owned = pb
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
        "方法多来源来自 self.x/other.x；Move 显式实参 pb 应 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_method_recursive_summary_reports_e4023() {
    // Arrange: recursive method has no finite summary; imported/instance call must not silently allow.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
Owned.recursive: (self: &Owned) -> &Int = (self) => self.recursive()
main: () -> Void = {
    pb: Owned = Owned(3, 4, [5])
    r: &Int = pb.recursive()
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
            .any(|diagnostic| { diagnostic.code == "E4023" && diagnostic.span.is_some() })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E2018")),
        "递归方法摘要不可闭合，调用点必须保守 E4023 且不得误 E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_method_multi_origin_move_receiver_rejected() {
    // Arrange: pick may return self.x or other.x; moving implicit receiver pa while r lives fails.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
Owned.pick: (self: &Owned, other: &Owned) -> &Int = (self, other) => {
    if self.x > other.x { return &self.x } else { return &other.x }
}
main: () -> Void = {
    pa: Owned = Owned(1, 2, [3])
    pb: Owned = Owned(3, 4, [5])
    r: &Int = pa.pick(&pb)
    moved: Owned = pa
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
        "方法多来源 self.x/other.x：隐式receiver pa也是可能owner，live期间Move pa应E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_method_multi_origin_unrelated_owner_allowed() {
    // Arrange: method result may borrow pa (self) or pb (other), never third owner pc.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
Owned.pick: (self: &Owned, other: &Owned) -> &Int = (self, other) => {
    if self.x > other.x { return &self.x } else { return &other.x }
}
main: () -> Void = {
    pa: Owned = Owned(1, 2, [3])
    pb: Owned = Owned(3, 4, [5])
    pc: Owned = Owned(7, 8, [9])
    r: &Int = pa.pick(&pb)
    moved: Owned = pc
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
        "方法多来源仅含receiver pa与实参pb，无关pc的Move应零诊断，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_method_same_owner_paths_reject_write_x() {
    // Arrange: method returns self.x or self.y of the same receiver; write x overlaps while r lives.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
Owned.get_choice: (self: &Owned) -> &Int = (self) => if self.x > self.y { &self.x } else { &self.y }
main: () -> Void = {
    mut pb: Owned = Owned(8, 4, [5])
    r: &Int = pb.get_choice()
    pb.x = 30
    value: Bool = r == 8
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
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "方法多路径 self.x/self.y 活在r期间写pb.x应在 `{write_line}` 行E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_method_same_owner_paths_reject_write_y() {
    // Arrange: same method set self.x/self.y; writing the other overlapping path y also fails.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
Owned.get_choice: (self: &Owned) -> &Int = (self) => if self.x > self.y { &self.x } else { &self.y }
main: () -> Void = {
    mut pb: Owned = Owned(8, 4, [5])
    r: &Int = pb.get_choice()
    pb.y = 40
    value: Bool = r == 8
    return
}
main()
"#;
    let write_line = line_of(source, "pb.y = 40");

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
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "方法多路径 self.x/self.y 活在r期间写pb.y应在 `{write_line}` 行E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_method_on_static_ref_alias_maps_underlying_owner() {
    // Arrange: rc is a statically known &Owned alias to pb; method summary must map to pb.x.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
Owned.get: (self: &Owned) -> &Int = (self) => &self.x
main: () -> Void = {
    pb: Owned = Owned(3, 4, [5])
    rc: &Owned = &pb
    r: &Int = rc.get()
    moved: Owned = pb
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
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "在静态引用别名rc=&pb上调用get，返回来源应还原pb并拒绝Move pb(E2018)，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_method_result_alias_keeps_receiver_token_live() {
    // Arrange: view copies r from pb.get(); reading view after Move pb must still conflict.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
Owned.get: (self: &Owned) -> &Int = (self) => &self.x
main: () -> Void = {
    pb: Owned = Owned(3, 4, [5])
    r: &Int = pb.get()
    view: &Int = r
    moved: Owned = pb
    value: Bool = view == 3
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
        "方法返回令牌复制给view后，view存活期间Move接收者pb应E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_method_rejects_move_live_receiver() {
    // Arrange: imported lib type owns MethodOwned.get returning &self.x; pb.get() must bind pb.
    let source = r#"use lib.{MethodOwned}
main: () -> Void = {
    pb: MethodOwned = MethodOwned(3, 4, [5])
    r: &Int = pb.get()
    moved: MethodOwned = pb
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_modules_diagnostics(&[("lib", CROSS_MODULE_METHOD_LIB)], source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pb") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "跨模块用户方法 pb.get() live期间Move pb必须E2018而非E4023/放行，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_method_allows_unrelated_owner_move() {
    // Arrange: imported get only derives from receiver pb; pa is unrelated.
    let source = r#"use lib.{MethodOwned}
main: () -> Void = {
    pa: MethodOwned = MethodOwned(1, 2, [3])
    pb: MethodOwned = MethodOwned(3, 4, [5])
    r: &Int = pb.get()
    moved: MethodOwned = pa
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_modules_diagnostics(&[("lib", CROSS_MODULE_METHOD_LIB)], source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "跨模块方法摘要只引用receiver pb，无关pa的Move应零诊断，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_method_allows_nll_move_after_last_use() {
    // Arrange: imported get result last used before moving receiver pb.
    let source = r#"use lib.{MethodOwned}
main: () -> Void = {
    pb: MethodOwned = MethodOwned(3, 4, [5])
    r: &Int = pb.get()
    value: Bool = r == 3
    moved: MethodOwned = pb
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_modules_diagnostics(&[("lib", CROSS_MODULE_METHOD_LIB)], source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "跨模块方法结果最后使用后Move接收者pb应NLL允许，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_method_path_write_invalidates() {
    // Arrange: imported get returns receiver .x; writing pb.x while r lives overlaps.
    let source = r#"use lib.{MethodOwned}
main: () -> Void = {
    mut pb: MethodOwned = MethodOwned(3, 4, [5])
    r: &Int = pb.get()
    pb.x = 30
    value: Bool = r == 3
    return
}
main()
"#;
    let write_line = line_of(source, "pb.x = 30");

    // Act
    let diagnostics = check_cross_modules_diagnostics(&[("lib", CROSS_MODULE_METHOD_LIB)], source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E2018"
                && diagnostic
                    .span
                    .is_some_and(|span| span.start.line == write_line)
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "跨模块方法返回路径pb.x活在r期间写pb.x应在 `{write_line}` 行E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_method_sibling_write_allowed() {
    // Arrange: imported get borrows only .x; sibling .y is disjoint.
    let source = r#"use lib.{MethodOwned}
main: () -> Void = {
    mut pb: MethodOwned = MethodOwned(3, 4, [5])
    r: &Int = pb.get()
    pb.y = 40
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_modules_diagnostics(&[("lib", CROSS_MODULE_METHOD_LIB)], source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "跨模块get只借.x，写兄弟pb.y应零诊断，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_method_multiple_paths_reject_each_write() {
    // Arrange: imported get_choice returns self.x or self.y; both paths belong to pb.
    let source = r#"use lib.{MethodOwned}
main: () -> Void = {
    mut pb: MethodOwned = MethodOwned(8, 4, [5])
    r: &Int = pb.get_choice()
    pb.x = 80
    pb.y = 40
    value: Bool = r == 8
    return
}
main()
"#;
    let line_x = line_of(source, "pb.x = 80");
    let line_y = line_of(source, "pb.y = 40");

    // Act
    let diagnostics = check_cross_modules_diagnostics(&[("lib", CROSS_MODULE_METHOD_LIB)], source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E2018"
                && diagnostic
                    .span
                    .is_some_and(|span| span.start.line == line_x)
        }) && diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E2018"
                && diagnostic
                    .span
                    .is_some_and(|span| span.start.line == line_y)
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "跨模块方法多路径集合应在写x({line_x})与写y({line_y})均E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_method_multi_origin_rejects_other_argument_move() {
    // Arrange: imported pick returns self.x or other.x; pb is explicit other argument.
    let source = r#"use lib.{MethodOwned}
main: () -> Void = {
    pa: MethodOwned = MethodOwned(1, 2, [3])
    pb: MethodOwned = MethodOwned(3, 4, [5])
    r: &Int = pa.pick(&pb)
    moved: MethodOwned = pb
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_modules_diagnostics(&[("lib", CROSS_MODULE_METHOD_LIB)], source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pb") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "跨模块多来源方法含other.x，live期间Move显式实参pb必须E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_method_multi_origin_rejects_receiver_move() {
    // Arrange: same imported pick also returns self.x, so receiver pa may be borrowed.
    let source = r#"use lib.{MethodOwned}
main: () -> Void = {
    pa: MethodOwned = MethodOwned(3, 2, [3])
    pb: MethodOwned = MethodOwned(1, 4, [5])
    r: &Int = pa.pick(&pb)
    moved: MethodOwned = pa
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_modules_diagnostics(&[("lib", CROSS_MODULE_METHOD_LIB)], source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pa") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "跨模块多来源方法含self.x，live期间Move receiver pa必须E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_method_multi_origin_allows_third_owner_move() {
    // Arrange: imported pick borrows only receiver pa or other pb; pc is unrelated.
    let source = r#"use lib.{MethodOwned}
main: () -> Void = {
    pa: MethodOwned = MethodOwned(1, 2, [3])
    pb: MethodOwned = MethodOwned(3, 4, [5])
    pc: MethodOwned = MethodOwned(7, 8, [9])
    r: &Int = pa.pick(&pb)
    moved: MethodOwned = pc
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_modules_diagnostics(&[("lib", CROSS_MODULE_METHOD_LIB)], source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "跨模块多来源方法不引用第三owner pc，Move pc应零诊断，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_method_recursive_reports_e4023() {
    // Arrange: exported recursive method summary is Unproven; instance call must reject E4023.
    let source = r#"use lib.{MethodOwned}
main: () -> Void = {
    pb: MethodOwned = MethodOwned(3, 4, [5])
    r: &Int = pb.recursive()
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_modules_diagnostics(&[("lib", CROSS_MODULE_METHOD_LIB)], source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| { diagnostic.code == "E4023" && diagnostic.span.is_some() })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "跨模块递归方法摘要不可闭合，调用点必须保守E4023且不误E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_method_imported_type_alias_maps_owner() {
    // Arrange: import original type under local alias Alias; method identity must survive alias.
    let source = r#"use lib.{MethodOwned as Alias}
main: () -> Void = {
    pb: Alias = Alias(3, 4, [5])
    r: &Int = pb.get()
    moved: Alias = pb
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_modules_diagnostics(&[("lib", CROSS_MODULE_METHOD_LIB)], source);

    // Assert
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| { diagnostic.code == "E2018" && diagnostic.message.contains("pb") })
            && diagnostics
                .iter()
                .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "跨模块类型内联别名Alias上的get必须按原类型身份映射到pb并E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_generic_receiver_method_rejects_move_while_live() {
    // Arrange: Box(T) generic receiver method borrows self.x; b remains syntactically reference-typed.
    let source = r#"Box: (T: Type) -> Type = { x: Int, v: T }
Box.borrow_x: (T: Type) -> ((self: &Box(T)) -> &Int) = (self) => &self.x
main: () -> Void = {
    b: Box(Vec(Int)) = Box(1, [2])
    r: &Int = b.borrow_x()
    moved: Box(Vec(Int)) = b
    value: Bool = r == 1
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E2018" && diagnostic.message.contains("b")
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "泛型receiver Box(T).borrow_x 的返回来源必须闭合为b.x，live期间Move b应E2018且无E1002/E4023，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_unsupported_method_shape_guards_missing_receiver_param() {
    // Arrange: curried method binding may expose zero outer params; ownership must not index params[0].
    let source = r#"Box2: Type = { x: Int }
Box2.borrow_x: () -> ((self: &Box2) -> &Int) = () => (self) => &self.x
main: () -> Void = {
    b: Box2 = Box2(7)
    r: &Int = b.borrow_x()
    moved: Box2 = b
    value: Bool = r == 7
    return
}
main()
"#;

    // Act: old implementation indexes params[0] and panics on this unsupported binding shape.
    let diagnostics = check_diagnostics(source);

    // Assert: unsupported method shape must not fabricate E2018 on receiver move.
    assert!(
        diagnostics.iter().all(|diagnostic| diagnostic.code != "E2018"),
        "参数表不含receiver的方法绑定shape必须guard返回，不得panic或误报E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_method_namespace_import_maps_receiver() {
    // Arrange: plain `use lib` imports namespace; inferred pb has nominal module-lib type.
    let source = r#"use lib
main: () -> Void = {
    pb = lib.make_method_owned(3)
    r: &Int = pb.get()
    moved = pb
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_cross_modules_diagnostics(&[("lib", CROSS_MODULE_METHOD_LIB)], source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E2018" && diagnostic.message.contains("pb")
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "use lib 命名空间导入后 pb.get() 必须按模块化方法身份映射pb.x并E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_method_same_type_name_modules_do_not_overwrite() {
    // Arrange: alpha.MethodOwned.get returns .x; beta.MethodOwned.get returns .y.
    // Both bare type/method names collide, but canonical DefPath identities include module keys.
    let alpha = r#"MethodOwned: Type = { x: Int, y: Int, keep: Vec(Int) }
MethodOwned.get: (self: &MethodOwned) -> &Int = (self) => &self.x
"#;
    let beta = r#"MethodOwned: Type = { x: Int, y: Int, keep: Vec(Int) }
MethodOwned.get: (self: &MethodOwned) -> &Int = (self) => &self.y
"#;
    let source = r#"use alpha.{MethodOwned as A}
use beta.{MethodOwned as B}
main: () -> Void = {
    mut pa: A = A(3, 4, [1])
    mut pb: B = B(5, 6, [2])
    ra: &Int = pa.get()
    rb: &Int = pb.get()
    pa.x = 30
    pb.y = 60
    va: Bool = ra == 3
    vb: Bool = rb == 6
    return
}
main()
"#;
    let line_x = line_of(source, "pa.x = 30");
    let line_y = line_of(source, "pb.y = 60");

    // Act
    let diagnostics = check_cross_modules_diagnostics(&[("alpha", alpha), ("beta", beta)], source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E2018"
                && diagnostic
                    .span
                    .is_some_and(|span| span.start.line == line_x)
        }) && diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E2018"
                && diagnostic
                    .span
                    .is_some_and(|span| span.start.line == line_y)
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "同名 MethodOwned.get 分属alpha/beta时必须各保留.x/.y映射，写pa.x({line_x})与pb.y({line_y})均E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_generic_method_rejects_move_live_receiver() {
    // Arrange: imported Box(T) generic method borrows self.x; pb lives while result is used.
    let source = r#"use lib.{Box}
main: () -> Void = {
    pb: Box(Vec(Int)) = Box(3, [5])
    r: &Int = pb.borrow_x()
    moved: Box(Vec(Int)) = pb
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics =
        check_cross_modules_diagnostics(&[("lib", CROSS_MODULE_GENERIC_METHOD_LIB)], source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E2018" && diagnostic.message.contains("pb")
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "跨模块泛型 Box(T).borrow_x() live期间Move接收者pb必须E2018且无E1002/E4023，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_generic_method_path_write_invalidates() {
    // Arrange: generic method result aliases receiver.x; writing pb.x while r lives overlaps.
    let source = r#"use lib.{Box}
main: () -> Void = {
    mut pb: Box(Vec(Int)) = Box(3, [5])
    r: &Int = pb.borrow_x()
    pb.x = 30
    value: Bool = r == 3
    return
}
main()
"#;
    let write_line = line_of(source, "pb.x = 30");

    // Act
    let diagnostics =
        check_cross_modules_diagnostics(&[("lib", CROSS_MODULE_GENERIC_METHOD_LIB)], source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E2018"
                && diagnostic
                    .span
                    .is_some_and(|span| span.start.line == write_line)
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "跨模块泛型方法返回pb.x，live期间写pb.x应在 `{write_line}` 行E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_generic_method_sibling_write_allowed() {
    // Arrange: borrow_x only projects .x; generic payload field .v is a disjoint sibling.
    let source = r#"use lib.{Box}
main: () -> Void = {
    mut pb: Box(Vec(Int)) = Box(3, [5])
    r: &Int = pb.borrow_x()
    pb.v = [9]
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics =
        check_cross_modules_diagnostics(&[("lib", CROSS_MODULE_GENERIC_METHOD_LIB)], source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "跨模块泛型方法只借.x，写兄弟payload字段pb.v应零诊断，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_generic_method_allows_nll_move_after_last_use() {
    // Arrange: result r last used before moving generic receiver pb.
    let source = r#"use lib.{Box}
main: () -> Void = {
    pb: Box(Vec(Int)) = Box(3, [5])
    r: &Int = pb.borrow_x()
    value: Bool = r == 3
    moved: Box(Vec(Int)) = pb
    return
}
main()
"#;

    // Act
    let diagnostics =
        check_cross_modules_diagnostics(&[("lib", CROSS_MODULE_GENERIC_METHOD_LIB)], source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "跨模块泛型方法结果最后使用后Move接收者pb应NLL允许，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_cross_module_generic_method_allows_unrelated_owner_move() {
    // Arrange: borrow_x result belongs only to receiver pb; pa is an unrelated Box instance.
    let source = r#"use lib.{Box}
main: () -> Void = {
    pa: Box(Vec(Int)) = Box(1, [2])
    pb: Box(Vec(Int)) = Box(3, [5])
    r: &Int = pb.borrow_x()
    moved: Box(Vec(Int)) = pa
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics =
        check_cross_modules_diagnostics(&[("lib", CROSS_MODULE_GENERIC_METHOD_LIB)], source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "跨模块泛型方法来源仅pb，Move无关owner pa应零诊断，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_local_closure_lambda_rejects_move_live_receiver() {
    // Arrange: local immutable closure get is a pure-parameter lambda borrowing its parameter field.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
main: () -> Void = {
    get: (p: &Owned) -> &Int = (p) => &p.x
    pb: Owned = Owned(3, 4, [5])
    r: &Int = get(&pb)
    moved: Owned = pb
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
        "局部纯参数闭包get返回&p.x，live期间Move pb必须E2018且无误诊断，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_local_closure_lambda_path_write_invalidates() {
    // Arrange: local closure result projects caller pb.x; writing pb.x while r lives overlaps.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
main: () -> Void = {
    get: (p: &Owned) -> &Int = (p) => &p.x
    mut pb: Owned = Owned(3, 4, [5])
    r: &Int = get(&pb)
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
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "局部闭包get(&pb)路径为pb.x，live期间写pb.x应在 `{write_line}` 行E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_local_closure_lambda_allows_nll_move_after_last_use() {
    // Arrange: local closure result last used before moving its source owner pb.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
main: () -> Void = {
    get: (p: &Owned) -> &Int = (p) => &p.x
    pb: Owned = Owned(3, 4, [5])
    r: &Int = get(&pb)
    value: Bool = r == 3
    moved: Owned = pb
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "局部闭包结果最后使用后Move来源pb应NLL允许，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_local_closure_lambda_allows_unrelated_owner_move() {
    // Arrange: local closure only borrows argument pb, never unrelated pa.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
main: () -> Void = {
    get: (p: &Owned) -> &Int = (p) => &p.x
    pa: Owned = Owned(1, 2, [3])
    pb: Owned = Owned(3, 4, [5])
    r: &Int = get(&pb)
    moved: Owned = pa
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
        "局部闭包get(&pb)不借无关pa，Move pa应零诊断，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_local_closure_alias_resolves_lambda_summary() {
    // Arrange: immutable local alias f binds the actual lambda get; call goes through f.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
main: () -> Void = {
    get: (p: &Owned) -> &Int = (p) => &p.x
    f = get
    pb: Owned = Owned(3, 4, [5])
    r: &Int = f(&pb)
    moved: Owned = pb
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
        "局部闭包别名f=get调用f(&pb)必须沿用lambda来源并拒绝Move pb(E2018)，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_local_closure_multi_origin_rejects_other_argument_move() {
    // Arrange: local closure pick can return either argument field; pb is second origin.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
main: () -> Void = {
    pick: (a: &Owned, b: &Owned) -> &Int = (a, b) => if a.x > b.x { &a.x } else { &b.x }
    pa: Owned = Owned(1, 2, [3])
    pb: Owned = Owned(3, 4, [5])
    r: &Int = pick(&pa, &pb)
    moved: Owned = pb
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
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "局部多来源闭包pick(&pa,&pb)返回&a.x或&b.x，live期间Move pb必须E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_local_closure_multi_origin_rejects_first_argument_move() {
    // Arrange: same local pick also returns &a.x, so first actual pa is a source owner.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
main: () -> Void = {
    pick: (a: &Owned, b: &Owned) -> &Int = (a, b) => if a.x > b.x { &a.x } else { &b.x }
    pa: Owned = Owned(1, 2, [3])
    pb: Owned = Owned(3, 4, [5])
    r: &Int = pick(&pa, &pb)
    moved: Owned = pa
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
        "局部多来源闭包pick(&pa,&pb)的可能owner pa在结果live期间Move也必须E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_local_closure_dynamic_parameter_reports_e4023() {
    // Arrange: apply receives function value through a parameter; no stable closure identity.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
main: () -> Void = {
    apply: (f: (p: &Owned) -> &Int, p: &Owned) -> &Int = (f, p) => f(p)
    get: (p: &Owned) -> &Int = (p) => &p.x
    pb: Owned = Owned(3, 4, [5])
    r: &Int = apply(get, &pb)
    moved: Owned = pb
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| diagnostic.code == "E4023")
        && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "经动态形参传入的返回借用闭包无法稳定证明，调用点必须保守E4023且不误绑定/误E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_local_closure_mutable_reassignment_reports_e4023() {
    // Arrange: mutable closure variable may be rebound; do not assume its initial lambda forever.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
main: () -> Void = {
    get_a: (p: &Owned) -> &Int = (p) => &p.x
    get_b: (p: &Owned) -> &Int = (p) => &p.y
    mut f: (p: &Owned) -> &Int = get_a
    f = get_b
    pb: Owned = Owned(3, 4, [5])
    r: &Int = f(&pb)
    moved: Owned = pb
    value: Bool = r == 4
    return
}
main()
"#;
    let call_line = line_of(source, "r: &Int = f(&pb)");

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E4023"
                && diagnostic
                    .span
                    .is_some_and(|span| span.start.line == call_line)
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "可变重赋值的闭包f无法证稳定，调用行 `{call_line}` 必须保守E4023且不误E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_local_closure_from_factory_reports_e4023() {
    // Arrange: get is a returned closure value whose body returns &parameter; origin is not tracked.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
make_get: () -> ((p: &Owned) -> &Int) = () => (p: &Owned) => &p.x
main: () -> Void = {
    get = make_get()
    pb: Owned = Owned(3, 4, [5])
    r: &Int = get(&pb)
    moved: Owned = pb
    value: Bool = r == 3
    return
}
main()
"#;
    let call_line = line_of(source, "r: &Int = get(&pb)");

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E4023"
                && diagnostic
                    .span
                    .is_some_and(|span| span.start.line == call_line)
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "从工厂返回的闭包get无法静态定位lambda身份，调用行 `{call_line}` 必须保守E4023且不误E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_local_closure_captured_environment_not_silently_accepted() {
    // Arrange: lambda borrows captured local pb.x rather than a parameter; no captured-origin proof.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
main: () -> Void = {
    pb: Owned = Owned(3, 4, [5])
    get: () -> &Int = () => &pb.x
    r: &Int = get()
    moved: Owned = pb
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| matches!(diagnostic.code.as_str(), "E4023" | "E1001"))
        && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "捕获环境引用的闭包不得静默放行；应由借用来源E4023或既有捕获屏障E1001拒绝且不得伪造E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_callable_struct_field_rejects_move_live_receiver() {
    // Arrange: immutable Holder literal stores get in field f; h.f(&pb) must reuse get summary.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
Holder: Type = { f: (p: &Owned) -> &Int }
main: () -> Void = {
    get: (p: &Owned) -> &Int = (p) => &p.x
    h: Holder = Holder(get)
    pb: Owned = Owned(3, 4, [5])
    r: &Int = h.f(&pb)
    moved: Owned = pb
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
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "不可变Holder.f持有实际get摘要，h.f(&pb) live期间Move pb必须精确E2018且无E4023/E1002，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_callable_struct_field_path_write_invalidates() {
    // Arrange: h.f resolves to get borrowing its actual argument.x; write pb.x while live.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
Holder: Type = { f: (p: &Owned) -> &Int }
main: () -> Void = {
    get: (p: &Owned) -> &Int = (p) => &p.x
    h: Holder = Holder(get)
    mut pb: Owned = Owned(3, 4, [5])
    r: &Int = h.f(&pb)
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
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "Holder.f映射get来源pb.x，live期间写pb.x应在 `{write_line}` 行精确E2018且无E4023/E1002，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_callable_array_static_index_rejects_move_live_receiver() {
    // Arrange: immutable array literal stores known local get at element 0; fs[0] resolves it.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
main: () -> Void = {
    get: (p: &Owned) -> &Int = (p) => &p.x
    fs: Vec((p: &Owned) -> &Int) = [get]
    pb: Owned = Owned(3, 4, [5])
    r: &Int = fs[0](&pb)
    moved: Owned = pb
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
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "局部数组fs=[get]静态索引fs[0]复用get摘要，live期间Move pb必须精确E2018且无E4023/E1002，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_callable_array_dynamic_index_reports_e4023() {
    // Arrange: runtime index i may select any callable; cannot pin lambda identity statically.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
main: () -> Void = {
    get: (p: &Owned) -> &Int = (p) => &p.x
    fs: Vec((p: &Owned) -> &Int) = [get]
    i: Int = 0
    pb: Owned = Owned(3, 4, [5])
    r: &Int = fs[i](&pb)
    moved: Owned = pb
    value: Bool = r == 3
    return
}
main()
"#;
    let call_line = line_of(source, "r: &Int = fs[i](&pb)");

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E4023"
                && diagnostic
                    .span
                    .is_some_and(|span| span.start.line == call_line)
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "动态下标fs[i]无法静态确定callable，返回&Int的调用行 `{call_line}` 必须保守E4023且不得静默/E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_destructure_closure_shadows_module_getter_and_borrows_first_argument() {
    // Arrange: tuple destructuring locally binds get to a lambda borrowing its first argument.
    // A module-level get exists with the same name but returns &b.x; it must not be reused.
    let source = r#"OwnedPoint: Type = { x: Int, y: Int, keep: Vec(Int) }
get: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => &b.x
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, 2, [3])
    pb: OwnedPoint = OwnedPoint(7, 8, [9])
    (get, unused) = ((a: &OwnedPoint, b: &OwnedPoint) => &a.x, 0)
    r: &Int = get(&pa, &pb)
    moved: OwnedPoint = pa
    value: Bool = r == 1
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert: local destructured lambda returns &a.x, so live Move pa must be E2018.
    assert!(
        diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "E2018" && diagnostic.message.contains("pa")
        }),
        "解构绑定的局部get遮蔽模块getter后应追踪局部lambda来源&a.x，Move pa必须E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_destructure_closure_shadowing_does_not_borrow_second_argument() {
    // Arrange: same shadowed local get borrows only first actual pa; moving second actual pb is safe.
    let source = r#"OwnedPoint: Type = { x: Int, y: Int, keep: Vec(Int) }
get: (a: &OwnedPoint, b: &OwnedPoint) -> &Int = (a, b) => &b.x
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(1, 2, [3])
    pb: OwnedPoint = OwnedPoint(7, 8, [9])
    (get, unused) = ((a: &OwnedPoint, b: &OwnedPoint) => &a.x, 0)
    r: &Int = get(&pa, &pb)
    moved: OwnedPoint = pb
    value: Bool = r == 1
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert: must never borrow pb via the obsolete module getter summary.
    assert!(
        diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code != "E2018"),
        "局部get来源是&a.x而非模块getter的&b.x，Move pb不得误E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_destructure_non_callable_values_do_not_report_borrow_provenance() {
    // Arrange: ordinary tuple destructuring values are not callables; no E4023/E2018 should appear.
    let source = r#"main: () -> Void = {
    (x, y) = (1, 2)
    value: Bool = x == 1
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
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E4023" | "E2018")),
        "非callable元组解构绑定必须保持普通值语义，不得报E4023/E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_dict_stored_callable_reports_e4023() {
    // Arrange: Dict value is a function returning &pa.x; indexing yields a runtime-selected callable.
    let source = r#"OwnedPoint: Type = { x: Int, y: Int, keep: Vec(Int) }
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(3, 4, [5])
    d: Dict(String, (p: &OwnedPoint) -> &Int) = {"f": (p: &OwnedPoint) => &p.x}
    r: &Int = d["f"](&pa)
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
        diagnostics.iter().any(|diagnostic| diagnostic.code == "E4023")
        && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "Dict值中的Ref返回callable经key索引调用不可静默；当前至少保守E4023且不误E2018/E1002，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_dict_pure_values_do_not_report_provenance() {
    // Arrange: ordinary Dict(String, Int) indexing is not a borrowed-return callable.
    let source = r#"main: () -> Void = {
    d: Dict(String, Int) = {"a": 1}
    v: Int = d["a"]
    value: Bool = v == 1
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
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E4023" | "E2018")),
        "Dict纯值索引不得报借用来源E4023/E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_dict_nonref_callable_does_not_report_provenance() {
    // Arrange: Dict callable returns Int by value, so no borrow provenance obligation exists.
    let source = r#"OwnedPoint: Type = { x: Int, y: Int, keep: Vec(Int) }
main: () -> Void = {
    pa: OwnedPoint = OwnedPoint(3, 4, [5])
    d: Dict(String, (p: &OwnedPoint) -> Int) = {"f": (p: &OwnedPoint) => p.x}
    v: Int = d["f"](&pa)
    value: Bool = v == 3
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
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E4023" | "E2018")),
        "Dict中返回值Int的非Ref函数不得误报借用来源E4023/E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_callable_struct_field_sibling_write_allowed() {
    // Arrange: get through Holder.f borrows argument.x only; pb.y is a disjoint sibling.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
Holder: Type = { f: (p: &Owned) -> &Int }
main: () -> Void = {
    get: (p: &Owned) -> &Int = (p) => &p.x
    h: Holder = Holder(get)
    mut pb: Owned = Owned(3, 4, [5])
    r: &Int = h.f(&pb)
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
        "Holder.f精确映射get只借.x，写兄弟pb.y及后续读取r应零诊断，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_callable_struct_field_allows_nll_move_after_last_use() {
    // Arrange: callable field result last used before moving actual borrowed argument pb.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
Holder: Type = { f: (p: &Owned) -> &Int }
main: () -> Void = {
    get: (p: &Owned) -> &Int = (p) => &p.x
    h: Holder = Holder(get)
    pb: Owned = Owned(3, 4, [5])
    r: &Int = h.f(&pb)
    value: Bool = r == 3
    moved: Owned = pb
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "Holder.f结果最后使用后Move实参pb应NLL允许且零诊断，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_callable_struct_field_allows_unrelated_owner_move() {
    // Arrange: Holder.f maps to pb only; pa is unrelated and may move while r lives.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
Holder: Type = { f: (p: &Owned) -> &Int }
main: () -> Void = {
    get: (p: &Owned) -> &Int = (p) => &p.x
    h: Holder = Holder(get)
    pa: Owned = Owned(1, 2, [3])
    pb: Owned = Owned(3, 4, [5])
    r: &Int = h.f(&pb)
    moved: Owned = pa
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
        "Holder.f结果仅来自pb，Move无关pa应零诊断，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_callable_struct_field_multi_origin_rejects_second_owner_move() {
    // Arrange: field holds multi-origin pick lambda; mapping must retain both actual owners.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
PickHolder: Type = { f: (a: &Owned, b: &Owned) -> &Int }
main: () -> Void = {
    pick: (a: &Owned, b: &Owned) -> &Int = (a, b) => if a.x > b.x { &a.x } else { &b.x }
    h: PickHolder = PickHolder(pick)
    pa: Owned = Owned(1, 2, [3])
    pb: Owned = Owned(3, 4, [5])
    r: &Int = h.f(&pa, &pb)
    moved: Owned = pb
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
        }) && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E4023")),
        "PickHolder.f复用多来源pick摘要，live期间Move第二owner pb必须E2018且无E4023/E1002，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_callable_array_static_index_allows_nll_move() {
    // Arrange: fs[0] precisely resolves get; after last use of its result pb may move.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
main: () -> Void = {
    get: (p: &Owned) -> &Int = (p) => &p.x
    fs: Vec((p: &Owned) -> &Int) = [get]
    pb: Owned = Owned(3, 4, [5])
    r: &Int = fs[0](&pb)
    value: Bool = r == 3
    moved: Owned = pb
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.is_empty(),
        "静态数组fs[0]复用get摘要，结果最后使用后Move pb应NLL允许且零诊断，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_callable_mutable_struct_container_reports_e4023() {
    // Arrange: mutable Holder can rebind field f; do not assume initial lambda identity stable.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
Holder: Type = { f: (p: &Owned) -> &Int }
main: () -> Void = {
    get: (p: &Owned) -> &Int = (p) => &p.x
    mut h: Holder = Holder(get)
    pb: Owned = Owned(3, 4, [5])
    r: &Int = h.f(&pb)
    moved: Owned = pb
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| diagnostic.code == "E4023")
        && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "可变Holder容器返回Ref的字段调用不得当作稳定摘要，必须保守E4023且无误E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_callable_struct_field_reassignment_reports_e4023() {
    // Arrange: writing h.f changes stored callable identity; subsequent h.f call is unresolved.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
Holder: Type = { f: (p: &Owned) -> &Int }
main: () -> Void = {
    get_x: (p: &Owned) -> &Int = (p) => &p.x
    get_y: (p: &Owned) -> &Int = (p) => &p.y
    mut h: Holder = Holder(get_x)
    h.f = get_y
    pb: Owned = Owned(3, 4, [5])
    r: &Int = h.f(&pb)
    moved: Owned = pb
    value: Bool = r == 4
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| diagnostic.code == "E4023")
        && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "字段h.f重赋后旧lambda身份失效，现存调用返回Ref必须保守E4023而非误用旧摘要E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_callable_array_element_reassignment_reports_e4023() {
    // Arrange: mutable array element write invalidates statically captured slot identity.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
main: () -> Void = {
    get_x: (p: &Owned) -> &Int = (p) => &p.x
    get_y: (p: &Owned) -> &Int = (p) => &p.y
    mut fs: Vec((p: &Owned) -> &Int) = [get_x]
    fs[0] = get_y
    pb: Owned = Owned(3, 4, [5])
    r: &Int = fs[0](&pb)
    moved: Owned = pb
    value: Bool = r == 4
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| diagnostic.code == "E4023")
        && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "数组元素fs[0]重赋后静态身份失效，现存索引调用返回Ref必须保守E4023而非误E2018，实际: {diagnostics:?}"
    );
}

#[test]
fn test_returned_borrow_callable_moved_struct_container_reports_e4023() {
    // Arrange: MoveHolder owns Vec payload so assigning it by value moves h; old field
    // identity must not remain usable after that move.
    let source = r#"Owned: Type = { x: Int, y: Int, keep: Vec(Int) }
MoveHolder: Type = { f: (p: &Owned) -> &Int, keep: Vec(Int) }
main: () -> Void = {
    get: (p: &Owned) -> &Int = (p) => &p.x
    h: MoveHolder = MoveHolder(get, [1])
    pb: Owned = Owned(3, 4, [5])
    moved: MoveHolder = h
    r: &Int = h.f(&pb)
    value: Bool = r == 3
    return
}
main()
"#;

    // Act
    let diagnostics = check_diagnostics(source);

    // Assert
    assert!(
        diagnostics.iter().any(|diagnostic| diagnostic.code == "E4023")
        && diagnostics
            .iter()
            .all(|diagnostic| !matches!(diagnostic.code.as_str(), "E1002" | "E2018")),
        "MoveHolder变量h移走后字段闭包身份失效，后续h.f返回Ref必须保守E4023且不误E2018，实际: {diagnostics:?}"
    );
}
