//! 泛型返回值注解统一、跨类型比较与 List/Vec/Array 容器注解测试（自 check.rs 拆分）

use super::*;

// ============ 3.20.12 / #442：注解收泛型调用返回值的两侧表示统一 ============
//
// 泛型函数调用点（monomorphize）返回的代入形态是**应用**——
// `Generic{Box, [Int64]}`；同名注解（`Box(Int)`）经 try_instantiate 展开成
// **记录** `Struct{Box, ...}`（与构造器直造值侧同形）。两侧语义相同、表示
// 不同，绑定校验直接 unify 必假拒绝：E1002 `Expected type 'Box', found type
// 'Box(int64)'`（issue #442 复现）。
//
// 修法：绑定校验前把 init 的具体应用展开成记录形态再统一（与值侧构造共用
// `expand_ctor_applications` 唯一实现）。mono 链不受影响——调用点返回位
// 代入与 instantiation_requests 均未触碰。

/// #442 主锚：带泛型类型实参的注解收泛型函数调用结果，零诊断。
#[test]
fn test_check_generic_call_result_binds_generic_annotated_type() {
    // Arrange: 泛型类型 Box + 泛型构造函数 make_box（声明返回位 `Box(T)`）；
    // `b: Box(Int) = make_box(9)` 是 issue #442 的假拒绝形态——修前报
    // E1002 Expected type 'Box', found type 'Box(int64)'。
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "generic_call_annotated_result.yx",
        "Box: (T: Type) -> Type = { value: T, tag: Int }\n\
         make_box: (T: Type) -> (v: T) -> Box(T) = { return Box(v, 0) }\n\
         main: () -> Void = {\n\
         \x20   b: Box(Int) = make_box(9);\n\
         \x20   print(b.value);\n\
         }",
    );

    // Act
    let result = check_file(&file);

    // Assert: 返回类型在调用点已代入 T:=Int，注解侧展开形态与之一致 ⇒ 零诊断。
    let errors = result.expect("generic call result should bind to annotated generic type");
    assert_eq!(
        errors, 0,
        "#442: annotated binding `b: Box(Int) = make_box(9)` must be accepted — the call-site return type Box(T) is instantiated at the call, so annotation and init differ only in representation (Generic app vs expanded record), not in type; got {errors} error(s)"
    );
}

/// #442 回归锚：无注解收泛型调用结果（既有绿形态不得变）。
#[test]
fn test_check_generic_call_unannotated_binding_still_accepted() {
    // Arrange: 与主锚同族但无注解——推断面（不受表示统一影响的路径）。
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "generic_call_unannotated.yx",
        "Box: (T: Type) -> Type = { value: T, tag: Int }\n\
         make_box: (T: Type) -> (v: T) -> Box(T) = { return Box(v, 0) }\n\
         main: () -> Void = {\n\
         \x20   a = make_box(9);\n\
         \x20   print(a.value);\n\
         \x20   print(a.tag);\n\
         }",
    );

    // Act
    let result = check_file(&file);

    // Assert: 无注解绑定与字段访问维持既有行为 ⇒ 零诊断。
    let errors = result.expect("unannotated generic call binding should keep passing");
    assert_eq!(
        errors, 0,
        "#442 regression: unannotated binding `a = make_box(9)` with field access was green before the fix and must stay green; got {errors} error(s)"
    );
}

/// #442 回归锚：构造器直造收注解（既有绿形态不得变）。
#[test]
fn test_check_generic_ctor_direct_construction_still_accepted() {
    // Arrange: `c: Box(Int) = Box(9, 0)`——值侧构造与注解同形（都是展开
    // 记录），表示统一段不介入（init 不是应用形态）。
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "generic_ctor_direct.yx",
        "Box: (T: Type) -> Type = { value: T, tag: Int }\n\
         main: () -> Void = {\n\
         \x20   c: Box(Int) = Box(9, 0);\n\
         \x20   print(c.value);\n\
         \x20   print(c.tag);\n\
         }",
    );

    // Act
    let result = check_file(&file);

    // Assert: 构造器直造维持既有行为 ⇒ 零诊断。
    let errors = result.expect("direct constructor call should keep passing");
    assert_eq!(
        errors, 0,
        "#442 regression: direct construction `c: Box(Int) = Box(9, 0)` was green before the fix and must stay green; got {errors} error(s)"
    );
}

