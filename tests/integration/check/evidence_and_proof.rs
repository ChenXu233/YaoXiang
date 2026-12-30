//! 方法与跨模块 const 证据检查（E1113）及证明函数嵌套义务测试（自 check.rs 拆分）

use super::*;

// ─────────────────────────────────────────────────────────────────────────────
// 3.20.21 / #538：方法面的编译期值参数实参证据检查（E1113，SPEC 6.9.2-B）
// ─────────────────────────────────────────────────────────────────────────────
//
// 病史门：issue #538 —— 方法调用 `b.get(y)(y)` 的 q=0（编译期值）槽被运行期
// 值填充时零诊断（整段判定走 NotTarget：调用点 `callee_generic_name` 对值
// 接收者的 FieldAccess 返回 None），同形函数调用 `f(y)(y)` 报错。修前红态
// 实测（2026-11-13，issue 修订 `0504e42e` 之后的 HEAD）：`mut y` 变体 check
// 0 error（本锚先红后绿的红态取证）。
//
// 判据单源：方法面与函数面共用同一发射点（`collect_const_arg_instantiation_request`）
// 与同一槽位判据（`bind_args_to_params` + 调用点形参名表），方法注册补写
// q=0 事实（`CallSiteSlots::const_params`），不造第二份判定。
//
// **判据口径注记（义务一查证结论）**：issue 原文夹具的 `y: Int = 3` 不是
// 运行期值——6.8.5-2a 值环境把「非 mut + 字面量初始化」的绑定登记为编译期
// 已知（先例提交 2fa43b2a，早于 issue 复现 revision），两个面对它都不报
// E1113。函数面对同一夹具报的是 E1002（特化类型强制机制：`f(3)` 把返回位
// 定成 `int64::3` 后外层实参 `int64` 不匹配），该机制属特化面、不在本批
// 接线范围（函数面零变化红线）。故本批的主锚用 `mut y` 变体钉住「真运行期
// 值」的红转绿，issue 原文夹具单独作现状锚。

/// #538 主锚（先红后绿）：方法面的 q=0 槽被**真运行期值**（`mut y`，无编译期
/// 值）填充必须报 E1113，位置指向该实参——与函数面同判据同出口。
#[test]
fn test_check_method_call_runtime_value_in_const_slot_reports_e1113() {
    // Arrange - issue #538 夹具的 `mut y` 变体：y 是真运行期绑定（6.8.5-2a
    // 不登记 mut 绑定的编译期值），把它填进 q=0 槽必须被证据检查拒绝
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "method_const_slot_runtime_value.yx",
        r#"
Box: Type = { v: Int }
Box.get: (N: Int) -> (n: N) -> Int = (n) => n
main: () -> Void = {
    b: Box = Box(v = 1)
    mut y: Int = 3
    r: Int = b.get(y)(y)
}
"#,
    );

    // Act
    let result = check_file(&file);
    let checked = check_result(&file);
    let codes = error_codes(&checked);

    // Assert - 翻面：check 从 0 错（修前红态实测）改为报 E1113
    let errors = result.expect("check should surface the evidence miss as an error count");
    assert_eq!(
        errors, 1,
        "#538: filling the q=0 slot of a method call with a runtime value must be rejected (E1113), not silently accepted; got {errors} error(s)"
    );
    assert_eq!(
        codes.len(),
        1,
        "#538: exactly one diagnostic expected, got: {codes:?}"
    );
    assert_eq!(
        codes[0], "E1113",
        "#538: the rejection must be E1113 (compile-time evidence, same code as the function face), got: {codes:?}"
    );
    // F3（3.20.21 复审）：主锚钉住位置——诊断落在**内层调用实参 y** 那一行
    // （`r: Int = b.get(y)(y)` 行；列指向第一个实参），与函数面先例
    // （compile_time_evidence 的 test_const_arg_missing_evidence_is_reported
    // 断言 `span.start.line`）同一纪律。行号按探针实测写死：夹具首行为空行。
    let diag = &checked.diagnostics[0].diagnostic;
    assert_eq!(
        diag.span.map(|s| s.start.line),
        Some(7),
        "#538: the diagnostic must sit on the inner call's runtime argument `y` (the `r:` line), not the declaration or the outer call"
    );
}

/// #538 合法形态锚：字面量与 const 表达式填 q=0 槽 ⇒ 修前修后同绿。
///
/// `b.get(3)(3)`（字面量）与 `b.get(2+3)(5)`（纯运算 const 表达式）都是
/// 6.9.2-B 判据下的合法证据，方法面接线不得误伤（修前实测 0 错）。
#[test]
fn test_check_method_call_compile_time_value_args_stay_accepted() {
    // Arrange
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "method_const_slot_legal_forms.yx",
        r#"
Box: Type = { v: Int }
Box.get: (N: Int) -> (n: N) -> Int = (n) => n
main: () -> Void = {
    b: Box = Box(v = 1)
    r: Int = b.get(3)(3)
    s: Int = b.get(2+3)(5)
}
"#,
    );

    // Act
    let result = check_file(&file);

    // Assert
    let errors = result.expect("check should not panic on legal method-face const args");
    assert_eq!(
        errors, 0,
        "#538: legal compile-time value arguments (literal / const expression) must stay accepted on the method face; got {errors} error(s)"
    );
}

