#![allow(clippy::result_large_err)]

//! 语句检查器
//!
//! 合并原 checking/BodyChecker 和 inference/StmtInferrer
//! 使用统一的 ScopeManager 管理变量作用域

use crate::frontend::core::sema::judgement::decide;
use crate::frontend::core::types::eval::written_table::TypeTable;
use crate::util::diagnostic::{Diagnostic, ErrorCodeDefinition};

use crate::frontend::core::sema::scope::VarInfo;
use crate::frontend::core::types::{MonoType, PolyType, TraitTable, TypeConstraintSolver};
use crate::frontend::module::registry::ModuleRegistry;
use crate::middle::passes::mono::instance::InstantiationRequest;
use std::collections::{HashMap, HashSet};

use super::scope::ScopeManager;
use crate::frontend::core::types::identity::Nominal;

/// 委托 [`ExpressionInferrer`] 前两处委托点**共有**的上下文灌注（#473：此前
/// 两处各抄一份 setter 序列且字段顺序已漂移——收敛为单一来源，新增字段只在
/// 这里登记一次）。
///
/// 必须是宏而非方法：`inferrer` 持有 `$self.scope` / `$self.solver` 的可变
/// 借用贯穿整个灌注期，任何 `&self` / `&mut self` 方法都与它冲突；宏在调用点
/// 展开，`$self.<field>` 保持**字段级**借用，与既有委托代码同型。
///
/// setter 排序依据 [`ExpressionInferrer`] 的字段声明序（`expressions/mod.rs`
/// 的结构体定义——该类型字段的唯一声明处），#473 的顺序漂移以此归一。
/// 各委托点的**差异项**留在调用侧：二元运算符委托点另传
/// `set_method_bindings`；表达式兜底委托点另传 `set_return_annotation_span`。
macro_rules! apply_shared_inferrer_context {
    ($self:ident, $inferrer:ident) => {{
        // #311：把 checker 侧循环深度传入，E1102 判定跨 walker 一致
        $inferrer.set_loop_depth($self.loop_depth);
        // RFC-010a 规则②：函数边界深度随语句侧上下文下传——命名函数体内
        // is_top_level=false → 1，模块初始化层 → 0，E1109（return 函数外）
        // 判定跨 walker 同源
        $inferrer.set_fn_depth(if $self.is_top_level { 0 } else { 1 });
        // #396：模块别名集合随委托传入（E1043 判定）
        $inferrer.set_module_aliases(&$self.module_aliases);
        // RFC-039 §3.4.8 ①：模块别名 → 模块限定键（限定调用 `lib.f(x)` 的
        // 实例化请求按它生成限定名）
        $inferrer.set_module_namespaces(&$self.module_namespaces);
        $inferrer.set_interface_impl_registry(&$self.interface_impl_registry);
        $inferrer.set_sum_types(&$self.sum_types);
        $inferrer.set_type_defs(&$self.type_defs);
        $inferrer.set_type_identity_index(&$self.type_identity_index);
        $inferrer.set_generic_type_defs(&$self.generic_type_defs);
        $inferrer.set_current_fn_param_constraints($self.current_fn_param_constraints.as_ref());
        $inferrer.set_method_overloads(&$self.method_overloads);
        $inferrer.set_import_face(&$self.import_face);
        $inferrer.set_current_expected($self.current_expected.clone());
        // #523：证明函数基类型表随委托传入——调用点剥精化与注册期同一判据
        // （strip_refined_with_proof_fns 单源）
        $inferrer.set_generic_fn_type_params(&$self.generic_fn_type_params);
        $inferrer.set_generic_fn_type_bounds(&$self.generic_fn_type_bounds);
        $inferrer.set_current_task_safe_scope(&$self.current_task_safe_scope);
        $inferrer.set_dep_env(&$self.dep_env);
        if let Some(gamma) = &mut $self.gamma {
            $inferrer.set_gamma(gamma);
        }
        // #321 W1003：导入名监视集随委托传入
        $inferrer.set_import_watch(&$self.import_watch);
        // #577：裸名歧义短名表随委托传入（Var 臂 E1116 判定）
        $inferrer.set_ambiguous_std_short_names(&$self.ambiguous_std_short_names);
        $inferrer.set_native_arities(&$self.native_arity);
        $inferrer.set_native_param_names(&$self.native_param_names);
        $inferrer.set_declared_call_site_params(&$self.declared_call_site_params);
        $inferrer.set_proof_fn_bases(&$self.proof_fn_bases);
    }};
}

/// 委托 [`ExpressionInferrer`] 后把它的采集面回流到**本**检查器（#473 的回流侧）。
///
/// 与注入侧同因：`inferrer` 持有 `$self.scope` / `$self.solver` 的可变借用贯穿
/// 整个委托期，任何 `&mut self` 方法都与它冲突；宏在调用点展开，`$self.<field>`
/// 保持字段级借用。两臂的差异项留在调用侧——兜底委托点另回流
/// `unevaluable_const_constraints`。
macro_rules! flow_back_expr_delegation {
    ($self:ident, $inferrer:ident) => {{
        $self.imported_used.extend($inferrer.take_import_used());
        $self
            .task_safe_calls
            .extend($inferrer.task_safe_calls.drain(..));
        $self
            .task_boundary_captures
            .extend($inferrer.task_boundary_captures.drain(..));
        $self
            .instantiation_requests
            .extend($inferrer.instantiation_requests);
        $self.call_ownership.extend($inferrer.call_ownership);
        $self
            .existential_coercions
            .extend($inferrer.existential_coercions);
        $self.try_expr_impls.append(&mut $inferrer.try_expr_impls);
        $self
            .overload_resolutions
            .append(&mut $inferrer.overload_resolutions);
        $self
            .operator_dispatches
            .extend($inferrer.operator_dispatches);
        // #389：match scrutinee 类型表随委托回流
        $self
            .match_scrutinee_types
            .extend($inferrer.match_scrutinee_types);
        // 调用点结果类型表随委托回流（PlanId 键控同一身份键）
        $self.expr_result_types.extend($inferrer.expr_result_types);
        $self.builtin_len_calls.extend($inferrer.builtin_len_calls);
    }};
}

mod expr;

mod fn_def;
mod imports;
mod refine;
mod stmt;

