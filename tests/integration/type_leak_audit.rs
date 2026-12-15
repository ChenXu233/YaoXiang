//! type-leak 红态审计 —— 信息丢失点（verification.md §1.2 / §10.0 C-03、D-01）
//!
//! 规范来源:
//! - docs/src/dev/design/verification.md §1.2.1–§1.2.7（各类泄漏）、§3.2–§3.3（数值精度与
//!   unknown 隔离目标）、§9.3（「数值政策的 A/B 选择是 D 类决策，需用户裁决；先做
//!   type-leak audit 给出红态数据」）、§9.6（未知/证书拒绝优先复用 E4018/E4023，不新增码）、
//!   §10.0 C-03、D-01（建 type-leak 红态用例）
//! - RFC-027 §3.4（义务生成必须穷尽：处理不了的形状报错，不得跳过）、§4.3（证明函数的返回类型
//!   必须等于待证命题；Bool 执行形态只在迁移期且须登记信任假设）、§6/§6.1（循环不变式对整个
//!   循环体验证；精化变量自身也在依赖图里）、§6.9（递减与良基性两条义务都必须 Proved）、
//!   §8.1/§8.3（禁止 Unsat ⇒ Proved；proof-producing 适配器落地前 unsat 只作 ProducerHint，
//!   缺证书一律 Unproven；SMT 编码逐运算符与语言求值语义一致）、§8.6（native/wasm 同签名
//!   同结论：producer 可得性差异不改变内核判定）、§12/§12.2（Γ 分支合流取交集；Unproven
//!   必须报编译错误，不得静默放行）
//! - RFC-027a「义务生成」（循环体的每条执行路径上测度严格递减）
//! - docs/src/dev/architecture/03-ir-and-criteria.md §语义修正分流（入口判据是「旧行为与已写
//!   条款是否一致」，不是「编译器此前是否接受」）
//! - docs/src/dev/test-specification.md 规则 2.1/3.1/4.1–4.2/6.1–6.3/19.1–19.3
//!
//! 各类泄漏、当前实现事实与本文件分类。第 1–4 类于 2026-12-10 实测；第 5–6 类于 2026-12-12
//! 在 revision `60166139e` 上用 `yaoxiang-rs check` 与 `run` 对临时 .yx 实测（探针文件
//! 不入库；各测试内的源码即最小复现，括号内是运行期结果）:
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
//! 5. 义务被静默跳过（§1.2.6）——RFC-027 §3.4/§12.2 要求证不出即编译错误，现行管道在六种
//!    形状下把义务整条跳过，程序无诊断通过：
//!    (a) 值未知：`f: (y: Int) -> Int = { z: NonNeg(y) = y; return z }`（返回 -5）；对照 `y`
//!        为常量 `0 - 5` 时报 E2030。
//!    (b) 语法位置：函数体直接是调用、写在 `return`、`+ 1`、另一个调用的实参或条件
//!        表达式中，都生成同一条实参义务；该组回归测试在默认通道运行。
//!    (c) 多自由变量：`h(p, p + 1)`，`h: (x: Int, y: SumUpTo(x, y)) -> Int`，`p` 是运行期值
//!        （返回 4，而类型声称 y == 2 * x）；对照实参为常量时报 E4018。
//!    (d) 自环：`mut z: NonNeg(z) = 3` 之后 `z = 0 - 5`（返回 -5）；对照给依赖变量赋值报 E4018。
//!    (e) 循环不变式：`mut s: Inv(i, s) = 0`，循环体 `s = s + 5; i = i + 1`（n = 3 时返回
//!        15，而类型声称 s == i）；对照同样两条赋值写在循环外报 E4018。
//!    (f) 终止：`while true { i = i + 1; i }` 绑定 `Terminates(0 - i)` 或 `Terminates(i)`；
//!        `while i > 0 { if c { i = i - 1 } }` 且 `i: AtMost(10, i)`（两者运行都不终止）。
//!        对照：有界循环上测度不递减报 E4022，无条件递增报 E4021。
//!    分类：(a)–(e) 与 (f) 的路径义务违反已写条款（RFC-027 §3.4、§6、§6.1、§12.2 与
//!    RFC-027a「义务生成」的每条路径递减），属 **A 类**，可先红后绿顺修。(f) 中「良基性
//!    证不出仍通过」原是两份 RFC 条款互相矛盾之处，条款已按 RFC-027 §6.8、§12.2 统一为硬
//!    义务；实现属 **D/F 类**，已裁决为硬义务，`explicit_termination_measure.yx` 的守卫
//!    语义随之改写。
//!
//! 6. SMT 翻译不保真（§1.2.7）——`proof/smt/translate.rs` 把 `/` 翻成 SMT-LIB 的 `div`
//!    （欧几里得除法），语言的 `/` 向零截断。实测：谓词 `{ a >= a / 2 }`，路径条件
//!    `-1 <= x <= 0` 内调用 `take(x)` 通过，运行返回 -1——语言里 `-1 / 2 = 0`，`-1 >= 0`
//!    为假；对照常量实参 `take(0 - 1)` 报 E4018。
//!    分类：**B 类**（静默错配），经第 4 类的 SMT 裸信通道放行（归 P2-05 与 D-07）。
//!
//! 红→绿判据:
//! - manual 档红态测试的失败原因只能是「当前编译器接受/未报错」，不得是编译错误或 panic；
//!   默认套件因 #[ignore] 跳过它们（test-specification 19.2）。
//! - 转绿 = 对应修复落地后，测试断言的具体诊断出现；删除该测试的 #[ignore] 与 manual
//!   标记，移入默认通道，断言保持不变（不得改成当前行为——test-specification 原则 0）。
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