/// #538 现状锚：issue 原文夹具（`y: Int = 3`，非 mut 字面量绑定）修后保持绿。
///
/// 判据：6.8.5-2a 值环境——非 mut + 字面量初始化的绑定编译期已知，是合法
/// 证据；方法面与函数面对它**同判据**（都不报 E1113）。函数面对同一夹具
/// 报 E1002 来自特化类型强制（`f(3)` 把 `n: N` 定成 `int64::3`），属特化面
/// 机制，方法面本批不接（见本节头注记）——同绿即判据单源的现状。
#[test]
fn test_check_method_call_compile_time_known_binding_stays_accepted() {
    // Arrange - issue #538 原文夹具逐字（`y: Int = 3` 非 mut）
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "method_const_slot_issue_fixture.yx",
        r#"
Box: Type = { v: Int }
Box.get: (N: Int) -> (n: N) -> Int = (n) => n
main: () -> Void = {
    b: Box = Box(v = 1)
    y: Int = 3
    r: Int = b.get(y)(y)
}
"#,
    );

    // Act
    let result = check_file(&file);

    // Assert - `y` 按 6.8.5-2a 是编译期已知值（合法证据）⇒ 修前修后同绿
    let errors = result.expect("check should not panic on the issue #538 fixture");
    assert_eq!(
        errors, 0,
        "#538: the issue fixture's `y: Int = 3` is compile-time known per the value env (6.8.5-2a) — legal evidence on both faces; got {errors} error(s)"
    );
}

// ── #538 修复轮（复审 F1）：方法绑定键的「解析-消费」窗口 ──────
//
// 病史门：3.20.21 t3 复审（冻结 rev 8355a283）F1——`infer_call_expr` 的顺序
// 是 infer(func) → 推断全部实参 → 判定，而判定函数的 None 分支才
// `std::mem::take` 状态位；实参自身的 FieldAccess 臂会在消费前清空/覆盖键，
// 判定读到的不再是被调方写入的键。修法：调用边界快照（infer(func) 之后立即
// take，经参数消费），判定不再读状态位。两条锚对应两类可观测后果，修前红态
// 均在 HEAD 8355a283 探针实测（2026-11-14）：
// - 实参是**普通记录字段**（`b.v`）：FieldAccess 臂进体清空键 ⇒ 判定取到
//   None ⇒ 正确的 E1113 被**静默吞掉**（check 0 error）；
// - 实参是**method 引用**（`f.other` 命中 `Foo.other`）：其键覆盖被调方的键
//   ⇒ 判定用**错方法**的槽位表发射 E1113，诊断点名错方法的 binder（'M'）。
//
// 修复轮另查出：状态位**不跨语句存活**（每条语句表达式新建 ExpressionInferrer，
// 构造器置 None）且值位置 method 引用在合法程序里被类型面拒绝（E1002，
// `fn(N)` 不与 `fn(int64)` 统一）——「残留键跨语句误读」在合法程序中不可构造，
// 快照修法对它是结构性消除（契约恢复），不设可观测锚。

/// #538 修复轮 F1 锚①（先红后绿）：实参里的**普通字段访问**清空方法绑定键，
/// 不得让 q=0 槽的证据检查被静默吞掉——修后报恰 1 条 E1113 点名 `Box.get`
/// 自己的 binder N，位置落在内层调用实参 `b.v` 上。
#[test]
fn test_check_method_call_field_access_arg_in_const_slot_reports_e1113() {
    // Arrange - `b.v` 是合法实参形态（普通记录字段），但它的 FieldAccess 推断
    // 会清空方法绑定键；q=0 槽 N 被运行期值填充的证据检查必须照常发射
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "method_const_slot_field_access_arg.yx",
        r#"
Box: Type = { v: Int }
Box.get: (N: Int) -> (n: N) -> Int = (n) => n
main: () -> Void = {
    b: Box = Box(v = 1)
    mut y: Int = 3
    r: Int = b.get(b.v)(y)
}
"#,
    );

    // Act
    let checked = check_result(&file);
    let codes = error_codes(&checked);

    // Assert - 修前红态实测：check 0 error（正确的 E1113 被清空键吞掉）
    assert_eq!(
        codes.len(),
        1,
        "an argument field access must not suppress the q=0 slot evidence check of the enclosing method call; got {codes:?}"
    );
    assert_eq!(
        codes[0], "E1113",
        "the rejection must be E1113 (compile-time evidence, same code as the function face), got: {codes:?}"
    );
    let diag = &checked.diagnostics[0].diagnostic;
    assert!(
        diag.message.contains("'N'"),
        "the diagnostic must name Box.get's own const binder N, not another method's binder; got: {}",
        diag.message
    );
    assert_eq!(
        diag.span.map(|s| s.start.line),
        Some(7),
        "the diagnostic must sit on the inner call's argument `b.v` (the `r:` line), not the declaration or the outer call"
    );
}