/// 语句检查器
///
/// 负责检查函数体中的语句和表达式的类型正确性。
/// 使用统一的 ScopeManager 实现作用域管理。
///
/// ## 错误收集模式
///
/// 支持两种错误处理模式：
/// - **短路模式**（默认）：遇到错误立即返回，保持向后兼容
/// - **收集模式**：收集所有错误后统一返回，用于 LSP 支持
///
/// 通过 `set_collect_all_errors(true)` 启用收集模式。
pub struct StatementChecker {
    /// 约束求解器
    solver: TypeConstraintSolver,
    /// 统一作用域管理器
    scope: ScopeManager,
    /// 已检查的函数
    checked_functions: HashMap<String, bool>,
    /// 重载候选存储
    overload_candidates:
        HashMap<String, Vec<crate::frontend::core::sema::passes::overload::OverloadCandidate>>,
    /// Native 函数签名表
    native_signatures: HashMap<String, MonoType>,
    /// 裸名歧义的标准库短名表（issue #577，用户裁决乙案）：短名 → 导出它的
    /// Std 单元列表。由 `add_native_function_types` 生产（同一次调用内先枚举
    /// 本表后注册短名键，跳过判定读同一张枚举结果），
    /// 消费面 = 表达式推断器 Var 臂：裸名查不到条目且命中本表 → E1116。
    ambiguous_std_short_names: HashMap<String, Vec<String>>,
    /// Native 函数 arity 区间表（#387，随签名表同源灌装）
    native_arity: HashMap<String, (usize, Option<usize>)>,
    /// #454：Native 导出形参名（全限定名 + 短名 → 声明序形参名）
    native_param_names: HashMap<String, crate::frontend::core::sema::environment::ExportParamInfo>,
    /// E1113（6.9.2-B）：本模块函数的**调用点实参序列**形参名表（函数名/方法键 →
    /// 声明序名字；非类型形参、q=0 保留；条目见 `CallSiteSlots`）。由 checker 的
    /// 签名收集登记（函数名与方法键同一次 walk，issue #538），与
    /// `native_param_names` 同一条注入链转发给表达式推断器。
    declared_call_site_params: HashMap<String, crate::frontend::core::sema::checker::CallSiteSlots>,
    /// 模块注册表（用于在函数体/块作用域中处理 use 语句）
    module_registry: ModuleRegistry,
    /// 模块别名集合（#396）：区分「模块别名 Struct」与真 struct，
    /// 成员缺失时分别报 E1043 / E1042。
    module_aliases: std::collections::HashSet<String>,
    /// 模块别名 → 模块限定键（use 路径，含 std 子模块：`use std.list` →
    /// `list` → `std.list`）。加工 use 时登记，随表达式委托注入表达式推断器。
    ///
    /// 用途（RFC-039 §3.4.8 ①）：限定调用 `lib.f(x)` 发实例化请求时，
    /// `generic_id` 必须用与 merged-IR 同源的限定名 `{module_key}.{f}`。
    /// 与 `TypeChecker::module_namespaces`（同名概念，供 lower 的 Resolver 用）
    /// 的差别：那张表按 `is_std_submodule` 规则**排除 std 裸子模块**，
    /// 本表是 body 检查期的完整视图（std 子模块一并登记），只服务请求的
    /// 限定名生成，不改任何既有名字解析。
    module_namespaces: HashMap<String, String>,
    /// 是否在顶层作用域（模块级，非函数内部）
    is_top_level: bool,
    /// 当前嵌套的 `unsafe {}` 深度（RFC-010：unsafe 块内允许类型定义）
    unsafe_depth: usize,
    /// 累积的错误（收集模式下使用）
    collected_errors: Vec<Diagnostic>,
    /// 是否启用错误收集模式（收集所有错误而非短路返回）
    collect_all_errors: bool,
    /// 保存函数体的变量（在退出函数作用域后保留）——**绑定身份键控**（#601）。
    ///
    /// 每条 = (定义位置 + 名字, 类型)，插入序保留：不同函数 / 块里的同名绑定各是
    /// 各的条目，按名合并只在导出边界（[`Self::vars`]）做。合并规则：同名身份
    /// 之间类型一致才放行；类型不同且**全是函数值类型**（调用契约）的名字从投影
    /// 剔除（AOT 报 `CallDyn expects [String], got [Int]` 的根因，issue #601）；
    /// 其余冲突保留旧口径（最后写入者），不改变既有合法程序的类型事实。
    function_local_vars: Vec<((crate::util::span::Span, String), PolyType)>,
    /// 当前函数的 Result 错误类型栈（用于 `?` 运算符约束）
    result_err_stack: Vec<Option<MonoType>>,
    /// 当前函数的预期返回类型（用于 return 语句的类型检查）
    expected_return_type: Option<MonoType>,
    /// 泛型类型定义模板表（从 TypeEnvironment 同步）
    generic_type_defs: std::collections::HashMap<
        Nominal,
        crate::frontend::core::sema::environment::GenericTypeDef,
    >,
    /// 方法绑定表：方法身份（[DefPath]）→ MonoType
    method_bindings: HashMap<crate::frontend::core::types::identity::DefPath, MonoType>,
    /// 导入面（D-5）：类型名 → 提供模块。与 env 的同一张表（副本随构造注入），
    /// 表达式推断器按引用借用它——方法身份的解析只经这一处。
    import_face: crate::frontend::core::sema::import_face::ImportFace,
    /// 泛型函数的**声明序类型参数名**：函数名 -> ["T", "Acc", ...]。
    ///
    /// 为什么需要单独一张表：`MonoType` 里类型参数只是普通 `TypeRef("T")`，
    /// 无法与「恰好没在本地注册的普通类型名」（std 的 `Error`/`Iterator` 等）
    /// 区分。调用点要做正确的类型参数替换就必须知道**声明**了哪些名字。
    /// `PolyType.type_binders` 存的是 `TypeVar`（编号），拿不回名字，故单列。
    generic_fn_type_params: HashMap<String, Vec<String>>,
    /// 函数泛型形参声明的约束（与声明序类型参数名对齐）。
    generic_fn_type_bounds: HashMap<String, Vec<Vec<MonoType>>>,
    /// 当前函数声明的词法类型参数及约束，用于调用点实参的 TaskSafe 判定。
    current_task_safe_scope: Vec<crate::frontend::core::sema::task_safe::LexicalTypeParam>,
    /// 待 TypeChecker 用完整类型环境校验的泛型调用点记录。
    task_safe_calls: Vec<crate::frontend::core::sema::task_safe::RecordedTaskSafeCall>,
    /// 待 TypeChecker 用完整类型环境校验的任务边界捕获。
    task_boundary_captures:
        Vec<crate::frontend::core::sema::task_safe::RecordedTaskBoundaryCapture>,
    /// 类型定义表: type_name -> PolyType（**与 `TypeEnvironment.types` 同型**）
    ///
    /// 用途一：TypeRef → Struct 解析；用途二（6.9.3d）：判等判定点的 δ 展开表
    /// ——`decide` 直接把它交给 `DefeqContext.types`，不需要为判等再造一张表。
    type_defs: TypeTable,
    /// `env.types` 的派生索引快照（身份→本地键）：随构造从 TypeChecker 注入，
    /// 与 `type_defs`/`import_face` 同形态；本批只借给 ExpressionInferrer。
    type_identity_index: HashMap<Nominal, String>,
    /// 实例化请求（收集所有泛型函数实例化需求）
    pub instantiation_requests: Vec<InstantiationRequest>,
    /// 编译期不可求值的 const 泛型约束（span + 约束描述）——
    /// 回收 ExpressionInferrer 同名收集字段，checker 汇聚发射 W1063
    pub unevaluable_const_constraints: Vec<(crate::util::span::Span, String)>,
    /// #335 G3 类型信息流接口：调用点所有权解析表（按调用 span 键控）
    pub call_ownership: super::call_ownership::CallOwnershipTable,
    /// RFC-011a §6 存在类型强制点（具体→存在包装点，ir_gen 按 span 查表注入包装）
    pub existential_coercions: Vec<super::existential::ExistentialCoercion>,
    /// RFC-011b: 接口实现登记表（运算符查询唯一判据，不经名字解析）
    interface_impl_registry:
        HashMap<String, Vec<crate::frontend::core::sema::environment::InterfaceImplEntry>>,
    /// 当前函数的约束形参（形参 → 接口名）：定义体内运算符延迟派发的依据
    current_fn_param_constraints: Option<std::collections::HashMap<String, String>>,
    /// RFC-011a §3：方法重载候选（方法身份 → 候选组：签名 + 声明期形参名同序）
    pub method_overloads: std::collections::HashMap<
        crate::frontend::core::types::identity::DefPath,
        crate::frontend::core::sema::environment::MethodOverloadCandidates,
    >,
    /// RFC-011a §3：重载决议点（**调用点 PlanId** → 混编 IR 名；PlanId 键控）
    pub overload_resolutions: Vec<(
        crate::util::plan_id::PlanId,
        crate::frontend::core::sema::types::MethodResolution,
    )>,
    /// 期望类型（带注解绑定的初始化推断时设置，方法重载按期望返回决议）
    pub current_expected: Option<MonoType>,
    /// RFC-010: 和类型登记表（类型名 → 变体定义，声明序）
    sum_types: HashMap<Nominal, Vec<crate::frontend::core::sema::environment::SumVariantDef>>,
    /// RFC-011b: 运算符派发点（显式接口实现命中处，ir_gen 按 span 注入方法调用）
    pub try_expr_impls: crate::frontend::core::sema::operator_interfaces::TryExprImpls,
    pub operator_dispatches:
        Vec<crate::frontend::core::sema::operator_interfaces::OperatorDispatch>,
    /// #389：match scrutinee 推断类型（match 节点 span 键控，ir_gen 回查）
    pub match_scrutinee_types: HashMap<crate::util::span::Span, MonoType>,
    /// 调用点结果类型（**调用点 `PlanId` 键控**，PlanId 键控）：ExpressionInferrer
    /// 在 `infer_call_expr` 返回处落表，随委托回流此处，由 checker 交给 IR 生成。
    pub expr_result_types: HashMap<crate::util::plan_id::PlanId, MonoType>,
    /// 内置 `.len()` 调用点的接收者分类（`PlanId` 键控；随语句检查汇总回流到 TypeCheckResult）
    pub builtin_len_calls:
        HashMap<crate::util::plan_id::PlanId, crate::frontend::core::sema::types::BuiltinLenKind>,
    /// 流敏感假设集 Γ（可选 — None 在测试或未启用证明管道时使用）
    gamma: Option<crate::frontend::core::sema::proof::assumptions::FlowSensitiveGamma>,
    /// 依赖类型环境（类型族注册与查找）
    dep_env: crate::frontend::core::types::eval::dependent_types::DependentTypeEnv,
    /// Trait 表（用于 classify_generic_params 判定 annotation 是否为 trait）
    trait_table: TraitTable,
    /// 证明函数基类型表: "IsPositive" -> Int(64)（RFC-027 Phase 2.5）。
    /// 专用于**剥精化取基类型**（`strip_refined_value_type` 与证明函数
    /// `Refined { base, .. }` 正格化）——不参与谓词排除判据：判据走
    /// `predicate_names`（3.20.8 起单一事实源，见其文档）。
    proof_fn_bases: HashMap<String, MonoType>,
    /// 谓词名字集（即注入的类型级命名空间 `probe::TypeLevelNamespace`：
    /// 内置谓词名 ∪ 全部可见单元的谓词声明名）。**谓词排除判据的单一
    /// 事实源**（3.20.8 收单点；3.20.9 / #522 起来源换声明级 namespace
    /// ——由 checker.rs 注入点 clone 传入，与 A 面 `used_as_const_in_annotation`
    /// 调用点的 `is_predicate_application`（现即 namespace 查询）by
    /// construction 同源）。消费者：const 用途精筛的 `is_predicate`
    /// 闭包——谓词应用的实参位是编译期表达式（值）不是类型引用，不得
    /// 计入 const 泛型用途（RFC-027a）。
    predicate_names: HashSet<String>,
    /// 类型命名空间（**已声明类型**：`env.types` 的键 —— 本地类型定义 + `use` 导入的
    /// 类型导出；checker.rs 从该表注入）：SPEC §7.1「被引用按命名空间解析」的单一事实源。
    ///
    /// 与 checker 三面的 `TypeChecker::is_declared_type_name` **同一集合**（四处同源；
    /// 见 `const_param::used_as_const_in_annotation` 的口径说明）。不含内置名 / 编译器
    /// 容器 / 接口名 / std 导出类型——那些属 `env.resolves_type_name` 的另一个问题。
    type_names: HashSet<String>,
    /// 预定义**常量函数**表（`env.const_functions`）。
    ///
    /// 用途单点：类型位的常量函数应用在编译期求值（SPEC §7.1 规范示例
    /// `Array(Int, factorial(5))` ⇒ 长度槽 120）。类型位的 `factorial(5)` 与
    /// `Array(Int, N)` 是同一个 AST 形态（`Generic`），转换层只能靠这张表判断
    /// 「这是常量函数应用，不是类型构造」；表由 `init_body_checker` 注入，
    /// 与 `TypeChecker::mono_from_annotation` 走同一个 helper。
    const_functions: HashMap<String, crate::frontend::core::types::eval::const_eval::ConstFunction>,
    /// 循环嵌套深度（#311）：语句级 for 由本 walker 递归走体，循环上下文在此追踪。
    /// 委托表达式检查给 ExpressionInferrer 时经 set_loop_depth 传入，保证
    /// E1102（break/continue 循环外）判定跨两个 walker 一致。
    loop_depth: usize,
    /// #321 W1003：导入名监视集（本地名 → 报告名；模块级由 TypeChecker 注入，
    /// 函数体级由 process_use_stmt 登记）。变量成功解析命中即视为对应导入已使用。
    import_watch: HashMap<String, String>,
    /// #321 W1003：已使用的监视名
    imported_used: HashSet<String>,
    /// #321 W1003：函数体级 use 登记的导入（本地名, use 语句 span）
    body_imports: Vec<(String, crate::util::span::Span)>,
    /// #414：显式导入登记（本地名 → 来源路径），导入冲突判定用（E5006/E5008）。
    /// 只收 process_use_stmt 的显式导入——prelude 短名（add_imported_var 注入）
    /// 不经此表，`use std.io.{print}` 不会撞 prelude 误报。
    import_sources: HashMap<String, String>,
    /// 最近一条表达式语句的类型（由 `check_stmt` 的 `StmtKind::Expr` 臂写入）。
    ///
    /// 用途：尾表达式返回类型校验。`check_stmt` 走体时**已经算过**每个表达式的
    /// 类型，但 `check_body_tail_type` 需要事后取回——只要在 walk 时顺手记下。
    ///
    /// 此前用 `peek_expr_type` 事后重建类型，而它只识字面量与变量，
    /// `if` / `match` / 调用等其他形态一律返回 `None` → **静默跳过校验**（#354）。
    last_expr_stmt_ty: Option<MonoType>,
    /// 当前函数体内已推断出的 `return` 载荷类型（按函数边界保存/隔离；仅作类型补全输入）。
    inferred_return_types: Vec<MonoType>,
    /// 当前函数**返回类型注解**的位置（#353：尾表达式不符时指向注解而非表达式）。
    tail_annotation_span: Option<crate::util::span::Span>,
    /// RFC-014 §项目模式：vendor 根目录（`<project>/.yaoxiang/vendor`）。
    ///
    /// 存在即表示项目处于 vendor 核心包源模式——`use <pkg>...` 解析失败
    /// （E5001）且缺的是依赖包时，help 追加「运行 `yaoxiang install`」。
    /// 由 orchestrator 注入（单文件模式为 None，不加提示）。
    vendor_root: Option<std::path::PathBuf>,
    /// 语义导入事件（#433/LSP 语义索引）：process_use_stmt 登记的 use 语句，
    /// 由 TypeChecker 排空进 SemanticDB 的 imports 表。
    /// 定义/引用事件走 ScopeManager 漏斗（scope.rs），不经此缓冲。
    semantic_imports: Vec<SemanticImportEvent>,
    /// 跨文件导入项的真实定义位置：use 行绑定名源 span →
    /// （定义文件， 定义名源 span）。import_binding 在导出携带
    /// `definition_span` 且模块携带 `definition_file` 时登记；std/native
    /// 导出不登记（回退现状：resolves_to 落 use 行）。TypeChecker 排空
    /// 引用事件时查本表重写 DefId，使跨文件跳转命中真实定义。
    import_def_locations: HashMap<crate::util::span::Span, (String, crate::util::span::Span)>,
}