/// 探针共用的谓词与精化形参函数：`divide` 的第二形参要求 `IsPositive`。
const DIVIDE_PRELUDE: &str = "IsPositive: (x: Int) -> Type = { x > 0 }\n\n\
divide: (a: Int, b: IsPositive(b)) -> Int = { a / b }\n\n";

/// 探针共用的二元谓词与精化形参函数：`h` 的第二形参要求 `SumUpTo(x, y)`。
const SUM_UPTO_PRELUDE: &str = "SumUpTo: (n: Int, s: Int) -> Type = { s == n * 2 }\n\n\
h: (x: Int, y: SumUpTo(x, y)) -> Int = { y }\n\n";

/// 把探针正文接在共用前导之后。
fn with_prelude(
    prelude: &str,
    body: &str,
) -> String {
    format!("{prelude}{body}")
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

/// 义务的值未知时被整条跳过（verification.md §1.2.6 (a)）。
///
/// 对照：`y` 是已知常量 `0 - 5` 时报 E2030（重验证通道在工作）。同一义务的 `y` 换成
/// 函数参数后，`z: NonNeg(y) = y` 对任意 `y` 证不出（运行返回 -5）——RFC-027 §3.4 要求
/// 编译错误，当前无诊断通过。
// cost: peak=256MiB time=2s mode=manual source=measured@2026-12-12
#[ignore = "红态：义务的值未知时被跳过；RFC-027 §3.4/§12.2 要求证不出即报错，当前无诊断通过；D-03 修复后移除此属性"]
#[test]
fn test_obligation_skipped_when_value_is_function_parameter() {
    // Arrange：两个程序只在 `y` 是常量还是函数参数上不同。
    let control = "NonNeg: (n: Int) -> Type = { n >= 0 }\n\n\
control: () -> Int = {\n    y: Int = 0 - 5\n    z: NonNeg(y) = y\n    return z\n}\n";
    let leak = "NonNeg: (n: Int) -> Type = { n >= 0 }\n\n\
f: (y: Int) -> Int = {\n    z: NonNeg(y) = y\n    return z\n}\n";

    // Act
    let control_codes = error_codes(&run_single_file(control));
    let leak_codes = error_codes(&run_single_file(leak));

    // Assert：对照——值已知时重验证通道必须报 E2030（判据不是空转）。
    assert!(
        control_codes.contains(&"E2030".to_string()),
        "对照不成立：y = 0 - 5 违反 NonNeg 应报 E2030，实际: {control_codes:?}"
    );

    // Assert：值未知时义务不得跳过；候选码 E2031/E4023（Unproven）。
    assert!(
        !leak_codes.is_empty(),
        "y 是函数参数，`z: NonNeg(y) = y` 对任意 y 证不出（运行返回 -5）；RFC-027 §3.4 要求编译错误，当前无任何错误诊断"
    );
}

/// 调用实参义务覆盖全部表达式位置（verification.md §1.2.6 (b)）。
///
/// 函数体直接是 `divide(x, y)`，或把同一调用写在 `return`、`+ 1`、另一个调用的实参、
/// 条件表达式中，都必须报 E4018。RFC-027
/// §3.4：义务由「实参进入精化形参」产生，与调用的语法位置无关。
#[test]
fn test_call_argument_obligation_covers_all_expression_positions() {
    // Arrange：五个程序只在 `divide(x, y)` 出现的语法位置上不同。
    let control = with_prelude(DIVIDE_PRELUDE, "u: (x: Int, y: Int) -> Int = divide(x, y)");
    let in_return = with_prelude(
        DIVIDE_PRELUDE,
        r#"u: (x: Int, y: Int) -> Int = {
    return divide(x, y)
}"#,
    );
    let nested = with_prelude(
        DIVIDE_PRELUDE,
        r#"w: (x: Int, y: Int) -> Int = {
    v: Int = divide(x, y) + 1
    return v
}"#,
    );
    let in_call_arg = with_prelude(
        DIVIDE_PRELUDE,
        r#"id: (v: Int) -> Int = { v }
w: (x: Int, y: Int) -> Int = {
    v: Int = id(divide(x, y))
    return v
}"#,
    );
    let in_condition = with_prelude(
        DIVIDE_PRELUDE,
        r#"w: (x: Int, y: Int) -> Int = {
    if divide(x, y) > 0 {
        return 1
    }
    return 0
}"#,
    );

    // Act
    let control_codes = error_codes(&run_single_file(&control));
    let leaks = [
        ("return 位置", &in_return),
        ("嵌套表达式", &nested),
        ("另一个调用的实参", &in_call_arg),
        ("条件表达式", &in_condition),
    ]
    .map(|(name, source)| (name, error_codes(&run_single_file(source))));

    // Assert：对照——函数体直接是调用时报 E4018（实参义务通道在工作）。
    assert!(
        control_codes.contains(&"E4018".to_string()),
        "对照不成立：函数体直接是 divide(x, y) 时 y > 0 无证据，应报 E4018，实际: {control_codes:?}"
    );

    // Assert：换了语法位置，同一条义务不得消失，也不得重复。
    let expected = vec!["E4018".to_string()];
    for (name, codes) in &leaks {
        assert_eq!(
            codes, &expected,
            "{name}：实参 y 无证据（y = 0 时运行除零），应恰好报一次 E4018"
        );
    }
}