/// #538 修复轮 F1 锚②（先红后绿）：判定对象必须是被调方**自己的键**——
/// 实参 method 引用写键覆盖后，判定不得借**别的方法**的槽位表与 q=0 名发射。
#[test]
fn test_check_method_call_evidence_names_callee_own_const_binder() {
    // Arrange - 实参 `f.other` 命中方法绑定 `Foo.other`（写键覆盖被调方的键），
    // 同时它对 `Box.get` 的 q=0 槽 N 确实缺编译期证据
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "method_const_slot_wrong_key_arg.yx",
        r#"
Box: Type = { v: Int }
Box.get: (N: Int) -> (n: N) -> Int = (n) => n
Foo: Type = { w: Int }
Foo.other: (M: Int) -> (m: M) -> Int = (m) => m
main: () -> Void = {
    b: Box = Box(v = 1)
    f: Foo = Foo(w = 2)
    mut y: Int = 3
    r: Int = b.get(f.other)(y)
}
"#,
    );

    // Act
    let checked = check_result(&file);
    let codes = error_codes(&checked);

    // Assert - 修前红态实测：E1113 点名 'M'（错方法 Foo.other 的 binder）——
    // 判定取到了实参覆盖写入的键；修后必须点名 'N'
    assert_eq!(
        codes.len(),
        1,
        "the evidence check must fire exactly once for the inner call's q=0 slot; got {codes:?}"
    );
    assert_eq!(
        codes[0], "E1113",
        "the rejection must be E1113, got: {codes:?}"
    );
    let diag = &checked.diagnostics[0].diagnostic;
    assert!(
        diag.message.contains("'N'"),
        "the diagnostic must name Box.get's own const binder N (the callee's key), not the arg's method binder M; got: {}",
        diag.message
    );
    assert!(
        !diag.message.contains("'M'"),
        "the diagnostic must not name the arg's method binder M — the judgment must use the callee's key; got: {}",
        diag.message
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 3.20.23 / #539：跨模块导入的 const 泛型调用不检查证据（E1113，SPEC 6.9.2-B）
// ─────────────────────────────────────────────────────────────────────────────
//
// 病史门：issue #539 —— 定义方的 q=0（编译期值）事实登记在签名收集期写入的
// `PolyType` 与槽位表里，两条都是 checker 本地状态；导出面只取 `body` 丢弃
// binder，导入面构造 callable（`import_binding`）也不经槽位表注入链 ⇒ 两个
// 事实在导入面双缺，判定整段 `NotTarget`：运行期值填 q=0 槽静默通过（对照：
// 同签名本地定义报 E1113）。修前红态实测（2026-11-14，HEAD `a5f315f9` 的
// CLI 探针）：`use lib.{pick}` + `mut y` 变体 check 0 error。
//
// 判据单源：修法 = `Export` 携带定义方**已登记形态**（`const_binders` 直读
// vars 的 PolyType、`call_site_params` 直读签名收集期槽位表，不从 AST 重推），
// 导入方 `import_binding` 按本地面 `check_fn_stmt` 的同款登记形态重建——
// 判定函数（`collect_const_arg_instantiation_request`）零改动，本地面零变化。
//
// **判据口径注记（义务一查证结论）**：SPEC type-system §7.1 / RFC-011 §4.1
// 明文「调用侧义务按声明强度检查……无证据时在调用点报告」，无跨模块豁免；
// 义务本身的强制（静默通过 → 编译错误）已由量词读数用户裁决（不可逆），
// 本批与 #538/#550/#551 同构——把已裁决义务接进尚未覆盖的面（语义修正分流 C 类）。
//
// **随本批对齐的既有差异（如实登记）**：特化强制（6.8.7 单值类型）与证据检查
// 共用同一段判定与同一组事实，导入面供给事实后两者**同时**生效——issue 原文
// 夹具（`y: Int = 3` 非 mut）修后与本地面同判：第二层调用报 E1002
// （`int64::3` 单值强制），修前导入面 0 error（静默放行无效程序）。
// 限定调用（`use lib` + `lib.pick(...)`）与方法面跨模块导入不经本批接线
// （scope 无限定名条目 / 方法槽位不随导出——#553 面），保持既有不判。

/// #539 主锚（先红后绿）：跨模块导入的 const 泛型函数，q=0 槽被**真运行期值**
/// （`mut y`，无编译期值）填充必须报 E1113——与本地面同码同位置同被调方 binder。
#[test]
fn test_check_imported_const_generic_call_runtime_value_reports_e1113() {
    // Arrange - issue #539 夹具的 `mut y` 变体：lib 定义 const 泛型函数，
    // main 导入后用真运行期绑定填 q=0 槽
    let dir = temp_dir();
    create_yx_file(
        &dir,
        "lib.yx",
        "pick: (N: Int) -> (n: N) -> Int = (n) => n\n",
    );
    let file = create_yx_file(
        &dir,
        "main.yx",
        "use lib.{pick}\n\
         \n\
         main: () -> Void = {\n\
         \x20   mut y: Int = 3\n\
         \x20   r: Int = pick(y)(y)\n\
         }\n",
    );

    // Act
    let checked = check_result(&file);
    let codes = error_codes(&checked);

    // Assert - 翻面：check 从 0 错（修前红态实测）改为报恰 1 条 E1113，
    // 点名被调方自己的 binder N、位置指向内层调用的运行期实参行
    assert_eq!(
        codes.len(),
        1,
        "#539: filling the q=0 slot of an imported const-generic call with a runtime value must be rejected (E1113), not silently accepted; got {codes:?}"
    );
    assert_eq!(
        codes[0], "E1113",
        "#539: the rejection must be E1113 (same code as the local face), got: {codes:?}"
    );
    let diag = &checked.diagnostics[0].diagnostic;
    assert!(
        diag.message.contains("'N'"),
        "#539: the diagnostic must name the callee's own const binder N (carried through the export payload), got: {}",
        diag.message
    );
    assert!(
        !diag.message.contains("'n'"),
        "#539: the diagnostic must not name the value param n — the judgment must use the callee's q=0 slot table; got: {}",
        diag.message
    );
    assert_eq!(
        diag.span.map(|s| s.start.line),
        Some(5),
        "#539: the diagnostic must sit on the inner call's runtime argument `y` (the `r:` line), not the declaration or the outer call"
    );
}

/// #539 合法形态锚：字面量与 const 表达式填导入函数的 q=0 槽 ⇒ 修前修后同绿。
///
/// `pick(3)(3)`（字面量）与 `pick(2+3)(5)`（纯运算 const 表达式）都是
/// 6.9.2-B 判据下的合法证据，导入面接线不得误伤（修前实测 0 错；
/// 运行期两次调用分别产出 3 与 5——特化请求的跨模块消费不改变运行值）。
#[test]
fn test_check_imported_const_generic_call_compile_time_args_stay_accepted() {
    // Arrange
    let dir = temp_dir();
    create_yx_file(
        &dir,
        "lib.yx",
        "pick: (N: Int) -> (n: N) -> Int = (n) => n\n",
    );
    let file = create_yx_file(
        &dir,
        "main.yx",
        "use lib.{pick}\n\
         \n\
         main: () -> Void = {\n\
         \x20   r: Int = pick(3)(3)\n\
         \x20   s: Int = pick(2+3)(5)\n\
         }\n",
    );

    // Act
    let result = check_file(&file);

    // Assert
    let errors = result.expect("check should not panic on legal imported const args");
    assert_eq!(
        errors, 0,
        "#539: legal compile-time value arguments (literal / const expression) must stay accepted on the imported face; got {errors} error(s)"
    );
}

/// #539 特化对齐锚（先红后绿）：导入面供给 q=0 事实后，6.8.7 单值类型强制
/// 与本地面**同判**——`pick(3)(4)` 的第二层实参对 `int64::3` 是真不匹配，
/// 必须报 E1002（修前导入面 0 error 静默放行；本地面同一夹具修前即报 E1002）。
#[test]
fn test_check_imported_const_generic_call_specialization_matches_local() {
    // Arrange - 与本地面 E1002 形态同构的导入夹具
    let dir = temp_dir();
    create_yx_file(
        &dir,
        "lib.yx",
        "pick: (N: Int) -> (n: N) -> Int = (n) => n\n",
    );
    let file = create_yx_file(
        &dir,
        "main.yx",
        "use lib.{pick}\n\
         \n\
         main: () -> Void = {\n\
         \x20   r: Int = pick(3)(4)\n\
         }\n",
    );

    // Act
    let checked = check_result(&file);
    let codes = error_codes(&checked);

    // Assert - 导入面与本地面同判（特化面机制随同一组事实对齐，不是新语义）
    assert_eq!(
        codes.len(),
        1,
        "#539: the imported face must enforce the single-value type exactly like the local face; got {codes:?}"
    );
    assert_eq!(
        codes[0], "E1002",
        "#539: the mismatched second-layer argument must be E1002 (specialization enforcement), got: {codes:?}"
    );
}

// ============ 3.20.22 / #537：证明函数形参精化的嵌套义务在调用点被静默丢弃 ============
//
// 证明函数（返回 `Type` 的声明）的形参带精化时，对该证明函数的每次编译期调用
// 都须先满足其形参精化（以调用实参代入）——规范面是 RFC-027 §3.1（「`b: Positive(b)`
// 和 `f(5)` 一样，就是函数调用」）与 §3.3（「函数前置条件：调用 `divide(a, b)` 时，
// `b` 必须满足 `Positive` 的证据要么来自当前假设，要么来自实参自身的精化类型标注」）
// 的组合，§12.2 另规定 Unproven 不得静默放行。
//
// 实现面缺口：证明执行器（frontend/proof_execution.rs）只求值被调函数**体**，
// 从不检查其形参精化 ⇒ 义务链在第一层嵌套处断裂（issue #537：`f(42, 7)` 违反
// `Eq(7, 0)` 却零诊断；普通函数对照面 g(7, 42) 正确报 E4018）。修法 = 在唯一
// 执行点展开被调方自身的形参精化（实参代入 → 嵌套证明调用入队 / 闭合 Bool 判定），
// 判据单源：被调签名取自 typecheck 的 `bindings`（checker 归一化的唯一真相源）。
//
// 隔离结论（探针矩阵，3.20.22 实录）：静默与 IR 生成器的谓词命名空间无关；
// 模块级常量变体同一根因（常量值可由模块 AST 字面折叠解析）。嵌套实参含负
// literal 的 E2031 是另一条独立边界（issue #556），3.20.24 已收编——折叠面
// 经共享 const 求值器接受一元取负字面量形态（见下方 #556 锚）。

/// #537 主锚：证明函数形参精化的嵌套义务违反必须报 E4018，且参数段是义务链
/// 终点 `Eq(7, 0)` 的实参 `[Int(7), Int(0)]`（不是外层调用的 `[Int(7), Int(42)]`）。
/// 修前红：零诊断（义务被静默丢弃）。
#[test]
fn test_check_proof_fn_param_refinement_nested_obligation_reported() {
    // Arrange: Check 的形参 p 带精化 Eq(n, 0)；调用点 f(42, 7) 使 Check(7, 42)
    // 的体为真，但 Check 自己的形参精化 Eq(7, 0) 为假
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "proof_fn_nested_obligation.yx",
        "Eq: (a: Int, b: Int) -> Type = { a == b }\n\
         Check: (n: Int, p: Eq(n, 0)) -> Type = { n > 0 }\n\
         f: (n: Int, p: Check(7, n)) -> Int = { n }\n\
         main: () -> Void = {\n\
         \x20   y: Int = f(42, 7)\n\
         }",
    );

    // Act: 子进程跑 CLI check（断言义务链终点的参数段文本）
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

    // Assert: E4018 且参数段 = 被调证明函数自己形参精化的实参（义务链终点）
    assert!(
        text.contains("E4018"),
        "#537: f(42, 7) violates Check's own param refinement Eq(7, 0) and must be rejected with E4018; zero diagnostics means the nested obligation was silently dropped (issue #537 regression); got:\n{text}"
    );
    assert!(
        text.contains("[Int(7), Int(0)]"),
        "#537: the E4018 must carry the nested obligation's args [Int(7), Int(0)] (Check's param refinement Eq(n, 0) substituted with Check's own args), not the outer call's args [Int(7), Int(42)]; got:\n{text}"
    );
}

