//! 谓词排除判据、跨单元谓词可见性、curry 精化与绑定注解测试（自 check.rs 拆分）

use super::*;

// ============ 3.20.8 / #511 t3 low：谓词排除判据不得回归窄化形态 ============
//
// 判据单源后（inference/statements.rs 的 const 用途精筛读 `predicate_names`，
// 由 checker.rs 注入点用 `is_predicate_application` 同源预计算——内置谓词 /
// `predicate_defs` / `env.vars` 三源），若该判据回归为 3.20.8 前的窄化形态
// （只认 `Terminates` 字面量 ∪ 证明函数基类型表判名），证明函数谓词
// `IsPositive` 应用 `IsPositive(b)` 的实参位 `b` 会被类型位置扫描
// （`ast::name_used_as_type` 的 `Generic` 臂）误计入 const 泛型用途——形参名被
// 当作 const 绑定并替换成底层具体类型，精化约束在到达消费端之前就丢失
// （E1092 类症状，见 `const_param::used_as_const_in_annotation` 的
// `is_predicate` 注入）。

/// 谓词应用实参位不得计入 const 泛型用途（判据窄化回归锚）。
#[test]
fn test_check_predicate_application_arg_not_collected_as_const() {
    // Arrange: 证明函数谓词 + 形参位精化——谓词应用的实参 `b` 是编译期
    // 表达式（值），不是类型引用；`f` 的签名不含 const 候选，check 应零诊断。
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "predicate_const_anchor.yx",
        "IsPositive: (x: Int) -> Type = { x > 0 }\n\
         f: (b: IsPositive(b)) -> Int = { 0 }\n\
         main = () => { print(f(5)) }",
    );

    // Act
    let result = check_file(&file);

    // Assert: 判据正确 ⇒ 谓词实参位被排除 ⇒ 无误收类诊断。
    // 判据回归窄化时 `b` 会进 const_binders 并被替换，此处将出现 E10xx。
    let errors = result.expect("well-formed predicate refinement should check cleanly");
    assert_eq!(
        errors, 0,
        "predicate application arg must not enter const binder names (3.20.8 single-source criterion); got {errors} error(s)"
    );
}

/// 内置谓词 `Terminates` 的测度位同样不得计入 const 泛型用途（内置源锚）。
#[test]
fn test_check_terminates_measure_arg_not_collected_as_const() {
    // Arrange: 内置谓词无源码声明（RFC-027 §6.9），判据必须经内置源命中；
    // 返回位 `Terminates(b)` 的 `b` 是测度表达式，`a`/`b` 均为运行时值参数。
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "terminates_const_anchor.yx",
        "gcd: (a: Int, b: Int) -> Terminates(b) = {\n\
         \x20 if b == 0 { return a }\n\
         \x20 return gcd(b, a % b)\n\
         }\n\
         main = () => { print(gcd(48, 18)) }",
    );

    // Act
    let result = check_file(&file);

    // Assert: 内置谓词源命中 ⇒ 测度位排除 ⇒ 零诊断（rfc027a T1 验收面）。
    let errors = result.expect("well-formed Terminates annotation should check cleanly");
    assert_eq!(
        errors, 0,
        "Terminates measure arg must not enter const binder names (3.20.8 single-source criterion); got {errors} error(s)"
    );
}

// ============ 3.20.9 / #522：跨单元谓词可见性（Registry 面）============
//
// 判据改为声明级 namespace（`probe::TypeLevelNamespace`，全部可见单元 scan
// 并集）后，lib.yx 声明谓词、main.yx 声明精化签名的多文件形态里，谓词应用
// 实参位 `N` 在全部诊断中必须保持**未替换**。修前 Registry 阶段判据三臂不
// 完整 ⇒ `N` 被误收 const 用途并替换成底层类型，诊断文本出现
// `IsPositive(int64)`（E1012 `found 'IsPositive(int64)'`）。
//
// 注：夹具经 check 仍会报既有的 `IsPositive(N)` 形态诊断（导入谓词的精化
// 正格化在导入面不可见，属另一缺陷面，非本锚判定对象）；本锚只钉
// 「误替换形态不得回归」。

/// #522 回归锚：多文件谓词应用实参位不得被替换成底层类型。
#[test]
fn test_check_multifile_predicate_arg_not_misreplaced() {
    // Arrange: lib.yx 声明谓词、main.yx `use lib.{IsPositive}` 后声明
    // const 形参签名——谓词应用实参位 `N` 是编译期表达式（值），不是类型引用
    let dir = temp_dir();
    create_yx_file(&dir, "lib.yx", "IsPositive: (x: Int) -> Type = { x > 0 }\n");
    let main_file = create_yx_file(
        &dir,
        "main.yx",
        "use lib.{IsPositive}\n\
         \n\
         sum: (N: Int) -> (x: IsPositive(N)) -> Int = (x) => x\n\
         \n\
         main: () -> Void = {\n\
         \x20   print(sum(42)(5))\n\
         }\n\
         \n\
         main()\n",
    );

    // Act: 子进程跑 CLI check（诊断文本是判据面，run_check_command_once 只回计数）
    let output = Command::new(env!("CARGO_BIN_EXE_yaoxiang-rs"))
        .arg("check")
        .arg(&main_file)
        .current_dir(&dir)
        .output()
        .expect("failed to run yaoxiang-rs check");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    // Assert: 谓词应用实参位 `N` 不得被替换——诊断中不得出现 `IsPositive(int64)`
    // （`N` 误收 const 用途并被替换成底层类型的 #522 形态）
    assert!(
        !text.contains("IsPositive(int64)"),
        "#522: cross-unit predicate application arg N must stay unreplaced in all diagnostics; got: {text}"
    );
}

