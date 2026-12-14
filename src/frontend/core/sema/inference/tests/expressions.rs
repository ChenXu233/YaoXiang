//! 表达式推断测试 — 基于语言规范 §3.2 & §4 & RFC-010
//!
//! §3.2: 原类型（Int 默认 8 字节 = Int(64)）
//! §4.1-§4.10: 表达式分类
//! RFC-010: 统一类型语法
//! RFC-029: 模块限定名 `{module_key}.{bare}`（`lower/module_ir.rs` 的 `qualify_names` 与
//!   `DefPath::project` 同源）
//! RFC-039 §3.4.8 ①: 跨模块限定调用 `lib.f(x)` 发泛型实例化请求（generic_id
//!   用限定名，与 merged-IR 的函数表键对齐）
//! issue #509 残留④：二元运算 Never 短路判据收敛为共享纯函数
//!   （expressions::never_short_circuit）——裁决表 pin（两遍历器同输入同裁决）

use crate::ast::Expr;
use crate::frontend::core::sema::inference::expressions::ExpressionInferrer;
use crate::frontend::core::sema::inference::scope::ScopeManager;
use crate::frontend::core::sema::probe::TypeLevelNamespace;
use crate::frontend::core::types::{MonoType, TypeConstraintSolver};
use crate::util::span::Span;

use std::collections::HashMap;

use crate::frontend::core::sema::TypeCheckResult;
use crate::frontend::module::ModuleInfo;
use crate::middle::passes::mono::instance::InstantiationRequest;

/// 按多文件编排的导出提取管线（tokenize → parse → extract_module_info）构造
/// 模块导出面——full_path 为 `{module_key}.{bare}`，与 `build_registry_from` 同源。
fn module_info_from_source(
    module_key: &str,
    source: &str,
) -> ModuleInfo {
    let tokens = crate::frontend::core::lexer::tokenize(source).expect("模块源码必须可词法分析");
    let parsed = crate::frontend::core::parser::parse(&tokens);
    assert!(
        !parsed.has_errors,
        "模块源码必须可解析：{:?}",
        parsed.errors
    );
    crate::frontend::module::orchestrator::extract_module_info(
        module_key,
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    )
}

/// 以真实 tokenize → parse → check 管线检查入口源码；`modules` 预先注册进
/// 检查器的模块注册表（等价于多文件编排预构建的用户模块集）。
fn check_entry_with_modules(
    source: &str,
    modules: Vec<ModuleInfo>,
) -> TypeCheckResult {
    let tokens = crate::frontend::core::lexer::tokenize(source).expect("入口源码必须可词法分析");
    let parsed = crate::frontend::core::parser::parse(&tokens);
    assert!(
        !parsed.has_errors,
        "入口源码必须可解析：{:?}",
        parsed.errors
    );
    let mut checker = crate::frontend::core::sema::TypeChecker::new("main");
    for module in modules {
        checker.env().module_registry.register(module);
    }
    checker.check_module_collect_all(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    )
}

/// 实例化请求快照：`(generic_id 名, 声明序类型参数名, 类型实参)`。
fn request_triples(requests: &[InstantiationRequest]) -> Vec<(String, Vec<String>, Vec<MonoType>)> {
    requests
        .iter()
        .map(|r| {
            (
                r.generic_id().name().to_string(),
                r.generic_id().type_params().to_vec(),
                r.type_args().to_vec(),
            )
        })
        .collect()
}

/// Test context that owns the dependencies borrowed by ExpressionInferrer.
struct TestContext {
    scope: ScopeManager,
    solver: TypeConstraintSolver,
    overload_candidates:
        HashMap<String, Vec<crate::frontend::core::sema::passes::overload::OverloadCandidate>>,
}

impl TestContext {
    fn new() -> Self {
        Self {
            scope: ScopeManager::new(),
            solver: TypeConstraintSolver::default(),
            overload_candidates: HashMap::new(),
        }
    }

    fn inferrer(&mut self) -> ExpressionInferrer<'_> {
        ExpressionInferrer::new(&mut self.scope, &mut self.solver, &self.overload_candidates)
    }
}

// Happy path 测试