/// 一条 use 的逐项本地名解析（3.24.3 t3 F5）：别名优先（名源位置随别名
/// token），无别名随项名（名源位置随项名 token）。
///
/// 单一实现——此前该解析模式在 `process_use_stmt` 的改绑表构建与导入循环
/// 各写一份；单元级预收集（TypeChecker 两条驱动）与本条 use 的条目改绑
/// 也取本函数，别名解析全仓只此一处。
pub(in crate::frontend::core::sema) fn use_item_locals(
    items: &[crate::ast::SpannedIdent],
    item_aliases: &Option<Vec<Option<crate::ast::SpannedIdent>>>,
) -> Vec<(String, crate::util::span::Span)> {
    items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            item_aliases
                .as_ref()
                .and_then(|aliases| aliases.get(i))
                .and_then(|alias| alias.as_ref())
                .map(|alias| (alias.name.clone(), alias.span))
                .unwrap_or_else(|| (item.name.clone(), item.span))
        })
        .collect()
}

/// 语义导入事件：一条 use 语句（#433/LSP 语义索引）。
#[derive(Debug, Clone)]
pub struct SemanticImportEvent {
    /// 例如 `"std.io"`
    pub module_path: String,
    /// 显式导入项；`use path` / `use path as a` 为空
    pub imported_names: Vec<String>,
    /// use 语句 span
    pub span: crate::util::span::Span,
}