// ============ 3.20.10 / #523：curry 内层参数位精化按 base 统一 ============
//
// RFC-027 §6：精化是编译期约束，对统一**透明**——消费端按证明函数基类型
// （`proof_fn_bases`）剥到 base 再统一。形参位（外层参数组）在注册期已剥
// （3.20.8 既有锚覆盖）；curry 内层参数组的精化标注此前原样进入调用点
// 统一，基类型实参被假拒绝——E1002 `Expected type 'IsPositive(N)', found
// type 'int64'`（N 保持未替换，判据面正确，是消费端统一缺口，#522 教训
// 的同轴：诊断不得出现替换后的谓词实参）。
//
// 修法：调用点逐参统一前与注册期共用同一剥除实现
// （`strip_refined_with_proof_fns`，判据单源）。

/// #523 主锚：curry 内层参数位的精化在完整应用时按 base 统一，不假拒绝。
#[test]
fn test_check_curry_inner_refined_param_unifies_with_base() {
    // Arrange: 本地谓词声明 + const 柯里签名，精化在内层参数组——
    // 部分应用 `sum(5)` 合法（约束不在此评估）；完整应用 `sum(5)(3)` 的
    // 第二个实参对内层 `IsPositive(N)` 统一，必须按基类型 Int(64) 接受。
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "curry_inner_refinement.yx",
        "IsPositive: (x: Int) -> Type = { x > 0 }\n\
         sum: (N: Int) -> (x: IsPositive(N)) -> Int = { 0 }\n\
         main = () => { print(sum(5)(3)) }",
    );

    // Act
    let result = check_file(&file);

    // Assert: 内层精化按 base 统一 ⇒ 零诊断（issue #523 验收面）。
    // 消费端缺口回归时此处报 E1002 `Expected type 'IsPositive(N)', found
    // type 'int64'`（假拒绝形态）。
    let errors = result.expect("curry call with inner refined param should check cleanly");
    assert_eq!(
        errors, 0,
        "#523: curry inner-layer refined param must unify by proof-fn base type (IsPositive(N) -> Int(64)), not be falsely rejected; got {errors} error(s)"
    );
}

/// #523 补锚：精化位在**后续** curry 组（第三层）同样按 base 统一。
#[test]
fn test_check_curry_refinement_in_later_group_unifies_with_base() {
    // Arrange: 三层柯里，精化只在第三组（中间组是普通值参数）——剥除
    // 必须逐层生效，不依赖「精化在第一个内层组」的位置假设。
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "curry_later_group_refinement.yx",
        "IsPositive: (x: Int) -> Type = { x > 0 }\n\
         f: (N: Int) -> (a: Int) -> (x: IsPositive(N)) -> Int = { 0 }\n\
         main = () => { print(f(5)(1)(3)) }",
    );

    // Act
    let result = check_file(&file);

    // Assert: 第三次应用的实参对 `IsPositive(N)` 统一按 base 放行。
    let errors = result.expect("curry call with refinement in a later group should check cleanly");
    assert_eq!(
        errors, 0,
        "#523: refined param in a later curry group must unify by base type; got {errors} error(s)"
    );
}

/// #523 补锚：**多个**内层组同时带精化，逐实参各自剥 base。
#[test]
fn test_check_curry_refined_params_in_two_groups_unify_with_base() {
    // Arrange: 两层内层组的参数位都带精化——剥除必须按实参逐位生效
    //（第二、第三次应用各自对精化形态统一），不能只剥第一处。
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "curry_two_refined_groups.yx",
        "IsPositive: (x: Int) -> Type = { x > 0 }\n\
         g: (N: Int) -> (x: IsPositive(N)) -> (y: IsPositive(N)) -> Int = { 0 }\n\
         main = () => { print(g(5)(3)(4)) }",
    );

    // Act
    let result = check_file(&file);

    // Assert: 两处内层精化都按 base 统一 ⇒ 零诊断。
    let errors = result.expect("curry call with refined params in two groups should check cleanly");
    assert_eq!(
        errors, 0,
        "#523: refined params in every curry group must unify by base type; got {errors} error(s)"
    );
}

/// #523 反向锚（t3 复审建议）：剥 base 只对统一**透明**，不遮蔽真不匹配——
/// 内层精化位的实参类型真错时必须仍报错。没有这条，「剥除退化成跳过统一」
/// 的遮蔽型回归会让上面三个零诊断锚全绿。
#[test]
fn test_check_curry_refined_param_genuine_mismatch_still_reports() {
    // Arrange: 与主锚同构，但第二实参是 String——对剥后基类型 Int(64)
    // 是真不匹配，必须恰好报一条错（E1002 Expected type 'int64'）。
    // 诊断文本不得含 IsPositive 字样（#522 红线，由既有
    // test_check_multifile_predicate_arg_not_misreplaced 的文本面锚钉住）。
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "curry_refined_genuine_mismatch.yx",
        "IsPositive: (x: Int) -> Type = { x > 0 }\n\
         sum: (N: Int) -> (x: IsPositive(N)) -> Int = { 0 }\n\
         main = () => { print(sum(5)(\"str\")) }",
    );

    // Act
    let result = check_file(&file);

    // Assert: 真不匹配仍被拒绝 ⇒ 恰一条诊断；零诊断 = 统一被遮蔽（回归）。
    let errors = result.expect("check should complete for genuinely mismatched refined param");
    assert_eq!(
        errors, 1,
        "#523: stripping refinement must stay transparent to unification — a genuinely mismatched argument (String vs Int(64)) must still be rejected with exactly one error; got {errors} error(s)"
    );
}

// ============ 3.20.11 / #524：导入谓词 def 跨单元传播（甲案）============
//
// 谓词 def（`PredicateDef { param_name, param_type, constraint }` 三元组）
// 随 Registry 导出面携带：Export 增设 `predicate_def` 载荷，定义方
// `extract_module_info` 用与第零遍同源的构建判据提取，导入方
// `register_use_export` 按 use 门控并入 `env.predicate_defs`，并同构登记
// proof-fn 形态变量（本地面的 `add_type_definition` RFC-027 Phase 2.5 分支
// 同款）——模板面与剥基类型面在导入方同权可用。
//
// 可见性语义（2026-11-03 用户裁决，甲案的一部分）：use 是唯一跨单元名引入
// 机制，**未导入的谓词解析失败是正确行为**——解析跟函数/类型走同一扇门。

