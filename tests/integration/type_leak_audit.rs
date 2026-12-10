//! C-03 type-leak 红态审计 —— 四类信息丢失点（verification.md §1.2.1–§1.2.4 / §10.0 C-03）
//!
//! 规范来源:
//! - docs/src/dev/design/verification.md §1.2.1–§1.2.4（四类泄漏）、§3.2–§3.3（数值精度与
//!   unknown 隔离目标）、§9.3（「数值政策的 A/B 选择是 D 类决策，需用户裁决；先做
//!   type-leak audit 给出红态数据」）、§9.6（未知/证书拒绝优先复用 E4018/E4023，不新增码）、
//!   §10.0 C-03（建 type-leak 红态用例）
//! - RFC-027 §4.3（证明函数的返回类型必须等于待证命题；Bool 执行形态只在迁移期且须登记
//!   信任假设）、§8.1/§8.3（禁止 Unsat ⇒ Proved；proof-producing 适配器落地前 unsat
//!   只作 ProducerHint，缺证书一律 Unproven）、§8.6（native/wasm 同签名同结论：producer
//!   可得性差异不改变内核判定）、§12/§12.2（Γ 分支合流取交集；Unproven 必须报编译错误，
//!   不得静默放行）
//! - docs/src/dev/architecture/03-ir-and-criteria.md §语义修正分流（入口判据是「旧行为与已写
//!   条款是否一致」，不是「编译器此前是否接受」）
//! - docs/src/dev/test-specification.md 规则 2.1/3.1/4.1–4.2/6.1–6.3/19.1–19.3
//!
//! 四类泄漏、当前实现事实与本文件分类（2026-12-10 用 yaoxiang-rs check 对临时 .yx
//! 实测，探针文件不入库）:
//!
//! 1. 数值宽度与隐式 widening（§1.2.1）——arithmetic_result_ty 对 Int(_) ⊕ Int(_)
//!    返回**左操作数**类型且宽度不敏感；赋值位允许 Int → Float。实测：
//!    (a: Int32, b: Int64) -> Int32 = a + b 与 (Int64, Int32) -> Int64 = a + b 均
//!    通过 check；反向声明 (Int32, Int64) -> Int64 = a + b 报 E1012（found int32），
//!    即结果类型取左操作数。分类：**D 类**（design §9.3 明写数值政策 A/B 是用户可见语义
//!    裁决；本文件按推荐方案 A「验证代码禁止隐式转换」断言 E1002，是裁决前的红态数据。
//!    若裁决选 B「显式 widening 格」，本测试须随裁决改写期望，不得迁就当前行为）。
//!
//! 2. 路径合流丢精化（§1.2.2）——FlowSensitiveGamma 没有 join；精化走查的已知值环境用
//!    meet_value_paths 只保留各路径出口等值的变量，合流后义务的自由变量无值时整条
//!    义务被跳过（无诊断）。实测：直线 y = 0 - 1; z: NonNeg(y) = y 报 E2030；把 y
//!    放进 if 两分支（then y = x、else y = 0 - 1）后同一义务零诊断、程序通过。
//!    分类：**A/B/C 可顺修**的最小面——RFC-027 §12.2 已写明 Unproven 不得静默放行；
//!    完整的析取 join 精度（让 if x > 0 { y = x } else { y = -x } 之后能证 y >= 0）
//!    是 P3 设计升级（D 类），不在本判据的红→绿范围内。本判据只要求「合流后证不出时
//!    必须报错」。
//!
//! 3. 未知类型兜底（§1.2.3）——调用结果类型未收敛（expr_result_types 过滤含推断变量的
//!    条目）时 IR 落显式未知 TypeRef("?")；check 仍成功，未知值照常进入 IR 值表（IR
//!    校验按「信息不足」放行）。实测：use std.dict; d = dict.new() 通过 check。
//!    分类：**D 类**——规范层只有 design §3.3 的目标（验证代码遇未知类型报 Unproven/错误，
//!    unknown 只能出现在 FFI/反射边界），RFC/SPEC 尚未写死策略与错误码，边界需用户裁决。
//!    本判据断言「至少一条错误」，候选码 E4023（一般 Unproven）或 E1002（类型面拒绝）。
//!
//! 4. 证明信任（§1.2.4）——try_implication/try_smt_solve 把 SMTResult::Unsat 直接映射
//!    Ok(())；proof_execution 把**类型构造器的 body**当 Bool 证明函数执行，返回 true 即
//!    放行。实测：if y > 5 { take(y) }（take 要求 y > 0，Γ 只有 y > 5，非精确匹配）通过；
//!    f: () -> (r: SumUpTo(3, r)) = { return 6 } 通过（false 形态 return 7 的 E4018 文案为
//!    「Proof function 'SumUpTo' returned false」，证明该路径确为编译期执行而非直接求值）。
//!    分类：**A/B/C 可顺修**——RFC-027 §8.1 明文禁止 Unsat ⇒ Proved，§8.3 要求适配器落地
//!    前 unsat 只作 ProducerHint；§4.3 要求证明函数的返回类型等于待证命题。当前实现两者
//!    都缺，属「静默接受未经证书/内核检查的证明」。修复归属 P2（P2-05 SMT 降级、
//!    P2-02 proof term/内核）。
//!
//! 红→绿判据:
//! - 每条测试当前必须为红，且失败原因只能是「当前编译器接受/未报错」，不得是编译错误或
//!   panic；默认套件因 mode=manual 的 #[ignore] 保持绿（test-specification 19.2）。
//! - 转绿 = 对应用户裁决/P1/P2 修复落地后，测试断言的具体诊断出现；届时删除该测试的
//!   #[ignore]，断言保持不变（不得改成当前行为——test-specification 原则 0）。
//! - 本文件只建判据、不改生产代码；每类的最小复现源码与实测输出写在各测试内。

