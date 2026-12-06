//! L3-1 收尾：lower 的类型表按**身份**取（同名跨模块）
//!
//! 判据（类型身份；设计 §2.5 执行口径「身份不得从名字串反解」）：
//! - 字段索引按类型身份取该定义自己的字段序（a.T{b} 与 b.T{x,y} 各用各的）；
//! - 和类型变体序按类型身份取（a.Color{red,blue} 与 b.Color{green,cyan} 各用各的）。
//!
//! 红态：旧实现（裸名 last-wins）下两个夹具分别报 E3005「无法解析字段索引」
//! 与 unsupported 变体——两个同名定义共用一条表项。

use super::driver::{make_script_project, run_merged_slot_values, run_multi};

/// 字段序不同的两个同名结构体：a.T 只有 v，b.T 是 x 在前、y 在后。
const STRUCT_A: &str = "T: Type = { v: Float }\n";
const STRUCT_B: &str = "T: Type = { x: Float, y: Float }\n";

#[test]
fn test_multifile_same_named_struct_field_index_uses_definition() {
    // Arrange - 两个同名类型经别名导入，各自字段位置不同（v=0 / y=1）
    let main = "use a.{T}\nuse b.{T as TB}\n\nt = T(9.0)\nu = TB(1.0, 2.0)\ntv = t.v\nuy = u.y\n";
    let (_dir, entry) =
        make_script_project(&[("a.yx", STRUCT_A), ("b.yx", STRUCT_B), ("main.yx", main)]);

    // Act
    let outcome = run_multi(&entry).expect("driver run failed");

    // Assert - 两种字段访问都按各自定义解析（旧实现缺 v 或 y 即 E3005）
    assert!(
        outcome.failure.is_none(),
        "同名跨模块类型的字段访问必须按身份取各自字段序：{:?}",
        outcome.failure
    );
    let values = run_merged_slot_values(outcome.module.expect("must produce IR"));
    assert!(
        values.iter().any(|v| v == "Float(9.0)"),
        "t.v 必须是 a.T 的 v（9.0），实际全局值：{values:?}"
    );
    assert!(
        values.iter().any(|v| v == "Float(2.0)"),
        "u.y 必须是 b.T 的第二个字段 y（2.0），实际全局值：{values:?}"
    );
}

/// 变体名不重叠的两个同名和类型：a.Color{red,blue}、b.Color{green,cyan}。
const SUM_A: &str = "Color: Type = {\n    red: () -> Color,\n    blue: () -> Color,\n}\n";
const SUM_B: &str = "Color: Type = {\n    green: () -> Color,\n    cyan: () -> Color,\n}\n";

