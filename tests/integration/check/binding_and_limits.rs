//! RFC-004 外部重绑定、深表达式资源闸与 7b.4 槽预算测试（自 check.rs 拆分）

use super::*;

// ---- RFC-004 外部重绑定：fn[pos] 极端位置值（issue #560）----

#[test]
fn test_check_binding_i64_min_position_reports_e1064_not_panic() {
    // Arrange — `T.m = f[-9223372036854775808]`：提取臂裸取负在溢出检查构建下
    // panic（探针 p1 实测 exit 101，panic 逐字 "attempt to negate with
    // overflow"，ast/mod.rs 取负臂）；修后极端负位（从末尾倒数 2^63 位）
    // 落 normalize_binding_positions 既有 E1064 判域（#560）。
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "binding_i64min.yx",
        r#"f: (a: Int, b: Int) -> Int = { return a + b }
T: Type = { x: Int }
T.m = f[-9223372036854775808]
"#,
    );

    // Act
    let result = check_result(&file);

    // Assert
    let codes = error_codes(&result);
    assert!(
        codes.contains(&"E1064".to_string()),
        "i64::MIN 形态绑定位置应报 E1064 而非 panic（#560）: {codes:?}"
    );
}

#[test]
fn test_check_binding_negative_position_valid_compiles() {
    // Arrange — 对照锚：边界内负位 [-1]（RFC-004 附录 A 从末尾计数），
    // 修前修后行为不变。
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "binding_neg1.yx",
        r#"f: (a: Int, b: Int) -> Int = { return a + b }
T: Type = { x: Int }
T.m = f[-1]
"#,
    );

    // Act
    let result = check_file(&file);

    // Assert
    assert!(
        result.is_ok(),
        "[-1] 负位绑定应通过类型检查（RFC-004 附录 A）"
    );
    assert_eq!(result.unwrap(), 0, "[-1] 负位绑定不应产生错误");
}

// ---- RFC-004 外部重绑定：fn[pos] 超 i64 位置字面量与 total=0 窗口（issue #563 甲案）----
//
// 用户 2026-11-20 裁决：超 i64 或超参数范围的位置字面量编译期拒绝（E1064），
// total=0 校验窗口一并收口。位置是结构性参数（决定实参槽位），截断是值字面量
// 的另一条既有语义——不在本判域。

#[test]
fn test_check_binding_out_of_i64_position_reports_e1064_not_truncate() {
    // Arrange — 顶层 `T.m = dist[18446744073709551617]`（2^64+1）+ 匿名风格
    // 参数（`(Int, Int)`）：修前提取器 `as i64` 截断为 [1]、normalize 遇
    // total=0 窗口放行，check 全绿绑定成功（issue #563 披露①实测）；修后
    // 提取器 Err → E1064。
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "binding_out_of_i64.yx",
        r#"dist: (Int, Int) -> Int = (x, y) => x + y
T: Type = { v: Int }
T.m = dist[18446744073709551617]
"#,
    );

    // Act
    let result = check_result(&file);

    // Assert
    let codes = error_codes(&result);
    assert!(
        codes.contains(&"E1064".to_string()),
        "2^64+1 位置字面量应报 E1064 而非静默截断绑定（#563 甲案）: {codes:?}"
    );
}

#[test]
fn test_check_binding_type_body_out_of_i64_position_reports_e1064() {
    // Arrange — 类型体 `m = dist[18446744073709551617]`：parser 提取器
    // （截断点②）修前 `as i64` 截断为 [1]、check 全绿；修后哨兵 i64::MAX
    // 落 normalize 判域报 E1064。
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "binding_type_body_overflow.yx",
        r#"dist: (Int, Int) -> Int = (x, y) => x + y
T: Type = {
    v: Int,
    m = dist[18446744073709551617],
}
"#,
    );

    // Act
    let result = check_result(&file);

    // Assert
    let codes = error_codes(&result);
    assert!(
        codes.contains(&"E1064".to_string()),
        "类型体 2^64+1 位置字面量应报 E1064 而非静默截断绑定（#563 甲案）: {codes:?}"
    );
}