/// #537 模块级常量变体锚：精化引用模块级常量（`p: Eq(K, 0)`，`K: Int = 7`）时
/// 嵌套义务同样必须判定——常量值由模块 AST 折叠解析（与函数面缺值闸门的
/// 「非形参名不判」边界不同：这里常量编译期可知，义务可闭合）。
/// 修前红：零诊断（issue 复审登记的第二个丢义务变体）。
#[test]
fn test_check_proof_fn_param_refinement_module_const_obligation_reported() {
    // Arrange: Check 的形参精化引用模块级常量 K=7；Check(7, 0) 的体为真，
    // 嵌套义务 Eq(K, 0) = Eq(7, 0) 为假
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "proof_fn_nested_obligation_module_const.yx",
        "Eq: (a: Int, b: Int) -> Type = { a == b }\n\
         K: Int = 7\n\
         Check: (n: Int, p: Eq(K, 0)) -> Type = { n > -100 }\n\
         f: (n: Int, p: Check(n, 0)) -> Int = { n }\n\
         main: () -> Void = {\n\
         \x20   y: Int = f(7, 0)\n\
         }",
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

    // Assert: 嵌套义务 Eq(7, 0)（常量代入后）违反，报 E4018 带义务链终点实参
    assert!(
        text.contains("E4018"),
        "#537: the module-constant variant of the nested obligation (Eq(K, 0) with K=7) must be judged — constants are compile-time known, the obligation closes; got:\n{text}"
    );
    assert!(
        text.contains("[Int(7), Int(0)]"),
        "#537: the module-const variant must report the same obligation-chain endpoint args [Int(7), Int(0)]; got:\n{text}"
    );
}