use yaoxiang::frontend::core::MonoType;
use yaoxiang::frontend::{CompilationResult, Pipeline};

/// 以单文件模式跑真实编译入口（与 CLI check 的 SingleFile 路径同源）。
fn run_single_file(source: &str) -> CompilationResult {
    let mut pipeline = Pipeline::default();
    pipeline.run("type_leak_audit.yx", source)
}

/// 编译结果里的错误诊断码（排序；warning 不计入——红态判据只看是否报错）。
fn error_codes(result: &CompilationResult) -> Vec<String> {
    let mut codes: Vec<String> = result
        .errors
        .iter()
        .filter_map(|error| error.diagnostic())
        .map(|diagnostic| diagnostic.code)
        .collect();
    codes.sort();
    codes
}

/// 用户入口 `main` 的 IR 值表里类型为显式未知 TypeRef("?") 的值（值序号）。
///
/// 这是「未知类型进入 IR」的机器判据：TypeRef("?") 是编译器内部的 unknown 洞，
/// 不是源语言类型（design §3.3）。只认用户入口，避免 std 导入面的既有未知值
/// 让判据前提在任何程序上都成立。
fn explicit_unknown_ir_value_sites(result: &CompilationResult) -> Vec<String> {
    let Some(ir) = result.ir.as_ref() else {
        return Vec::new();
    };
    let mut sites = Vec::new();
    for function in &ir.functions {
        if function.name != "main" {
            continue;
        }
        for (index, value) in function.values().iter().enumerate() {
            if matches!(&value.ty, MonoType::TypeRef(name) if name == "?") {
                sites.push(format!("{}#{}", function.name, index));
            }
        }
    }
    sites
}

/// 编译出的 IR 函数名（失败信息里用于区分「未复现」与「确实为红」）。
fn ir_function_names(result: &CompilationResult) -> Vec<String> {
    result
        .ir
        .as_ref()
        .map(|ir| ir.functions.iter().map(|f| f.name.clone()).collect())
        .unwrap_or_default()
}