#[test]
fn test_check_binding_negative_overflow_position_reports_e1064() {
    // Arrange — `T.m = dist[-18446744073709551615]`（-(2^64-1)）：修前取负臂
    // `as i64` 截断低 64 位得 [1]、check 全绿；修后提取器 Err → E1064。
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "binding_neg_overflow.yx",
        r#"dist: (Int, Int) -> Int = (x, y) => x + y
T: Type = { v: Int }
T.m = dist[-18446744073709551615]
"#,
    );

    // Act
    let result = check_result(&file);

    // Assert
    let codes = error_codes(&result);
    assert!(
        codes.contains(&"E1064".to_string()),
        "-(2^64-1) 位置字面量应报 E1064 而非静默截断绑定（#563 甲案）: {codes:?}"
    );
}

#[test]
fn test_check_binding_parser_neg_i64_min_form_reports_e1064_not_panic() {
    // Arrange — 类型体 `m = dist[-9223372036854775808]`（-i64::MIN 形态）：
    // parse_binding_positions 修前裸 `-i64::MIN` 溢出 panic（探针实测
    // types.rs:942 "attempt to negate with overflow"，#560 同族遗留）。
    // 用 CLI 子进程跑：panic 会把进程带走，诊断必须来自正常管线。
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "binding_parser_neg_i64min.yx",
        r#"dist: (Int, Int) -> Int = (x, y) => x + y
T: Type = {
    v: Int,
    m = dist[-9223372036854775808],
}
"#,
    );

    // Act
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

    // Assert
    assert!(
        !text.contains("panicked"),
        "-i64::MIN 形态绑定不得 panic（#560 同族遗留，#563 顺路修）: {text}"
    );
    assert!(
        text.contains("E1064"),
        "-i64::MIN 形态绑定应报 E1064（负位极端交 normalize 判域）而非 panic: {text}"
    );
}

#[test]
fn test_check_binding_out_of_range_position_on_unannotated_params_reports_e1064() {
    // Arrange — total=0 窗口绕过构造：匿名风格参数 `(Int, Int)` 的签名登记
    // 丢参（`filter_map(|p| p.ty)`），MonoType 参数虚减为 0，normalize 修前
    // 静默放行 `dist[5]`（CLI 实测 check 全绿）；修后以声明序值形参名表为
    // 元数事实源（2），[5] 越界报 E1064。
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "binding_window_bypass.yx",
        r#"dist: (Int, Int) -> Int = (x, y) => x + y
T: Type = { v: Int }
T.m = dist[5]
"#,
    );

    // Act
    let result = check_result(&file);

    // Assert
    let codes = error_codes(&result);
    assert!(
        codes.contains(&"E1064".to_string()),
        "匿名风格参数下 dist[5] 应报 E1064（RFC-004 pos < params.len()，#563 \
         窗口收口）而非静默绑定: {codes:?}"
    );
}

#[test]
fn test_check_binding_zero_arity_position_reports_e1064() {
    // Arrange — 真零元函数 + 显式位置 [0]：RFC-004 条款下 `0 >= 0` 恒无效，
    // 修前 total=0 窗口静默放行（CLI 实测 check 全绿）；修后 E1064。
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "binding_zero_arity.yx",
        r#"fn0: () -> Int = { return 7 }
T: Type = { v: Int }
T.m = fn0[0]
"#,
    );

    // Act
    let result = check_result(&file);

    // Assert
    let codes = error_codes(&result);
    assert!(
        codes.contains(&"E1064".to_string()),
        "零元函数的显式位置 [0] 应报 E1064（pos >= params.len()，#563 窗口收口）\
         而非静默绑定: {codes:?}"
    );
}

#[test]
fn test_check_binding_legal_positions_on_unannotated_params_still_compile() {
    // Arrange — 对照锚（合法位置逐字零变化）：匿名风格参数 `(Int, Int)` 的
    // [0] / [1] / [-1] 绑定——修前经 total=0 窗口放行，修后以真元数 2 校验
    // 仍放行；窗口收口不得误伤合法位置程序（#563 语义边界硬判据）。
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "binding_legal_unannotated.yx",
        r#"dist: (Int, Int) -> Int = (x, y) => x + y
T: Type = { v: Int }
T.m0 = dist[0]
T.m1 = dist[1]
T.mm1 = dist[-1]
"#,
    );

    // Act
    let result = check_result(&file);

    // Assert
    let codes = error_codes(&result);
    assert!(
        codes.is_empty(),
        "匿名风格参数的合法位置 [0]/[1]/[-1] 绑定应零诊断通过（对照锚），\
         实际: {codes:?}"
    );
}

