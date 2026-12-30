//! 限定调用形态的 E1113 证据判定（issue #558；量词读数 / SPEC type-system §7.1）
//!
//! 整体导入（`use lib` / `use lib as l`）后的限定调用 `lib.f(y)(42)` 与裸名导入
//! （issue #539，`use lib.{f}`）承担**同一组义务**：义务按参数成立、不按调用形态
//! 区分，q=0 形参吃到运行期值必须报 E1113（SPEC type-system §7.1 的调用侧义务
//! 无跨模块豁免；量词读数已裁决「f(y) 无证据从静默通过变编译错误」）。
//!
//! 病史面：issue #539 修裸名导入时把限定形态登记为「保持不判的边界」（其提交
//! 记录原文「模块限定调用——需值命名空间限定名条目 → 另案 #558」）；修前限定
//! 双形态（`use lib` 与 `use lib as l`）对运行期实参 0 诊断静默放行（2026-11-29
//! HEAD 探针实测）。本文件把限定键事实登记与判定消费**直驱**钉住：定义方走
//! `orchestrator::extract_module_info`（生产唯一导出构造点），导入方走
//! `TypeChecker::check_module_collect_all` 的 `process_use_stmt`（生产唯一导入
//! 入口，#539 的 import_binding 同点）——手工构造登记数据不算证据。
//!
//! 第三接线点（`use path.{sub}` 的 SubModule 命名空间臂）单独成面：子模块头
//! `sub.f(y)(42)` 修前同样 0 诊断静默放行（2026-11-29 修前态 222351314 实测，
//! 修复提交 290ba533f 的提交记录同载）——限定键 `lib.sub.f` 的值/槽位条目双双
//! 缺项，判定入口即 NotTarget。夹具构造披露（缺口如实说明）：
//! `orchestrator::extract_module_info` 的 items 遍历只产 `TypeDefinition` /
//! `Assign` 两臂导出（其余 `_ => {}` 兜底），yx 源的嵌套模块**不产生**
//! SubModule 导出——lib 上的 SubModule 导出项
//! 按仓库内唯一生产构造点（`registry.rs` `register_std_modules` 的 std 子模块臂）
//! 同款字段手工挂上；子模块本体 `lib.sub` 的导出面仍走 `extract_module_info`
//! 生产构造点——判定所消费的 `const_binders` / `call_site_params` 无一是手工构造。
//!
//! 12 形态 CLI 矩阵（290ba533f 提交记录）的 sema 层直驱补面同文件钉住：
//! 双 use 共存（整体 + 别名各一调用点，各报 1 条 E1113，同键二次登记无害）、
//! 值环境证据（局部常量绑定 → 特化对齐 E1002）、Γ 等式证据（零诊断）、
//! 裸名字面量（零诊断）。
//!
//! 防误伤矩阵同文件钉住：字面量实参 / 无 q=0 义务的普通柯里函数不报；
//! 命名实参形态照判；特化对齐（类型不匹配）与非限定形态同判 E1002；
//! 裸名形态 E1113 不回归（对照锚）。

use crate::frontend::core::lexer::tokenize;
use crate::frontend::core::parser::parse_with_probe;
use crate::frontend::core::sema::checker::TypeChecker;
use crate::frontend::core::sema::probe::{SemanticProbe, TypeLevelNamespace};
use crate::frontend::core::sema::TypeCheckResult;
use crate::frontend::module::orchestrator;
use crate::frontend::module::{Export, ExportKind, ModuleInfo};

/// 被导入单元：const 泛型柯里函数 `f`（q=0 首层）+ 无 q=0 的普通柯里函数 `g`。
const LIB_SOURCE: &str =
    "f: (N: Int) -> (n: N) -> Int = (n) => n\ng: (a: Int) -> (b: Int) -> Int = (b) => b\n";