/// #537 内联形态锚：嵌套精化是**已注册单参谓词**（Checker 把它内联成 Bool 约束，
/// 不留证明调用）时，嵌套义务同样必须判定——闭合 Bool 约束在执行器内直接求值。
/// 修前红：零诊断。
#[test]
fn test_check_proof_fn_param_refinement_inline_predicate_reported() {
    // Arrange: Check2 的形参精化 Positive(n) 走谓词内联面（约束 = n > 0 非 Call）；
    // Check2(0, 0) 的体为真，嵌套义务 0 > 0 为假
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "proof_fn_nested_obligation_inline.yx",
        "Positive: (x: Int) -> Type = { x > 0 }\n\
         Check2: (n: Int, p: Positive(n)) -> Type = { n > -100 }\n\
         f: (n: Int, p: Check2(n, 0)) -> Int = { n }\n\
         main: () -> Void = {\n\
         \x20   y: Int = f(0, 0)\n\
         }",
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

    // Assert: 闭合 Bool 约束违反 → E4018，约束文本是代入后的闭合式 (0 > 0)
    assert!(
        text.contains("E4018"),
        "#537: the inline-predicate variant (Positive(n) inlined to a Bool constraint) must also be judged — the substituted constraint (0 > 0) is closed and false; got:\n{text}"
    );
    assert!(
        text.contains("0 > 0"),
        "#537: the inline variant's E4018 must show the substituted closed constraint (0 > 0); got:\n{text}"
    );
}

/// #537 合法形态锚（分流判据第 2 条的控制面）：嵌套义务**成立**的合法程序
/// 零诊断——修复只把「原先非成功」的路径变响亮，不得让合法链开始报错。
#[test]
fn test_check_proof_fn_param_refinement_nested_valid_chain_accepted() {
    // Arrange: 同构于主锚，但实参使嵌套义务成立：Check(0, 0) 的体为真
    //（0 > -100），Check 的形参精化 Eq(0, 0) 也成立
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "proof_fn_nested_obligation_valid.yx",
        "Eq: (a: Int, b: Int) -> Type = { a == b }\n\
         Check: (n: Int, p: Eq(n, 0)) -> Type = { n > -100 }\n\
         f: (n: Int, p: Check(n, 0)) -> Int = { n }\n\
         main: () -> Void = {\n\
         \x20   y: Int = f(0, 0)\n\
         }",
    );

    // Act
    let result = check_file(&file);

    // Assert: 合法义务链零诊断（原先成功的程序不得因修复变失败）
    let errors = result.expect("valid nested obligation chain should check");
    assert_eq!(
        errors, 0,
        "#537: a program whose nested refinement obligations all hold (Eq(0, 0) is true) must stay accepted with 0 diagnostics — the fix may only turn previously-failing obligations loud; got {errors} error(s)"
    );
}

// ---- issue #556：负字面量证明调用实参在 try_proof_fn_call 的折叠 ----
//
// RFC-027 §3.1：`f(5)` 与 `f(-5)` 同为函数调用实参形态（词法 `Literal::Int`
// 为 i128，一元取负是表达式语法的一部分）——折叠面拒收负字面量 ⇒ 义务不进
// 证明管道，合法程序被 E2031 假拒绝（修前实测，3.20.24 探针 p1/p2/p5）。
// 修法：折叠面把一元取负形态交共享 const 求值器（i128 checked_neg，#507 口径）。
//
// 嵌套面无需改动（查证修正 issue 自述）：嵌套义务的实参来自①被调签名约束
//（声明侧负字面量已在类型域经共享项归一化折叠为 `MonoType::Literal`，
// mono.rs `GenericArg::as_type`）与②已折叠的 `ConstValue` 实参——`UnOp`
// 形态在那里不可达；声明侧负字面量的嵌套义务修前已正常判定（探针 p6/p8）。