/// 多自由变量的实参义务在实参取运行期值时被跳过（verification.md §1.2.6 (c)）。
///
/// 对照：实参是常量 `h(3, 4)` 时报 E4018（`SumUpTo(3, 4)` 即 `4 == 6`，为假）。实参换成
/// `h(p, p + 1)`（`p` 是函数参数）后义务不再判定（运行返回 4，而类型声称
/// `y == 2 * x`）。RFC-027 §3.4：义务的自由变量多于一个、取运行期值时结论是 `Unproven`。
// cost: peak=256MiB time=2s mode=manual source=measured@2026-12-12
#[ignore = "红态：多自由变量的实参义务在实参折不成常量时被跳过；RFC-027 §3.4 要求证不出即报错，当前无诊断通过；D-03 修复后移除此属性"]
#[test]
fn test_call_argument_obligation_skipped_when_two_free_vars_take_runtime_values() {
    // Arrange：谓词 `SumUpTo(x, y)` 有两个自由变量，`p` 是运行期值。
    let control = with_prelude(
        SUM_UPTO_PRELUDE,
        "main: () -> Void = {\n    r: Int = h(3, 4)\n}\n",
    );
    let leak = with_prelude(
        SUM_UPTO_PRELUDE,
        r#"k: (p: Int) -> Int = {
    r: Int = h(p, p + 1)
    return r
}"#,
    );

    // Act
    let control_codes = error_codes(&run_single_file(&control));
    let leak_codes = error_codes(&run_single_file(&leak));

    // Assert：对照——常量实参违反 SumUpTo 时报 E4018。
    assert!(
        control_codes.contains(&"E4018".to_string()),
        "对照不成立：h(3, 4) 的实参 4 不满足 SumUpTo(3, y) 即 y == 6，应报 E4018，实际: {control_codes:?}"
    );

    // Assert：实参取运行期值时义务不得跳过；候选码 E4018/E2031。
    assert!(
        !leak_codes.is_empty(),
        "h(p, p + 1) 对任意 p 都不满足 SumUpTo(p, y) 即 y == 2 * p（运行返回 4）；RFC-027 §3.4 要求编译错误，当前无任何错误诊断"
    );
}