/// 子模块本体（`lib.sub`）源码：与 lib 的 `f` 同形（q=0 首层 const 泛型柯里）。
const SUB_SOURCE: &str = "f: (N: Int) -> (n: N) -> Int = (n) => n\n";

/// 用**生产导出构造点**把 yx 源码变成模块导出面（q=0 事实随导出携带）。
pub(super) fn module_from_source(
    module_key: &str,
    source: &str,
) -> ModuleInfo {
    let tokens = tokenize(source).unwrap_or_else(|error| {
        panic!("模块 {module_key} 源码必须可词法分析：\n{source}\n{error:?}")
    });
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "模块 {module_key} 源码必须可解析：{:?}\n{source}",
        parsed.errors
    );
    orchestrator::extract_module_info(
        module_key,
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    )
}

/// lib 的导出面（q=0 事实随导出携带）。
fn lib_module() -> ModuleInfo {
    module_from_source("lib", LIB_SOURCE)
}

/// 子模块本体 `lib.sub` 的导出面——**生产导出构造点**（与 lib 同一函数），
/// `f` 的 q=0 事实（`const_binders` / `call_site_params`）随导出携带。
fn sub_module() -> ModuleInfo {
    module_from_source("lib.sub", SUB_SOURCE)
}

/// 带子模块命名空间头的 lib 导出面。
///
/// 构造披露（缺口如实说明）：`orchestrator::extract_module_info` 的 items 遍历
/// 只产 `TypeDefinition` / `Assign` 两臂导出（其余 `_ => {}` 兜底），yx 源的
/// 嵌套模块不产生 SubModule 导出。SubModule 导出项按仓库内唯一生产构造点
/// （`registry.rs` `register_std_modules` 的 std 子模块臂）同款字段手工挂上；
/// 子模块本体 `lib.sub` 的导出面（q=0 事实随行）仍走 `extract_module_info`
/// 生产构造点——判定所消费的事实无一是手工构造。
fn lib_with_sub_module() -> ModuleInfo {
    let mut lib = lib_module();
    lib.add_submodule("sub".to_string());
    lib.add_export(Export {
        name: "sub".to_string(),
        full_path: "lib.sub".to_string(),
        kind: ExportKind::SubModule,
        signature: "Module".to_string(),
        mono_type: None,
        type_params: None,
        param_names: None,
        type_param_bounds: None,
        borrow_summary: None,
        type_payload: None,
        definition_span: None,
        predicate_def: None,
        proof_fn_params: None,
        const_binders: Vec::new(),
        call_site_params: Vec::new(),
    });
    lib
}

/// 走真实入口检查流程：模块注册（多份注入）→ `use` 解析（process_use_stmt）
/// → 三遍检查。
pub(super) fn check_entry_with_modules(
    source: &str,
    modules: Vec<ModuleInfo>,
) -> TypeCheckResult {
    let tokens = tokenize(source).expect("入口源码必须可词法分析");
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "入口源码必须可解析：{:?}",
        parsed.errors
    );
    let mut checker = TypeChecker::new("entry");
    for module in modules {
        checker.env().module_registry.register(module);
    }
    let method_bindings = checker.env().module_registry.all_method_bindings();
    checker.env().method_bindings.extend(method_bindings);
    checker.check_module_collect_all(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    )
}

/// 单模块（lib）形态的入口检查：整体导入 / 别名 / 裸名用例的同一夹具。
fn check_entry(source: &str) -> TypeCheckResult {
    check_entry_with_modules(source, vec![lib_module()])
}

/// 取全部诊断码（错误 + 诊断级 warning 都在此列；死代码族 W1xxx 在 driver 层，
/// 不进本结果）。
fn codes_of(result: &TypeCheckResult) -> Vec<&str> {
    result
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code.as_str())
        .collect()
}

