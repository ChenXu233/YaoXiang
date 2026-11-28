//! 限定调用形态的 E1113 证据判定（issue #558；RFC-039 D62 / SPEC type-system §7.1）
//!
//! 整体导入（`use lib` / `use lib as l`）后的限定调用 `lib.f(y)(42)` 与裸名导入
//! （issue #539，`use lib.{f}`）承担**同一组义务**：义务按参数成立、不按调用形态
//! 区分，q=0 形参吃到运行期值必须报 E1113（SPEC type-system §7.1 的调用侧义务
//! 无跨模块豁免；RFC-039 D62 已裁决「f(y) 无证据从静默通过变编译错误」）。
//!
//! 病史面：issue #539 修裸名导入时把限定形态登记为「保持不判的边界」（其提交
//! 记录原文「模块限定调用——需值命名空间限定名条目 → 另案 #558」）；修前限定
//! 双形态（`use lib` 与 `use lib as l`）对运行期实参 0 诊断静默放行（2026-11-29
//! HEAD 探针实测）。本文件把限定键事实登记与判定消费**直驱**钉住：定义方走
//! `orchestrator::extract_module_info`（生产唯一导出构造点），导入方走
//! `TypeChecker::check_module_collect_all` 的 `process_use_stmt`（生产唯一导入
//! 入口，#539 的 import_binding 同点）——手工构造登记数据不算证据。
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
use crate::frontend::module::ModuleInfo;

/// 被导入单元：const 泛型柯里函数 `f`（q=0 首层）+ 无 q=0 的普通柯里函数 `g`。
const LIB_SOURCE: &str =
    "f: (N: Int) -> (n: N) -> Int = (n) => n\ng: (a: Int) -> (b: Int) -> Int = (b) => b\n";

/// 用**生产导出构造点**把 lib 源码变成模块导出面（q=0 事实随导出携带）。
fn lib_module() -> ModuleInfo {
    let tokens = tokenize(LIB_SOURCE).expect("lib 源码必须可词法分析");
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "lib 源码必须可解析：{:?}",
        parsed.errors
    );
    orchestrator::extract_module_info(
        "lib",
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    )
}

/// 走真实入口检查流程：模块注册 → `use` 解析（process_use_stmt）→ 三遍检查。
fn check_entry(source: &str) -> TypeCheckResult {
    let tokens = tokenize(source).expect("入口源码必须可词法分析");
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "入口源码必须可解析：{:?}",
        parsed.errors
    );
    let mut checker = TypeChecker::new("entry");
    checker.env().module_registry.register(lib_module());
    checker.check_module_collect_all(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    )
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