impl StatementChecker {
    /// 本模块声明的函数类型参数名表快照（名字 → 按声明序的参数名）。
    /// 供 `embedded_std_module_info` 随导出暴露给调用方（跨模块单态化用）。
    pub fn generic_fn_type_params_snapshot(&self) -> HashMap<String, Vec<String>> {
        self.generic_fn_type_params.clone()
    }
    /// 本模块函数泛型形参约束快照（名字 → 与声明序参数名对齐的 bounds）。
    pub fn generic_fn_type_bounds_snapshot(&self) -> HashMap<String, Vec<Vec<MonoType>>> {
        self.generic_fn_type_bounds.clone()
    }
    /// 注入本模块已收集的泛型函数约束表。
    pub fn set_generic_fn_type_bounds(
        &mut self,
        bounds: HashMap<String, Vec<Vec<MonoType>>>,
    ) {
        self.generic_fn_type_bounds = bounds;
    }
    /// 取走本次函数体检查记录的泛型调用点，供 TypeChecker 统一校验。
    pub(in crate::frontend::core::sema) fn take_task_safe_calls(
        &mut self
    ) -> Vec<crate::frontend::core::sema::task_safe::RecordedTaskSafeCall> {
        std::mem::take(&mut self.task_safe_calls)
    }
    /// 取走本次检查记录的任务边界捕获。
    pub(in crate::frontend::core::sema) fn take_task_boundary_captures(
        &mut self
    ) -> Vec<crate::frontend::core::sema::task_safe::RecordedTaskBoundaryCapture> {
        let mut captures = std::mem::take(&mut self.task_boundary_captures);
        // 结果类型在 Spawn/SpawnFor 推断时可能仍带求解器中间 TypeVar；全部语句检查完、
        // 约束已收敛后再取事实，避免把稍后可解出的 Vec(T) 误报为缺 TaskSafe 证明。
        for capture in &mut captures {
            capture.ty = self.solver.resolve_type(&capture.ty);
        }
        captures
    }
    /// 创建新的语句检查器
    pub fn new(
        solver: &mut TypeConstraintSolver,
        gamma: Option<crate::frontend::core::sema::proof::assumptions::FlowSensitiveGamma>,
        dep_env: crate::frontend::core::types::eval::dependent_types::DependentTypeEnv,
        trait_table: TraitTable,
    ) -> Self {
        Self {
            solver: solver.clone(),
            scope: ScopeManager::new(),
            checked_functions: HashMap::new(),
            overload_candidates: HashMap::new(),
            native_signatures: HashMap::new(),
            ambiguous_std_short_names: HashMap::new(),
            native_arity: HashMap::new(),
            native_param_names: HashMap::new(),
            declared_call_site_params: HashMap::new(),
            module_registry: ModuleRegistry::with_std(),
            module_aliases: std::collections::HashSet::new(),
            module_namespaces: HashMap::new(),
            is_top_level: true,
            unsafe_depth: 0,
            collected_errors: Vec::new(),
            collect_all_errors: false,
            function_local_vars: Vec::new(),
            result_err_stack: Vec::new(),
            current_fn_param_constraints: None,
            method_overloads: std::collections::HashMap::new(),
            overload_resolutions: Vec::new(),
            current_expected: None,
            expected_return_type: None,
            generic_type_defs: std::collections::HashMap::new(),
            method_bindings: HashMap::new(),
            import_face: crate::frontend::core::sema::import_face::ImportFace::default(),
            generic_fn_type_params: HashMap::new(),
            generic_fn_type_bounds: HashMap::new(),
            current_task_safe_scope: Vec::new(),
            task_safe_calls: Vec::new(),
            task_boundary_captures: Vec::new(),
            type_defs: TypeTable::default(),
            type_identity_index: HashMap::new(),
            instantiation_requests: Vec::new(),
            unevaluable_const_constraints: Vec::new(),
            call_ownership: super::call_ownership::CallOwnershipTable::new(),
            existential_coercions: Vec::new(),
            interface_impl_registry: HashMap::new(),
            sum_types: HashMap::new(),
            try_expr_impls: Vec::new(),
            operator_dispatches: Vec::new(),
            match_scrutinee_types: HashMap::new(),
            expr_result_types: HashMap::new(),
            builtin_len_calls: HashMap::new(),
            gamma,
            dep_env,
            trait_table,
            proof_fn_bases: HashMap::new(),
            predicate_names: HashSet::new(),
            type_names: HashSet::new(),
            const_functions: HashMap::new(),
            loop_depth: 0,
            import_watch: HashMap::new(),
            imported_used: HashSet::new(),
            body_imports: Vec::new(),
            import_sources: HashMap::new(),
            last_expr_stmt_ty: None,
            inferred_return_types: Vec::new(),
            tail_annotation_span: None,
            vendor_root: None,
            semantic_imports: Vec::new(),
            import_def_locations: HashMap::new(),
        }
    }
    /// #321 W1003：注入模块级导入名监视集（由 TypeChecker 在 pass2 登记后传入）
    pub fn set_import_watch(
        &mut self,
        names: HashMap<String, String>,
    ) {
        self.import_watch.extend(names);
    }
    fn mono_from_annotation(
        &self,
        ty: &crate::ast::Type,
    ) -> MonoType {
        let mono = self.import_face.mono_from_annotation(ty);
        // SPEC type-system §7.1：类型位的常量函数应用在编译期求值（与 checker 侧
        // `TypeChecker::mono_from_annotation` 同一 helper、同一张表）。
        crate::frontend::core::types::eval::const_eval::evaluate_const_call_in_type_position(
            &mono,
            &self.const_functions,
        )
    }
    /// #321 W1003：取走导入使用跟踪数据（函数体级导入记录 + 已使用名集合）
    pub fn drain_import_tracking(
        &mut self
    ) -> (Vec<(String, crate::util::span::Span)>, HashSet<String>) {
        (
            std::mem::take(&mut self.body_imports),
            std::mem::take(&mut self.imported_used),
        )
    }
    /// 设置类型定义表的派生索引（身份→本地键，随构造注入）。
    pub fn set_type_identity_index(
        &mut self,
        index: HashMap<Nominal, String>,
    ) {
        self.type_identity_index = index;
    }
    /// 设置类型定义表
    pub fn set_type_defs(
        &mut self,
        defs: TypeTable,
    ) {
        self.type_defs = defs;
    }
    /// 解析 TypeRef 为实际的类型定义
    ///
    /// 如果 `ty` 是 `TypeRef("Circle")` 且 `Circle` 在 `type_defs` 中定义为
    /// `Struct { ... }`，则返回该 Struct 类型。对于内置类型名也进行解析。
    fn resolve_type_ref_type(
        &self,
        ty: &MonoType,
    ) -> MonoType {
        match ty {
            MonoType::TypeRef(name) => {
                // 先查内置类型名
                if let Some(builtin) = MonoType::from_builtin_name(name.bare()) {
                    return builtin;
                }
                // 再查用户类型定义
                if let Some(struct_ty) = self.type_def(name).map(|p| &p.body) {
                    return struct_ty.clone();
                }
                ty.clone()
            }
            _ => ty.clone(),
        }
    }
    /// 设置泛型类型定义模板表
    /// 写出名 → 名义类型（解析不到保持平路径）。
    fn nominal_for(
        &self,
        written: &str,
    ) -> Nominal {
        self.import_face
            .type_identity(
                crate::frontend::core::sema::import_face::WrittenTypeName::from_ast(written),
            )
            .unwrap_or_else(|| match written.rsplit_once('.') {
                Some((module, bare)) if !module.is_empty() && !bare.is_empty() => {
                    Nominal::item(module, bare)
                        .expect("qualified written type must have a valid module and bare name")
                }
                _ => Nominal::flat(written).expect("type name must be bare and non-empty"),
            })
    }
    /// 名义类型 → `env.types` 本地表项（身份索引；平路径回落裸名）。
    fn type_def(
        &self,
        nominal: &Nominal,
    ) -> Option<&PolyType> {
        if nominal.module().is_empty() {
            return self.type_defs.get(nominal.bare());
        }
        let key = self.type_identity_index.get(nominal)?;
        self.type_defs.get(key.as_str())
    }
    /// 名义类型 → 泛型定义模板（与 [`Self::type_def`] 同一本地键口径）。
    fn generic_def(
        &self,
        nominal: &Nominal,
    ) -> Option<&crate::frontend::core::sema::environment::GenericTypeDef> {
        self.generic_type_defs.get(nominal)
    }
    pub fn set_generic_type_defs(
        &mut self,
        defs: std::collections::HashMap<
            Nominal,
            crate::frontend::core::sema::environment::GenericTypeDef,
        >,
    ) {
        self.generic_type_defs = defs;
    }
    /// 设置导入面（D-5）：类型名 → 提供模块
    pub fn set_import_face(
        &mut self,
        face: crate::frontend::core::sema::import_face::ImportFace,
    ) {
        self.import_face = face;
    }
    /// 设置方法绑定表（键是方法身份）
    pub fn set_method_bindings(
        &mut self,
        bindings: HashMap<crate::frontend::core::types::identity::DefPath, MonoType>,
    ) {
        self.method_bindings = bindings;
    }
    /// RFC-011a §3：设置方法重载候选表（键是方法身份，候选与形参名同序同组）
    pub fn set_method_overloads(
        &mut self,
        overloads: std::collections::HashMap<
            crate::frontend::core::types::identity::DefPath,
            crate::frontend::core::sema::environment::MethodOverloadCandidates,
        >,
    ) {
        self.method_overloads = overloads;
    }
    /// RFC-011b: 注入接口实现登记表
    pub fn set_interface_impl_registry(
        &mut self,
        registry: HashMap<
            String,
            Vec<crate::frontend::core::sema::environment::InterfaceImplEntry>,
        >,
    ) {
        self.interface_impl_registry = registry;
    }
    /// RFC-010: 注入和类型登记表
    pub fn set_sum_types(
        &mut self,
        sum_types: HashMap<Nominal, Vec<crate::frontend::core::sema::environment::SumVariantDef>>,
    ) {
        self.sum_types = sum_types;
    }
    /// 设置证明函数基类型表（RFC-027 Phase 2.5）
    pub fn set_proof_fn_bases(
        &mut self,
        bases: HashMap<String, MonoType>,
    ) {
        self.proof_fn_bases = bases;
    }
    /// 设置谓词名字集——谓词排除判据的单一事实源（3.20.8；3.20.9 / #522
    /// 起来源换声明级）。
    ///
    /// 由 checker.rs 注入点从类型级命名空间（`probe::TypeLevelNamespace`
    /// clone）传入——内置谓词名 ∪ 全部可见单元的谓词声明名，与 A 面两个
    /// `used_as_const_in_annotation` 调用点 by construction 同判据。
    pub fn set_predicate_names(
        &mut self,
        names: HashSet<String>,
    ) {
        self.predicate_names = names;
    }
    /// 注入类型命名空间（已声明类型名 + 类型参数名）——SPEC §7.1 的命名空间解析
    /// 问答，与 `set_predicate_names` 同一点注入。
    pub fn set_type_names(
        &mut self,
        names: HashSet<String>,
    ) {
        self.type_names = names;
    }
    /// 注入预定义常量函数表（类型位常量函数应用的求值判据，SPEC §7.1）。
    pub fn set_const_functions(
        &mut self,
        functions: HashMap<String, crate::frontend::core::types::eval::const_eval::ConstFunction>,
    ) {
        self.const_functions = functions;
    }
    /// 尝试实例化泛型类型
    ///
    /// 当 type_annotation 为 `List(Int)` 时，查找 `List` 的泛型模板，
    /// 将类型参数 `T` 替换为 `Int`，返回展开后的结构体类型。
    ///
    /// **仅当全部类型实参都已具体化时才展开**。若实参含未绑定的类型参数
    /// （`L(T)`，T 是所在泛型的参数），展开得到的 Struct 与签名侧给出的
    /// `Generic{name:“L”}` 表示不一致，unify 会报 E1002——而它们语义相同。
    /// 此时返回 None 让调用方回退到 `Generic` 形态，两侧表示一致。
    fn try_instantiate_generic_type(
        &mut self,
        type_ann: &crate::ast::Type,
    ) -> Option<MonoType> {
        use crate::frontend::core::sema::TypeEnvironment;
        match type_ann {
            crate::ast::Type::Generic {
                name,
                args,
                name_span,
            } => {
                let def = self.generic_def(&self.nominal_for(name)).cloned()?;
                let arg_types: Vec<MonoType> = args
                    .iter()
                    .map(|a| self.mono_from_annotation(&a.clone()))
                    .collect();
                // 含未绑定类型参数（TypeRef）时不做结构体展开，保持 Generic 形态。
                // 但**构造器引用**（`Box` / `Vec` 这类类型构造器名）不是未绑定参数：
                // 它们是类型实参本身，必须展开成与值侧同形的记录形态。
                if arg_types.iter().any(|t| {
                    contains_unresolved_param(t)
                        && !super::expressions::is_ctor_reference(t, &self.generic_type_defs)
                }) {
                    return None;
                }
                match TypeEnvironment::instantiate_generic_type(&def, &arg_types) {
                    Ok(inst) => {
                        // 3.4.1：不可求值 const 约束事实上达（W1063 汇聚链）
                        self.unevaluable_const_constraints.extend(
                            inst.unevaluable_constraints
                                .iter()
                                .map(|c| (*name_span, c.clone())),
                        );
                        // 构造器变量头部（`F(A)`）的类型：实例化产物里的具体应用
                        // （`Box(Int)`）展开成记录形态，与注解/值侧同形。
                        Some(super::expressions::instantiate_with_ctor_heads(
                            inst.ty,
                            &def,
                            &self.generic_type_defs,
                        ))
                    }
                    Err(_) => None,
                }
            }
            _ => None,
        }
    }
    fn current_result_err(&self) -> Option<MonoType> {
        self.result_err_stack.last().cloned().flatten()
    }
    /// 设置是否启用错误收集模式
    ///
    /// 启用后，类型检查不会在遇到第一个错误时短路返回，
    /// 而是尽可能多地收集错误，最终统一返回。
    /// 这对于 LSP 诊断非常重要，因为用户需要看到所有错误。
    pub fn set_collect_all_errors(
        &mut self,
        collect: bool,
    ) {
        self.collect_all_errors = collect;
    }
    /// 取出所有累积的错误（消耗）
    pub fn drain_collected_errors(&mut self) -> Vec<Diagnostic> {
        std::mem::take(&mut self.collected_errors)
    }
    /// 收集错误（在收集模式下添加到列表，否则忽略）
    fn collect_error(
        &mut self,
        error: Diagnostic,
    ) {
        self.collected_errors.push(error);
    }
    /// 设置 native 函数签名表
    pub fn set_native_signatures(
        &mut self,
        signatures: HashMap<String, MonoType>,
    ) {
        self.native_signatures = signatures;
    }
    /// 裸名歧义的标准库短名表（issue #577）随签名表同源注入；委托宏转发给
    /// 表达式推断器（Var 臂 E1116 的唯一消费面）。
    pub fn set_ambiguous_std_short_names(
        &mut self,
        names: HashMap<String, Vec<String>>,
    ) {
        self.ambiguous_std_short_names = names;
    }
    /// 设置 native 函数 arity 区间表（#387）
    pub fn set_native_arities(
        &mut self,
        arities: HashMap<String, (usize, Option<usize>)>,
    ) {
        self.native_arity = arities;
    }
    /// 设置 native 导出形参名表（#454）
    pub fn set_native_param_names(
        &mut self,
        names: HashMap<String, crate::frontend::core::sema::environment::ExportParamInfo>,
    ) {
        self.native_param_names = names;
    }
    /// 设置本模块函数的调用点形参名表（E1113 的槽位判据，见字段文档）
    pub fn set_declared_call_site_params(
        &mut self,
        names: HashMap<String, crate::frontend::core::sema::checker::CallSiteSlots>,
    ) {
        self.declared_call_site_params = names;
    }
    /// 设置模块注册表
    pub fn set_module_registry(
        &mut self,
        registry: ModuleRegistry,
    ) {
        self.module_registry = registry;
    }
    /// 注入模块别名集合（#396）：FieldAccess 在模块别名上取成员失败时按模块
    /// 语义报 E1043，而非 struct 语义的 E1042。
    pub fn set_module_aliases(
        &mut self,
        aliases: std::collections::HashSet<String>,
    ) {
        self.module_aliases = aliases;
    }
    /// 注入 vendor 根目录（RFC-014 §项目模式）。
    ///
    /// 存在即开启「缺依赖包 → help 提示 `yaoxiang install`」语义；
    /// orchestrator 在项目模式且 vendor 目录存在时调用。
    pub fn set_vendor_root(
        &mut self,
        root: std::path::PathBuf,
    ) {
        self.vendor_root = Some(root);
    }
    fn default_callable_type(&mut self) -> MonoType {
        MonoType::Fn {
            params: vec![self.solver.new_var()],
            return_type: Box::new(self.solver.new_var()),
        }
    }
    /// 获取求解器
    pub fn solver(&mut self) -> &mut TypeConstraintSolver {
        &mut self.solver
    }
    /// 取走累积的语义导入事件（#433/LSP 语义索引）：check 收尾时由 TypeChecker 调用一次。
    /// 定义/引用事件走 ScopeManager 漏斗（`take_binding_events`/`take_reference_events`）。
    pub fn take_import_events(&mut self) -> Vec<SemanticImportEvent> {
        std::mem::take(&mut self.semantic_imports)
    }
    /// 取走跨文件导入项的真实定义位置表：use 行绑定名源 span →
    /// （定义文件， 定义名源 span）。TypeChecker 排空引用事件时查表重写
    /// `resolves_to` 的 DefId。
    pub fn take_import_def_locations(
        &mut self
    ) -> HashMap<crate::util::span::Span, (String, crate::util::span::Span)> {
        std::mem::take(&mut self.import_def_locations)
    }
    /// 取走作用域累积的定义事件（#433/LSP 语义索引）：转发 ScopeManager 采集漏斗
    pub fn take_binding_events(&mut self) -> Vec<super::scope::BindingEvent> {
        self.scope.take_binding_events()
    }
    /// 取走作用域累积的引用事件（#433/LSP 语义索引）：转发 ScopeManager 采集漏斗
    pub fn take_reference_events(&mut self) -> Vec<super::scope::SemanticRefEvent> {
        self.scope.take_reference_events()
    }
    /// 添加变量到当前作用域
    pub fn add_var(
        &mut self,
        name: String,
        poly: PolyType,
        is_mut: bool,
        definition_span: crate::util::span::Span,
    ) {
        self.scope.add_var(name, poly, is_mut, definition_span);
    }
    /// 注入「前向引用占位」：名字可见（供函数体引用后置绑定），
    /// 但 §4.3 的声明判定不把它当现有绑定（否则 `mut x = v` 误报遮蔽）。
    pub fn add_forward_declared_var(
        &mut self,
        name: String,
        poly: PolyType,
    ) {
        self.scope
            .add_forward_declared_var(name, poly, crate::util::span::Span::default());
    }
    /// 注入「导入名」：来自 `use` 的符号（std 导出 / 跨模块）或 std native 短名。
    /// 可见可调用，但**不是本文件的绑定**——不参与 spec §4.3 的赋值判定。
    pub fn add_imported_var(
        &mut self,
        name: String,
        poly: PolyType,
    ) {
        self.scope
            .add_imported_var(name, poly, crate::util::span::Span::default());
    }
    /// 添加参数（函数签名参数，lambda 体可继承）
    pub fn add_param(
        &mut self,
        name: String,
        poly: PolyType,
        is_mut: bool,
        definition_span: crate::util::span::Span,
    ) {
        self.scope.add_param(name, poly, is_mut, definition_span);
    }
    /// 添加**被单值钉住**的值参数（`k: N`）：binder 名随绑定入链
    /// （`VarInfo::pin_binder`），供 C3 的钉住消去 `k → N`。
    pub fn add_pinned_param(
        &mut self,
        name: String,
        poly: PolyType,
        is_mut: bool,
        definition_span: crate::util::span::Span,
        binder: String,
    ) {
        self.scope
            .add_pinned_param(name, poly, is_mut, definition_span, binder);
    }
    /// 添加**类型参数**（编译期名）：体内类型位置可解析，但不占运行时帧槽位。
    /// 嵌套函数体引用它不算「从外层帧取值」，故不受捕获屏障遮挡。
    pub fn add_type_param(
        &mut self,
        name: String,
        poly: PolyType,
        definition_span: crate::util::span::Span,
    ) {
        self.scope.add_type_param(name, poly, definition_span);
    }
    /// 变量类型账本（#256）：移交给所有权检查做 Move/Dup 分类
    pub fn var_type_ledger(&self) -> &std::collections::HashMap<(usize, String), PolyType> {
        self.scope.type_ledger()
    }
    /// 获取变量（从最内层作用域开始查找）
    pub fn get_var(
        &self,
        name: &str,
    ) -> Option<&PolyType> {
        self.scope.get_var(name)
    }