/// 整体导入 + 限定调用，实参 `y` 是运行期形参 ⇒ 恰一条 E1113，位置指向该实参。
///
/// 与裸名形态（issue #539）同码同义：义务按 q=0 参数成立，限定名不豁免。
#[test]
fn test_returned_borrow_imports_use_signature_and_bound_arguments() {
    // Arrange
    let lib = module_from_source(
        "origin",
        "choose: (ignore: &Int, selected: &Int) -> &Int = (ignore, selected) => selected",
    );
    for (import, target) in [
        ("use origin as m", "m.choose"),
        ("use origin.{choose as read}", "read"),
    ] {
        let src = format!("{import}\nmain: () -> Void = {{ mut a = 1; b = 2; r = {target}(selected = &a, ignore = &b); a = 3; v = r; return }}\nmain()");

        // Act
        let result = check_entry_with_modules(&src, vec![lib.clone()]);

        // Assert
        assert!(
            result
                .diagnostics
                .iter()
                .any(|d| d.code == "E2018" && d.span.is_some()),
            "the exported source must track a despite named argument order: {src} {:?}",
            result.diagnostics
        );
    }
}

#[test]
fn test_returned_borrow_import_rejects_missing_signature_evidence() {
    // Arrange
    let mut lib = module_from_source("origin", "get: (p: &Int) -> &Int = (p) => p");
    lib.exports
        .get_mut("get")
        .expect("get export")
        .borrow_summary = None;
    let src = "use origin as m\nmain: () -> Void = { a = 1; r = m.get(&a); return }\nmain()";

    // Act
    let result = check_entry_with_modules(src, vec![lib]);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4023" && d.span.is_some()),
        "missing exported origins must not silently pass: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_returned_borrow_method_cross_module_invalidates_after_write() {
    // Arrange
    let lib = module_from_source(
        "origin",
        "Point: Type = { x: Int }\nPoint.get_x: (self: &Point) -> &Int = (self) => &self.x",
    );
    let src = "use origin.{Point}\nmain: () -> Void = {\n    mut p = Point(1)\n    r = p.get_x()\n    p.x = 9\n    v = r\n    return\n}\nmain()\n";

    // Act
    let result = check_entry_with_modules(src, vec![lib]);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| { d.code == "E2018" && d.span.is_some_and(|span| !span.is_dummy()) }),
        "a valid exported method borrow must be invalidated by a write to its field: {:?}",
        result.diagnostics
    );
    assert!(
        !result.diagnostics.iter().any(|d| d.code == "E4023"),
        "a valid exported method borrow summary must not be rejected as Unproven: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_returned_borrow_method_missing_cross_module_summary_fails_closed() {
    // Arrange
    let mut lib = module_from_source(
        "origin",
        "Point: Type = { x: Int }\nPoint.get_x: (self: &Point) -> &Int = (self) => &self.x",
    );
    lib.method_borrow_summaries.clear();
    let src = "use origin.{Point}\nmain: () -> Void = {\n    mut p = Point(1)\n    r = p.get_x()\n    p.x = 9\n    v = r\n    return\n}\nmain()\n";

    // Act
    let result = check_entry_with_modules(src, vec![lib]);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| { d.code == "E4023" && d.span.is_some_and(|span| !span.is_dummy()) }),
        "a missing exported method borrow summary must fail closed as E4023: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_qualified_const_call_with_runtime_arg_reports_e1113() {
    // Arrange — 整体导入，调用在 y 可见的作用域内（Γ 等式屏障不隔断本帧形参）
    let source = "use lib\n\nouter: (y: Int) -> Int = {\n    r: Int = lib.f(y)(42)\n    r\n}\n";

    // Act
    let result = check_entry(source);

    // Assert
    let codes = codes_of(&result);
    assert_eq!(
        codes,
        vec!["E1113"],
        "限定调用 lib.f(y)(42) 对运行期实参应恰报一条 E1113（与非限定形态同码）；实际: {:?}",
        codes
    );
    let diagnostic = &result.diagnostics[0];
    assert!(
        diagnostic.message.contains("'N'"),
        "诊断必须点名缺证据的编译期值参数 N；实际: {}",
        diagnostic.message
    );
    assert_eq!(
        diagnostic.span.map(|span| span.start.line),
        Some(4),
        "诊断应落在第 4 行 `lib.f(y)` 的实参 y 处（与裸名形态同位语义，不是声明处或调用整体）"
    );
}