// ==================== 深表达式资源闸锚（issue #540） ====================
//
// 规范来源：RFC-013 错误码规范 E0019/E3014 + 语义修正分流 C 类崩溃面直修授权
// （用户裁决：大栈线程消解 razor + 解析深度闸 1024 + 新码 E0019）。
//
// razor 区实测基线（debug 构建 / 1MB 主线程栈，修前逐层实测）：
// - 调用嵌套修前编译成功至 123 层、崩溃起点 124 层（exit 0xC00000FD
//   零诊断）——razor（修前崩溃修后成功）自 124 层起；修后（大栈线程）
//   125 层编译成功——修前非成功面，换行为合法；
// - 块嵌套 220 层修前编译成功（exit 0），修后必须逐字不变
//   （「原先成功程序对外表现不变」判据的 razor 锚）。

#[test]
fn test_check_deep_call_razor_boundary_compiles_without_crash() {
    // Arrange：125 层调用嵌套——修前崩溃区内（实测崩溃起点 124 层，
    // exit 127 / 0xC00000FD），修后大栈线程上编译成功（寄存器占用未超
    // E3014 上限）
    let dir = temp_dir();
    let expr = format!("{}1{}", "id(".repeat(125), ")".repeat(125));
    let file = create_yx_file(
        &dir,
        "razor_call.yx",
        &format!(
            "id: (Int) -> Int = (x) => x\nmain = () => {{\n    y = {expr}\n    print(y)\n}}\n"
        ),
    );

    // Act
    let result = check_file(&file);

    // Assert：非崩溃且恰 0 错误（崩溃 → 成功的 C 类转换锚）
    assert!(
        result.is_ok(),
        "125 层调用嵌套不得崩溃（修前 exit 0xC00000FD）"
    );
    assert_eq!(result.unwrap(), 0, "125 层调用嵌套修后编译成功");
}

#[test]
fn test_check_deep_block_razor_boundary_unchanged() {
    // Arrange：220 层块嵌套——修前编译成功（razor 区通过锚），修后
    // 必须保持零诊断（原先成功程序逐字不变）
    let dir = temp_dir();
    let source = format!("main = () => {}1{}\n", "{ ".repeat(220), " }".repeat(220));
    let file = create_yx_file(&dir, "razor_block.yx", &source);

    // Act
    let result = check_file(&file);

    // Assert
    assert!(result.is_ok(), "220 层块嵌套不得报错（修前即编译成功）");
    assert_eq!(result.unwrap(), 0, "修前成功的 razor 形态行为逐字不变");
}

#[test]
fn test_check_normal_depth_expression_zero_diagnostics() {
    // Arrange：50 项二元链实参——远低于一切资源闸的正常形态（对照锚：
    // 限内程序诊断零变化）
    let dir = temp_dir();
    let expr = "1 + ".repeat(50) + "1";
    let file = create_yx_file(
        &dir,
        "normal_depth.yx",
        &format!(
            "id: (Int) -> Int = (x) => x\nmain = () => {{\n    y = id({expr})\n    print(y)\n}}\n"
        ),
    );

    // Act
    let result = check_file(&file);

    // Assert
    assert!(result.is_ok(), "正常深度形态不得报错");
    assert_eq!(result.unwrap(), 0, "对照锚：限内程序零诊断");
}

// ==================== 7b.4 槽预算判据（裁决 ②）：5 形态 × 成功面 / 拒绝面 ====================
//
// 规范来源：任务 7b.4 的提交信息（预算判据按用户裁决 ② 改写）+ RFC-013 E3014。
// 7a 的 5 个 >255 探针（函数 / 方法 / lambda / 匿名绑定 / curry 最内层）在
// 7b.4 后按新语义拆成两面：
// - 成功面：300 项扁平链——**值总数 >255，但活跃值是常数级** ⇒ 帧槽 ≤255 ⇒
//   零诊断（7a 的「由 E3014 拒绝」在这面不再成立，语义修正分流 C 类假拒绝直修）；
// - 拒绝面：300 个具名常驻绑定——**具名基址 >255，真装不下** ⇒ 恰 1 条 E3014
//   且带函数体 span（闸仍有牙）。