/// #524 主锚：导入谓词的精化签名在完整应用时零诊断。
#[test]
fn test_check_imported_predicate_def_propagates_full_application() {
    // Arrange: lib.yx 声明谓词、main.yx `use lib.{IsPositive}` 后声明精化
    // 签名并完整应用——修前 env.predicate_defs 与 proof_fn_bases 双缺，
    // E1012 + E1002（CLI 复现：target/yx-scratch 同构夹具，2026-11-03）
    let dir = temp_dir();
    create_yx_file(&dir, "lib.yx", "IsPositive: (x: Int) -> Type = { x > 0 }\n");
    let main_file = create_yx_file(
        &dir,
        "main.yx",
        "use lib.{IsPositive}\n\
         \n\
         sum: (N: Int) -> (x: IsPositive(N)) -> Int = (x) => x\n\
         \n\
         main: () -> Void = {\n\
         \x20   print(sum(5)(3))\n\
         }\n",
    );

    // Act
    let result = check_file(&main_file);

    // Assert: def 随导出传播、按 use 门控并入 ⇒ 模板正格化与剥基类型在
    // 导入方都可用 ⇒ 零诊断（义务验证含在内）
    let errors = result.expect("imported predicate refinement should check cleanly");
    assert_eq!(
        errors, 0,
        "#524: imported predicate def must propagate via Registry export surface — full application sum(5)(3) must check with 0 diagnostics; got {errors} error(s)"
    );
}

/// #524 补锚：部分应用形态同样零诊断（#523 教训同轴——curry 内层精化位
/// 在「先部分应用、再完整应用」路径上同样要按 base 统一）。
#[test]
fn test_check_imported_predicate_def_propagates_partial_application() {
    // Arrange: 与主锚同构，部分应用先落一个绑定、再经绑定完整应用
    let dir = temp_dir();
    create_yx_file(&dir, "lib.yx", "IsPositive: (x: Int) -> Type = { x > 0 }\n");
    let main_file = create_yx_file(
        &dir,
        "main.yx",
        "use lib.{IsPositive}\n\
         \n\
         sum: (N: Int) -> (x: IsPositive(N)) -> Int = (x) => x\n\
         \n\
         main: () -> Void = {\n\
         \x20   partial = sum(5)\n\
         \x20   print(partial(3))\n\
         }\n",
    );

    // Act
    let result = check_file(&main_file);

    // Assert: 部分应用产出的函数值与后续完整应用都按剥后基类型统一 ⇒ 零诊断
    let errors = result.expect("imported predicate partial application should check cleanly");
    assert_eq!(
        errors, 0,
        "#524: imported predicate def must propagate — partial application sum(5) then full application must check with 0 diagnostics; got {errors} error(s)"
    );
}

/// #524 use 门控锚：**未导入**的谓词解析失败是正确行为（可见性语义，
/// 2026-11-03 用户裁决）——use 是唯一跨单元名引入机制，解析跟函数/类型
/// 走同一扇门。此锚常驻：若日后把全部 def 无视 use 门控整体并入，此处翻红。
#[test]
fn test_check_unimported_predicate_use_still_rejected() {
    // Arrange: lib 声明两个谓词，main 只导入其一，另一谓词用于精化签名
    let dir = temp_dir();
    create_yx_file(
        &dir,
        "lib.yx",
        "IsPositive: (x: Int) -> Type = { x > 0 }\n\
         NonNegative: (x: Int) -> Type = { x >= 0 }\n",
    );
    let main_file = create_yx_file(
        &dir,
        "main.yx",
        "use lib.{IsPositive}\n\
         \n\
         sum: (N: Int) -> (x: NonNegative(N)) -> Int = (x) => x\n\
         \n\
         main: () -> Void = {\n\
         \x20   print(sum(5)(3))\n\
         }\n",
    );

    // Act
    let result = check_file(&main_file);

    // Assert: 未导入谓词的使用必须被拒绝（不钉具体诊断码——那是解析失败
    // 形态的实现细节；钉住的是「必须失败」这一语义决策面）
    let errors = result.expect("check should complete for unimported predicate use");
    assert!(
        errors >= 1,
        "#524 visibility: an imported-gated predicate NOT brought in by use must fail resolution (use is the only cross-unit name introduction); got {errors} error(s)"
    );
}

// ============ 3.20.16 / #527：多参数谓词的导入面与本地面同构 ============
//
// 多参数带约束 TypeDefinition 形态谓词（`SumUpTo: (n: Int, s: Int) -> Type =
// { s == n * 2 }`）在本地面由 `add_type_definition` 的 RFC-027 Phase 2.5 分支
// 登记为 proof-fn 形态变量（形参类型 = 签名全部形参，经
// `lookup_proof_fn_base_type` 按全形参查元数可解析）；导入面此前因 def 构建
// 判据按单参数收窄（`PredicateDef` 是单参数三元组）拿不到 def，
// `register_use_export` Type 臂回退 Struct poly，与本地面不同构 ⇒ 使用被
// E1012 + E1002 拒绝——#524 甲案「导入谓词与本地面同权」在多参数形态的
// 边界偏差。
//
// 修法 = proof-fn 形参清单随导出携带（`Export.proof_fn_params`，定义方
// `env.vars` 已登记形态直读，判据单源仍是 `add_type_definition` 与
// `PredicateDef::proof_fn_type`），导入方经形态构造单源重建同构变量。
// 两条不变量由锚常驻钉住：
// - 模板面不扩权：多参数谓词**不并入** `env.predicate_defs`（本地面的
//   第零遍同样不登记）——元数检查只走证明函数面
//   （`lookup_proof_fn_base_type`），expected = 声明形参个数；若模板面被
//   扩权（def 并入后 `try_resolve` 阶段 1 接管），元数边界锚会因 E1093
//   消失而翻红。
// - use 门控不变：新载荷只随 use 选中的导出物化，未导入仍拒
//   （2026-11-03 裁决语义，#524 门控锚同轴）。