/// 数值宽度与隐式 widening（verification.md §1.2.1）。
///
/// 规范方向（design §3.2 推荐方案 A）：验证代码禁止隐式转换，Int32 与 Int64 不可混算；
/// 本测试断言混合宽度运算/赋值与 Int→Float 隐式赋值都报 E1002。当前实现四种形态全部
/// 通过 check（红态）；反向声明在 -> Int64 时才因「结果取左操作数」报 E1012。
///
// cost: peak=256MiB time=2s mode=manual source=measured@2026-12-10
#[ignore = "红态：C-03 数值宽度；规范要求混合宽度与隐式 Int→Float 报 E1002，当前编译器接受；P1-01/P1-02 修复（或数值政策裁决）后移除此属性"]
#[test]
fn test_numeric_mixed_width_arithmetic_accepted_with_left_operand_type() {
    // Arrange：同一泄漏的四种可观察形态（§1.2.1）。反向声明的对照
    // (a: Int32, b: Int64) -> Int64 = a + b 当前报 E1012（found int32），
    // 是「结果类型取左操作数」的直接证据（2026-12-10 实测）；它不进断言，
    // 因为修复后操作数位应先报 E1002，该对照会随修复改形。
    let cases: [(&str, &str); 4] = [
        (
            "int32 在左",
            "mixed: (a: Int32, b: Int64) -> Int32 = a + b\n",
        ),
        (
            "int64 在左",
            "mixed: (a: Int64, b: Int32) -> Int64 = a + b\n",
        ),
        (
            "混合结果赋给左操作数类型",
            "mixed: (a: Int32, b: Int64) -> Void = {\n    c: Int32 = a + b\n}\n",
        ),
        (
            "Int32 隐式赋给 Float64",
            "widen: (a: Int32) -> Void = {\n    b: Float64 = a\n}\n",
        ),
    ];

    // Act & Assert：每种形态都必须报「类型不匹配」E1002。
    for (name, source) in cases {
        let result = run_single_file(source);
        let codes = error_codes(&result);
        assert!(
            codes.contains(&"E1002".to_string()),
            "{name}：混合宽度/隐式 widening 应按规范报 E1002（不得按操作数位置定型、不得隐式转换）；实际诊断: {codes:?}"
        );
    }
}

/// 路径合流丢精化（verification.md §1.2.2）。
///
/// 对照（直线、值已知）必须报 E2030；同一义务放到 if 合流之后，else 路径的 y = -1
/// 已足以证伪，但已知值环境 meet 丢掉 y、义务被整条跳过——程序零诊断通过（红态）。
/// 规范最低要求来自 RFC-027 §12.2：Unproven 不得静默放行。
///
// cost: peak=256MiB time=2s mode=manual source=measured@2026-12-10
#[ignore = "红态：C-03 路径合流；RFC-027 §12.2 要求证不出即报错，当前合流后精化义务被跳过并放行；P1-03/P3-02 修复后移除此属性"]
#[test]
fn test_path_join_drops_refinement_and_skips_post_join_obligation() {
    // Arrange：直线对照与合流形态只在「y 是否跨分支改写」上不同。
    let straight_line = "NonNeg: (n: Int) -> Type = { n >= 0 }\n\n\
control: () -> Int = {\n    y: Int = 0 - 1\n    z: NonNeg(y) = y\n    y\n}\n";
    let after_join = "NonNeg: (n: Int) -> Type = { n >= 0 }\n\n\
f: (x: Int) -> Int = {\n    mut y: Int = 0\n    if x > 0 {\n        y = x\n    } else {\n        y = 0 - 1\n    }\n    z: NonNeg(y) = y\n    y\n}\n";

    // Act
    let straight_codes = error_codes(&run_single_file(straight_line));
    let join_codes = error_codes(&run_single_file(after_join));

    // Assert：对照——值可知时重验证通道必须报 E2030（判据不是空转）。
    assert!(
        straight_codes.contains(&"E2030".to_string()),
        "对照不成立：直线形态 y = -1 违反 NonNeg 应报 E2030，实际: {straight_codes:?}"
    );

    // Assert：合流后 else 路径 y = -1 仍违反 NonNeg，规范要求至少一条错误；
    // 候选码 E2030（按路径反例）或 E2031（合流后无法证明，保守拒绝）。
    assert!(
        !join_codes.is_empty(),
        "合流后精化义务不得静默放行（RFC-027 §12.2）；else 路径 y = 0 - 1 违反 NonNeg(y)，当前却无任何错误诊断"
    );
}