/// 别名整体导入（`use lib as l`）的限定键与裸别名无关（判定按 `{module_key}.{f}`
/// 查表）——同组事实必须同样可达。
#[test]
fn test_qualified_const_call_with_alias_import_reports_e1113() {
    // Arrange — 别名导入：`l.f(...)` 的被调名仍是 `lib.f`
    let source = "use lib as l\n\nouter: (y: Int) -> Int = {\n    r: Int = l.f(y)(42)\n    r\n}\n";

    // Act
    let result = check_entry(source);

    // Assert
    let codes = codes_of(&result);
    assert_eq!(
        codes,
        vec!["E1113"],
        "别名限定调用 l.f(y)(42) 应与 lib.f(y)(42) 同判 E1113（键按模块路径，别名不影响事实可达性）；实际: {:?}",
        codes
    );
}

/// 防误伤①：字面量实参构成编译期证据，限定形态不得报 E1113。
#[test]
fn test_qualified_const_call_with_literal_arg_is_accepted() {
    // Arrange — 实参 42 是闭项，证据齐备
    let source = "use lib\n\nouter: (y: Int) -> Int = {\n    r: Int = lib.f(42)(42)\n    r\n}\n";

    // Act
    let result = check_entry(source);

    // Assert
    let codes = codes_of(&result);
    assert!(
        codes.is_empty(),
        "限定调用的字面量实参有编译期证据，不得报任何诊断；实际: {:?}",
        codes
    );
}

/// 命名实参指向 q=0 槽（实参无证据）：证据判定照判——「不支持特化」不是跳过理由
/// （与裸名形态 `f(N = y)` 同判，见 compile_time_evidence.rs 的命名锚）。
#[test]
fn test_qualified_const_call_with_named_runtime_arg_reports_e1113() {
    // Arrange — 命名实参按槽位名 N 入位，实参 y 是运行期值
    let source = "use lib\n\nouter: (y: Int) -> Int = {\n    r: Int = lib.f(N = y)(42)\n    r\n}\n";

    // Act
    let result = check_entry(source);

    // Assert
    let codes = codes_of(&result);
    assert!(
        codes.contains(&"E1113"),
        "命名实参 lib.f(N = y) 的运行期实参应报 E1113（命名形态不豁免证据判定）；实际: {:?}",
        codes
    );
}

/// 防误伤②：无 q=0 义务的普通柯里函数，限定调用不受本判定影响。
#[test]
fn test_qualified_plain_curried_call_is_accepted() {
    // Arrange — `g` 无 const_binders，运行期实参走普通类型检查
    let source = "use lib\n\nouter: (y: Int) -> Int = {\n    r: Int = lib.g(y)(y)\n    r\n}\n";

    // Act
    let result = check_entry(source);

    // Assert
    let codes = codes_of(&result);
    assert!(
        codes.is_empty(),
        "普通函数的限定调用没有 q=0 证据义务，不得误报；实际: {:?}",
        codes
    );
}

/// 防误伤④：特化对齐——字面量实参但内层类型不匹配，与非限定形态同判 E1002
/// （`lib.f(3)` 的 `n: N` 定成 `int64::3`，内层实参 `4` 不匹配）。
#[test]
fn test_qualified_const_call_type_mismatch_reports_e1002() {
    // Arrange — 外层字面量 3（证据齐备），内层 4 撞单值类型
    let source = "use lib\n\nouter: (y: Int) -> Int = {\n    r: Int = lib.f(3)(4)\n    r\n}\n";

    // Act
    let result = check_entry(source);

    // Assert
    let codes = codes_of(&result);
    assert_eq!(
        codes,
        vec!["E1002"],
        "限定调用的特化对齐应与非限定形态同判 E1002（修前该形态静默放行）；实际: {:?}",
        codes
    );
}