    /// 获取所有变量（从所有作用域，内层覆盖外层）
    /// 包含函数体变量（在退出作用域后保留）
    ///
    /// **名字投影**（#601）：按绑定身份收齐后再合并——同名身份之间类型一致的
    /// 才放行；类型不同且全是函数值类型的名字从投影剔除（见
    /// [`Self::ambiguous_local_names`]），其余冲突保留旧口径（最后写入者）。
    pub fn vars(&self) -> HashMap<String, PolyType> {
        self.merged_local_vars().0
    }

    /// 名字投影里**身份冲突**的名字集合（#601）：这些名字在不同函数 / 块里是
    /// 不同绑定、类型也不同，名字投影无法给出唯一答案——导出边界据此跳过它们。
    pub fn ambiguous_local_names(&self) -> std::collections::HashSet<String> {
        self.merged_local_vars().1
    }

    /// 名字投影的唯一实现：`(可导出名字表, 冲突名字集合)`。
    ///
    /// 起点是当前存活作用域链（模块级局部，旧口径：内层覆盖外层，先到先得）。
    /// 再并入函数退出前的**身份表**，按名分组：
    /// - 同名的各身份类型**相等** → 放行（名字与身份无关，投影安全）；
    /// - 类型不同且**全是函数值类型** → 该名字从投影剔除并记入冲突集：函数值类型
    ///   是调用契约，顶错会让下游 `CallDyn` / AOT 用另一个函数的签名（#601）；
    /// - 其余类型不同 → 保留旧口径（**最后写入者**），不改变既有合法程序的类型事实。
    ///
    /// 一致判定用**相等**（未经统一求解）：类型变量 / 未收敛推断类型不相等，宁可
    /// 按旧口径或剔除，也不把两个身份硬说成同一类型。
    fn merged_local_vars(&self) -> (HashMap<String, PolyType>, std::collections::HashSet<String>) {
        let mut exported = self.scope.vars();
        // 已退出函数作用域的绑定按名分组（Vec 保留插入序，末位 = 最后写入者）。
        let mut saved: HashMap<&str, Vec<&PolyType>> = HashMap::new();
        for ((_, name), poly) in &self.function_local_vars {
            if exported.contains_key(name) {
                continue;
            }
            saved.entry(name.as_str()).or_default().push(poly);
        }
        let mut ambiguous = std::collections::HashSet::new();
        for (name, polys) in saved {
            let first = &polys[0].body;
            let consistent = polys.iter().all(|poly| &poly.body == first);
            if consistent {
                exported.insert(name.to_string(), polys[0].clone());
                continue;
            }
            let all_fn = polys
                .iter()
                .all(|poly| matches!(poly.body, MonoType::Fn { .. }));
            if all_fn {
                ambiguous.insert(name.to_string());
            } else if let Some(last) = polys.last() {
                exported.insert(name.to_string(), (*last).clone());
            }
        }
        (exported, ambiguous)
    }