/// #527 本地面现状锚：多参数谓词在本文件的签名形参位使用——钉住现状
/// （修前修后同绿：本地面的登记形态与解析路径零变化）。
#[test]
fn test_check_local_multiparam_predicate_signature_use_clean() {
    // Arrange: 多参数带约束 TypeDefinition 谓词 + 签名形参位完整应用
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "local_multiparam_predicate.yx",
        "SumUpTo: (n: Int, s: Int) -> Type = { s == n * 2 }\n\
         g: (b: Int) -> (x: SumUpTo(b, 4)) -> Int = (x) => x\n\
         main: () -> Void = { print(g(3)(5)) }",
    );

    // Act
    let result = check_file(&file);

    // Assert: 本地面多参数谓词可解析（现状零诊断，导入面修后须与此同判）
    let errors = result.expect("local multiparam predicate should check cleanly");
    assert_eq!(
        errors, 0,
        "#527: local surface for a multi-param constrained predicate must stay clean (registration form and resolution path unchanged by the fix); got {errors} error(s)"
    );
}

/// #527 主锚：同一谓词 use 导入后，签名形参位使用与本地面同判（零诊断）。
/// 修前红：E1012 `expected 'int64', found 'SumUpTo(b, int64::4)'` +
/// E1002（导入面回退 Struct poly，正格化不发生）。
#[test]
fn test_check_imported_multiparam_predicate_matches_local() {
    // Arrange: lib.yx 声明多参数谓词、main.yx `use lib.{SumUpTo}` 后同形态使用
    let dir = temp_dir();
    create_yx_file(
        &dir,
        "lib.yx",
        "SumUpTo: (n: Int, s: Int) -> Type = { s == n * 2 }\n",
    );
    let main_file = create_yx_file(
        &dir,
        "main.yx",
        "use lib.{SumUpTo}\n\
         \n\
         g: (b: Int) -> (x: SumUpTo(b, 4)) -> Int = (x) => x\n\
         \n\
         main: () -> Void = {\n\
         \x20   print(g(3)(5))\n\
         }\n",
    );

    // Act
    let result = check_file(&main_file);

    // Assert: 导入面拿到与本地同构的 proof-fn 形态登记 ⇒ 与本地面同判零诊断
    //（#524 甲案同权语义在多参数形态成立）
    let errors = result.expect("imported multiparam predicate should check cleanly");
    assert_eq!(
        errors, 0,
        "#527: an imported multi-param predicate must resolve exactly like the local surface (proof-fn form registered via use-gated export payload); got {errors} error(s)"
    );
}

/// #527 use 门控锚（多参数形态）：未由 use 引入的多参数谓词仍解析失败。
/// 新载荷（`proof_fn_params`）只随 use 选中面物化——若导入面把多参数谓词
/// 无视 use 门整体并入，此处翻红（与 #524 门控锚同轴，#524 锚只覆盖单参数）。
#[test]
fn test_check_unimported_multiparam_predicate_still_rejected() {
    // Arrange: lib 声明多参数谓词，main 只导入另一谓词，多参数谓词用于精化签名
    let dir = temp_dir();
    create_yx_file(
        &dir,
        "lib.yx",
        "SumUpTo: (n: Int, s: Int) -> Type = { s == n * 2 }\n\
         NonNegative: (x: Int) -> Type = { x >= 0 }\n",
    );
    let main_file = create_yx_file(
        &dir,
        "main.yx",
        "use lib.{NonNegative}\n\
         \n\
         g: (b: Int) -> (x: SumUpTo(b, 4)) -> Int = (x) => x\n\
         \n\
         main: () -> Void = {\n\
         \x20   print(g(3)(5))\n\
         }\n",
    );

    // Act
    let result = check_file(&main_file);

    // Assert: 未导入的多参数谓词使用必须被拒绝（不钉具体诊断码——同 #524
    // 门控锚的口径：钉住「必须失败」这一语义决策面）
    let errors = result.expect("check should complete for unimported multiparam predicate use");
    assert!(
        errors >= 1,
        "#527 visibility: a multi-param predicate NOT brought in by use must fail resolution (the new proof_fn_params payload materializes only through use-selected exports); got {errors} error(s)"
    );
}

/// #527 反向锚：导入后**真不满足**的使用仍被拒绝——同构化不得遮蔽统一
/// 的真不匹配（与 #523 反向锚同轴：剥基类型对统一透明，不是跳过统一）。
#[test]
fn test_check_imported_multiparam_predicate_genuine_mismatch_still_reports() {
    // Arrange: 与主锚同构，但第二实参是 String——对剥后基类型 Int(64)
    // 是真不匹配
    let dir = temp_dir();
    create_yx_file(
        &dir,
        "lib.yx",
        "SumUpTo: (n: Int, s: Int) -> Type = { s == n * 2 }\n",
    );
    let main_file = create_yx_file(
        &dir,
        "main.yx",
        "use lib.{SumUpTo}\n\
         \n\
         g: (b: Int) -> (x: SumUpTo(b, 4)) -> Int = (x) => x\n\
         \n\
         main: () -> Void = {\n\
         \x20   print(g(3)(\"str\"))\n\
         }\n",
    );

    // Act
    let result = check_file(&main_file);

    // Assert: 真不匹配仍被拒绝 ⇒ 恰一条诊断（E1002 int64 vs string，与本地面
    // 同形态逐字同判）；零诊断 = 同构化吞掉了真不匹配（回归）。
    let errors =
        result.expect("check should complete for genuinely mismatched imported predicate use");
    assert_eq!(
        errors, 1,
        "#527: aligning the import surface with the local surface must stay transparent to unification — a genuinely mismatched argument (String vs Int(64) base) must still be rejected with exactly one error; got {errors} error(s)"
    );
}