/// #556 主锚（违反值）：`f(-5, 0)` 使义务 `Eq(-5, 0)` 为假——修前 E2031（合法
/// 义务被假拒绝），修后必须进证明管道报 E4018，且参数段是折叠后的实参。
#[test]
fn test_check_proof_fn_call_neg_literal_violation_reports_e4018() {
    // Arrange: Eq(-5, 0) 为假（a == b 证伪）
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "proof_fn_neg_literal_violation.yx",
        "Eq: (a: Int, b: Int) -> Type = { a == b }\n\
         f: (n: Int, p: Eq(n, 0)) -> Int = { n }\n\
         main: () -> Void = {\n\
         \x20   y: Int = f(-5, 0)\n\
         }",
    );

    // Act: 子进程跑 CLI check（断言诊断码与折叠后的义务实参文本）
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

    // Assert: E4018 且参数段为折叠后的 [Int(-5), Int(0)]——不得再是 E2031
    assert!(
        text.contains("E4018"),
        "#556: f(-5, 0) violates Eq(-5, 0) and must be rejected via the proof pipeline with E4018; a bare E2031 means the negative-literal arg was not folded (issue #556 regression); got:\n{text}"
    );
    assert!(
        text.contains("[Int(-5), Int(0)]"),
        "#556: the E4018 must carry the folded args [Int(-5), Int(0)]; got:\n{text}"
    );
    assert!(
        !text.contains("E2031"),
        "#556: the negative-literal obligation must reach the proof pipeline, not fall through to E2031; got:\n{text}"
    );
}

/// #556 满足值锚：`f(-5, 0)` 使义务 `Eq(-5, -5)` 成立——修前 E2031，修后
/// 零诊断编译通过（合法程序的假拒绝被修复，且不得反向新增其它诊断）。
#[test]
fn test_check_proof_fn_call_neg_literal_satisfied_compiles_clean() {
    // Arrange: Eq(n, n) 代入 -5 得 Eq(-5, -5)，义务成立
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "proof_fn_neg_literal_satisfied.yx",
        "Eq: (a: Int, b: Int) -> Type = { a == b }\n\
         f: (n: Int, p: Eq(n, n)) -> Int = { n }\n\
         main: () -> Void = {\n\
         \x20   y: Int = f(-5, 0)\n\
         }",
    );

    // Act
    let result = check_file(&file);

    // Assert: 零诊断（修前 E2031 的合法程序，修后编译通过）
    let errors = result.expect("satisfied negative-literal proof call should check");
    assert_eq!(
        errors, 0,
        "#556: f(-5, 0) with the always-true obligation Eq(-5, -5) must compile with 0 diagnostics; got {errors} error(s)"
    );
}