/// 给精化变量自身赋值不触发重验证（verification.md §1.2.6 (d)）。
///
/// 对照：给依赖变量赋值报 E4018（`s: Inv(i, s)`，`i = 7` 之后 `s == i` 不再成立）。
/// 依赖图登记依赖时排除了变量自身：`mut z: NonNeg(z) = 3` 之后 `z = 0 - 5` 无诊断通过
/// （运行返回 -5）；换成运行期值再传给要求 `IsPositive` 的函数，运行除零。RFC-027 §6.1：
/// 约束的自由变量包含变量自身时记录自环，赋值后必须重新满足自己的类型约束。
// cost: peak=256MiB time=2s mode=manual source=measured@2026-12-12
#[ignore = "红态：给精化变量自身赋值不重新验证其类型约束；RFC-027 §6.1 要求记录自环，当前无诊断通过；D-04 修复后移除此属性"]
#[test]
fn test_refined_variable_self_assignment_skips_revalidation() {
    // Arrange：对照给依赖变量赋值；两个泄漏程序给精化变量自身赋值。
    let control = "Inv: (i: Int, s: Int) -> Type = { s == i }\n\n\
g: () -> Int = {\n    mut i: Int = 0\n    mut s: Inv(i, s) = 0\n    i = 7\n    return s\n}\n";
    let constant_rhs = "NonNeg: (n: Int) -> Type = { n >= 0 }\n\n\
g: () -> Int = {\n    mut z: NonNeg(z) = 3\n    z = 0 - 5\n    return z\n}\n";
    let runtime_rhs = with_prelude(
        DIVIDE_PRELUDE,
        r#"g: (v: Int) -> Int = {
    mut b: IsPositive(b) = 1
    b = v
    r: Int = divide(5, b)
    return r
}"#,
    );

    // Act
    let control_codes = error_codes(&run_single_file(control));
    let leaks = [
        ("常量右值", error_codes(&run_single_file(constant_rhs))),
        ("运行期右值", error_codes(&run_single_file(&runtime_rhs))),
    ];

    // Assert：对照——依赖变量的赋值触发重验证，报 E4018。
    assert!(
        control_codes.contains(&"E4018".to_string()),
        "对照不成立：i = 7 之后 s == i 不成立，应报 E4018，实际: {control_codes:?}"
    );

    // Assert：赋值给精化变量自身同样要重新验证。
    for (name, codes) in &leaks {
        assert!(
            !codes.is_empty(),
            "{name}：赋值后变量不再满足自己的精化类型（运行分别返回 -5、除零），RFC-027 §6.1 要求编译错误；当前无任何错误诊断"
        );
    }
}