    /// 三链模型的全局绑定（模块级变量）——checker 收集 bindings 用（#295）
    pub fn scope_globals(&self) -> &std::collections::HashMap<String, VarInfo> {
        self.scope.globals()
    }
    /// 变量赋值操作 - 统一处理所有作用域的变量赋值
    ///
    /// 统一变量类型并写回 scope，确保后续类型推断能获取最新类型。
    /// 修复了之前在当前作用域赋值时未写回导致 for 循环等场景类型丢失的问题。
    /// 关键：直接使用右侧表达式的类型（new_ty），而不是依赖 solver.resolve()。
    ///
    /// `enforce_unify`：右值是否必须与变量当前类型统一（与带注解初值同口径，
    /// 失败报 E1002）。`x = <右值>` 形式的重赋值必须为 true——此前直接覆写导致
    /// 类型可变（Int 变量可赋 String），漏检到运行时 E6007 才爆（工作流验证 Bug 1）。
    /// false 仅用于无初值注解绑定的占位覆写路径（顶层预注册占位类型随后被
    /// 真实注解类型覆写，覆写是该流程的承重墙，见 rfc011 编译期求值测试）。
    fn assign_var(
        &mut self,
        name: &str,
        new_ty: MonoType,
        span: crate::util::span::Span,
        enforce_unify: bool,
        assigned_target: Option<&str>,
    ) -> Result<(), Box<Diagnostic>> {
        if enforce_unify {
            if let Some(poly) = self.scope.get_var(name) {
                let declared = poly.body.clone();
                if let Err(failure) = decide(
                    &mut self.solver,
                    &new_ty,
                    &declared,
                    Some(span),
                    &self.type_defs,
                    Some(&self.dep_env),
                ) {
                    let declared_target = self
                        .scope
                        .get_var_info(name)
                        .and_then(|info| info.function_target.clone());
                    let declared_params = declared_target
                        .as_deref()
                        .and_then(|key| self.generic_fn_type_params.get(key))
                        .cloned()
                        .unwrap_or_default();
                    let assigned_params = assigned_target
                        .and_then(|key| self.generic_fn_type_params.get(key))
                        .cloned()
                        .unwrap_or_default();
                    if super::function_alias::function_values_alpha_equivalent(
                        &mut self.solver,
                        &declared,
                        &new_ty,
                        &declared_params,
                        &assigned_params,
                    ) {
                        self.scope.update_var(name, PolyType::mono(new_ty));
                        return Ok(());
                    }
                    return Err(Box::new(failure.or_site({
                        let names = crate::frontend::core::types::mono::render_type_names(&[
                            &declared, &new_ty,
                        ]);
                        ErrorCodeDefinition::type_mismatch(&names[0], &names[1])
                            .at(span)
                            .build()
                    })));
                }
            }
        }
        // 直接使用右侧表达式的类型更新变量（变量不存在则新建，保持原行为）
        self.scope.update_var(name, PolyType::mono(new_ty));
        Ok(())
    }
    /// 进入新的块作用域（#295 三链模型：块不逃逸，局部变量穿透）
    pub fn enter_scope(&mut self) {
        self.scope.enter_block();
    }
    /// 退出当前块作用域
    pub fn exit_scope(&mut self) {
        self.scope.exit_block();
    }
}

/// 精化纯函数的对外面：调用方沿用 `statements::X` 路径；
/// 实现已迁至 `refine.rs`，此处只重导出，不复制实现。
pub(super) use refine::{
    ambiguous_std_export_diag, contains_unresolved_param, refine_binding_annotation,
    strip_refined_with_proof_fns,
};