/// 防误伤③（对照锚）：裸名导入形态的 E1113 不回归——限定键接线不得影响
/// issue #539 已覆盖的判定路径。
#[test]
fn test_unqualified_const_call_still_reports_e1113() {
    // Arrange — 显式项导入，裸名调用（#539 形态）
    let source = "use lib.{f}\n\nouter: (y: Int) -> Int = {\n    r: Int = f(y)(42)\n    r\n}\n";

    // Act
    let result = check_entry(source);

    // Assert
    let codes = codes_of(&result);
    assert_eq!(
        codes,
        vec!["E1113"],
        "裸名形态 f(y)(42) 的 E1113 不得因限定键接线回归；实际: {:?}",
        codes
    );
}

// ── 第三接线点：use path.{sub} 的 SubModule 命名空间臂 ────────────────────
// 命名空间头 `sub` 经 module_namespaces 映射到 `lib.sub`，限定键 `lib.sub.f`
// 的值/槽位事实由 SubModule 臂的 registry 直查同构登记——与整体导入两臂同判。

/// 子模块命名空间头的限定调用，实参 `y` 是运行期形参 ⇒ 恰一条 E1113，
/// 位置指向该实参（与整体导入/裸名形态同码同位）。
#[test]
fn test_submodule_qualified_const_call_with_runtime_arg_reports_e1113() {
    // Arrange — use lib.{sub} 导入子模块头，sub.f 的 y 是运行期形参
    let source =
        "use lib.{sub}\n\nouter: (y: Int) -> Int = {\n    r: Int = sub.f(y)(42)\n    r\n}\n";

    // Act
    let result = check_entry_with_modules(source, vec![lib_with_sub_module(), sub_module()]);

    // Assert
    let codes = codes_of(&result);
    assert_eq!(
        codes,
        vec!["E1113"],
        "子模块限定调用 sub.f(y)(42) 对运行期实参应恰报一条 E1113（SubModule 臂与整体导入同构登记）；实际: {:?}",
        codes
    );
    let diagnostic = &result.diagnostics[0];
    assert!(
        diagnostic.message.contains("'N'"),
        "诊断必须点名缺证据的编译期值参数 N；实际: {}",
        diagnostic.message
    );
    assert_eq!(
        diagnostic.span.map(|span| span.start.line),
        Some(4),
        "诊断应落在第 4 行 `sub.f(y)` 的实参 y 处（与整体导入/裸名形态同位语义）"
    );
}

/// 子模块命名空间头的特化对齐——字面量实参但内层类型不匹配，与整体导入/
/// 裸名形态同判 E1002（修前该形态静默放行，2026-11-29 修前态实测）。
#[test]
fn test_submodule_qualified_const_call_type_mismatch_reports_e1002() {
    // Arrange — 外层字面量 3（证据齐备，`n: N` 定成 `int64::3`），内层 4 撞单值类型
    let source =
        "use lib.{sub}\n\nouter: (y: Int) -> Int = {\n    r: Int = sub.f(3)(4)\n    r\n}\n";

    // Act
    let result = check_entry_with_modules(source, vec![lib_with_sub_module(), sub_module()]);

    // Assert
    let codes = codes_of(&result);
    assert_eq!(
        codes,
        vec!["E1002"],
        "子模块限定调用的特化对齐应与整体导入/裸名形态同判 E1002；实际: {:?}",
        codes
    );
}

// ── 12 形态 CLI 矩阵（290ba533f 提交记录）的 sema 层直驱补面 ─────────────