/// #442 反向锚：表示统一对真不匹配透明，不遮蔽——注解实参真错仍拒绝。
#[test]
fn test_check_generic_call_result_genuine_mismatch_still_reports() {
    // Arrange: 与主锚同构，但注解实参是 String——调用点代入的是 int64，
    // 展开逐字段统一必然失败，必须仍报错。没有这条，「展开退化成跳过统一」
    // 的遮蔽型回归会让主锚的零诊断失去含金量（#523 反向锚同构先例）。
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "generic_call_result_genuine_mismatch.yx",
        "Box: (T: Type) -> Type = { value: T, tag: Int }\n\
         make_box: (T: Type) -> (v: T) -> Box(T) = { return Box(v, 0) }\n\
         main: () -> Void = {\n\
         \x20   b: Box(String) = make_box(9);\n\
         \x20   print(b.value);\n\
         }",
    );

    // Act
    let result = check_file(&file);

    // Assert: 真不匹配仍被拒绝 ⇒ 恰一条诊断。
    let errors = result.expect("check should complete for genuinely mismatched annotation");
    assert_eq!(
        errors, 1,
        "#442: expanding the call-site application must stay transparent to real mismatches — `b: Box(String) = make_box(9)` (T:=int64) must still be rejected with exactly one error; got {errors} error(s)"
    );

    // Assert（文本面）：E1002 文本逐字钉住原始形态（expected 侧是记录名、
    // found 侧是应用形态）。单靠计数断言会被「跳过统一引发 E1001 级联恰好
    // 一条」的遮蔽形态巧合满足——文本面能区分。
    let output = Command::new(env!("CARGO_BIN_EXE_yaoxiang-rs"))
        .arg("check")
        .arg(&file)
        .current_dir(&dir)
        .output()
        .expect("failed to run yaoxiang-rs check");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        text.contains("error [E1002] Expected type 'Box', found type 'Box(int64)'"),
        "#442: genuine mismatch must report E1002 verbatim against the original forms (record name on the expected side, application form on the found side); got: {text}"
    );
}