/// #556 嵌套面现状锚：被调签名里的声明侧负字面量（`p: Eq(n, -1)`）在嵌套
/// 义务展开处修前已正常判定（声明侧经共享项归一化折叠为字面量值，见上方
/// 查证注记）——本修不动嵌套面，该形态必须保持报 E4018。
#[test]
fn test_check_proof_fn_nested_declared_neg_literal_still_reported() {
    // Arrange: Check 的形参精化 Eq(n, -1) 代入 n=5 得 Eq(5, -1)，为假；
    // Check 的体 n > -100 在 n=5 处为真——E4018 只能来自嵌套义务
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "proof_fn_nested_declared_neg_literal.yx",
        "Eq: (a: Int, b: Int) -> Type = { a == b }\n\
         Check: (n: Int, p: Eq(n, -1)) -> Type = { n > -100 }\n\
         f: (n: Int, p: Check(n, 0)) -> Int = { n }\n\
         main: () -> Void = {\n\
         \x20   y: Int = f(5, 0)\n\
         }",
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

    // Assert: 嵌套义务 Eq(5, -1) 判伪报 E4018，参数段 [Int(5), Int(-1)]
    assert!(
        text.contains("E4018"),
        "#556: the nested obligation Eq(5, -1) with a declared negative literal must be judged (declaration-side negatives fold to literal values); got:\n{text}"
    );
    assert!(
        text.contains("[Int(5), Int(-1)]"),
        "#556: the nested E4018 must carry the substituted args [Int(5), Int(-1)]; got:\n{text}"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 3.20.32 / #553：方法面证据检查的剩余形态（E1113，SPEC type-system §7.1）
// ─────────────────────────────────────────────────────────────────────────────
//
// 病史门：issue #553 —— #538（3.20.21）接线了「变量接收者 + 无接收者位声明」
// 形态后，其余方法形态的 q=0（编译期值）槽被运行期值填充仍零诊断：
// ① 显式 self 接收者（`Box.get: (self: &Box, N: Int) -> (n: N) -> Int`）——
//    接收者占签名 params[0]，`method_binding_call_key` 命中后判定整段让路；
//    且柯里化签名的槽位表是全链拍平名，首次调用只填外层位 ⇒ 共享绑定判据的
//    缺参校验把内层位当缺参退回恒等对位，恒等落在接收者槽上（非 const 位）；
// ③ 外部绑定（`Box.get = f`，含类型体 `get = f`）——只登记 `method_bindings`，
//    调用点槽位查表缺项 ⇒ NotTarget。
// 修前红态实测（2026-11-17，CLI 探针，HEAD `72f12e99` 纯净构建）：下列四个
// 主锚夹具的 `mut y` 变体全部 check 0 error；对照夹具（字面量实参）同批实测
// 0 error（合法证据两形态都放行）。
//
// 形态②查证结论（如实登记）：类型体方法带**方法自带 q=0 槽**的注解在当前
// 语言不可构造——方法自己的 q=0 参数名在类型体注解作用域外（E1003，探针
// p2_min_curried）；借类型自身的 q=0 参数名且体未引用时报 E1094（探针
// p2_anon_typeslot）；补引用后构造位报 E1002（探针 p2_anon_typeslot2）。可构造
// 的类型体方法是 External/DefaultExternal 绑定（`{ get = f }`），它与顶层
// `Type.method = f` 走同一登记口 ⇒ 本批由同一条槽位登记路径覆盖（主锚②）。
// 类型体 Anonymous 绑定（`((..)->R)[pos] = lambda`）注册 method_bindings 但
// 无法声明 q=0 槽 ⇒ 无 E1113 面，不登记空条目。无 [pos] 的
// `{ get: FnType = lambda }` 是**默认值字段**而非方法绑定，其调用是记录形态
// 调用（`method_binding_call_key` 依既有判据返回 None），不经方法面链路。
//
// 判据单源：本批不改 E1113 判定（槽位定位、证据判据、发射点沿用 #538 同段）；
// 修法只有两处注入——① 判定入口的接收者位偏移（`method_binding_call_key` 的
// 既有接收者校验为唯一判据，实参对位沿用共享 `bind_args_to_params` 的
// `recv_offset` 形参——与调用侧 `bind_named_args` 的 offset 1 同一口径），
// ③ 外部绑定登记口补写槽位事实（直读被绑函数已登记形态，#539 同纪律）。
//
// 跨模块方法导入不在本批（issue #553 face ④ / #539 轴）：方法槽位事实需随
// `ModuleInfo.method_bindings` 跨界的平行载体（该方法类型本身已跨界——
// `extract_module_info` 克隆 env.method_bindings、driver 注入 env——但槽位表
// `declared_call_site_params` 无对应载体），且方法随 use 的门控粒度属语义设计
// 面 ⇒ 另案登记，本批保持既有不判。

/// #553 主锚①（先红后绿）：显式 `self` 接收者方法的 q=0 槽被**真运行期值**
/// （`mut y`）填充必须报 E1113，点名被调方自己的 binder N——与 #538 锚同判据。
#[test]
fn test_check_method_with_explicit_receiver_runtime_value_in_const_slot_reports_e1113() {
    // Arrange - 形态①：声明含接收者位（params[0] = &Box），q=0 槽 N 在内层
    // 柯里位；`mut y` 按 6.8.5-2a 是真运行期绑定（无编译期值）
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "method_self_recv_const_slot_runtime_value.yx",
        r#"
Box: Type = { v: Int }
Box.get: (self: &Box, N: Int) -> (n: N) -> Int = (n) => n
main: () -> Void = {
    b: Box = Box(v = 1)
    mut y: Int = 3
    r: Int = b.get(y)(y)
}
"#,
    );

    // Act
    let checked = check_result(&file);
    let codes = error_codes(&checked);

    // Assert - 翻面：check 从 0 错（修前红态实测）改为恰 1 条 E1113，
    // 点名被调方 binder N、位置指向填槽实参行
    assert_eq!(
        codes.len(),
        1,
        "#553 form①: filling the q=0 slot of an explicit-receiver method call with a runtime value must be rejected (E1113), not silently accepted; got {codes:?}"
    );
    assert_eq!(
        codes[0], "E1113",
        "#553 form①: the rejection must be E1113 (same code as the function face), got: {codes:?}"
    );
    let diag = &checked.diagnostics[0].diagnostic;
    assert!(
        diag.message.contains("'N'"),
        "#553 form①: the diagnostic must name Box.get's own const binder N; got: {}",
        diag.message
    );
    assert_eq!(
        diag.span.map(|s| s.start.line),
        Some(7),
        "#553 form①: the diagnostic must sit on the slot-filling argument `y` (the `r:` line), not the declaration"
    );
}

/// #553 主锚③a（先红后绿）：顶层外部绑定 `Box.get = f` 的 q=0 槽被运行期值
/// 填充必须报 E1113——绑定登记口补写槽位事实后，与本地方法声明同判。
#[test]
fn test_check_external_binding_runtime_value_in_const_slot_reports_e1113() {
    // Arrange - 形态③（接收者无位绑定）：被绑函数首参不是接收者类型 ⇒
    // `method_binding_call_key` 不命中，实参直对声明槽位（recv_offset 0）
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "external_binding_const_slot_runtime_value.yx",
        r#"
Box: Type = { v: Int }
get_impl: (N: Int) -> (n: N) -> Int = (n) => n
Box.get = get_impl
main: () -> Void = {
    b: Box = Box(v = 1)
    mut y: Int = 3
    r: Int = b.get(y)(y)
}
"#,
    );

    // Act
    let checked = check_result(&file);
    let codes = error_codes(&checked);

    // Assert - 翻面：check 从 0 错（修前红态实测）改为恰 1 条 E1113，
    // 点名被绑函数登记的 q=0 名 N
    assert_eq!(
        codes.len(),
        1,
        "#553 form③: filling the q=0 slot of an externally bound method with a runtime value must be rejected (E1113); got {codes:?}"
    );
    assert_eq!(
        codes[0], "E1113",
        "#553 form③: the rejection must be E1113 (same code as the declaration face), got: {codes:?}"
    );
    let diag = &checked.diagnostics[0].diagnostic;
    assert!(
        diag.message.contains("'N'"),
        "#553 form③: the diagnostic must name the bound function's q=0 name N; got: {}",
        diag.message
    );
}