/// #527 元数边界锚（模板面不扩权的实证）：导入多参数谓词在绑定注解位用错
/// 元数，E1093 必须发射且 expected = 声明形参个数（2）——判据走证明函数面
/// （`lookup_proof_fn_base_type` 按全形参查）。若多参数 def 被错误并入
/// `env.predicate_defs`（模板面扩权），`try_resolve` 阶段 1 的单参数模型会
/// 吞掉本次元数失配（expected==1==found），E1093 消失——本锚翻红。
/// 本地面同形态（修前实测）：E1002 + E1093 `'SumUpTo' expected 2 argument(s),
/// found 1`，导入面修后须同判。
#[test]
fn test_check_imported_multiparam_predicate_wrong_arity_reports_e1093_by_declaration() {
    // Arrange: 导入多参数谓词，绑定注解位只给 1 个实参（声明有 2 个）
    let dir = temp_dir();
    create_yx_file(
        &dir,
        "lib.yx",
        "SumUpTo: (n: Int, s: Int) -> Type = { s == n * 2 }\n",
    );
    let main_file = create_yx_file(
        &dir,
        "main.yx",
        "use lib.{SumUpTo}\n\
         \n\
         main = {\n\
         \x20   y: SumUpTo(1) = 5\n\
         \x20   print(y)\n\
         }\n",
    );

    // Act: 子进程跑 CLI check（E1093 的 expected 数是判据面，
    // run_check_command_once 只回计数）
    let output = Command::new(env!("CARGO_BIN_EXE_yaoxiang-rs"))
        .arg("check")
        .arg(&main_file)
        .current_dir(&dir)
        .output()
        .expect("failed to run yaoxiang-rs check");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    // Assert: E1093 发射且元数按声明的 2 个形参判（模板面未扩权的实证——
    // expected 数是「按声明形参查元数」与「阶段 1 单参数模型」的分界）
    assert!(
        text.contains("E1093"),
        "#527: arity mismatch against an imported multi-param predicate must be rejected via the proof-fn face (E1093); if the template face were expanded, stage-1 try_resolve would swallow this mismatch and E1093 would vanish; got:\n{text}"
    );
    assert!(
        text.contains("expected 2 argument(s)"),
        "#527: E1093 must count against the declaration's full parameter list (expected = 2), not the stage-1 single-param model; got:\n{text}"
    );
}

// ============ 3.20.35 / #441：调用形谓词体的精化入口 ============
//
// 谓词体是用户函数调用（`{ check_nn(x) }` 形）时，类型应用走精化判定
// （RFC-027 §3.1 应用即调用 + Phase 2.5 第 4 级）。修法 = 声明面判据单源
// `probe::is_constraint_body_item` 收宽（内核 ConstExpr 形态之外认**纯断言
// 体**里的 `Expr(Generic)` 调用项），模板面（`predicate_defs`）与 proof-fn
// 登记面（`add_type_definition` Phase 2.5 分支）同批登记。
//
// 本组锚（准入门：条款 = RFC-027 §3.1/§4.3 + 病史 = issue #441 修前假拒绝
// E1003+E1002 实测）分四面：①主锚红→绿（违反值 E4018，子进程 CLI 断码）；
// ②缺失被调的当前映射（E4018 proof_error 位——E4020 保持既有消费面，
// 「缺失 → E4020」是 #441 期望中未实现的部分，登记为后续工作项）；
// ③lambda 声明形同判；④守卫与导入面边界。运行时满足值面在
// execution.rs（run_ok 端到端）。锚不进语料差分基线面（tests/yaoxiang），
// 本批红线零基线再生。

/// #441 守卫锚：带字段记录体里的 `Assert` 项不进谓词登记——调用形收窄到
/// **纯断言体**。若守卫失效（谓词模板面劫持带字段记录），`Wrap(3)` 注解
/// 会被正格化为 `Refined` 而非记录构造面，此处从 0 诊断翻红。
#[test]
fn test_check_record_with_assert_item_keeps_record_face() {
    // Arrange: 单参数记录 + Assert 表达式项（字段与断言并存 = RFC-027 §14
    // 依赖记录形态，不是 `{ 断言 }` 谓词形态）
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "record_assert_item.yx",
        "Wrap: (N: Int) -> Type = { v: Int, Assert(N > 0) }\n\
         \n\
         main: () -> Int = {\n\
         \x20   mut z: Wrap(3) = Wrap(3)\n\
         \x20   return z.v\n\
         }\n",
    );

    // Act
    let result = check_file(&file);

    // Assert: 记录构造面照常工作（修前修后同为 0 诊断）
    let errors = result.expect("check should complete for record with Assert item");
    assert_eq!(
        errors, 0,
        "#441 guard: a record body with fields must keep its record-construction face — the call-form entry widens to assertion-only bodies (`{{ assertion }}`) and must not hijack records with Assert items; got {errors} error(s)"
    );
}

/// #441 导入面同权锚：调用形谓词随 `use` 导入后，签名形参位使用与本地面
/// 同判（0 诊断）。def（模板面）与 proof-fn 形态变量随导出 payload 同批
/// 携带——若导入面漏掉任一登记，注解实参位会落类型命名空间（E1003 族），
/// 此处翻红。
#[test]
fn test_check_imported_call_form_predicate_signature_use_matches_local() {
    // Arrange: lib 声明调用形谓词体；main 导入后在签名形参位使用
    //（符号实参、柯里形态——与 #527 同款，义务面不触发证明执行）
    let dir = temp_dir();
    create_yx_file(
        &dir,
        "lib.yx",
        "check_nn: (v: Int) -> Bool = { v >= 0 }\n\
         NonNegative: (x: Int) -> Type = { check_nn(x) }\n",
    );
    let main_file = create_yx_file(
        &dir,
        "main.yx",
        "use lib.{NonNegative}\n\
         \n\
         g: (b: Int) -> (x: NonNegative(b)) -> Int = (x) => x\n\
         \n\
         main: () -> Void = {\n\
         \x20   print(g(3)(5))\n\
         }\n",
    );

    // Act
    let result = check_file(&main_file);

    // Assert: 导入面拿到与本地同构的登记（def 进模板面 + proof-fn 形态
    // 变量重建），签名位使用零诊断
    let errors = result.expect("check should complete for imported call-form predicate use");
    assert_eq!(
        errors, 0,
        "#441: an imported call-form predicate must resolve its annotation exactly like the local surface (predicate_def and proof-fn form var travel with the use-gated export payload); got {errors} error(s)"
    );
}