/// #442 边界探针：跨单元（use 导入）注解收泛型调用结果。
#[test]
fn test_check_cross_unit_generic_call_result_binds_annotation() {
    // Arrange: lib.yx 定义 Box + make_box，main.yx use 后注解收返回值。
    // 跨单元与单文件走同一绑定校验段（声明名管道 #511 提供的只是名字来源，
    // 表示统一发生在消费端），修前同样假拒绝、修后同批转绿——钉住现状。
    let dir = temp_dir();
    create_yx_file(
        &dir,
        "lib.yx",
        "Box: (T: Type) -> Type = { value: T, tag: Int }\n\
         make_box: (T: Type) -> (v: T) -> Box(T) = { return Box(v, 0) }\n",
    );
    let main_file = create_yx_file(
        &dir,
        "main.yx",
        "use lib.{Box, make_box}\n\
         \n\
         main: () -> Void = {\n\
         \x20   b: Box(Int) = make_box(9);\n\
         \x20   print(b.value);\n\
         }\n",
    );

    // Act
    let result = check_file(&main_file);

    // Assert: 跨单元形态与单文件同判据同源 ⇒ 零诊断。
    let errors = result.expect("cross-unit generic call result should bind to annotation");
    assert_eq!(
        errors, 0,
        "#442: cross-unit `b: Box(Int) = make_box(9)` via use must be accepted — the binding-level representation unification is shared by both units; got {errors} error(s)"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// #500：比较兜底臂的编译期守卫——排序比较拒绝跨类型（运行期 E6007 是底线防御）
// ─────────────────────────────────────────────────────────────────────────────

/// #500 编译期守卫：跨类型**排序**比较（`1 < "x"`）在编译期被拒（E1002）。
///
/// 这守的是比较的层级防御关系：`infer_binary` 的比较臂（BinOp::Lt/Le/Gt/Ge）
/// 对两侧 unify 失败按纪律拒绝（B9 修复，不再吞错误），运行期 exec_compare 的
/// type mismatch 兜底臂只是底线防御——编译期已拦的形态不该再走到运行期。
///
/// 实测记录（2026-11-13 HEAD）：任务原文设想守卫「静态 Void vs Int 比较被编译
/// 期拒绝」——该前提**不成立**：跨类型**相等**比较（`1 == "a"`、void 值 == Int）
/// 经 `infer_equality` 对非记录类型吞掉 unify 结果而编译期放行、运行期落 E6007。
/// 该差异当时按任务边界只报告不顺路修，已由 issue #549 收口（2026-11-20 用户
/// 裁决甲案）：`infer_equality` 非记录形态走同一「两侧同型」纪律（见下方 #549
/// 锚组）；本守卫钉住排序比较这一侧的既有纪律。
#[test]
fn test_check_cross_type_ordered_comparison_rejected() {
    // Arrange
    let dir = temp_dir();
    let file = create_yx_file(&dir, "lt_mismatch.yx", r#"x = 1 < "x""#);

    // Act
    let result = check_file(&file);

    // Assert
    let error_count = result.expect("check should not panic on cross-type < comparison");
    assert!(
        error_count > 0,
        "跨类型排序比较（1 < \"x\"）必须编译期拒绝（infer_binary 比较臂纪律），实际 error_count = {error_count}"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// #549：Eq/Neq 非记录形态的「两侧同型」编译期守卫（2026-11-20 用户裁决甲案）
// ─────────────────────────────────────────────────────────────────────────────

// 先红后绿证据（实测）：2026-11-21 修前 HEAD 二进制探针——`1 == "a"` /
// `1 != "a"` / `1 == 2.5` / `[1] == ["x"]` / `(1, 2) == (1, "x")` /
// `(1, 2) == [1, 2]` 六形态 `yaoxiang-rs check` 全部 exit 0（吞 unify 恒放行，
// 标量异型与静态 Void 运行期落 E6007、容器异型族运行成功打印 false）；
// 修后同六形态全部报 E1002、exit 1。本组锚按语义修正分流先红后绿纪律钉住
// 甲案落地面；诊断码与文面与排序比较臂同族同文（E1002，resolve 后两侧形态）。

/// #549 主锚：跨类型**相等**标量比较（`1 == "a"`）编译期拒绝（E1002）。
///
/// 修前该形态编译放行、运行期才落 E6007（#500 查证实测）；甲案后与排序
/// 比较臂同纪律，编译期报 E1002。
#[test]
fn test_check_cross_type_equality_scalar_rejected() {
    // Arrange
    let dir = temp_dir();
    let file = create_yx_file(&dir, "eq_scalar_mismatch.yx", r#"x = 1 == "a""#);

    // Act
    let result = check_result(&file);

    // Assert
    let codes = error_codes(&result);
    assert!(
        codes.iter().any(|c| c == "E1002"),
        "跨类型相等比较（1 == \"a\"）必须编译期报 E1002（infer_equality 两侧同型纪律，#549 甲案），实际 codes = {codes:?}"
    );
}

/// #549 同臂锚：`!=` 与 `==` 走同一判定（infer_equality 同时承载两者），
/// 跨类型**不等**标量比较同样编译期报 E1002。
#[test]
fn test_check_cross_type_inequality_scalar_rejected() {
    // Arrange
    let dir = temp_dir();
    let file = create_yx_file(&dir, "neq_scalar_mismatch.yx", r#"x = 1 != "a""#);

    // Act
    let result = check_result(&file);

    // Assert
    let codes = error_codes(&result);
    assert!(
        codes.iter().any(|c| c == "E1002"),
        "跨类型不等比较（1 != \"a\"）必须编译期报 E1002（与 Eq 同臂，#549 甲案），实际 codes = {codes:?}"
    );
}

/// #549 混合数值锚：`1 == 2.5`（Int vs Float）编译期拒绝。
///
/// RFC-011b 的 Int~Float 混合 widening 只承诺**算术**（Add/Sub/Mul/Div），
/// 比较无此承诺（infer_binary 比较臂注释同款判据）；unify 无 Int~Float 规则
/// （solver.rs 仅同宽度同型相等），故 Eq 侧混合数值按异型拒绝。
#[test]
fn test_check_cross_type_equality_int_float_rejected() {
    // Arrange
    let dir = temp_dir();
    let file = create_yx_file(&dir, "eq_int_float_mismatch.yx", r#"x = 1 == 2.5"#);

    // Act
    let result = check_result(&file);

    // Assert
    let codes = error_codes(&result);
    assert!(
        codes.iter().any(|c| c == "E1002"),
        "混合数值相等比较（1 == 2.5）必须编译期报 E1002（widening 仅算术承诺，比较两侧同型），实际 codes = {codes:?}"
    );
}

/// #549 容器元素锚：`Vec(Int) == Vec(String)` 形态（`[1] == ["x"]`）编译期拒绝。
///
/// 修前该族编译放行且**运行成功打印 false**（3.20.20 探针矩阵四形态族之一，
/// #304 运行期语义）——甲案裁决点本体。
#[test]
fn test_check_cross_type_equality_container_element_rejected() {
    // Arrange
    let dir = temp_dir();
    let file = create_yx_file(&dir, "eq_container_elem_mismatch.yx", r#"x = [1] == ["x"]"#);

    // Act
    let result = check_result(&file);

    // Assert
    let codes = error_codes(&result);
    assert!(
        codes.iter().any(|c| c == "E1002"),
        "容器元素异型相等（[1] == [\\\"x\\\"]）必须编译期报 E1002（#549 甲案裁决点），实际 codes = {codes:?}"
    );
}

/// #549 跨容器锚：`(1, 2) == [1, 2]`（Tuple vs List）编译期拒绝。
///
/// 该形态原是语料 `tests/yaoxiang/01-syntax/operators/range_equality.yx:31`
/// 的行为断言（「false 而非类型错误」）；甲案落地后按语料标准迁入
/// `tests/yaoxiang/06-compile-errors/types/cross_container_equality_err.yx`
/// （expect: compile-error E1002），本锚钉住同一契约的 CLI 判定面。
#[test]
fn test_check_cross_type_equality_cross_container_rejected() {
    // Arrange
    let dir = temp_dir();
    let file = create_yx_file(&dir, "eq_cross_container.yx", r#"x = (1, 2) == [1, 2]"#);

    // Act
    let result = check_result(&file);

    // Assert
    let codes = error_codes(&result);
    assert!(
        codes.iter().any(|c| c == "E1002"),
        "跨容器相等比较（(1, 2) == [1, 2]）必须编译期报 E1002（#549 甲案），实际 codes = {codes:?}"
    );
}

/// #549 对照锚：**同型**相等比较零变化——标量、容器、变量、`Any` 槽位四形态
/// 编译零错误。`Any == Any` 是 std/test.yx 的 `assert_eq: (a: Any, b: Any)`
/// 槽位（unify 顶部类型规则放行）；借用操作数按 RFC-009 读穿透剥层
/// （std/list.yx 的 `list[i] == item` 形态 (A, &A)），同一性质在此锚内
/// 由 `Any` 槽位形态共同守护。
#[test]
fn test_check_same_type_equality_stays_accepted() {
    // Arrange
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "eq_same_type_ok.yx",
        r#"
eq_int = 1 == 1
eq_str = "a" == "b"
eq_list = [1, 2] == [1, 3]
eq_any: (a: Any, b: Any) -> Bool = (a, b) => {
    return a == b
}
eq_via_any = eq_any(1, 2)
"#,
    );

    // Act
    let result = check_result(&file);

    // Assert
    let codes = error_codes(&result);
    assert!(
        codes.is_empty(),
        "同型相等比较（标量/容器/变量/Any 槽位）必须编译零错误（既有放行面零变化），实际 codes = {codes:?}"
    );
}

/// #549 边界登记锚：接口存在类型包装值（`Animal` 值 == `Animal` 值）走**记录
/// 臂**结构推导、与 #549 非记录臂无关——接口名经 type_defs 解析为 Struct，
/// `as_user_record` 命中后按「全字段可比」推导；接口体字段全是方法签名
/// （fn 不可比），故报 E1101 而非 E1002。同实现/跨实现形态同判（mono 不感知
/// 存在包装，RFC-011a §表示：typecheck 层用户可见类型仍是接口名）。此锚钉住
/// 边界：#549 只改非记录臂，记录形态（含接口名形态）既有判据零变化。
#[test]
fn test_check_interface_existential_equality_field_inference_rejected() {
    // Arrange：接口 + 两实现 + 存在容器元素相等（同实现/跨实现各一处）
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "iface_existential_eq.yx",
        r#"
Animal: (Self: Type) -> Type = {
    speak: (self: &Self) -> String,
}
Dog: Type = {
    name: String,
    Animal(Dog),
}
Dog.speak: (self: &Dog) -> String = { return "Woof" }
Cat: Type = {
    lives: Int,
    Animal(Cat),
}
Cat.speak: (self: &Cat) -> String = { return "Meow" }
main: () -> Void = {
    animals: Vec(Animal) = [Dog("Rex"), Cat(9)]
    cross = animals[0] == animals[1]
    same_elem = animals[0] == animals[0]
}
main()
"#,
    );

    // Act
    let result = check_result(&file);

    // Assert
    let codes = error_codes(&result);
    let e1101_count = codes.iter().filter(|c| *c == "E1101").count();
    assert!(
        e1101_count >= 2,
        "接口存在类型包装值相等（Animal 值 == Animal 值）走记录臂结构推导报 E1101（字段全为方法签名不可比；同/跨实现同判），实际 codes = {codes:?}"
    );
    assert!(
        !codes.iter().any(|c| c == "E1002"),
        "接口名形态不得落入 #549 非记录臂（记录判据零变化），实际 codes = {codes:?}"
    );
}

/// 规范来源：RFC-004 括号语义（返回位置的 `(T)` 是「完整类型（值）」，柯里链条
/// 到此终止）+ RFC-010a 规则①（return 值与值级返回位统一，E1012）。
/// 病史门：issue #546 —— `make_box: (T: Type) -> ((v: T) -> Box(T))` 的体是
/// 块体 `return (v) => Box(v, 0)`（作者写的 return 语句，载荷是 lambda）时，
/// 值级分解的 wrapped_closure 探测漏认 `StmtKind::Expr(Expr::Return(Some(Lambda)))`
/// 表示（control_flow.rs 的 return 语句与 pratt 箭头糖是两种并存表示），
/// 类型泛型注册分支剥到最内层，E1012 假拒绝（expected 'Box(t38)'）。修后
/// expected = 括号声明的那一层（内层 Fn 整体）。
#[test]
fn test_check_paren_return_generic_block_body_lambda_accepted() {
    // Arrange：issue #546 原文夹具——类型泛型 + 括号返回 + 块体 return lambda
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "issue546.yx",
        r#"
Box: (T: Type) -> Type = { value: T, tag: Int }
make_box: (T: Type) -> ((v: T) -> Box(T)) = { return (v) => Box(v, 0) }
"#,
    );

    // Act
    let result = check_file(&file);

    // Assert：括号声明的「返回内层函数值」形态必须零错误（E1012 假拒绝不得复发）
    let error_count = result.expect("check should not panic on issue #546 fixture");
    assert_eq!(
        error_count, 0,
        "嵌套括号声明（泛型 + 块体 return lambda）必须按 RFC-004 括号语义通过类型检查，实际 error_count = {error_count}"
    );
}

/// 规范来源：RFC-010a 规则①（return 值与值级返回位统一，E1012）。
/// 病史门：issue #546 修复的**拒绝面**——wrapped_closure 探测扩臂（认手写
/// return 的载荷 lambda）后，同形态的**真不匹配**不得被吞成接受：块体
/// return 的载荷 lambda 返回类型错误（应产 Box(T)，实产 Int）必须仍报
/// E1012，且 expected 侧是括号声明层（内层 Fn 整体 `fn(T) -> Box(T)`）。
/// 计数 + 文本逐字双断言（#442 批次工艺：计数面会被级联巧合满足，文本面
/// 才能钉住诊断形状）。
#[test]
fn test_check_paren_return_generic_block_body_genuine_mismatch_still_reports() {
    // Arrange：同主锚形态，但 return 载荷 lambda 返回 Int（真不匹配）
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "issue546_mismatch.yx",
        r#"
Box: (T: Type) -> Type = { value: T, tag: Int }
make_box: (T: Type) -> ((v: T) -> Box(T)) = { return (v) => 42 }
"#,
    );

    // Act
    let result = check_file(&file);

    // Assert：恰 1 条 E1012，expected 侧为括号声明层（内层 Fn 整体）
    let error_count = result.expect("check should not panic on issue #546 mismatch fixture");
    assert_eq!(
        error_count, 1,
        "块体 return 载荷真不匹配必须恰报 1 条错误（不吞成接受），实际 error_count = {error_count}"
    );
    let output = Command::new(env!("CARGO_BIN_EXE_yaoxiang-rs"))
        .arg("check")
        .arg(&file)
        .current_dir(&dir)
        .output()
        .expect("failed to run yaoxiang-rs check");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    // 文本面钉语义形状（类型变量号随分配序漂移，不逐字钉全串）：
    // expected 必须是括号声明层（内层 Fn 整体 `fn(tX) -> Box(tX)`——出现
    // `-> fn(t` 即剥到了整链或别的层），found 是 int64 载荷 lambda。
    assert!(
        text.contains("error [E1012] return type mismatch"),
        "#546: genuine mismatch must still report E1012 (not swallowed into acceptance); got: {text}"
    );
    assert!(
        text.contains("expected 'fn(t") && !text.contains("-> fn(t"),
        "#546: expected side must be the paren-declared layer (inner Fn whole, no second fn group); got: {text}"
    );
    assert!(
        text.contains("Box(t") && text.contains("-> int64'"),
        "#546: found side must be the Int-returning lambda against a Box expectation; got: {text}"
    );
}

// ── #403：`List(T)` 注解落点归一───────────────────────────
//
// 条款门：SPEC syntax.md §1.6.4 与 type-system.md §4.1.1 关键规则——
// 「裸字面量与 `List(T)` 注解落可增长列表」。当前架构里可增长列表就是
// `Vec(T)`（`MonoType::is_list`），源名 `List` 进类型域统一落 `Vec` 面
// （判据单源 `MonoType::source_container_face`，源名进类型域的门共三处：
// AST 注解 From、调用点显式类型实参 `type_arg_of_expr`、native 签名串解析
// `parse_type_str_with_generics`）。
//
// 病史门：issue #403——修前 `List(T)` 注解落成幽灵面 `Generic{"List"}`（无
// 定义无值），与字面量/构造器/std.list 的 `Vec` 面必败 unify，合法程序被
// E1002 假拒绝（旧行为非成功，语义修正分流 C 类，#556/#538 同族判据）。
//
// 修前红态（CLI 探针逐字留档，2026-11-18，dev@8ff9f21d 的 check 输出）：
// - `v: List(Int) = [1, 2]` + `for x in v` →
//   error [E1002] Expected type 'List(int64)', found type 'Vec(int64)'
//     --> …:2:5（注解 vs 字面量）
//   error [E1002] Expected type 'List/Array/Range/String/Dict/Tuple（可迭代）',
//   found type 'never' --> …:3:14（迭代位；另有 E2014 'x' moved 传导次生）
// - `v: List(Int) = []` →
//   error [E1002] Expected type 'List(int64)', found type 'Vec(t37)'
// 本锚块在摘除归一补丁的同一树上复测（stash 摘 4 源文件后重建）：主锚①
// 得 ["E1002","E1002","E2014"]、主锚②得 ["E1002"]、遮挡锚 0 诊断、运行锚
// exit 1 双 E1002——与探针留档逐字一致；对照锚①②绿、对照锚③恰 1 条
// E3004（既有形态，见其注释）。
//
// 遮挡退出（用户裁决 A 案，2026-11-18）：用户自定义 `List` 记录使 `List(T)`
// 注解**不再展开为该记录**——注解统一落 `Vec` 面，记录字段访问报正式诊断
// （恰 1 条 E1053）。修前该形态 0 诊断成功（CLI 探针实测 exit=0）。

/// #403 主锚①（先红后绿）：`v: List(Int) = [1, 2]` 与对它做 `for x in v`
/// 迭代——修前双 E1002（形态见上方留档），修后 0 诊断。
#[test]
fn test_check_list_type_annotation_literal_and_for_iteration_zero_diagnostics() {
    // Arrange - issue #403 主形态：List(Int) 注解 + 字面量初始化 + for 迭代
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "list_annot_literal_for.yx",
        r#"
use std.io
main: () -> Void = {
    v: List(Int) = [1, 2]
    for x in v {
        io.print(x)
    }
}
main()
"#,
    );

    // Act
    let result = check_result(&file);
    let codes = error_codes(&result);

    // Assert - 翻面：check 从 2 条 E1002（修前红态实测）改为 0 诊断
    assert!(
        codes.is_empty(),
        "#403: `v: List(Int) = [1, 2]` + `for x in v` must type-check clean — the List(T) annotation lands on the growable-list face (same face as the literal), not on a ghost Generic{{\"List\"}}; got {codes:?}"
    );
}

/// #403 主锚②（先红后绿）：空字面量构造 `v: List(Int) = []`——修前
/// E1002 'List(int64)' vs 'Vec(t37)'（形态见上方留档），修后 0 诊断。
#[test]
fn test_check_list_type_annotation_empty_literal_zero_diagnostics() {
    // Arrange - 空字面量形态：无元素可推断，注解是唯一落点依据
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "list_annot_empty.yx",
        r#"
use std.io
main: () -> Void = {
    v: List(Int) = []
    io.print(v.length)
}
main()
"#,
    );

    // Act
    let result = check_result(&file);
    let codes = error_codes(&result);

    // Assert - 翻面：check 从 1 条 E1002（修前红态实测）改为 0 诊断
    assert!(
        codes.is_empty(),
        "#403: `v: List(Int) = []` must type-check clean — an empty literal under a List(Int) annotation lands on the growable-list face; got {codes:?}"
    );
}

/// #403 遮挡退出锚（用户裁决 A 案，2026-11-18）：用户自定义 `List` 记录定义
/// 后，`List(Int)` 注解不再展开为该记录（注解统一落 `Vec` 面）——记录字段
/// 访问报恰 1 条正式诊断（E1053）。修前该程序 0 诊断成功（CLI 探针实测）。
#[test]
fn test_check_user_list_definition_shadowing_list_annotation_reports_e1053() {
    // Arrange - 遮挡类程序逐字（用户自定义 List 记录 + 字段访问求和）
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "user_list_def_shadow.yx",
        r#"
use std.io

List: (T: Type) -> Type = {
    data: Vec(T),
    length: Int,
}

sum: (l: List(Int)) -> Int = {
    mut acc = 0
    mut i = 0
    while i < l.length {
        acc = acc + l.data[i]
        i = i + 1
    }
    return acc
}

main: () -> Void = {
    l: List(Int) = List([1, 2, 3], 3)
    total = sum(l)
    io.print(total)
}
main()
"#,
    );

    // Act
    let result = check_result(&file);
    let codes = error_codes(&result);
    let diag = &result.diagnostics[0].diagnostic;

    // Assert - 翻面：check 从 0 诊断（修前成功形态实测）改为恰 1 条 E1053
    assert_eq!(
        codes.len(),
        1,
        "#403 ruling A: a user-defined `List` record must make `List(Int)` annotations report exactly one formal diagnostic (annotation lands on the Vec face, the record is no longer expanded); got {codes:?}"
    );
    assert_eq!(
        codes[0], "E1053",
        "#403 ruling A: the shadow-exit diagnostic must be E1053 (field access on the non-struct growable-list face); got: {codes:?}"
    );
    assert!(
        diag.message.contains("Vec(int64)"),
        "#403 ruling A: the diagnostic must name the landing face Vec(int64); got: {}",
        diag.message
    );
}

/// #403 对照锚①：裸字面量 `for x in [1, 2]` 迭代——修前修后同绿
/// （落点不受注解面影响；修前探针实测无 E1002）。
#[test]
fn test_check_bare_list_literal_for_iteration_stays_accepted() {
    // Arrange - 无注解的裸字面量迭代（#403 的对照面）
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "bare_literal_for.yx",
        r#"
use std.io
main: () -> Void = {
    for x in [1, 2] {
        io.print(x)
    }
}
main()
"#,
    );

    // Act
    let result = check_result(&file);
    let codes = error_codes(&result);

    // Assert - 对照：修前修后逐字不变（0 诊断）
    assert!(
        codes.is_empty(),
        "#403 control: bare literal `for x in [1, 2]` must stay accepted unchanged by the landing-face unification; got {codes:?}"
    );
}

/// #403 对照锚②：`Vec(Int)` 注解 + for 迭代——修前修后同绿
///（修前探针实测 exit=0，CLI 全绿形态逐字）。
#[test]
fn test_check_vec_type_annotation_for_iteration_stays_accepted() {
    // Arrange - Vec(Int) 注解形态（#403 的对照面，修前已绿的同一形态）
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "vec_annot_for.yx",
        r#"
use std.io
main: () -> Void = {
    v: Vec(Int) = [1, 2]
    for x in v {
        io.print(x)
    }
}
main()
"#,
    );

    // Act
    let result = check_result(&file);
    let codes = error_codes(&result);

    // Assert - 对照：修前修后逐字不变（0 诊断）
    assert!(
        codes.is_empty(),
        "#403 control: `v: Vec(Int) = [1, 2]` + `for x in v` must stay accepted unchanged; got {codes:?}"
    );
}

/// #403 对照锚③：`Array(Int, 3)` 注解 + for 迭代——定长数组面不受落点归一
/// 影响。`Array` 作 for 迭代源在 ir_gen 层不支持（E3004 正式诊断）——这是
/// **修前既有形态**（修前探针实测逐字：`error [E3004] Unsupported iterator
/// type: Array(int64, int64::3)`，恰 1 条；此前 CLI 探针只报 E1001 print_int
/// 是变量解析错误挡住了后续阶段），修后逐字不变。
#[test]
fn test_check_array_type_annotation_for_iteration_reports_existing_e3004() {
    // Arrange - Array(Int, 3) 注解形态（#403 的对照面）
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "array_annot_for.yx",
        r#"
use std.io
main: () -> Void = {
    v: Array(Int, 3) = [1, 2, 3]
    for x in v {
        io.print(x)
    }
}
main()
"#,
    );

    // Act
    let result = check_result(&file);
    let codes = error_codes(&result);
    let diag = &result.diagnostics[0].diagnostic;

    // Assert - 对照：修前修后逐字不变（恰 1 条 E3004，点名 Array 面）
    assert_eq!(
        codes.len(),
        1,
        "#403 control: `v: Array(Int, 3) = [1, 2, 3]` + `for x in v` must stay unchanged by the landing-face unification (exactly the pre-existing E3004 — fixed-length arrays are not an ir_gen iterator source); got {codes:?}"
    );
    assert_eq!(
        codes[0], "E3004",
        "#403 control: the sole diagnostic must remain the pre-existing E3004, got: {codes:?}"
    );
    assert!(
        diag.message.contains("Array(int64, int64::3)"),
        "#403 control: E3004 must name the fixed-length face Array(int64, int64::3); got: {}",
        diag.message
    );
}

