//! `backends::common::value` 模块的单元测试
//!
//! 覆盖 RFC-010「运行时表示与相等」中的**和类型身份**约定：
//! Enum 相等比较 `type_id`，故同一和类型名在任何时刻、任何解释器实例、
//! 任何构造顺序下都必须得到同一个 `TypeId`，否则同名类型会静默判不等。
//!
//! RFC-010 明文：运行时表示中，和类型的相等 = 类型身份 + 变体序 + 载荷逐值相等。
//!
//! 另覆盖 RFC-026 §1.1/1.2 编译期 FFI 描述值的拒绝面：LibraryRef / ExternRef
//! 没有运行时数据表示，`from_const_value` 必须返回可定位错误而非 panic。

use crate::backends::common::value::{from_const_value, RuntimeValue, TypeId};
use crate::frontend::core::types::const_data::ConstValue;

/// RFC-010：身份是**名字的确定性函数**，且不同名字不碰撞。
///
/// 断言取自 RFC-010 的「类型身份」约定（名字定身份），非当前实现输出。
#[test]
fn test_sum_type_id_deterministic_and_collision_free() {
    // Arrange：同一名字多次取、中间夹杂别的名字
    let color_first = TypeId::for_sum_name("Color");

    // Act
    let other = TypeId::for_sum_name("Other");
    let color_again = TypeId::for_sum_name("Color");

    // Assert：同名恒等、异名不等
    assert_eq!(color_first, color_again, "同名和类型必须恒得同一身份");
    assert_ne!(color_first, other, "不同和类型必须得到不同身份");
}

/// 已登记名字的 ID 不随**后续**登记而变（顺序无关）。
///
/// 契约意义：身份只由名字决定。若改成「按登记顺序分配」，先构造 `Other`
/// 的解释器会把 `Color` 排到另一个号，跨解释器比较即静默判不等。
/// 本测试只看全进程登记表是否满足该契约（单进程下单实例调用测不出
/// 「两个解释器各持一表」的旧实现差异，故这是契约锁，不是缺陷复现）。
#[test]
fn test_id_stable_under_subsequent_registrations() {
    // Arrange
    let baseline = TypeId::for_sum_name("OrderProbeA");

    // Act：掺入一批新名字，可能改变内部计数
    for i in 0..50 {
        let _ = TypeId::for_sum_name(&format!("OrderNoise{i}"));
    }

    // Assert
    assert_eq!(
        TypeId::for_sum_name("OrderProbeA"),
        baseline,
        "已登记名字的 ID 不得随后续登记而变（身份必须只由名字决定）"
    );
}

/// LibraryRef 进转换点：拒绝且诊断可定位（变体名 + 库名），不是 panic。
///
/// 病史门：此函数曾对编译期 FFI 描述值 `todo!()`——证明执行直接 panic；
/// 现与 .42 写侧（`src/middle/bytecode/file.rs`）对齐拒绝。
#[test]
fn test_from_const_value_library_ref_rejected_without_panic() {
    // Arrange
    let cv = ConstValue::LibraryRef {
        mechanism: "Native".to_string(),
        lib: "sqlite3".to_string(),
    };

    // Act
    let err = from_const_value(&cv).expect_err("编译期 FFI 描述值必须被拒绝，不得 panic 穿过去");

    // Assert
    let message = format!("{err}");
    assert!(
        message.contains("LibraryRef"),
        "诊断必须点出常量种类 LibraryRef（缺）：{message}"
    );
    assert!(
        message.contains("sqlite3"),
        "诊断必须带库名以便定位（缺）：{message}"
    );
}

/// ExternRef 进转换点：拒绝且诊断可定位（变体名 + 符号名），不是 panic。
#[test]
fn test_from_const_value_extern_ref_rejected_without_panic() {
    // Arrange
    let cv = ConstValue::ExternRef {
        mechanism: "Native".to_string(),
        lib: "sqlite3".to_string(),
        symbol: "sqlite3_open".to_string(),
    };

    // Act
    let err = from_const_value(&cv).expect_err("编译期 FFI 描述值必须被拒绝，不得 panic 穿过去");

    // Assert
    let message = format!("{err}");
    assert!(
        message.contains("ExternRef"),
        "诊断必须点出常量种类 ExternRef（缺）：{message}"
    );
    assert!(
        message.contains("sqlite3_open"),
        "诊断必须带符号名以便定位（缺）：{message}"
    );
}

/// 转换 happy path 不受拒绝面影响：Int 照常转成 RuntimeValue::Int。
#[test]
fn test_from_const_value_int_converts() {
    // Arrange
    let cv = ConstValue::Int(42);

    // Act
    let value = from_const_value(&cv).expect("Int 是运行期可表示的常量，必须转换成功");

    // Assert
    assert_eq!(
        value,
        RuntimeValue::Int(42),
        "Int(42) 必须转为 RuntimeValue::Int(42)"
    );
}

/// `RuntimeValue` 的尺寸上界是**性质**而不是实现选择：它是解释器每条指令
/// 要搬动、每个槽位要存的值类型，尺寸翻倍直接翻倍热路径内存流量。
///
/// 门：证明。① 性质：`size_of::<RuntimeValue>() <= 24`（栈上寄存器级尺寸）；
/// ② 为何必须成立：变大变体（Struct / Function / Range / OpaqueHandle）的
/// 载荷与冷热无关，用 `Box` 把冷数据移到堆上不改变任何可观察行为，而让
/// 所有寄存器槽位共享同一个紧凑尺寸；③ 最便宜的观察点：`size_of` 是编译期
/// 常量，一个断言即覆盖「有人把某个大载荷搬回内联」这一整类回归，
/// 不需要任何运行期构造。
#[test]
fn test_runtime_value_size_stays_compact() {
    // Arrange + Act：尺寸是类型固有的编译期常量，无需构造实例。
    let size = std::mem::size_of::<RuntimeValue>();

    // Assert
    assert!(
        size <= 24,
        "RuntimeValue 必须保持紧凑（<= 24 字节），实测 {size} 字节——\
         新增变体或把冷载荷搬回内联会让每条指令的寄存器搬运成倍变慢"
    );
}