/// #441 主锚（红→绿）：调用形谓词体 + 违反值（y=-5 → check_nn(-5)=false）
/// 必须报 E4018（第 4 级证明调用经 pipeline `execute_proof_calls` 编译期
/// 执行被调函数，返回 false）。修前同夹具假拒绝 E1003（实参 `y` 落类型
/// 命名空间）+ E1002——两条旧码必须**消失**（红→绿证据）。
/// 证明调用诊断在 check_module **之后**执行，`check_file` 的计数通道只给
/// 数量——码级断言走子进程 CLI。
#[test]
fn test_check_call_form_predicate_body_violating_value_reports_e4018() {
    // Arrange: issue #441 原夹具（违反值）
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "call_form_violates.yx",
        "check_nn: (v: Int) -> Bool = { v >= 0 }\n\
         NonNegative: (x: Int) -> Type = { check_nn(x) }\n\
         \n\
         main: () -> Int = {\n\
         \x20   mut y: Int = -5\n\
         \x20   mut z: NonNegative(y) = y\n\
         \x20   return z\n\
         }\n",
    );

    // Act: 子进程跑 CLI check（E4018 的码是判据面，计数通道只回数量）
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

    // Assert: 精化违反经证明调用执行被调 → E4018；修前假拒绝的两条旧码
    // 不得复活
    assert!(
        !output.status.success(),
        "#441: the violating value must be rejected at compile time; got success:\n{text}"
    );
    assert!(
        text.contains("E4018"),
        "#441: the violating value must reach the level-4 proof call (execute_proof_calls runs check_nn(-5) = false → E4018); got:\n{text}"
    );
    assert!(
        !text.contains("E1003"),
        "#441: the pre-fix false rejection (E1003: annotation argument resolved as a type name) must be gone; got:\n{text}"
    );
    assert!(
        !text.contains("E1002"),
        "#441: the pre-fix secondary false rejection (E1002: annotation stayed a generic application) must be gone; got:\n{text}"
    );
}

/// #441 缺失被调锚（当前映射）：谓词体调用的函数不在模块内时，精化入口
/// 照常正格化，证明调用进 pipeline 后被调找不到 → E4018（proof_error
/// 说明位「未在 AST 中找到」）。诊断码口径：E4020 保持既有消费面不变
/// （生产发射点 = 导入记录模型证明来源前置检查 + `UnprovenReason::
/// ProofFunctionRequired` 的 verdict 映射）；「缺失 → E4020」是 #441 期望
/// 中未实现的部分，登记为后续工作项——本锚钉住当前真实映射，后续轮若
/// 转 E4020 须随该轮裁决同步改锚。
#[test]
fn test_check_call_form_predicate_body_missing_callee_reports_e4018() {
    // Arrange: 调用形谓词体，但 check_nn 无定义
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "call_form_missing_callee.yx",
        "NonNegative: (x: Int) -> Type = { check_nn(x) }\n\
         \n\
         main: () -> Int = {\n\
         \x20   mut y: Int = 5\n\
         \x20   mut z: NonNegative(y) = y\n\
         \x20   return z\n\
         }\n",
    );

    // Act: 子进程跑 CLI check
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

    // Assert: 入口面不因被调缺失而拒绝声明（无 E1003 族），执行面缺被调
    // → E4018 proof_error 位
    assert!(
        !output.status.success(),
        "#441: a missing callee must fail the proof-call execution; got success:\n{text}"
    );
    assert!(
        text.contains("E4018"),
        "#441: missing callee must surface as E4018 (proof_error slot: callee not found in module AST); got:\n{text}"
    );
    assert!(
        !text.contains("E1003"),
        "#441: the annotation must still resolve (entry face is independent of callee existence); got:\n{text}"
    );
}

/// #441 lambda 声明形主锚：同一调用形谓词体的 Assign/lambda 形
/// （`= (x) => check_nn(x)`）与 TypeDefinition 形同判——违反值 E4018。
/// 修前该形态经证明函数面 IR 路径执行，链接不了用户被调
/// （E4018 执行失败位「Native function not found」）——同码不同因。
#[test]
fn test_check_call_form_lambda_body_violating_value_reports_e4018() {
    // Arrange: lambda 形调用体谓词 + 违反值
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "call_form_lambda_violates.yx",
        "check_nn: (v: Int) -> Bool = { v >= 0 }\n\
         NonNegativeA: (x: Int) -> Type = (x) => check_nn(x)\n\
         \n\
         main: () -> Int = {\n\
         \x20   mut y: Int = -5\n\
         \x20   mut z: NonNegativeA(y) = y\n\
         \x20   return z\n\
         }\n",
    );

    // Act: 子进程跑 CLI check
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

    // Assert: lambda 形走模板面正确执行被调体 → E4018（返回 false）
    assert!(
        !output.status.success(),
        "#441: the lambda-form violating value must be rejected at compile time; got success:\n{text}"
    );
    assert!(
        text.contains("E4018"),
        "#441: the lambda-form violating value must reach the level-4 proof call via the template face (check_nn(-5) = false → E4018); got:\n{text}"
    );
    assert!(
        !text.contains("E1003"),
        "#441: the lambda form must not fall back to generic-application rejection (E1003); got:\n{text}"
    );
}