/// #403 对照锚④：user-List 遮挡下的容器直造形态 `Vec(List(Int))(…)`——
/// 内层 `List(Int)` 作显式类型实参走 lower 侧 `type_arg_of_expr_ir`（#403
/// 单源判据的第四门）。探针实测（2026-11-19，主仓工作树）：用户自定义
/// `List` 和类型 + 直造调用编译通过、运行打印 2——修前修后行为不变（L3
/// 视图不 unify），本锚钉住的是**可接受性**：表示归一（无论 L2 还是 L3 门）
/// 不得把这一原先成功形态变成任何诊断。
#[test]
fn test_check_user_list_shadowed_type_arg_direct_construction_stays_accepted() {
    // Arrange - user-List 遮挡 + Vec(List(Int)) 直造（#403 单源判据第四门的可达面）
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "user_list_direct_constr.yx",
        r#"
use std.io

List: (T: Type) -> Type = {
    item: (T) -> List(T),
    empty: () -> List(T),
}

main: () -> Void = {
    a = List(Int).item(1)
    b = List(Int).empty()
    n = Vec(List(Int))(a, b).length
    io.print(n)
}
main()
"#,
    );

    // Act
    let result = check_result(&file);
    let codes = error_codes(&result);

    // Assert - 对照：修前修后逐字不变（0 诊断）
    assert!(
        codes.is_empty(),
        "#403 control: user-List shadowed `Vec(List(Int))(...)` direct construction must stay accepted (the L3 view normalization in type_arg_of_expr_ir is view-only and must not reject); got {codes:?}"
    );
}