#[test]
fn test_expression_inferrer_creation() {
    // Arrange
    let mut ctx = TestContext::new();
    let mut inferrer = ctx.inferrer();

    // Assert - 验证创建后能正常推断
    let expr = Expr::Lit(
        crate::frontend::core::lexer::tokens::Literal::Int(0),
        Span::dummy(),
    );
    let result = inferrer.infer_expr(&expr);
    assert!(
        result.is_ok(),
        "newly created inferrer should handle basic expressions"
    );
}

/// §3.2: 整数字面量默认推断为 Int(64)（8 字节）
#[test]
fn test_infer_integer_literal() {
    // Arrange
    let mut ctx = TestContext::new();
    let mut inferrer = ctx.inferrer();
    let expr = Expr::Lit(
        crate::frontend::core::lexer::tokens::Literal::Int(42),
        Span::dummy(),
    );

    // Act
    let result = inferrer.infer_expr(&expr);

    // Assert - 规范 §3.2：Int 默认 8 字节 = Int(64)
    assert!(result.is_ok(), "should infer integer literal");
    assert_eq!(
        result.unwrap(),
        MonoType::Int(64),
        "integer literal should be Int(64) per spec §3.2"
    );
}

// Error path 测试

/// §4: 未定义变量应报错
#[test]
fn test_infer_undefined_variable() {
    // Arrange
    let mut ctx = TestContext::new();
    let mut inferrer = ctx.inferrer();
    let expr = Expr::Var("undefined_var".to_string(), Span::dummy());

    // Act
    let result = inferrer.infer_expr(&expr);

    // Assert
    assert!(result.is_err(), "should fail for undefined variable");
}

// ─────────────────────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────────────────────
// RFC-039 §3.4.8 ①：跨模块限定调用 lib.f(x) 的泛型实例化请求
// ─────────────────────────────────────────────────────────────────────────────

/// RFC-039 §3.4.8 ① / RFC-029：`use lib` 后限定调用泛型函数 `lib.f(x)` 必须
/// 发出实例化请求，且 `generic_id` 用与 merged-IR 同源的限定名 `lib.f`
///（`lower/module_ir.rs` 的 `qualify_names` 把每个模块的顶层函数重写为 `{module_key}.{bare}`；
/// 用裸名 `f` 在 merged-IR 的函数表里匹配不到，请求会被下游静默跳过）。
///
/// D2 裁甲（2026-10-10）：用户模块导出随 `Export::type_params` 携带声明期
/// 类型参数名快照，故 `generic_id` 的类型参数名由原先的空表变为 ["T"]——
/// 声明名是权威来源，mono 单态化按它给特化版本命名。
#[test]
fn test_instantiation_request_qualified_module_call_uses_module_qualified_name() {
    // Arrange：lib 导出泛型 f: (T) -> T；入口整体导入后限定调用
    let lib = module_info_from_source("lib", "f: (T: Type) -> (x: T) -> T = (x) => x\n");
    let source = "use lib\nv = lib.f(42)\n";

    // Act：真实 tokenize → parse → check 管线
    let result = check_entry_with_modules(source, vec![lib]);

    // Assert：请求携带限定名 lib.f，实参已解成 Int(64)
    assert!(
        result.diagnostics.is_empty(),
        "限定调用不应产生诊断，实际：{:?}",
        result
            .diagnostics
            .iter()
            .map(|d| d.to_string())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        request_triples(&result.instantiation_requests),
        vec![(
            "lib.f".to_string(),
            vec!["T".to_string()],
            vec![MonoType::Int(64)],
        )],
        "限定调用的 generic_id 必须是限定名 lib.f 且携带导出快照的声明名 T"
    );
}