// ============ 3.20.18 / #551：单参数无标注形参谓词的导入面与本地面同构 ============
//
// 单参数谓词且形参无类型标注（`P: (x) -> Type = { x > 0 }`，约束体可转
// ConstExpr ⇒ def 有登记）时，两臂构造的 proof-fn 形态变量分歧：
// - 本地面 `add_type_definition`（RFC-027 Phase 2.5 分支）按签名形参
//   `filter_map` 收集——无标注形参被丢弃 ⇒ vars 形参表为空 ⇒ 不进
//   `proof_fn_bases`（`params.first()` 取不到基类型）⇒ 注解不精化，
//   值绑定/返回位使用被拒（E1012 + E1002，实测 HEAD 夹具）。
// - 导入面 `register_use_export` 的 #524 单参数臂按 `def.param_type` 重建
//   ——`collect_predicate_defs` 对无标注形参默认 Int(64) ⇒ 形参表
//   [Int(64)] ⇒ 进 `proof_fn_bases` ⇒ 同形态使用被放行（0 诊断）。
// 修法（#527 同族统一化）：`extract_module_info` 的 `proof_fn_params` 载荷
// 取消「def 缺席」分流——全部 proof-fn 形态统一直读定义方 `env.vars` 的
// 已登记形态；导入臂据此重建（单参数与多参数同通道），def 仍进
// `env.predicate_defs`（模板面 #524 语义不变）。修后导入面与本地面逐字
// 同判；本地面与带标注形态零变化。
// 判据单源不变：vars 直读已是单源（`add_type_definition` +
// `PredicateDef::proof_fn_type`），导入面照抄，不开第二份。

/// #551 前提锚：无标注单参数谓词的**本地面**使用形态——钉住现状
/// （本地面零变化：修前修后同红，恰 2 条诊断）。若本地面形态翻绿或
/// 诊断数漂移，说明本地面被本修之外的改动触碰，先查那笔改动。
#[test]
fn test_check_local_unannotated_singleparam_predicate_use_rejected() {
    // Arrange: 无标注单参数谓词 + 精化签名形参位使用（值经 curry 返回）
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "local_unannotated_singleparam_predicate.yx",
        "P: (x) -> Type = { x > 0 }\n\
         g: (b: Int) -> (v: P(b)) -> Int = (v) => v\n\
         main: () -> Void = { print(g(3)(5)) }",
    );

    // Act
    let result = check_file(&file);

    // Assert: 现状恰 2 条（E1012 返回位 + E1002 绑定校验）——本地面形态
    // 修前修后同红（钉现状，不钉诊断码：码面是发射点位置的实现细节）
    let errors = result.expect("local unannotated predicate use should check completely");
    assert_eq!(
        errors, 2,
        "#551 premise: local surface for an un-annotated single-param predicate must keep its current verdict (exactly 2 diagnostics: return-position + binding unification) — the fix only aligns the import surface, the local surface must not move; got {errors} error(s)"
    );
}

/// #551 主锚：同一谓词 use 导入后，同形态使用与本地面**同判**（恰本地
/// 同款 2 条诊断）。修前红：导入面 0 诊断（def.param_type 的 Int(64)
/// 默认值造出本地面没有的形参表，假放行）；修后导入臂改从 vars 已登记
/// 形态重建 ⇒ 与本地面逐字同判。
#[test]
fn test_check_imported_unannotated_singleparam_predicate_matches_local() {
    // Arrange: 同一谓词与本地面同款使用，分别在单文件（本地面）与
    // use 导入（导入面）两个夹具中跑 check
    let local_dir = temp_dir();
    let local_file = create_yx_file(
        &local_dir,
        "local.yx",
        "P: (x) -> Type = { x > 0 }\n\
         g: (b: Int) -> (v: P(b)) -> Int = (v) => v\n\
         main: () -> Void = { print(g(3)(5)) }",
    );
    let import_dir = temp_dir();
    create_yx_file(&import_dir, "lib.yx", "P: (x) -> Type = { x > 0 }\n");
    let import_file = create_yx_file(
        &import_dir,
        "main.yx",
        "use lib.{P}\n\
         \n\
         g: (b: Int) -> (v: P(b)) -> Int = (v) => v\n\
         \n\
         main: () -> Void = { print(g(3)(5)) }",
    );

    // Act
    let local_errors =
        check_file(&local_file).expect("local surface fixture should check completely");
    let import_errors =
        check_file(&import_file).expect("import surface fixture should check completely");

    // Assert: 导入面与本地面同判，且确有拒绝（≥1 防 0==0 平凡通过）——
    // 修前导入面 0 诊断与本地面 2 诊断分歧，本锚翻红
    assert_eq!(
        import_errors, local_errors,
        "#551: an imported un-annotated single-param predicate must produce exactly the same verdict as the local surface (proof-fn form rebuilt from the defining unit's registered vars shape, not def.param_type's Int(64) default); got import {import_errors} vs local {local_errors} error(s)"
    );
    assert!(
        import_errors >= 1,
        "#551: the aligned import surface must still reject this use (same as the local premise anchor) — zero diagnostics would mean the fix swallowed the divergence instead of aligning it; got {import_errors} error(s)"
    );
}

/// #551 反向锚：导入无标注谓词在**元数不符**的使用上仍被模板面拒绝
/// （E1093，expected = 声明的单参数模型 1）——统一化只换 proof-fn 变量的
/// 构造源，def 并入 `env.predicate_defs` 的模板面（#524 甲案）不得受影响。
/// 此锚常驻：若 def 载荷在重构中被丢掉，此处翻红。
#[test]
fn test_check_imported_unannotated_singleparam_predicate_wrong_arity_reports_e1093() {
    // Arrange: 导入无标注单参数谓词，绑定注解位给 2 个实参（声明 1 个）
    let dir = temp_dir();
    create_yx_file(&dir, "lib.yx", "P: (x) -> Type = { x > 0 }\n");
    let main_file = create_yx_file(
        &dir,
        "main.yx",
        "use lib.{P}\n\
         \n\
         main = {\n\
         \x20   y: P(1, 2) = 5\n\
         \x20   print(y)\n\
         }",
    );

    // Act: 子进程跑 CLI check（E1093 的 expected 数是判据面，
    // run_check_command_once 只回计数）
    let output = Command::new(env!("CARGO_BIN_EXE_yaoxiang-rs"))
        .arg("check")
        .arg(&main_file)
        .current_dir(&dir)
        .output()
        .expect("failed to run yaoxiang-rs check");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    // Assert: E1093 发射且元数按声明的单参数模型判（expected = 1）——
    // 模板面（try_resolve 阶段 1）未受统一化影响的实证
    assert!(
        text.contains("E1093"),
        "#551: wrong-arity use of an imported un-annotated predicate must still be rejected by the template face (E1093) — def propagation into env.predicate_defs is #524 semantics and must survive the vars-direct-read unification; got:\n{text}"
    );
    assert!(
        text.contains("expected 1 argument(s)"),
        "#551: E1093 must keep the stage-1 single-param model (expected = 1) on the import surface, same as the local surface; got:\n{text}"
    );
}