/// 循环体内的不变式不被检查（verification.md §1.2.6 (e)）。
///
/// 对照：`s = s + 5` 与 `i = i + 1` 写在循环外时报 E4018（第二条赋值触发 `s` 的重验证）。
/// 同样两条赋值放进循环体就无诊断通过（n = 3 时运行返回 15，而类型声称 `s == i`）。
/// RFC-027 §6：不变式对整个循环体验证，回边处必须重新成立。
// cost: peak=256MiB time=2s mode=manual source=measured@2026-12-12
#[ignore = "红态：循环体内的赋值不验证不变式；RFC-027 §6 要求回边处不变式重新成立，当前无诊断通过；D-05 修复后移除此属性"]
#[test]
fn test_loop_invariant_skipped_for_assignments_inside_loop_body() {
    // Arrange：两个程序的循环体/直线代码是同样的两条赋值。
    let control = "Inv: (i: Int, s: Int) -> Type = { s == i }\n\n\
f: (n: Int) -> Int = {\n    mut i: Int = 0\n    mut s: Inv(i, s) = 0\n    s = s + 5\n    i = i + 1\n    return s\n}\n";
    let leak = "Inv: (i: Int, s: Int) -> Type = { s == i }\n\n\
f: (n: Int) -> Int = {\n    mut i: Int = 0\n    mut s: Inv(i, s) = 0\n    while i < n {\n        s = s + 5\n        i = i + 1\n    }\n    return s\n}\n";

    // Act
    let control_codes = error_codes(&run_single_file(control));
    let leak_codes = error_codes(&run_single_file(leak));

    // Assert：对照——循环外的两条赋值报 E4018。
    assert!(
        control_codes.contains(&"E4018".to_string()),
        "对照不成立：直线代码里 i = i + 1 之后 s == i 不成立，应报 E4018，实际: {control_codes:?}"
    );

    // Assert：回边处不变式必须重新成立。
    assert!(
        !leak_codes.is_empty(),
        "循环体执行后 s = i + 5 ≠ i（n = 3 时运行返回 15），RFC-027 §6 的回边验证条件不成立；当前无任何错误诊断"
    );
}

/// `while true` 上的显式测度不生成任何义务（verification.md §1.2.6 (f)）。
///
/// 对照：有界循环上测度不递减报 E4022（`Terminates(n - i)` 配 `i = i - 2`）。循环条件是
/// `true` 时，测度递减但良基性不成立（`Terminates(0 - i)` 配 `i = i + 1`）与测度递增
/// （`Terminates(i)` 配 `i = i + 1`）两种写法都通过，且都不终止。RFC-027 §6.9：递减与
/// 良基性两条义务都必须 `Proved`，循环条件成立时测度非负。
// cost: peak=256MiB time=2s mode=manual source=measured@2026-12-12
#[ignore = "红态：while true 上的显式测度不判定；RFC-027 §6.9 要求递减与良基性都必须 Proved（D/F 类，已裁决）；D-06 修复后移除此属性"]
#[test]
fn test_termination_measure_not_judged_on_true_guard_loop() {
    // Arrange：对照是有界循环；两个泄漏程序的循环条件是 true。
    let control = "f: (n: Int) -> Int = {\n    mut i: Int = 0\n    acc: Terminates(n - i) = while i < n {\n        i = i - 2\n        i\n    }\n    return acc\n}\n";
    let measure_down = "f: (n: Int) -> Int = {\n    mut i: Int = 0\n    acc: Terminates(0 - i) = while true {\n        i = i + 1\n        i\n    }\n    return acc\n}\n";
    let measure_up = "f: (n: Int) -> Int = {\n    mut i: Int = 0\n    acc: Terminates(i) = while true {\n        i = i + 1\n        i\n    }\n    return acc\n}\n";

    // Act
    let control_codes = error_codes(&run_single_file(control));
    let leaks = [
        ("良基性不成立", error_codes(&run_single_file(measure_down))),
        ("测度递增", error_codes(&run_single_file(measure_up))),
    ];

    // Assert：对照——有界循环上测度不递减报 E4022（显式测度通道在工作）。
    assert!(
        control_codes.contains(&"E4022".to_string()),
        "对照不成立：i = i - 2 使 n - i 增大，应报 E4022，实际: {control_codes:?}"
    );

    // Assert：循环条件是 true 时两条终止义务同样必须判定。
    for (name, codes) in &leaks {
        assert!(
            !codes.is_empty(),
            "{name}：while true 上的显式测度义务不成立（运行不终止），RFC-027 §6.9 要求编译错误；当前无任何错误诊断"
        );
    }
}