/// RFC-039 §3.4.8 ①：限定名必须能按名解析出被调方的声明序类型参数名——
/// `use std.list` 的 `list.len` 声明为 `(A: Type) -> (&Vec(A)) -> Int`，
/// 请求的 `generic_id` 名 = `std.list.len`、类型参数名 = ["A"]。
#[test]
fn test_instantiation_request_qualified_std_call_resolves_declared_type_params() {
    // Arrange：std.list 由 with_std 预载（含 yx 表面导出），入口限定调用 len
    let source = "use std.list\nxs = [1, 2]\nv = list.len(xs)\n";

    // Act
    let result = check_entry_with_modules(source, Vec::new());

    // Assert：限定名 + 声明名 A（限定名解析不出声明名时 arity 无从判定，请求发不出）
    assert!(
        result.diagnostics.is_empty(),
        "限定调用不应产生诊断，实际：{:?}",
        result
            .diagnostics
            .iter()
            .map(|d| d.to_string())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        request_triples(&result.instantiation_requests),
        vec![(
            "std.list.len".to_string(),
            vec!["A".to_string()],
            vec![MonoType::Int(64)]
        )],
        "限定名 std.list.len 必须解析出声明序类型参数名 [\"A\"]"
    );
}

/// 导入导出的泛型签名必须在本模块求解器内重新实例化类型变量。
///
/// 回归背景：`std.list.reduce` 的导出签名带定义模块求解器的 `TypeVar` 下标；
/// 前置 `get`/`map`/`filter`/`last` 让本模块求解器绑定同号变量后，调用点把签名
/// 解析成具体类型，`monomorphize` 看不到类型变量，因而发不出实例化请求（AOT
/// 侧表现为缺少特化签名）。修复前本用例取不到 `std.list.reduce` 的请求，修复后
/// 请求携带完整类型实参 `[Int, Int]`。
#[test]
fn test_instantiation_request_emits_imported_generic_after_other_calls() {
    // Arrange：入口源码复刻「前置泛型调用 + reduce」的调用序列，std 模块由
    // with_std 预载
    let source = "use std.assert\n\
        use std.io\n\
        use std.list\n\
        main: () -> Void = {\n\
            xs = [1, 2, 3]\n\
            assert.assert(list.get(xs, 1) == 2, \"get\")\n\
            doubled = list.map(xs, x => x * 2)\n\
            assert.assert(doubled.length == 3, \"map length\")\n\
            assert.assert(doubled[0] == 2, \"map first\")\n\
            assert.assert(doubled[2] == 6, \"map last\")\n\
            evens = list.filter(xs, x => x % 2 == 0)\n\
            assert.assert(evens.length == 1, \"filter length\")\n\
            assert.assert(evens[0] == 2, \"filter first\")\n\
            assert.assert(list.last(xs) == 3, \"last\")\n\
            total = list.reduce(xs, (acc, x) => acc + x, 0)\n\
            io.println(total)\n\
        }\n\
        main()\n";

    // Act：真实 tokenize → parse → check 管线
    let result = check_entry_with_modules(source, Vec::new());
    let reduce_requests: Vec<_> = request_triples(&result.instantiation_requests)
        .into_iter()
        .filter(|(name, _, _)| name == "std.list.reduce")
        .collect();

    // Assert：诊断为空，且 reduce 的请求携带声明序类型参数名与完整类型实参
    assert!(
        result.diagnostics.is_empty(),
        "前置泛型调用 + reduce 不应产生诊断，实际：{:?}",
        result
            .diagnostics
            .iter()
            .map(|d| d.to_string())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        reduce_requests,
        vec![(
            "std.list.reduce".to_string(),
            vec!["T".to_string(), "Acc".to_string()],
            vec![MonoType::Int(64), MonoType::Int(64)],
        )],
        "导入的泛型调用必须发出完整类型实参的实例化请求"
    );
}

/// 行为守恒（验收红线）：无 `use` 的单文件路径一字不改——裸 `Var` 调用仍发
/// **裸名**请求（不带模块前缀），声明名与实参照旧。
#[test]
fn test_instantiation_request_bare_call_keeps_unqualified_name() {
    // Arrange：本模块定义泛型 identity，无模块别名世界
    let source = "identity: (T: Type) -> (x: T) -> T = (x) => x\nv = identity(42)\n";

    // Act
    let result = check_entry_with_modules(source, Vec::new());

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "泛型裸调用不应产生诊断，实际：{:?}",
        result
            .diagnostics
            .iter()
            .map(|d| d.to_string())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        request_triples(&result.instantiation_requests),
        vec![(
            "identity".to_string(),
            vec!["T".to_string()],
            vec![MonoType::Int(64)]
        )],
        "裸 Var 调用的请求名保持裸名 identity（不得被限定化）"
    );
}