// ============ 3.20.19 / #550：绑定注解位谓词精化的块局部绑定同权 ============
//
// 绑定注解位（`y: SumUpTo(1, 2) = 5`）的谓词精化，规范面由 RFC-027 §3.1
// 定义：「编译期谓词在绑定位置使用时（参数声明、变量声明、返回类型）」
// 且「同样适用于局部变量声明」——SPEC type-system §7.1 同口径（写
// `b: Positive(b)` 是与强度声明「同一个动作」，绑定注解位无排除）。
//
// 实现面此前的缺口轴：`StatementChecker::check_var_stmt_inner`（顶层与
// 带 Fn 注解函数体的绑定）已做 Refined 正格化，而 `ExpressionInferrer::
// infer_stmt` 的 Assign 臂（**块局部绑定**——无注解块值 / if 分支 /
// 循环体 / spawn 体经 `infer_block` 走查）直接用 raw `Generic` 形态统一，
// Refined 转换未发生 ⇒ 可满足值被 E1002 假拒绝。修法：正格化判据提取为
// 共享 `refine_binding_annotation`（判据单源，禁令三），两处消费面同判。
//
// 已知相邻缺口（不在本修范围，另案）：导入面**多参数**谓词的约束求值
// （proof_execution 在主模块 AST 中找证明函数）跨模块不可达，E4018
// 「未在 AST 中找到」——顶层同样发生，与绑定注解位无关。

/// #550 主锚（单参数）：块局部绑定注解位的可满足谓词应用零诊断。
/// 修前红：E1002 `Expected type 'IsPositive(int64::5)', found type 'int64'`
/// （raw Generic 统一，Refined 转换未发生）。
#[test]
fn test_check_binding_annotation_predicate_singleparam_block_local_accepted() {
    // Arrange: 单参数谓词 + 主块（无注解块值，走 infer_block）内的绑定注解
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "binding_annotation_singleparam.yx",
        "IsPositive: (x: Int) -> Type = { x > 0 }\n\
         main = {\n\
         \x20   y: IsPositive(5) = 3\n\
         \x20   print(y)\n\
         }",
    );

    // Act
    let result = check_file(&file);

    // Assert: RFC-027 §3.1 绑定注解位谓词——可满足值（3 > 0）零诊断；
    // E1002 = Refined 转换未发生（回归）
    let errors = result.expect("single-param block-local predicate binding should check");
    assert_eq!(
        errors, 0,
        "#550: a satisfiable predicate application on a block-local binding annotation must be refined (RFC-027 §3.1 declares variable declarations as binding positions) and accepted with 0 diagnostics; got {errors} error(s)"
    );
}

/// #550 主锚（多参数）：块局部绑定注解位的可满足多参谓词应用零诊断。
/// 修前红：E1002 `Expected type 'SumUpTo(int64::1, int64::2)', found type 'int64'`。
#[test]
fn test_check_binding_annotation_predicate_multiparam_block_local_accepted() {
    // Arrange: 多参数谓词 + 主块内绑定注解（2 == 1 * 2 可满足）
    let dir = temp_dir();
    let file = create_yx_file(
        &dir,
        "binding_annotation_multiparam.yx",
        "SumUpTo: (n: Int, s: Int) -> Type = { s == n * 2 }\n\
         main = {\n\
         \x20   y: SumUpTo(1, 2) = 5\n\
         \x20   print(y)\n\
         }",
    );

    // Act
    let result = check_file(&file);

    // Assert: 多参数与本地面同判（issue #550 四组合矩阵的本地面多参数臂）
    let errors = result.expect("multi-param block-local predicate binding should check");
    assert_eq!(
        errors, 0,
        "#550: a satisfiable multi-param predicate application on a block-local binding annotation must be accepted with 0 diagnostics, matching the top-level surface; got {errors} error(s)"
    );
}

/// #550 反向锚：块局部绑定注解位**真不满足**的谓词应用仍被拒——拒绝判据
/// 走证明函数面（E4018 约束求值），不是退回类型不匹配（E1002），更不是吞诊断。
/// E1002 缺席是「Refined 转换已发生、统一对剥基透明」的实证。
#[test]
fn test_check_binding_annotation_predicate_unsatisfiable_still_rejected() {
    // Arrange: 与主锚同构，但约束不可满足（3 == 1 * 2 为假）
    let dir = temp_dir();
    let main_file = create_yx_file(
        &dir,
        "binding_annotation_unsatisfiable.yx",
        "SumUpTo: (n: Int, s: Int) -> Type = { s == n * 2 }\n\
         main = {\n\
         \x20   y: SumUpTo(1, 3) = 5\n\
         \x20   print(y)\n\
         }",
    );

    // Act: 子进程跑 CLI check（E4018 的码面是判据面，run_check_command_once
    // 只回计数）
    let output = Command::new(env!("CARGO_BIN_EXE_yaoxiang-rs"))
        .arg("check")
        .arg(&main_file)
        .current_dir(&dir)
        .output()
        .expect("failed to run yaoxiang-rs check");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    // Assert: 拒绝来自证明函数面（E4018 约束不满足），而非类型不匹配（E1002）
    assert!(
        text.contains("E4018"),
        "#550: an unsatisfiable predicate application on a block-local binding annotation must still be rejected via the proof-function face (E4018 constraint evaluation), not swallowed; got:\n{text}"
    );
    assert!(
        !text.contains("E1002"),
        "#550: the rejection must come from the constraint face — E1002 here would mean the refinement conversion did not happen and unification ran against the raw Generic form (the pre-fix false rejection); got:\n{text}"
    );
}