/// `count` 个具名常驻绑定（每条都在语句边界之后，具名槽不复用）。
fn named_bindings(
    count: usize,
    indent: &str,
) -> String {
    (0..count)
        .map(|i| format!("{indent}v{i} = {i}\n"))
        .collect()
}

/// 5 个函数体形态的成功面源码：`chain` 放在该形态的**值模式函数体**里。
fn slot_budget_success_forms(chain: &str) -> Vec<(&'static str, String)> {
    vec![
        (
            "函数体",
            format!("id: (Int) -> Int = (x) => x\nmain = () => {{\n    y = id({chain})\n}}\n"),
        ),
        (
            "方法体",
            format!(
                "T: Type = {{ x: Int }}\nT.m: (self: &T) -> Int = {{\n    y = {chain}\n    y\n}}\n"
            ),
        ),
        (
            "lambda 体",
            format!("main = () => {{\n    g = (x: Int) => {chain}\n}}\n"),
        ),
        (
            "curry 最内层",
            format!("f: (a: Int) -> (b: Int) -> Int = (a) => (b) => {chain}\n"),
        ),
        (
            "匿名绑定体",
            format!(
                "P: Type = {{\n    x: Int,\n    cb: ((a: Int) -> Int)[0] = a => {chain},\n}}\n"
            ),
        ),
    ]
}

/// 5 个函数体形态的拒绝面源码：300 个具名常驻绑定把具名基址推过 255。
fn slot_budget_reject_forms() -> Vec<(&'static str, String)> {
    vec![
        (
            "函数体",
            format!("main = () => {{\n{}}}\n", named_bindings(300, "    ")),
        ),
        (
            "方法体",
            format!(
                "T: Type = {{ x: Int }}\nT.m: (self: &T) -> Void = {{\n{}}}\n",
                named_bindings(300, "    ")
            ),
        ),
        (
            "lambda 体",
            format!(
                "main = () => {{\n    g = () => {{\n{}    }}\n}}\n",
                named_bindings(300, "        ")
            ),
        ),
        (
            "curry 最内层",
            format!(
                "f: (a: Int) -> (b: Int) -> Void = (a) => (b) => {{\n{}}}\n",
                named_bindings(300, "    ")
            ),
        ),
        (
            "匿名绑定体",
            format!(
                "P: Type = {{\n    x: Int,\n    cb: ((a: Int) -> Void)[0] = a => {{\n{}    }},\n}}\n",
                named_bindings(300, "        ")
            ),
        ),
    ]
}

/// 成功面：5 形态的扁平深链一律零诊断（帧槽按活跃区间复用后装得下）。
#[test]
fn test_slot_budget_deep_chain_succeeds_in_five_body_forms() {
    // Arrange
    let chain = "1 + ".repeat(300) + "1";
    let forms = slot_budget_success_forms(&chain);

    // Act & Assert
    for (form, source) in forms {
        let dir = temp_dir();
        let file = create_yx_file(&dir, "success_form.yx", &source);
        let result = check_result(&file);
        let codes = error_codes(&result);
        assert!(
            codes.is_empty(),
            "{form}: 300 项链的活跃值是常数级、帧槽装得下，必须零诊断，实际: {codes:?}"
        );
    }
}

/// 拒绝面：5 形态的 300 个具名绑定一律报恰 1 条 E3014，且带函数体 span。
#[test]
fn test_slot_budget_named_base_overflow_reports_e3014_with_span_in_five_body_forms() {
    // Arrange
    let forms = slot_budget_reject_forms();

    // Act & Assert
    for (form, source) in forms {
        let dir = temp_dir();
        let file = create_yx_file(&dir, "reject_form.yx", &source);
        let result = check_result(&file);
        let overflows: Vec<_> = result
            .diagnostics
            .iter()
            .filter(|entry| entry.diagnostic.code == "E3014")
            .collect();
        assert_eq!(
            overflows.len(),
            1,
            "{form}: 具名基址 300 > 255 必须恰报 1 条 E3014，实际 {} 条",
            overflows.len()
        );
        assert!(
            overflows[0].diagnostic.span.is_some(),
            "{form}: E3014 必须带函数体 span（#271/#324 的发射点要求）"
        );
    }
}