/// #511：接口约束形态 `(T: Add)`（type-system.md:151）的跨单元请求必须携带
/// 声明名——修前登记口只认 `(T: Type)`（MetaType），`Export::type_params`
/// 为 None ⇒ 请求 `type_params` 为空表，走签名反推兜底（#510 探针实证）。
#[test]
fn test_instantiation_request_qualified_call_carries_interface_constraint_param_name() {
    // Arrange：lib 导出接口约束泛型 f，入口整体导入后限定调用
    let lib = module_info_from_source("lib", "f: (T: Add) -> (x: T) -> T = (x) => x\n");
    let source = "use lib\nv = lib.f(42)\n";

    // Act：真实 tokenize → parse → check 管线
    let result = check_entry_with_modules(source, vec![lib]);

    // Assert：请求携带限定名 lib.f 且带声明名 ["T"]
    assert!(
        result.diagnostics.is_empty(),
        "限定调用不应产生诊断，实际：{:?}",
        result
            .diagnostics
            .iter()
            .map(|d| d.to_string())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        request_triples(&result.instantiation_requests),
        vec![(
            "lib.f".to_string(),
            vec!["T".to_string()],
            vec![MonoType::Int(64)],
        )],
        "(T: Add) 接口约束的跨单元请求必须携带导出快照的声明名 [\"T\"]（不得退回空表反推）"
    );
}

/// #511 行为守恒锚（issue #558 后口径更新）：const 泛型**限定调用**与同形
/// **本地调用**同判——特化对齐诊断同码（E1002），实例化请求同形（const 项与
/// 类型项同走 `instantiation_requests` 通道，实参按 `GenericArg::Const` 入列）。
/// #511 的原始意图（登记口扩容不得让 const 调用误发**类型泛型**请求、声明名
/// 不得错配）保留为：两侧请求除 generic_id 名外逐项相同。限定请求的名字按
/// RFC-039 §3.4.8 ① 携带 merged-IR 同源限定名 `{module_key}.{f}`，本地请求
/// 是裸名——名字差异是契约，不是漂移。本锚曾钉「零诊断 + 零请求」，那是
/// #538/#558 接线前判定不进限定面的旧世界（#539 提交记录把该面显式留给
/// #558）；接线完成后守恒判据改为与本地形态逐项对齐。
#[test]
fn test_instantiation_request_qualified_const_call_matches_local_form() {
    // Arrange：同一 const 泛型声明的两种调用形态——整体导入限定 / 本地裸名，
    // 首段 42 是编译期 const 实参，末段 5 是运行时值实参
    let lib = module_info_from_source("lib", "f: (N: Int) -> (n: N) -> Int = (n) => n\n");
    let qualified = check_entry_with_modules("use lib\nv = lib.f(42)(5)\n", vec![lib]);
    let local = check_entry_with_modules(
        "f: (N: Int) -> (n: N) -> Int = (n) => n\nv = f(42)(5)\n",
        vec![],
    );

    // Act：取两侧诊断码与实例化请求快照
    let q_codes: Vec<&str> = qualified
        .diagnostics
        .iter()
        .map(|d| d.code.as_str())
        .collect();
    let l_codes: Vec<&str> = local.diagnostics.iter().map(|d| d.code.as_str()).collect();
    let q_requests = request_triples(&qualified.instantiation_requests);
    let l_requests = request_triples(&local.instantiation_requests);

    // Assert：诊断同码（特化对齐）、请求逐项守恒、名字各按契约
    assert_eq!(
        q_codes, l_codes,
        "限定与本地 const 调用必须同判（内层实参 5 撞单值类型 int64::42，E1002）"
    );
    assert_eq!(
        q_codes,
        vec!["E1002"],
        "特化对齐应报 E1002（与 issue #539 的裸名形态锚同判）；实际: {:?}",
        q_codes
    );
    assert_eq!(
        q_requests.len(),
        l_requests.len(),
        "请求条数必须守恒：限定 {:?} vs 本地 {:?}",
        q_requests,
        l_requests
    );
    for (q, l) in q_requests.iter().zip(l_requests.iter()) {
        assert_eq!(
            q.1, l.1,
            "声明序参数名必须守恒（#511：登记口扩容不得错配声明名）；限定 {:?} vs 本地 {:?}",
            q.1, l.1
        );
        assert_eq!(
            q.2, l.2,
            "实例化实参必须守恒（const 项走同一通道）；限定 {:?} vs 本地 {:?}",
            q.2, l.2
        );
    }
    let q_names: Vec<&str> = q_requests.iter().map(|r| r.0.as_str()).collect();
    let l_names: Vec<&str> = l_requests.iter().map(|r| r.0.as_str()).collect();
    assert_eq!(
        q_names,
        vec!["lib.f"],
        "限定请求的 generic_id 必须携带 merged-IR 同源限定名（RFC-039 §3.4.8 ①）；实际: {:?}",
        q_names
    );
    assert_eq!(
        l_names,
        vec!["f"],
        "本地请求的 generic_id 是裸名；实际: {:?}",
        l_names
    );
}