#[test]
fn test_multifile_same_named_sum_variants_use_definition() {
    // Arrange - 两个同名和类型经别名导入，变体名互不相同（裸名表只有一条）
    let main = "use a.{Color as ColorA}\nuse b.{Color as ColorB}\n\nca = ColorA.red()\ncb = ColorB.green()\nra = match ca {\n    red() -> 1,\n    blue() -> 2,\n}\nrb = match cb {\n    green() -> 3,\n    cyan() -> 4,\n}\n";
    let (_dir, entry) = make_script_project(&[("a.yx", SUM_A), ("b.yx", SUM_B), ("main.yx", main)]);

    // Act
    let outcome = run_multi(&entry).expect("driver run failed");

    // Assert - 两次 match 各按自己的变体序编译（旧实现共用一条表项即 unsupported）
    assert!(
        outcome.failure.is_none(),
        "同名跨模块和类型的变体匹配必须按身份取各自变体序：{:?}",
        outcome.failure
    );
    let values = run_merged_slot_values(outcome.module.expect("must produce IR"));
    assert!(
        values.iter().any(|v| v == "Int(1)"),
        "a.Color.red 必须命中 a 的变体序（ra=1），实际全局值：{values:?}"
    );
    assert!(
        values.iter().any(|v| v == "Int(3)"),
        "b.Color.green 必须命中 b 的变体序（rb=3），实际全局值：{values:?}"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 4.9.11 P3：相等口径切到「shape ∧ identity ∧ 实参」——幽灵实参参与判等
// ─────────────────────────────────────────────────────────────────────────────
//
// `Phantom(T) = { x: Int }` 的形参**不出现**在任何字段里（幽灵实参）。旧口径
// `identity + 字段表` 下 `Phantom(Int)` 与 `Phantom(String)` 相等 ⇒ 互赋静默通过；
// 新口径比 `args` ⇒ 必须报 E1002。这三条用例是该翻转的判据（含正控与 const 形态）。

const PHANTOM_UNUSED: &str = "use std.assert\n\nPhantom: (T: Type) -> Type = { x: Int }\n";

#[test]
fn test_phantom_type_arg_instances_are_not_assignable() {
    // Arrange - 形参 T 未被字段使用；两个不同实参的实例互赋
    let main = "use lib.{Phantom}\n\nmain: () -> Void = {\n    a: Phantom(Int) = Phantom(1)\n    b: Phantom(String) = a\n    assert.assert(b.x == 1, \"unreachable when rejected\")\n}\n\nmain()\n";
    let (_dir, entry) = super::check_rootless_mono::make_rootless_project(&[
        ("lib.yx", PHANTOM_UNUSED),
        ("main.yx", main),
    ]);

    // Act
    let outcome = super::check_rootless_mono::run_check(&entry).expect("driver run failed");
    let codes = super::check_rootless_mono::check_codes(&outcome, "main.yx");

    // Assert - 幽灵实参不同 ⇒ 不同实例，互赋必须报类型不符
    assert!(
        codes.iter().any(|c| c == "E1002"),
        "Phantom(Int) 与 Phantom(String) 的实参不同，形参未被字段使用也不得判等（旧口径会把它们判成同一类型）: {codes:?}"
    );
}

const PHANTOM_USED: &str = "use std.assert\n\nPhantom2: (T: Type) -> Type = { x: T }\n";

#[test]
fn test_phantom_positive_control_same_arg_still_assignable() {
    // Arrange - 正控：同一实参的两个实例互赋（口径切换不得把合法赋值打红）
    let main = "use lib.{Phantom2}\n\nmain: () -> Void = {\n    a: Phantom2(Int) = Phantom2(1)\n    b: Phantom2(Int) = a\n    assert.assert(b.x == 1, \"same-arg assignment must stay accepted\")\n}\n\nmain()\n";
    let (_dir, entry) = super::check_rootless_mono::make_rootless_project(&[
        ("lib.yx", PHANTOM_USED),
        ("main.yx", main),
    ]);

    // Act
    let outcome = super::check_rootless_mono::run_check(&entry).expect("driver run failed");
    let codes = super::check_rootless_mono::check_codes(&outcome, "main.yx");

    // Assert - 同一实参 ⇒ 同一实例，不得误报
    assert!(
        !codes.iter().any(|c| c == "E1002"),
        "同实参实例互赋必须继续通过（正控）: {codes:?}"
    );
}

// Assert-only 夹具：const 形参 `N` 在 **AST 类型位置**出现在 `Assert(N > 0)` 里（因此过 E1094），
// 但实例化后该字段的 MonoType 是 `<const-expr>` 占位 —— 两个实例的字段表逐字节相同，
// 互赋是否被拒只取决于 const 实参。
//
// 复核曾对「该形态不可达」提出质疑，probe 结果：**可达**。早先观察到的 E1053 来自用例自己的
// 字段访问（`b: Wrap(2)` 后取 `b.x`），不是实例化产物；改为函数形参互赋后只报 E1002
// （`Expected type 'Wrap(int64::1)', found type 'Wrap(int64::2)'`），见本笔提交信息里的 probe。
const WRAP_ASSERT_ONLY: &str =
    "use std.assert\n\nWrap: (N: Int) -> Type = {\n    _assert_n: Assert(N > 0),\n    x: Int,\n}\n";

#[test]
fn test_assert_only_const_arg_instances_are_not_assignable() {
    // Arrange — const 形参只出现在 Assert 里；两个不同实参的实例经函数形参互赋。
    // 只做赋值（不取字段）：本用例只钉「互赋是否被拒」，与字段访问面无关。
    // 用函数形参做互赋（不经构造器调用）：判据只关于「Wrap(2) 能否当 Wrap(1) 传」。
    let main = "use lib.{Wrap}\n\ntake1: (a: Wrap(1)) -> Void = (a) => {}\n\ntake2: (b: Wrap(2)) -> Void = (b) => {\n    take1(b)\n}\n\nmain: () -> Void = {}\n\nmain()\n";
    let (_dir, entry) = super::check_rootless_mono::make_rootless_project(&[
        ("lib.yx", WRAP_ASSERT_ONLY),
        ("main.yx", main),
    ]);

    // Act
    let outcome = super::check_rootless_mono::run_check(&entry).expect("driver run failed");

    // Assert ①：夹具本身合法——两个文件都不得有 E1094（const 参数未被类型位置引用）
    // 或 E1053（非结构体字段访问）：否则本用例证明的不是相等口径。
    let lib_codes = super::check_rootless_mono::check_codes(&outcome, "lib.yx");
    let main_codes = super::check_rootless_mono::check_codes(&outcome, "main.yx");
    for (file, file_codes) in [("lib.yx", &lib_codes), ("main.yx", &main_codes)] {
        assert!(
            !file_codes.iter().any(|c| c == "E1094"),
            "{file} 不得有 E1094（const 形参必须在类型位置被引用，夹具才合法）: {file_codes:?}"
        );
        assert!(
            !file_codes.iter().any(|c| c == "E1053"),
            "{file} 不得有 E1053（否则说明该形态根本不是 Struct 互赋判等）: {file_codes:?}"
        );
    }
    // Assert ②：const 实参不同的实例互赋必须报类型不符
    assert!(
        main_codes.iter().any(|c| c == "E1002"),
        "Wrap(1) 与 Wrap(2) 的 const 实参不同 ⇒ 不同实例，互赋必须报类型不符: {main_codes:?}"
    );
}