/// 未知类型兜底（verification.md §1.2.3）。
///
/// dict.new() 的类型实参未收敛，调用结果类型不落 expr_result_types，IR 值表因此出现
/// TypeRef("?")；check 不报错（红态）。design §3.3：unknown 只能出现在边界，验证代码
/// 遇到未知类型必须报 Unproven/错误。
///
// cost: peak=256MiB time=2s mode=manual source=measured@2026-12-10
#[ignore = "红态：C-03 未知类型兜底；design §3.3 要求验证代码遇未知类型报错/Unproven，当前 IR 落 TypeRef(?) 且 check 通过；P1-04 修复后移除此属性"]
#[test]
fn test_unknown_call_result_type_enters_ir_without_rejection() {
    // Arrange：dict.new() 的 K/V 推断变量没有使用点收敛，是当前唯一实测可复现的
    // 「调用结果类型落显式未知」源（Vec() 裸构造在 IR 入口报 E3006，不是接受形态）。
    let source = "use std.dict\n\nmain: () -> Void = {\n    d = dict.new()\n}\n";

    // Act
    let result = run_single_file(source);
    let unknown_sites = explicit_unknown_ir_value_sites(&result);
    let codes = error_codes(&result);

    // Assert：判据前提——用户函数 main 的 IR 值表确实落显式未知（不是「未复现」）。
    // 不把 std 导入面的未知值算进前提：它们属 std 导出签名边界，不是本判据的用户代码。
    let main_has_unknown = unknown_sites.iter().any(|site| site.starts_with("main#"));
    assert!(
        main_has_unknown,
        "判据前提不成立：dict.new() 的未收敛结果未在用户函数 main 的 IR 值表落 TypeRef(\"?\")；实际未知点: {unknown_sites:?}，IR 函数: {:?}，诊断: {:?}",
        ir_function_names(&result),
        codes
    );

    // Assert：规范要求未知类型不得静默穿过验证面；候选码 E4023（一般 Unproven）
    // 或 E1002（类型面直接拒绝）待裁决。
    assert!(
        !codes.is_empty(),
        "未知类型已进入 IR 值表 {unknown_sites:?}，但 check 无任何错误诊断；design §3.3 要求验证代码遇未知类型报 Unproven/错误"
    );
}

/// 证明信任（verification.md §1.2.4）。
///
/// 两个同根因入口：
/// a) Γ 中只有 y > 5、目标是 y > 0（非精确匹配），唯一能放行的是 SMT 蕴含的裸 unsat
///    直接返回 Ok(())；
/// b) SumUpTo 是返回 Type 的类型构造器，却被当作 Bool 证明函数编译期执行，
///    SumUpTo(3, 6) 返回 true 即视为证明，无内核证书检查。
/// RFC-027 §8.1/§8.3/§4.3 要求两者都必须有可重放证书或命题型证明项，否则 Unproven。
///
// cost: peak=256MiB time=2s mode=manual source=measured@2026-12-10
#[ignore = "红态：C-03 证明信任；RFC-027 §8.1 禁止 Unsat⇒Proved、§4.3 要求内核检查证明项，当前 SMT 裸 unsat 与 Bool 证明函数执行为 true 均直接放行；P2-05/P2-02 修复后移除此属性"]
#[test]
fn test_proof_trust_accepts_bare_smt_unsat_and_bool_proof_fn() {
    // Arrange
    // a) y > 5 ⇒ y > 0：直接求值缺 y 的值、精确 Γ 匹配失败（y > 5 ≠ y > 0）、
    //    约束不是 Call 形态，因此只有第 2b 级 SMT 蕴含能放行。
    let smt_only = "Pos: (n: Int) -> Type = { n > 0 }\n\
take: (n: Pos(n)) -> Int = n\n\n\
f: (y: Int) -> Int = {\n    if y > 5 {\n        take(y)\n    } else {\n        0\n    }\n}\n";
    // b) 返回位义务 SumUpTo(3, 6)：false 形态 return 7 的 E4018 文案已证明该路径走
    //    证明函数编译期执行（Proof function 'SumUpTo' returned false）。
    let bool_proof_fn = "SumUpTo: (n: Int, s: Int) -> Type = { s == n * 2 }\n\n\
f: () -> (r: SumUpTo(3, r)) = {\n    return 6\n}\n\n\
main: () -> Void = {}\n";

    // Act
    let smt_codes = error_codes(&run_single_file(smt_only));
    let proof_codes = error_codes(&run_single_file(bool_proof_fn));

    // Assert a：无证书的 SMT unsat 不得直接成为 Proved；候选码 E2031/E4023（Unproven）。
    assert!(
        !smt_codes.is_empty(),
        "y > 5 ⇒ y > 0 仅由 SMT 蕴含的裸 unsat 放行，RFC-027 §8.1/§8.3 要求交出可重放证书，缺证书应为 Unproven；当前无错误诊断"
    );

    // Assert b：返回 Bool 的类型构造器不是「返回类型等于待证命题」的证明函数
    // （RFC-027 §4.3），不得以执行结果为 true 直接放行；候选码 E2031/E4023。
    assert!(
        !proof_codes.is_empty(),
        "SumUpTo 的 body 被当 Bool 证明函数执行、返回 true 即放行，但它是返回 Type 的类型构造器、无内核证书检查；RFC-027 §4.3 要求命题型证明项；当前无错误诊断"
    );
}