/// #511 / 3.20.5 t3-low② 收口：混合签名（约束段 `(T: Add)` + 值依赖 const 段
/// `(N: Int)`）的跨单元**全柯里调用**与纯 const 形态同构——**零请求**。实测
/// （探针先行）其单态化不经 `instantiation_requests` 通道；t3 提出的
/// 「param_names.position 取 last_type_args[idx] 对齐性」疑虑因此在请求通道
/// 上不成立（该疑虑所在的 E1106 约束复检路径系结构性死码，已经 2026-10-31
/// 用户裁决甲案删除，见 RFC-011b 附录B 与 issue #519）。
/// 未覆盖边界：混合签名的部分应用（调用停在 const 段之前）无测试。
#[test]
fn test_instantiation_request_qualified_mixed_signature_call_stays_request_free() {
    // Arrange：lib 导出混合签名 f（约束段 T + const 段 N，返回类型引用 N）；
    // 约束段不吃调用位（T 从值实参类型反推），调用位 = N 的 const 实参 + x + n
    let lib = module_info_from_source(
        "lib",
        "f: (T: Add) -> (N: Int) -> (x: T) -> (n: N) -> N = (x, n) => n\n",
    );
    let source = "use lib\nv = lib.f(7)(1)(2)\n";

    // Act：真实 tokenize → parse → check 管线
    let result = check_entry_with_modules(source, vec![lib]);

    // Assert：零诊断 + 零请求（与纯 const 形态守恒一致）
    assert!(
        result.diagnostics.is_empty(),
        "混合签名限定调用不应产生诊断，实际：{:?}",
        result
            .diagnostics
            .iter()
            .map(|d| d.to_string())
            .collect::<Vec<_>>()
    );
    assert!(
        result.instantiation_requests.is_empty(),
        "混合签名全柯里调用不得发实例化请求（与纯 const 形态守恒一致），实际：{:?}",
        request_triples(&result.instantiation_requests)
    );
}

/// 边界：被调方是 FieldAccess 但接收者是**值**（方法调用），不是导入模块别名——
/// 不产生任何实例化请求（请求只属于模块限定调用 `lib.f(x)`）。
#[test]
fn test_instantiation_request_value_receiver_method_call_not_collected() {
    // Arrange：Point 类型上声明方法 get_x，值为接收者调用 p.get_x()
    let source =
        "Point: Type = { x: Int }\nPoint.get_x: (self: &Point) -> Int = (self) => self.x\n\
                p = Point(1)\nv = p.get_x()\n";

    // Act
    let result = check_entry_with_modules(source, Vec::new());

    // Assert：值接收者方法调用不是模块限定调用，零请求
    assert!(
        result.diagnostics.is_empty(),
        "方法调用不应产生诊断，实际：{:?}",
        result
            .diagnostics
            .iter()
            .map(|d| d.to_string())
            .collect::<Vec<_>>()
    );
    assert!(
        result.instantiation_requests.is_empty(),
        "值接收者方法调用不得产生实例化请求，实际：{:?}",
        request_triples(&result.instantiation_requests)
    );
}