/// 双 use 共存（`use lib` + `use lib as l`）：两个调用点各报恰一条 E1113——
/// 同一限定键 `lib.f` 被两条 use 各登记一次，二次登记不得重复报、不得漏报。
#[test]
fn test_both_aliases_qualified_const_calls_report_e1113_independently() {
    // Arrange — 整体导入与别名导入共存，两个调用点各吃各的运行期实参
    let source = concat!(
        "use lib\nuse lib as l\n\n",
        "outer: (y: Int) -> Int = {\n    r: Int = lib.f(y)(42)\n    r\n}\n\n",
        "outer2: (z: Int) -> Int = {\n    r: Int = l.f(z)(42)\n    r\n}\n"
    );

    // Act
    let result = check_entry(source);

    // Assert
    let codes = codes_of(&result);
    assert_eq!(
        codes,
        vec!["E1113", "E1113"],
        "双 use 共存的两个限定调用点应各报恰一条 E1113（同键二次登记无害：不重复不漏报）；实际: {:?}",
        codes
    );
    assert_eq!(
        result.diagnostics[0].span.map(|span| span.start.line),
        Some(5),
        "第一条 E1113 应落在第 5 行 `lib.f(y)` 的实参处"
    );
    assert_eq!(
        result.diagnostics[1].span.map(|span| span.start.line),
        Some(10),
        "第二条 E1113 应落在第 10 行 `l.f(z)` 的实参处"
    );
}

/// 值环境证据（局部常量绑定 `k: Int = 7`）让外层实参有编译期值 ⇒ 特化对齐
/// 生效，内层 `y: Int` 撞单值类型 `int64::7` 报 E1002——与非限定形态
/// （compile_time_evidence.rs 的值环境单值收紧锚）同判。
#[test]
fn test_qualified_const_call_with_value_env_arg_reports_e1002() {
    // Arrange — k 是非 mut 字面量绑定（6.8.5-2a 编译期已知值），外层证据齐备
    let source = "use lib\n\nouter: (y: Int) -> Int = {\n    k: Int = 7\n    r: Int = lib.f(k)(y)\n    r\n}\n";

    // Act
    let result = check_entry(source);

    // Assert
    let codes = codes_of(&result);
    assert_eq!(
        codes,
        vec!["E1002"],
        "值环境证据应触发特化对齐：lib.f(k)(y) 的 y 撞 int64::7 应报 E1002；实际: {:?}",
        codes
    );
}

/// Γ 等式证据（分支守卫 `y == 42`）让限定调用的运行期实参在分支内有编译期值
/// ⇒ 零诊断（第四证据源对限定形态同样可达，判定函数零改动）。
#[test]
fn test_gamma_equality_qualified_call_is_accepted() {
    // Arrange — 守卫成立的分支内 `lib.f(y)(42)` 与 `lib.f(42)(42)` 同形
    let source = "use lib\n\nouter: (y: Int) -> Int = {\n    if y == 42 {\n        r: Int = lib.f(y)(42)\n        r\n    } else {\n        0\n    }\n}\n";

    // Act
    let result = check_entry(source);

    // Assert
    let codes = codes_of(&result);
    assert!(
        codes.is_empty(),
        "Γ 等式证据（y == 42）应让分支内 lib.f(y)(42) 通过，不得报任何诊断；实际: {:?}",
        codes
    );
}

/// 裸名字面量实参（`use lib.{f}` 后 `f(42)(42)`）零诊断——证据齐备的既有
/// 合法形态不得因限定键接线误伤（#539 形态的防误伤对照）。
#[test]
fn test_bare_import_const_call_with_literal_arg_is_accepted() {
    // Arrange — 显式项导入，字面量实参（闭项，证据齐备）
    let source = "use lib.{f}\n\nouter: (y: Int) -> Int = {\n    r: Int = f(42)(42)\n    r\n}\n";

    // Act
    let result = check_entry(source);

    // Assert
    let codes = codes_of(&result);
    assert!(
        codes.is_empty(),
        "裸名形态 f(42)(42) 的字面量实参有编译期证据，不得报任何诊断；实际: {:?}",
        codes
    );
}