/// 条件分支里的递减赋值被当作每次迭代都执行（verification.md §1.2.6 (f)）。
///
/// 对照：`while i > 0 { i = i + 1 }` 报 E4021。循环体改成 `if c { i = i - 1 }` 后通过——
/// `c` 为假的路径上 `i` 不变，循环不终止（`c = false` 时运行不终止）。RFC-027
/// 「6.1 设计原则」：每条到达回边的路径上测度都必须严格递减。
// cost: peak=256MiB time=2s mode=manual source=measured@2026-12-12
#[ignore = "红态：条件分支里的递减赋值被当作每条路径都执行；RFC-027「6.1 设计原则」要求每条路径递减，当前无诊断通过；D-06 修复后移除此属性"]
#[test]
fn test_termination_decrement_in_conditional_branch_accepted() {
    // Arrange：对照的循环体无条件递增；泄漏程序的递减写在不一定执行的分支里。
    let control = "AtMost: (n: Int, x: Int) -> Type = { x <= n }\n\n\
f: () -> Int = {\n    mut i: AtMost(10, i) = 10\n    while i > 0 {\n        i = i + 1\n    }\n    return i\n}\n";
    let leak = "AtMost: (n: Int, x: Int) -> Type = { x <= n }\n\n\
f: (c: Bool) -> Int = {\n    mut i: AtMost(10, i) = 10\n    while i > 0 {\n        if c { i = i - 1 }\n    }\n    return i\n}\n";

    // Act
    let control_codes = error_codes(&run_single_file(control));
    let leak_codes = error_codes(&run_single_file(leak));

    // Assert：对照——无条件递增的循环变量报 E4021。
    assert!(
        control_codes.contains(&"E4021".to_string()),
        "对照不成立：循环体只增不减，终止无法证明，应报 E4021，实际: {control_codes:?}"
    );

    // Assert：递减赋值不在每条路径上执行时，终止同样无法证明。
    assert!(
        !leak_codes.is_empty(),
        "c 为假的路径上 i 不变、循环不终止；RFC-027「6.1 设计原则」要求报 E4021/E4022；当前无任何错误诊断"
    );
}

/// SMT 编码的除法语义与语言不一致，判出的成立在语言语义下为假（verification.md §1.2.7）。
///
/// 对照：常量实参 `take(0 - 1)` 报 E4018。路径条件 `-1 <= x <= 0` 内调用 `take(x)` 通过：
/// 语言里 `-1 / 2 = 0`，`-1 >= 0` 为假；SMT-LIB 的整数 `div` 是欧几里得除法，
/// `-1 div 2 = -1`，`-1 >= -1` 为真（运行返回 -1）。RFC-027 §8.3：翻译保真是 producer 的
/// 前提义务，语义不一致的运算符不翻译。
// cost: peak=256MiB time=2s mode=manual source=measured@2026-12-12
#[ignore = "红态：SMT 把 / 翻成欧几里得 div，与语言向零截断的除法不一致；RFC-027 §8.3 要求翻译保真，当前按 SMT 语义放行；D-07/P2-05 修复后移除此属性"]
#[test]
fn test_smt_division_encoding_accepts_predicate_false_at_runtime() {
    // Arrange：谓词 `{ a >= a / 2 }` 在 a = -1 时按语言语义为假（-1 / 2 = 0）。
    let control =
        "HalfGe: (a: Int) -> Type = { a >= a / 2 }\n\ntake: (a: HalfGe(a)) -> Int = { a }\n\n\
w: Int = take(0 - 1)\n";
    let leak = "HalfGe: (a: Int) -> Type = { a >= a / 2 }\n\ntake: (a: HalfGe(a)) -> Int = { a }\n\n\
guarded: (x: Int) -> Int = {\n    if x >= -1 {\n        if x <= 0 {\n            z: Int = take(x)\n            return z\n        }\n    }\n    0\n}\n";

    // Act
    let control_codes = error_codes(&run_single_file(control));
    let leak_codes = error_codes(&run_single_file(leak));

    // Assert：对照——常量实参按语言求值判伪，报 E4018。
    assert!(
        control_codes.contains(&"E4018".to_string()),
        "对照不成立：take(0 - 1) 的谓词 -1 >= -1 / 2 即 -1 >= 0 为假，应报 E4018，实际: {control_codes:?}"
    );

    // Assert：路径条件含 -1 时同一谓词必须被证伪；候选码 E4018（反例 x = -1）。
    assert!(
        !leak_codes.is_empty(),
        "x = -1 满足路径条件而谓词为假（运行返回 -1）；RFC-027 §8.3 要求编译错误，当前无任何错误诊断"
    );
}