/// RFC-039 §3.4.8 ①（钉测试）：跨模块限定调用的**声明名前**权威来源——导出快照。
///
/// 探针形态：被调泛型函数 read 的类型参数 T 只出现在嵌套/借用位置
/// （形参 x: &T，整份签名里没有裸 T）——类型实参本应由形参位的借用解出，
/// 而声明序声明名 ["T"] 只能来自被调模块的导出快照；签名形态反推在这类
/// 形态上什么也收集不到。用户模块导出硬编码 type_params: None 时请求不发出
/// （mono 不特化 → 运行时报 E6006）。
#[test]
fn test_qualified_generic_call_borrowed_param_uses_export_declared_type_params() {
    // Arrange：lib 导出泛型 read: (T) -> (&T) -> T；类型参数只出现在借用内层
    let lib = module_info_from_source("lib", "read: (T: Type) -> (x: &T) -> T = (x) => x\n");
    let source = "use lib\nv = lib.read(7)\n";

    // Act：真实 tokenize → parse → check 管线
    let result = check_entry_with_modules(source, vec![lib]);

    // Assert：诊断为空 + 请求带限定名 lib.read 与声明序声明名 ["T"]
    assert!(
        result.diagnostics.is_empty(),
        "限定调用不应产生诊断，实际：{:?}",
        result
            .diagnostics
            .iter()
            .map(|d| d.to_string())
            .collect::<Vec<_>>()
    );
    let triples = request_triples(&result.instantiation_requests);
    assert_eq!(
        triples.len(),
        1,
        "被调泛型函数的类型参数只在借用内层时，仍必须发出恰好一条实例化请求，实际：{triples:?}"
    );
    assert_eq!(
        triples[0].0, "lib.read",
        "generic_id 名必须是限定名 lib.read（与 merged-IR 函数表键同源），实际：{:?}",
        triples[0].0
    );
    assert_eq!(
        triples[0].1,
        vec!["T".to_string()],
        "声明序类型参数名必须由导出快照携带（用户模块 Export::type_params），实际：{:?}",
        triples[0].1
    );
}

// ============ issue #509 残留④锚============

/// 判据（issue #509 残留④，门 = 病史 + 证明）：二元运算 Never 短路判据原为
/// `ExpressionInferrer::infer_binary` 与 `StatementChecker` 二元运算臂两份
/// 逐字拷贝（仅注释互指），一处改另一处忘改即两路径裁决分歧（#469 处 3 引入、
/// #509 收敛为共享纯函数）。本测试钉住裁决表——两个遍历器现在调用**同一个**
/// 函数，同输入必得同裁决；任何一侧的裁决变化都必然先过这张表。
#[test]
fn test_never_short_circuit_criterion_pins_shared_verdict_for_both_traversers() {
    use crate::frontend::core::sema::inference::expressions::{
        never_short_circuit, NeverShortCircuit,
    };

    // Arrange：四个输入形态——两侧 Never / 仅左 / 仅右 / 两侧具体类型
    let never = MonoType::Never;
    let int = MonoType::Int(64);

    // Act & Assert：裁决表（两遍历器共用的唯一实现）
    assert!(
        matches!(
            never_short_circuit(&never, &never),
            Some(NeverShortCircuit::Both)
        ),
        "两侧都是 Never 必须裁决 Both（调用方发 fresh var 推迟）"
    );
    assert!(
        matches!(
            never_short_circuit(&never, &int),
            Some(NeverShortCircuit::TakeRight)
        ),
        "仅左侧 Never 必须裁决 TakeRight（结果取右侧具体形态）"
    );
    assert!(
        matches!(
            never_short_circuit(&int, &never),
            Some(NeverShortCircuit::TakeLeft)
        ),
        "仅右侧 Never 必须裁决 TakeLeft（结果取左侧具体形态）"
    );
    assert!(
        never_short_circuit(&int, &int).is_none(),
        "两侧都非 Never 必须返回 None（按正常推断走，不短路）"
    );
}