/// #553 主锚③b（先红后绿）：被绑函数**首参是接收者类型**的外部绑定
/// （`get_impl: (b: Box, ..)`，实例占住 params[0]）——实参从 params[1..] 对位
/// （接收者位偏移 1），q=0 槽被运行期值填充必须报 E1113。
#[test]
fn test_check_external_binding_receiver_typed_fn_runtime_value_reports_e1113() {
    // Arrange - 形态③（接收者占位绑定）：`method_binding_call_key` 的接收者
    // 校验命中（params[0] = Box）⇒ 槽位对位必须跳过接收者槽，实参 y 才对到
    // q=0 名 N
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "external_binding_receiver_fn_const_slot.yx",
        r#"
Box: Type = { v: Int }
get_impl: (b: Box, N: Int) -> (n: N) -> Int = (n) => n
Box.get = get_impl
main: () -> Void = {
    b: Box = Box(v = 1)
    mut y: Int = 3
    r: Int = b.get(y)(y)
}
"#,
    );

    // Act
    let checked = check_result(&file);
    let codes = error_codes(&checked);

    // Assert - 翻面：check 从 0 错（修前红态实测）改为恰 1 条 E1113
    assert_eq!(
        codes.len(),
        1,
        "#553 form③b: a receiver-occupying external binding must align args past the receiver slot and reject a runtime value in the q=0 slot (E1113); got {codes:?}"
    );
    assert_eq!(
        codes[0], "E1113",
        "#553 form③b: the rejection must be E1113, got: {codes:?}"
    );
    let diag = &checked.diagnostics[0].diagnostic;
    assert!(
        diag.message.contains("'N'"),
        "#553 form③b: the diagnostic must name the bound function's q=0 name N (not the receiver b); got: {}",
        diag.message
    );
}

/// #553 主锚②（先红后绿）：类型体外部绑定（`{ get = f }`，DefaultExternal）
/// 与顶层 `Type.method = f` 走同一登记口——q=0 槽被运行期值填充必须报 E1113。
#[test]
fn test_check_type_body_external_binding_runtime_value_in_const_slot_reports_e1113() {
    // Arrange - 形态②的可构造形态：类型体 DefaultExternal 绑定；被绑函数带
    // q=0 槽（柯里化签名，首次调用只填外层位）
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "type_body_external_binding_const_slot.yx",
        r#"
Box: Type = { v: Int, get = get_impl }
get_impl: (N: Int) -> (n: N) -> Int = (n) => n
main: () -> Void = {
    b: Box = Box(v = 1)
    mut y: Int = 3
    r: Int = b.get(y)(y)
}
"#,
    );

    // Act
    let checked = check_result(&file);
    let codes = error_codes(&checked);

    // Assert - 翻面：check 从 0 错（修前红态实测）改为恰 1 条 E1113
    assert_eq!(
        codes.len(),
        1,
        "#553 form②: filling the q=0 slot of a type-body external binding with a runtime value must be rejected (E1113); got {codes:?}"
    );
    assert_eq!(
        codes[0], "E1113",
        "#553 form②: the rejection must be E1113, got: {codes:?}"
    );
    let diag = &checked.diagnostics[0].diagnostic;
    assert!(
        diag.message.contains("'N'"),
        "#553 form②: the diagnostic must name the bound function's q=0 name N; got: {}",
        diag.message
    );
}

/// #553 对照锚①：显式接收者方法的**编译期常量实参**（字面量 / 纯 const 表达式）
/// 修前修后同绿——证据齐备的合法调用不得被新增的接收者位对位误伤。
#[test]
fn test_check_method_with_explicit_receiver_compile_time_args_stay_accepted() {
    // Arrange - 同一形态①声明，q=0 槽填字面量与 const 表达式（修前实测 0 错）
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "method_self_recv_const_slot_legal_args.yx",
        r#"
Box: Type = { v: Int }
Box.get: (self: &Box, N: Int) -> (n: N) -> Int = (n) => n
main: () -> Void = {
    b: Box = Box(v = 1)
    r: Int = b.get(3)(3)
    s: Int = b.get(2+3)(5)
}
"#,
    );

    // Act
    let result = check_file(&file);

    // Assert
    let errors = result.expect("check should not panic on legal receiver-ful const args");
    assert_eq!(
        errors, 0,
        "#553: legal compile-time value arguments must stay accepted on the explicit-receiver method face; got {errors} error(s)"
    );
}

/// #553 对照锚③：外部绑定方法的编译期常量实参修前修后同绿（两条绑定路径
/// 各一形态——接收者无位与接收者占位）。
#[test]
fn test_check_external_binding_compile_time_args_stay_accepted() {
    // Arrange - 形态③两变体的合法形态（修前实测 0 错）
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "external_binding_const_slot_legal_args.yx",
        r#"
Box: Type = { v: Int }
get_impl: (N: Int) -> (n: N) -> Int = (n) => n
get_recv_impl: (b: Box, N: Int) -> (n: N) -> Int = (n) => n
Box.get = get_impl
Box.get2 = get_recv_impl
main: () -> Void = {
    b: Box = Box(v = 1)
    r: Int = b.get(3)(3)
    s: Int = b.get2(2+3)(5)
}
"#,
    );

    // Act
    let result = check_file(&file);

    // Assert
    let errors = result.expect("check should not panic on legal external-binding const args");
    assert_eq!(
        errors, 0,
        "#553: legal compile-time value arguments must stay accepted on both external-binding registration paths; got {errors} error(s)"
    );
}
