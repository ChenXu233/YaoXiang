#![allow(clippy::result_large_err)]

//! 语句检查器
//!
//! 合并原 checking/BodyChecker 和 inference/StmtInferrer
//! 使用统一的 ScopeManager 管理变量作用域

use crate::frontend::core::sema::judgement::decide;
use crate::util::diagnostic::{Diagnostic, ErrorCodeDefinition};

use crate::ast::{classify_generic_params, Block, Expr, Param, Stmt};
use crate::frontend::core::sema::scope::VarInfo;
use crate::frontend::core::types::{MonoType, PolyType, TraitTable, TypeConstraintSolver};
use crate::frontend::module::registry::ModuleRegistry;
use crate::frontend::module::{Export, ExportKind, ModuleInfo};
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
    /// 保存函数体的变量（在退出函数作用域后保留）
    function_local_vars: HashMap<String, PolyType>,
    /// 当前函数的 Result 错误类型栈（用于 `?` 运算符约束）
    result_err_stack: Vec<Option<MonoType>>,
    /// 当前函数的预期返回类型（用于 return 语句的类型检查）
    expected_return_type: Option<MonoType>,
    /// 泛型类型定义模板表（从 TypeEnvironment 同步）
    generic_type_defs:
        std::collections::HashMap<String, crate::frontend::core::sema::environment::GenericTypeDef>,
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
    /// 类型定义表: type_name -> PolyType（**与 `TypeEnvironment.types` 同型**）
    ///
    /// 用途一：TypeRef → Struct 解析；用途二（6.9.3d）：判等判定点的 δ 展开表
    /// ——`decide` 直接把它交给 `DefeqContext.types`，不需要为判等再造一张表。
    type_defs: HashMap<String, PolyType>,
    /// `env.types` 的派生索引快照（身份→本地键）：随构造从 TypeChecker 注入，
    /// 与 `type_defs`/`import_face` 同形态；本批只借给 ExpressionInferrer。
    type_identity_index: HashMap<Nominal, String>,
    /// 实例化请求（收集所有泛型函数实例化需求）
    pub instantiation_requests: Vec<InstantiationRequest>,
    /// WBS 3.4.1：编译期不可求值的 const 泛型约束（span + 约束描述）——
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
    /// RFC-011a §3：重载决议点（**调用点 PlanId** → 混编 IR 名；RFC-039 D20）
    pub overload_resolutions: Vec<(
        crate::util::plan_id::PlanId,
        crate::frontend::core::sema::types::MethodResolution,
    )>,
    /// 期望类型（带注解绑定的初始化推断时设置，方法重载按期望返回决议）
    pub current_expected: Option<MonoType>,
    /// RFC-010: 和类型登记表（类型名 → 变体定义，声明序）
    sum_types: HashMap<String, Vec<crate::frontend::core::sema::environment::SumVariantDef>>,
    /// RFC-011b: 运算符派发点（显式接口实现命中处，ir_gen 按 span 注入方法调用）
    pub try_expr_impls: crate::frontend::core::sema::operator_interfaces::TryExprImpls,
    pub operator_dispatches:
        Vec<crate::frontend::core::sema::operator_interfaces::OperatorDispatch>,
    /// #389：match scrutinee 推断类型（match 节点 span 键控，ir_gen 回查）
    pub match_scrutinee_types: HashMap<crate::util::span::Span, MonoType>,
    /// 调用点结果类型（**调用点 `PlanId` 键控**，RFC-039 D20）：ExpressionInferrer
    /// 在 `infer_call_expr` 返回处落表，随委托回流此处，由 checker 交给 IR 生成。
    pub expr_result_types: HashMap<crate::util::plan_id::PlanId, MonoType>,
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
    /// 当前函数**返回类型注解**的位置（#353：尾表达式不符时指向注解而非表达式）。
    tail_annotation_span: Option<crate::util::span::Span>,
    /// RFC-014 §项目模式：vendor 根目录（`<project>/.yaoxiang/vendor`）。
    ///
    /// 存在即表示项目处于 vendor 核心包源模式——`use <pkg>...` 解析失败
    /// （E5001）且缺的是依赖包时，help 追加「运行 `yaoxiang install`」。
    /// 由 orchestrator 注入（单文件模式为 None，不加提示）。
    vendor_root: Option<std::path::PathBuf>,
    /// 语义导入事件（#433/D55）：process_use_stmt 登记的 use 语句，
    /// 由 TypeChecker 排空进 SemanticDB 的 imports 表。
    /// 定义/引用事件走 ScopeManager 漏斗（scope.rs），不经此缓冲。
    semantic_imports: Vec<SemanticImportEvent>,
    /// 跨文件导入项的真实定义位置（WBS 4.6.1）：use 行绑定名源 span →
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

/// 语义导入事件：一条 use 语句（#433/D55）。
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
            function_local_vars: HashMap::new(),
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
            type_defs: HashMap::new(),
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
            gamma,
            dep_env,
            trait_table,
            proof_fn_bases: HashMap::new(),
            predicate_names: HashSet::new(),
            type_names: HashSet::new(),
            loop_depth: 0,
            import_watch: HashMap::new(),
            imported_used: HashSet::new(),
            body_imports: Vec::new(),
            import_sources: HashMap::new(),
            last_expr_stmt_ty: None,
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
        self.import_face.mono_from_annotation(ty)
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

    /// #321 W1003：变量成功解析时调用——命中监视集的名字记为对应导入已使用
    fn note_import_use(
        &mut self,
        name: &str,
    ) {
        if let Some(report_as) = self.import_watch.get(name) {
            let report_as = report_as.clone();
            self.imported_used.insert(report_as);
        }
    }

    /// #321 W1003：登记函数体级导入本地名（同时进监视集，随后的引用即可标记使用）
    fn note_body_import(
        &mut self,
        name: &str,
        span: crate::util::span::Span,
    ) {
        self.body_imports.push((name.to_string(), span));
        self.import_watch.insert(name.to_string(), name.to_string());
    }

    /// #321 W1003：函数体级整体导入的成员监视（导出成员名 → 模块别名）
    fn note_body_import_members(
        &mut self,
        alias: &str,
        module: &ModuleInfo,
        span: crate::util::span::Span,
    ) {
        self.note_body_import(alias, span);
        for name in module.exports.keys() {
            self.import_watch.insert(name.clone(), alias.to_string());
        }
    }

    /// #414：导入名冲突判定（RFC-029 §导入冲突「同名绑定直接报错」）。
    ///
    /// 两类冲突分流：
    /// - 撞先前的**显式导入** → E5006（重复导入）：同名本地名导两次，无论同模块
    ///   还是跨模块（含一条 use 语句内重复别名 `as m, m`——逐别名判定自然命中）；
    /// - 撞**本文件的现有绑定**（顶层值/函数，非前向占位、非导入名）→ E5008
    ///   （导入名冲突）。prelude 短名与先前导入都是 `imported=true`，不触发。
    ///
    /// 判定通过后把 (本地名 → 来源) 记入 import_sources。
    fn ensure_import_name_free(
        &mut self,
        name: &str,
        source: &str,
        span: crate::util::span::Span,
    ) -> Result<(), Box<Diagnostic>> {
        if self.import_sources.contains_key(name) {
            return Err(Box::new(
                ErrorCodeDefinition::duplicate_import(name).at(span).build(),
            ));
        }
        let collides = self
            .scope
            .get_var_info(name)
            .is_some_and(|info| !info.forward_declared && !info.imported);
        if collides {
            return Err(Box::new(
                ErrorCodeDefinition::import_name_conflict(name, source)
                    .at(span)
                    .build(),
            ));
        }
        self.import_sources
            .insert(name.to_string(), source.to_string());
        Ok(())
    }

    /// 设置类型定义表的派生索引（身份→本地键，随构造注入）。
    pub fn set_type_identity_index(
        &mut self,
        index: HashMap<Nominal, String>,
    ) {
        self.type_identity_index = index;
    }

    /// 只读派生索引（S4 查询用；macro 直接借字段）。
    #[allow(dead_code)]
    pub fn type_identity_index(&self) -> &HashMap<Nominal, String> {
        &self.type_identity_index
    }

    /// 设置类型定义表
    pub fn set_type_defs(
        &mut self,
        defs: HashMap<String, PolyType>,
    ) {
        self.type_defs = defs;
    }

    /// 设置 Trait 表
    pub fn set_trait_table(
        &mut self,
        trait_table: TraitTable,
    ) {
        self.trait_table = trait_table;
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
            .unwrap_or_else(|| {
                Nominal::flat(written).expect("type name must be bare and non-empty")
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
        if nominal.module().is_empty() {
            return self.generic_type_defs.get(nominal.bare());
        }
        let key = self.type_identity_index.get(nominal)?;
        self.generic_type_defs.get(key.as_str())
    }

    pub fn set_generic_type_defs(
        &mut self,
        defs: std::collections::HashMap<
            String,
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
        sum_types: HashMap<String, Vec<crate::frontend::core::sema::environment::SumVariantDef>>,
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

    /// 获取是否启用了错误收集模式
    pub fn is_collect_all_errors(&self) -> bool {
        self.collect_all_errors
    }

    /// 获取累积的错误
    pub fn collected_errors(&self) -> &[Diagnostic] {
        &self.collected_errors
    }

    /// 取出所有累积的错误（消耗）
    pub fn drain_collected_errors(&mut self) -> Vec<Diagnostic> {
        std::mem::take(&mut self.collected_errors)
    }

    /// 检查是否有累积的错误
    pub fn has_collected_errors(&self) -> bool {
        !self.collected_errors.is_empty()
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

    fn export_type(
        &mut self,
        export: &Export,
    ) -> MonoType {
        match export.kind {
            ExportKind::SubModule => {
                if let Some(sub_module) = self.module_registry.get(&export.full_path).cloned() {
                    return self.module_as_struct_type(&sub_module, &export.name);
                }
                self.default_callable_type()
            }
            _ => {
                // 跨模块单态化：把被调模块声明的类型参数名登记进本检查器的表，
                // 调用点（`list.len(v)`）才能按声明序绑定签名里的 `TypeRef("A")`。
                // 同时登记短名与限定名两种键，两种调用形态都命中。
                if let Some(tp) = &export.type_params {
                    if !tp.is_empty() {
                        self.generic_fn_type_params
                            .entry(export.name.clone())
                            .or_insert_with(|| tp.clone());
                        self.generic_fn_type_params
                            .entry(export.full_path.clone())
                            .or_insert_with(|| tp.clone());
                    }
                }
                // 优先级：**限定名精确签名** → **导出自身携带的类型** → 短名兜底。
                //
                // 短名兜底必须排最后：它按裸名查 native 表，`list.len` 的导出名是
                // `len`，会命中 `std.string.len`（`&String -> Int`）——签名完全错位
                // （D5 切换时实测）。导出自带 `mono_type`（来自模块源码的类型检查）
                // 才是权威来源，短名兜底只服务既有无 mono_type 的旧路径。
                self.native_signatures
                    .get(&export.full_path)
                    .cloned()
                    .or_else(|| export.mono_type.clone())
                    .or_else(|| self.native_signatures.get(&export.name).cloned())
                    .unwrap_or_else(|| self.default_callable_type())
            }
        }
    }

    fn module_as_struct_type(
        &mut self,
        module: &ModuleInfo,
        name: &str,
    ) -> MonoType {
        let mut fields = Vec::new();
        for export in module.exports.values() {
            // 同命名空间口径（旧表示为空默认值向量 ⇒ required=0，零行为保持）。
            fields.push(crate::frontend::core::types::mono::StructFieldInfo {
                name: export.name.clone(),
                ty: self.export_type(export),
                quantity: None,
                is_mut: false,
                has_default: true,
            });
        }

        MonoType::Struct(crate::frontend::core::types::mono::StructType {
            name: Nominal::flat(AsRef::<str>::as_ref(&(name)))
                .expect("type name must be bare and non-empty"),
            fields,
            methods: HashMap::new(),
            interfaces: vec![],
        })
    }

    /// 导入面 `PolyType` 的重建（#539/#558 判据单源）：q=0 binder 非空才包
    /// `new_with_const`，与本地声明面 `check_fn_stmt` 的登记形态逐字一致。
    /// 两个登记口（[`Self::import_binding`] 的裸键 / [`Self::register_qualified_call_facts`]
    /// 的限定键）共用本构造器，保证两面的条目同构——判定函数对两侧零感知。
    fn import_poly(
        export: &Export,
        ty: MonoType,
    ) -> PolyType {
        if export.const_binders.is_empty() {
            PolyType::mono(ty)
        } else {
            PolyType::new_with_const(Vec::new(), export.const_binders.clone(), ty)
        }
    }

    fn import_binding(
        &mut self,
        binding_name: &str,
        definition_span: crate::util::span::Span,
        export: &Export,
        module: &ModuleInfo,
    ) {
        let ty = self.export_type(export);
        // E1113（6.9.2-B / issue #539）：导入函数与本地面**同权**——q=0 事实
        // 随 Export 跨界携带（定义方 `PolyType::const_binders` 与签名收集期
        // 槽位表的已登记形态直读，判据单源，不从签名形态反推），在此按
        // `check_fn_stmt` 的本地登记形态重建同构 `PolyType`（binder 非空才包
        // `new_with_const`，与本地两臂逐字一致），并把调用点形参名写进
        // `declared_call_site_params`（函数条目同款：`const_params` 留空、
        // q=0 名以 binder 清单为登记口）。判定函数零改动——本地面消费的
        // 两个事实在导入面就位后，同一段判定自然成立。
        // 键按**首登记为准**（`or_insert`，与函数面 `collect_function_signature`
        // 同口径）；E5006/E5008 已拦同名冲突，不存在跨导入争键。
        let poly = Self::import_poly(export, ty);
        // 标记为导入：导入名不是本文件的绑定，不参与 spec §4.3 的
        // 「沿作用域链查找」（否则 `ok = ...` 撞 `std.result.ok` 会误报 E2010）。
        // definition_span = use 行该项的名源位置：定义事件与引用 resolves_to
        // 同源落到 use 行（#433 余项：导入项跳转）。
        self.scope
            .add_imported_var(binding_name.to_string(), poly, definition_span);
        if !export.call_site_params.is_empty() {
            self.declared_call_site_params
                .entry(binding_name.to_string())
                .or_insert(crate::frontend::core::sema::checker::CallSiteSlots {
                    names: export.call_site_params.clone(),
                    const_params: Vec::new(),
                });
        }
        // 4.6.1：被导入符号在**定义文件**里有真实位置时（用户/vendor 模块
        // 的函数与常量导出），登记 use 行 span → 真实定义的映射；排空引用
        // 事件时据此把 resolves_to 重定向出本文件（跨文件跳转命中定义）。
        // std/native 导出两个位置都缺（definition_file/definition_span 为
        // None），不登记——resolves_to 维持落 use 行的现状语义。
        if let (Some(file), Some(def_span)) = (&module.definition_file, export.definition_span) {
            self.import_def_locations
                .insert(definition_span, (file.display().to_string(), def_span));
        }
    }

    /// E1113（6.9.2-B / issue #558）：整体导入的**限定调用键**事实登记。
    ///
    /// 限定调用 `lib.f(y)(42)` 的被调名由判定入口的 `callee_generic_name`
    /// （`inference/expressions/call/instantiation.rs`）定为 `{module_key}.{f}`
    /// ——`module_key` 取 use 路径（与 merged-IR 同源，`DefPath::project`
    /// 唯一拼接），**与本地别名无关**（`use lib` 与 `use lib as l` 产生同一个
    /// 键 `lib.f`）。判定按这个键查值环境与槽位表，而 #539 的登记键是显式
    /// 项导入的裸名（`use lib.{f}` → `f`）——限定形态下值条目与槽位条目双双
    /// 缺项，判定在入口即 `NotTarget`，静默放行（应报未报，A 类）。
    ///
    /// 本帮助函数在**每个 module_namespaces 登记点**（`use path` / `use path
    /// as alias` / `use path.{sub}` 命名空间项，与该表的既有插入点一一对应）
    /// 把该模块携带 q=0 事实的函数导出按限定键**同构**登记，判定函数零改动
    /// （#539 先例延续）：
    /// - 值条目：`add_imported_var`，与 [`Self::import_binding`] 同一登记口；
    ///   键带点，任何裸名查询（引用解析 / E2010 / 冲突判定）都不可达，唯一
    ///   消费者是判定的限定名查询；
    /// - 槽位条目：`declared_call_site_params`，首登记为准（import_binding
    ///   同口径）；`const_params` 留空，q=0 名以 [`Export::call_site_params`]
    ///   为登记口。
    ///
    /// 登记范围 = `const_binders` 非空的导出：const_names 为空的被调在判定里
    /// 本就是 `NotTarget`（q=0 空表早退），登记它们不产生任何新判定。类型取
    /// 导出自身携带的 [`Export::mono_type`]（已登记形态直读）：q=0 事实只可能
    /// 来自 yx 源导出面（native 与测试桩恒为空表，见 `Export::const_binders`
    /// 文档），该面 `mono_type` 恒为 `Some`——不经 `export_type`，避免给
    /// `generic_fn_type_params` 引入本修复面之外的键。span 传 dummy：限定键
    /// 不是用户可见绑定（不产生定义事件；导入项名的事件仍由 import_binding
    /// 按名源 span 登记不变）。
    fn register_qualified_call_facts(
        &mut self,
        module_key: &str,
        module: &ModuleInfo,
    ) {
        for export in module.exports.values() {
            if export.const_binders.is_empty() {
                continue;
            }
            let qualified_key =
                crate::frontend::core::types::identity::DefPath::item(module_key, &export.name)
                    .project();
            let ty = export
                .mono_type
                .clone()
                .unwrap_or_else(|| self.default_callable_type());
            self.scope.add_imported_var(
                qualified_key.clone(),
                Self::import_poly(export, ty),
                crate::util::span::Span::dummy(),
            );
            if !export.call_site_params.is_empty() {
                self.declared_call_site_params
                    .entry(qualified_key)
                    .or_insert(crate::frontend::core::sema::checker::CallSiteSlots {
                        names: export.call_site_params.clone(),
                        const_params: Vec::new(),
                    });
            }
        }
    }

    pub(in crate::frontend::core::sema) fn process_use_stmt(
        &mut self,
        path: &str,
        path_span: crate::util::span::Span,
        path_parts: &[crate::ast::SpannedIdent],
        items: &Option<Vec<crate::ast::SpannedIdent>>,
        alias: &Option<Vec<crate::ast::SpannedIdent>>,
        item_aliases: &Option<Vec<Option<crate::ast::SpannedIdent>>>,
    ) -> Result<(), Box<Diagnostic>> {
        let Some(module) = self.module_registry.get(path).cloned() else {
            // E5001：模块未找到（此前静默 return，错误延后成"unknown variable"）。
            // RFC-014 §项目模式：vendor 核心包源下缺依赖包时，
            // help 提示 `yaoxiang install`（Node 语义：不静默自动安装）。
            let mut builder = ErrorCodeDefinition::module_not_found(path).at(path_span);
            if let Some(vendor_root) = &self.vendor_root {
                // use 首段 = 包名；该包在 vendor 中无目录 → 视为缺依赖
                let pkg = path.split('.').next().unwrap_or(path);
                if !vendor_root.join(format!("{pkg}-")).exists() {
                    // help 走 locales per-site 键（issue #469 处 1）：文案随
                    // error_lang() 渲染，{pkg} 插值，不在发射点硬编成品串
                    builder = builder
                        .param("pkg", pkg)
                        .with_help_key("E5001.vendor_missing.help");
                }
            }
            return Err(Box::new(builder.build()));
        };

        // 语义导入事件（#433/D55）：模块解析成功即登记。
        // `imported_names` 只收显式项（`use path.{a, b}`）；整体导入/别名导入
        // 为空表——导入项名的绑定经 import_binding 走定义事件漏斗，
        // definition_span = use 行该项名源位置，引用侧 resolves_to 同源指回。
        self.semantic_imports.push(SemanticImportEvent {
            module_path: path.to_string(),
            imported_names: items
                .clone()
                .unwrap_or_default()
                .into_iter()
                .map(|i| i.name)
                .collect(),
            span: path_span,
        });

        match (items.as_ref(), alias.as_ref()) {
            // use path
            (None, None) => {
                let module_alias = path.split('.').next_back().unwrap_or(path);
                // 绑定名源位置 = 路径末段 token（本地名就是它，如 `use std.io` 的 io）
                let binding_span = path_parts.last().map(|p| p.span).unwrap_or_default();
                // #414：同名绑定直接报错（RFC-029 §导入冲突）
                self.ensure_import_name_free(module_alias, path, path_span)?;
                // 模块限定键登记（限定调用的实例化请求用，见字段注释）：
                // use 路径即该模块的 module_key（orchestrator::discover_with_used 以
                // use 路径作 DiscoveredFile.module_key，ir_gen 的限定名前缀同源）
                self.module_namespaces
                    .insert(module_alias.to_string(), path.to_string());
                // E1113（#558）：限定调用的值/槽位事实按限定键同构登记（判定
                // 按 `{module_key}.{f}` 查表——键与别名无关，见帮助函数文档）
                self.register_qualified_call_facts(path, &module);
                // #321 W1003：登记导入本地名与导出成员监视
                self.note_body_import_members(module_alias, &module, path_span);
                let module_ty = self.module_as_struct_type(&module, module_alias);
                self.scope.add_var(
                    module_alias.to_string(),
                    PolyType::mono(module_ty),
                    false,
                    binding_span,
                );
            }
            // use path as alias（#414：单/多别名统一——每个别名各绑一份模块 record）
            (None, Some(aliases)) => {
                for module_alias in aliases {
                    self.ensure_import_name_free(&module_alias.name, path, path_span)?;
                    // 模块限定键登记：别名与模块键分离（`use lib as l` → l → lib）
                    self.module_namespaces
                        .insert(module_alias.name.clone(), path.to_string());
                    // #321 W1003：登记导入本地名与导出成员监视
                    self.note_body_import_members(&module_alias.name, &module, path_span);
                    let module_ty = self.module_as_struct_type(&module, &module_alias.name);
                    self.scope.add_var(
                        module_alias.name.clone(),
                        PolyType::mono(module_ty),
                        false,
                        module_alias.span,
                    );
                }
                // E1113（#558）：限定调用键与别名无关（`use lib as l` 的调用
                // `l.f(...)` 仍按 `{path}.{f}` 查表）——整个 use 语句登记一次，
                // 多别名不重复
                self.register_qualified_call_facts(path, &module);
            }
            // use path.{a, b} / use path.{a as x}（#245：仅内联别名）
            (Some(item_names), _) => {
                // 逐项本地名一次收集（3.24.3 t3 F5）：别名解析只此一处。
                let locals = use_item_locals(item_names, item_aliases);
                for (i, item) in item_names.iter().enumerate() {
                    // 本地名：内联别名（#245）优先，名源位置随别名 token；
                    // 无别名时随项名 token——绑定与 use 行该项同源
                    let (local_name, local_span) = (&locals[i].0, locals[i].1);
                    // E5003：导出未找到（此前静默跳过，用户只看到下游 unknown variable）
                    let Some(export) = module.exports.get(&item.name).cloned() else {
                        return Err(Box::new(
                            ErrorCodeDefinition::export_not_found(&item.name, path)
                                .at(path_span)
                                .build(),
                        ));
                    };
                    // #414：同名字项导入两次直接报错（RFC-029 §导入冲突）
                    self.ensure_import_name_free(
                        local_name,
                        &format!("{path}.{}", item.name),
                        path_span,
                    )?;
                    // 子模块项是命名空间头（`use std.{io as printer}` 后
                    // `printer.println`）——模块限定键随导出携带的 full_path
                    // （同 TypeChecker 侧 #415 的登记判据）。函数/常量/类型项不是
                    // 命名空间，不入表。
                    if matches!(export.kind, ExportKind::SubModule) {
                        self.module_namespaces
                            .insert(local_name.to_string(), export.full_path.clone());
                        // E1113（#558）：子模块命名空间头的限定调用键同构登记——
                        // registry 直查与 export_type 的 SubModule 臂同一取模判据
                        if let Some(sub) = self.module_registry.get(&export.full_path).cloned() {
                            self.register_qualified_call_facts(&export.full_path, &sub);
                        }
                    }
                    // #321 W1003：登记导入本地名（内联别名优先）
                    self.note_body_import(local_name, path_span);
                    self.import_binding(local_name, local_span, &export, &module);
                }
            }
        }
        Ok(())
    }

    /// 获取求解器
    pub fn solver(&mut self) -> &mut TypeConstraintSolver {
        &mut self.solver
    }

    /// 取走累积的语义导入事件（#433/D55）：check 收尾时由 TypeChecker 调用一次。
    /// 定义/引用事件走 ScopeManager 漏斗（`take_binding_events`/`take_reference_events`）。
    pub fn take_import_events(&mut self) -> Vec<SemanticImportEvent> {
        std::mem::take(&mut self.semantic_imports)
    }

    /// 取走跨文件导入项的真实定义位置表（WBS 4.6.1）：use 行绑定名源 span →
    /// （定义文件， 定义名源 span）。TypeChecker 排空引用事件时查表重写
    /// `resolves_to` 的 DefId。
    pub fn take_import_def_locations(
        &mut self
    ) -> HashMap<crate::util::span::Span, (String, crate::util::span::Span)> {
        std::mem::take(&mut self.import_def_locations)
    }

    /// 取走作用域累积的定义事件（#433/D55）：转发 ScopeManager 采集漏斗
    pub fn take_binding_events(&mut self) -> Vec<super::scope::BindingEvent> {
        self.scope.take_binding_events()
    }

    /// 取走作用域累积的引用事件（#433/D55）：转发 ScopeManager 采集漏斗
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
    pub fn vars(&self) -> HashMap<String, PolyType> {
        let mut result = self.scope.vars();
        // 合并退出作用域前保存的变量
        for (name, poly) in &self.function_local_vars {
            if !result.contains_key(name) {
                result.insert(name.clone(), poly.clone());
            }
        }
        result
    }

    /// 三链模型的全局绑定（模块级变量）——checker 收集 bindings 用（#295）
    pub fn scope_globals(&self) -> &std::collections::HashMap<String, VarInfo> {
        self.scope.globals()
    }

    /// 检查变量是否存在于任何作用域中
    pub fn var_exists_in_any_scope(
        &self,
        name: &str,
    ) -> bool {
        self.scope.var_in_any_scope(name)
    }

    /// 检查变量是否存在于当前作用域
    pub fn var_exists_in_current_scope(
        &self,
        name: &str,
    ) -> bool {
        self.scope.var_in_current_scope(name)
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
                    return Err(Box::new(
                        failure.or_site(
                            ErrorCodeDefinition::type_mismatch(
                                &format!("{}", declared),
                                &format!("{}", new_ty),
                            )
                            .at(span)
                            .build(),
                        ),
                    ));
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

    /// 检查函数定义
    ///
    /// 在收集模式下，遇到错误不会短路返回，而是继续检查后续语句，
    /// 尽可能收集所有错误。
    pub fn check_fn_def(
        &mut self,
        name: &str,
        params: &[Param],
        body: &Block,
    ) -> Result<(), Box<Diagnostic>> {
        self.check_fn_def_with_subst(
            name,
            params,
            &body.stmts,
            None,
            body.span,
            &std::collections::HashMap::new(),
            None,
            &std::collections::HashMap::new(),
        )
    }

    /// 带 const 替换的 check_fn_def（const 泛型参数名 → 底层类型的 MonoType）
    ///
    /// `declared_value_params`：实现头第 i 位的**声明来源**（按位对齐到声明里
    /// 实现头所绑那一层的运行期值位，`ast::Type::impl_head_runtime_params`）。
    /// 体内绑定与 E1011 标注对照共用这一份——两者的声明侧口径必须相同。
    ///
    /// `type_param_vars`：类型参数名 → 新鲜类型变量，进参数链供体内值位置
    /// 引用（`Result(T, E).err(e)` 的 T/E）。
    // 与 check_fn_body 同款：声明侧来源分三路（声明值位 / const 替换 / 类型参数变量），
    // 来源不同不宜合并成结构体。仓库内 ir_gen / formatter 同类签名同样用本条。
    #[allow(clippy::too_many_arguments)]
    fn check_fn_def_with_subst(
        &mut self,
        name: &str,
        params: &[Param],
        body_stmts: &[Stmt],
        expression_body: Option<&Expr>,
        body_span: crate::util::span::Span,
        const_subst: &std::collections::HashMap<String, MonoType>,
        declared_value_params: Option<&[Param]>,
        type_param_vars: &std::collections::HashMap<String, MonoType>,
    ) -> Result<(), Box<Diagnostic>> {
        let expected_ret = self.expected_return_type.clone();
        self.check_fn_body(
            name,
            params,
            body_stmts,
            expression_body,
            body_span,
            const_subst,
            expected_ret,
            declared_value_params,
            type_param_vars,
        )
    }

    /// `check_fn_def_with_subst` 的实现体。
    ///
    /// `expected_ret`：声明的返回类型（None = 未标注）。用于 RFC-010a 规则①
    /// 的尾表达式类型检查——此前函数体从不与声明返回类型做统一，
    /// `f: () -> Int = { "s" }` 能编译通过、拖到运行时才报错。
    ///
    /// `value_params`：见 [`Self::check_fn_def_with_subst`]。
    // 形参已含 self 共 8 个：函数体检查需同时拿到声明返回类型（RFC-010a 规则①）
    // 与值级形参签名（#泛型柯里化下传），两者来源不同不宜合并。与仓库既有
    // lower/stmt.rs 的 `generate_function_ir` / formatter/handlers/stmt.rs 的同类签名一致。
    /// 直接检查表达式形态的函数体，并与语句形态共用尾类型记录。
    fn check_expression_body(
        &mut self,
        expression: &Expr,
    ) -> Result<(), Box<Diagnostic>> {
        let ty = self.check_expr(expression)?;
        self.last_expr_stmt_ty = Some(ty);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    /// 实现头标注与声明同位的值级类型是否**指同一个类型**（D54 修复轮 F2）。
    ///
    /// 判据是结构相等，不是「可统一」：
    /// - 同 id 的未绑定变量 ↔ 同一变量；
    /// - 声明侧未绑定变量 ↔ 作者写回的同名类型参数 `TypeRef(name)`——`type_param_vars[name]`
    ///   就是声明里那个新鲜变量，属同一个类型，是「等价」而非「收窄」（std 里
    ///   `(xs: &Vec(T))` 这类写法全部走这条）；
    /// - 其余按构造逐层相等（`Ref` / `Fn` / `Generic` 递归，叶子走 `PartialEq`）。
    ///
    /// 具体标注 vs 未绑定类型变量 ⇒ **不相等**（收窄与放宽都不是对照一致），这正是旧
    /// 沙箱判据吞掉的那一类。
    fn annotation_matches(
        &self,
        declared: &MonoType,
        own: &MonoType,
        type_param_vars: &std::collections::HashMap<String, MonoType>,
    ) -> bool {
        match (declared, own) {
            (MonoType::TypeVar(a), MonoType::TypeVar(b)) => a == b,
            (MonoType::TypeVar(v), MonoType::TypeRef(n))
            | (MonoType::TypeRef(n), MonoType::TypeVar(v)) => {
                matches!(
                    self.solver
                        .resolve_type(type_param_vars.get(n.bare()).unwrap_or(&MonoType::Void)),
                    MonoType::TypeVar(w) if w == *v
                )
            }
            (MonoType::TypeVar(_), _) | (_, MonoType::TypeVar(_)) => false,
            (
                MonoType::Ref {
                    mutable: m1,
                    inner: i1,
                },
                MonoType::Ref {
                    mutable: m2,
                    inner: i2,
                },
            ) => m1 == m2 && self.annotation_matches(i1, i2, type_param_vars),
            (
                MonoType::Fn {
                    params: p1,
                    return_type: r1,
                    ..
                },
                MonoType::Fn {
                    params: p2,
                    return_type: r2,
                    ..
                },
            ) => {
                p1.len() == p2.len()
                    && p1
                        .iter()
                        .zip(p2.iter())
                        .all(|(a, b)| self.annotation_matches(a, b, type_param_vars))
                    && self.annotation_matches(r1, r2, type_param_vars)
            }
            (
                MonoType::Generic { name: n1, args: a1 },
                MonoType::Generic { name: n2, args: a2 },
            ) => {
                n1 == n2
                    && a1.len() == a2.len()
                    && a1
                        .iter()
                        .zip(a2.iter())
                        .all(|(a, b)| self.annotation_matches(a, b, type_param_vars))
            }
            _ => declared == own,
        }
    }

    // 形参已含 self 共 8 个：函数体检查需同时拿到声明返回类型（RFC-010a 规则①）
    // 与值级形参签名（#泛型柯里化下传），两者来源不同不宜合并。与仓库既有
    // lower/stmt.rs 的 `generate_function_ir` / formatter/handlers/stmt.rs 的同类签名一致。
    #[allow(clippy::too_many_arguments)]
    fn check_fn_body(
        &mut self,
        name: &str,
        params: &[Param],
        body_stmts: &[Stmt],
        expression_body: Option<&Expr>,
        body_span: crate::util::span::Span,
        const_subst: &std::collections::HashMap<String, MonoType>,
        expected_ret: Option<MonoType>,
        declared_value_params: Option<&[Param]>,
        type_param_vars: &std::collections::HashMap<String, MonoType>,
    ) -> Result<(), Box<Diagnostic>> {
        // 检查是否已经检查过
        if self.checked_functions.contains_key(name) {
            return Ok(());
        }

        // 标记为已检查
        self.checked_functions.insert(name.to_string(), true);

        // 保存当前顶层状态，进入函数后不再是顶层
        let was_top_level = self.is_top_level;
        self.is_top_level = false;

        // #311：函数体是循环上下文边界——外层循环的 break/continue 不可跨入
        let saved_loop_depth = self.loop_depth;
        self.loop_depth = 0;

        // #335 路径 A：函数上下文——体内嵌套泛型调用的请求以此为 containing_fn
        let prev_fn_context = self.scope.fn_context().map(str::to_owned);
        self.scope.set_fn_context(Some(name.to_string()));

        // 6.9.2-B 修复 F1：登记本帧的**编译期值参数名**（单值钉住判据）。
        // 名字集合来自 `const_subst` 键——与 `const_binders` 同一来源（`resolve_const_candidates`
        // 的命中者），故体里 `k: N` 的 `TypeRef("N")` 能凭它判成「编译期可求值」。
        let saved_const_binders = self
            .scope
            .set_const_binders(const_subst.keys().cloned().collect());

        // RFC-009 §2.3 捕获屏障：函数定义体不得借参数链读**外层帧**的值
        // （外层参数 / 语句绑定值）。屏障按当前参数链深度定格——此后 enter_fn
        // 压入的本函数参数层在屏障之上，照常可见；类型参数（编译期名）不挡。
        // 挡掉后由上层既有的「未解析变量」判定发 E1001（与捕获外层块局部同码同文案）。
        // 作用域：只有**函数定义体**；lambda 表达式体走 #254 创建点固化，行为不变。
        let saved_param_barrier = self.scope.enter_capture_barrier();

        // 创建函数作用域（#295 三链模型：参数层 + 新局部层，外层函数局部变量不可见）
        self.scope.enter_fn();

        // 形参标注冲突（WBS 6.8.2a / D54 ④）：实现头自带标注，而它与声明在同一
        // 形参位的值级类型不符 → E1011。旧行为是 parser 按位**覆盖**实现头的标注
        // （作者写的 String 直接丢弃）：实测 `f: (a: Int) -> Int = (a: String) => a`
        // check 绿、打印 1——声明与实现的分歧被静默择一。声明是权威源，冲突必须
        // 响亮；两者相容（精化剥除、const 替换后一致）时按既有口径保留标注形态。
        //
        // `value_params` 由绑定位按「值级签名末尾 N 位」对齐后传入（N = 实现
        // 形参数，见 check_fn_stmt 的 aligned_value_params），故这里按**前缀**
        // 一一对应：第 i 个实现对第 i 个值级位。
        if let Some(declared) = declared_value_params {
            for (i, param) in params.iter().enumerate().take(declared.len()) {
                let Some(own) = param.ty.as_ref() else {
                    continue;
                };
                let Some(declared_ty) = declared.get(i).and_then(|d| d.ty.clone()) else {
                    continue;
                };
                // 与下方绑定同款预处理：精化剥成基类型、const 参数按 const_subst
                // 替换——否则 `(n: N)` 这类合法写法会被误判成冲突。声明侧与作者标注
                // 走**同一份**替换/剥精化（两侧口径必须相同才能比较）。
                let own_ty = self
                    .mono_from_annotation(&own.clone())
                    .substitute(const_subst);
                let own_ty = self.strip_refined_value_type(own_ty);
                // 声明侧同样先剥**精化**：`IsPositive(N)` 与其基类型在值级是同一个
                // 类型（与标注路径同源，`strip_refined_value_type` 单点）。#523 回归：
                // parser 停止填参后，精化位才第一次走到「按声明取值」+ 结构比较这条路。
                let expected = self
                    .mono_from_annotation(&declared_ty)
                    .substitute(const_subst);
                let expected = self.strip_refined_value_type(expected);
                let expected = self.solver.resolve_type(&expected);

                let found = self.solver.resolve_type(&own_ty);
                // 判据 = **结构相等**，不是「求解器能统一」（D54 修复轮 F2 订正）：旧口径在
                // 克隆沙箱里 unify，把「具体标注 vs 未绑定类型变量」判为相容（变量绑成具体
                // 类型后随即丢弃），于是实现比声明更窄的约束被吞、编译期拒绝退化成运行期
                // 错误（实测 `pick: (T: Type) -> (x: T) -> T = (x: Int) => x + 1`：check 绿、
                // `pick(String)("hi")` 运行期 E6007）。结构比较不做任何绑定。
                if !self.annotation_matches(&expected, &found, type_param_vars) {
                    // 诊断里的「期望」要能读懂：声明侧是类型参数的未绑定变量时打印**参数名**
                    //（否则用户看到的是内部变量号 t38，看不出它指声明的 T）。
                    let expected_display = match &expected {
                        MonoType::TypeVar(v) => type_param_vars
                            .iter()
                            .find(|(_, ty)| {
                                matches!(self.solver.resolve_type(ty), MonoType::TypeVar(w) if w == *v)
                            })
                            .map(|(n, _)| n.clone())
                            .unwrap_or_else(|| format!("{expected}")),
                        _ => format!("{expected}"),
                    };
                    return Err(Box::new(
                        ErrorCodeDefinition::parameter_type_mismatch(
                            &expected_display,
                            &format!("{found}"),
                        )
                        .at(param.span)
                        .build(),
                    ));
                }
            }
        }

        // 添加参数到函数作用域。`declared_value_params` 按位置对应实现形参：声明是
        // 权威源，实现头的名字只决定体内用哪个名字引用第 i 个值（WBS 6.8.2a / D54 ①）。
        //
        // 旧口径要求「个数恰好相等」才按位取值，而 #295 会把签名里未出现于实现头的
        // 形参追加到参数表尾部 ⇒ 个数恒不等，按位取值整段失效、形参退回 fresh var：
        // 实测 `f: (a: Int) -> Int = (b) => b + "s"` 的 b 是 fresh var，`b + "s"`
        // 顺利 unify 成 String，check 绿、运行期 E6007。改名不该改变判据——按位对齐
        // 与名字无关，越界位（尾部追加的 curry 外层值参数）本就不在值级签名里。
        //
        // 只补空洞：参数自带标注时保留标注形态（TypeRef 名字是 IR 单态化按声明名
        // 改写的链路，替换成匿名 TypeVar 会断链——monomorphization.yx 嵌套泛型调用
        // 回归实证）；缺标注时取**声明标注原文**（parser 不再往实现头填声明类型之后，
        // 这是「实现头缺标注」的唯一来源；形态与旧口径逐字一致）。
        // 单值钉住（RFC-011 §4.1）：形参的**声明类型**就是本帧某个编译期值参数
        // （`k: N`）时，它的值在编译期已知——标记随**该绑定**入链（`VarInfo::pinned`）。
        // 判据必须取**替换前**的类型：下行 `substitute(const_subst)` 会把 N 换成
        // 基类型 Int(64)，替换后就分不出「钉住」与「普通 Int 形参」了。
        // 标记挂在绑定上（不是按名旁表）：同名新绑定（match 臂、块内遮蔽）不继承。
        for (i, param) in params.iter().enumerate() {
            let param_ty =
                if let (None, Some(declared)) = (param.ty.as_ref(), declared_value_params) {
                    // 与「形参自带标注」同款预处理：声明在位的类型若是精化（证明函数）形态，
                    // 必须先剥成基类型（#523 回归实证：parser 停填后精化位才第一次走这条路径）。
                    match declared.get(i).and_then(|d| d.ty.clone()) {
                        Some(declared_ty) => {
                            self.strip_refined_value_type(self.mono_from_annotation(&declared_ty))
                        }
                        None => self.solver.new_var(),
                    }
                } else {
                    // RFC-027 §6.1：形参**自带标注**时走的是注解（保留 TypeRef 声明名，
                    // 单态化依赖它），但精化标注必须剥成基类型——否则 `b: NonNegative(b)`
                    // 在体内是名义类型 `NonNegative(b)`，当值用报 E1012/E1002。
                    // 只剥证明函数名与 `Terminates`，普通类型名不受影响。
                    param
                        .ty
                        .as_ref()
                        .map(|t| self.mono_from_annotation(&t.clone()))
                        .map(|t| self.strip_refined_value_type(t))
                        .unwrap_or_else(|| self.solver.new_var())
                };
            // 钉住身份 = **本帧哪一个编译期值参数**（binder 名），不只是 bool：
            // C3 的钉住消去要把 `k` 消解回 `N`（P3），故这里就落成 binder 名。
            let pin_binder = match &param_ty {
                MonoType::TypeRef(q) if const_subst.contains_key(q.bare()) => Some(q.clone()),
                _ => None,
            };
            let param_ty = param_ty.substitute(const_subst);
            if let Some(binder) = pin_binder {
                self.add_pinned_param(
                    param.name.clone(),
                    PolyType::mono(param_ty),
                    param.is_mut,
                    param.span,
                    binder.bare().to_string(),
                );
            } else {
                self.add_param(
                    param.name.clone(),
                    PolyType::mono(param_ty),
                    param.is_mut,
                    param.span,
                );
            }
        }

        // const 泛型参数（如 `gt: (t: Int) -> ...` 的 t）也进参数链：
        // 函数体引用编译期常量参数合法（RFC-011 §4.1），类型为底层类型。
        for (const_name, const_ty) in const_subst {
            if !params.iter().any(|p| &p.name == const_name) {
                self.add_param(
                    const_name.clone(),
                    PolyType::mono(const_ty.clone()),
                    false,
                    crate::util::span::Span::default(),
                );
            }
        }

        // 类型参数进参数链（与值级签名同一批新鲜变量）：体内值位置引用
        // `Result(T, E)` 的 T/E 由此解析为类型级值。IR 层变体构造擦除类型位，
        // 不产生运行时形态。登记为**编译期名**：嵌套函数体引用外层类型参数
        // 不构成对外层帧的取值，故不被捕获屏障遮挡（`add_type_param`）。
        for (tp_name, tp_ty) in type_param_vars {
            if !params.iter().any(|p| &p.name == tp_name) {
                self.add_type_param(
                    tp_name.clone(),
                    PolyType::mono(tp_ty.clone()),
                    crate::util::span::Span::default(),
                );
            }
        }

        // #295：函数体推断期间，外层函数的局部变量不可见（函数不捕获外层局部变量）。
        // 外层函数的**参数**同样在读值意义上不可见——由上面的捕获屏障实现（RFC-009
        // §2.3）；本函数参数与全局/模块级名照常可见。类型参数（编译期名）不受遮挡。
        // 例外：lambda **表达式**体（#254 创建点固化）不走本屏障，行为保持原样。

        // 6.9.4 P5 / T17(a)：函数体是 **Γ 证据边界**。体外（模块层 / 外层分支）的
        // 常量等式事实不得进入本函数体——本体的同名形参是**新的运行期绑定**，拿外层
        // 同名事实当编译期证据会把运行期值错当常量（unsound）。体内自产的事实
        // （守卫 / 裸 assert）落在新深度，只在本体内可见，出体即亡。
        let saved_gamma_barrier = self.gamma.as_mut().map(|gamma| gamma.enter_barrier());

        if self.collect_all_errors {
            // 收集模式：收集所有错误，不短路
            let mut first_err = None;
            self.clear_tail_ty();
            let expression_result =
                expression_body.map(|expression| self.check_expression_body(expression));
            for stmt in body_stmts {
                if let Err(e) = self.check_stmt(stmt) {
                    if first_err.is_none() {
                        first_err = Some(e.clone());
                    }
                    self.collect_error(*e);
                }
            }
            if let Some(Err(e)) = expression_result {
                if first_err.is_none() {
                    first_err = Some(e.clone());
                }
                self.collect_error(*e);
            }
            if let Err(e) = self.check_body_tail_type(
                body_stmts,
                expression_body,
                body_span,
                expected_ret.as_ref(),
            ) {
                if first_err.is_none() {
                    first_err = Some(e.clone());
                }
                self.collect_error(*e);
            }

            // 退出函数作用域前，保存所有变量（解决退出作用域后变量丢失的问题）
            for (name, poly) in self.scope.vars() {
                self.function_local_vars.insert(name, poly);
            }

            // 6.9.4 P5：退出函数体的 Γ 证据边界（与上方 enter_barrier 成对；
            // 两条退出路径都不能漏，否则体内事实泄漏成体外证据）
            if let (Some(gamma), Some(saved)) = (self.gamma.as_mut(), saved_gamma_barrier) {
                gamma.restore_barrier(saved);
            }

            // 退出函数作用域
            self.scope.exit_fn();
            self.scope.restore_capture_barrier(saved_param_barrier);
            self.is_top_level = was_top_level;
            self.loop_depth = saved_loop_depth;
            self.scope.set_const_binders(saved_const_binders.clone());
            self.scope.set_fn_context(prev_fn_context);

            match first_err {
                Some(e) => Err(e),
                None => Ok(()),
            }
        } else {
            // 短路模式：遇到第一个错误立即返回
            let mut err = None;
            self.clear_tail_ty();
            let expression_result =
                expression_body.map(|expression| self.check_expression_body(expression));
            for stmt in body_stmts {
                if let Err(e) = self.check_stmt(stmt) {
                    err = Some(e);
                    break;
                }
            }
            if let Some(Err(e)) = expression_result {
                err = Some(e);
            }
            if err.is_none() {
                if let Err(e) = self.check_body_tail_type(
                    body_stmts,
                    expression_body,
                    body_span,
                    expected_ret.as_ref(),
                ) {
                    err = Some(e);
                }
            }

            // 退出函数作用域前，保存所有变量（解决退出作用域后变量丢失的问题）
            for (name, poly) in self.scope.vars() {
                self.function_local_vars.insert(name, poly);
            }

            // 6.9.4 P5：退出函数体的 Γ 证据边界（与上方 enter_barrier 成对；
            // 两条退出路径都不能漏，否则体内事实泄漏成体外证据）
            if let (Some(gamma), Some(saved)) = (self.gamma.as_mut(), saved_gamma_barrier) {
                gamma.restore_barrier(saved);
            }

            // 退出函数作用域
            self.scope.exit_fn();
            self.scope.restore_capture_barrier(saved_param_barrier);
            self.is_top_level = was_top_level;
            self.loop_depth = saved_loop_depth;
            self.scope.set_const_binders(saved_const_binders.clone());
            self.scope.set_fn_context(prev_fn_context);

            match err {
                Some(e) => Err(e),
                None => Ok(()),
            }
        }
    }

    /// 检查函数体的**尾表达式**类型是否与声明的返回类型一致（RFC-010a 规则①）。
    ///
    /// 块的值 = 尾表达式的类型，**逐语句形态判定，不得早退**：
    ///
    /// - 空块 `{}`：值 `Void`
    /// - 末位为表达式 / `if`：walk 时记下的类型
    /// - 末位为其余语句（赋值、`for`、`use`、类型定义…）：值 `Void`
    /// - `return`：`Never`（爆炸原理放行）
    ///
    /// 早退曾让三条路径逃逸校验——RFC-010a「开放问题」第 5 条（#342）：`f: () -> Int = {}`（空块）、
    /// `f: () -> Int = { x = 5 }`（末位赋值）、`f: () -> Int = { for .. }`（末位 `for`）
    /// 均静默通过。RFC-010a 附录B「机制与保护分工」要求类型检查拦截此类不匹配，
    /// 故 `Void` 必须参与统一而非被跳过。
    ///
    /// `Never`（`return` 作尾表达式）按爆炸原理 `Never <: T` 一律放行。
    /// 块值类型（RFC-010a 规则①）——**单一口径**，尾校验与循环取块值共用。
    ///
    /// - 空块 `{}` → `Void`
    /// - 末位为表达式 / `if` → walk 时 `check_stmt` 记下的类型
    /// - 末位为 `return` → `Never`（爆炸原理放行）
    /// - 末位为其余语句（赋值、`for`、`use`、类型定义…）→ `Void`
    ///
    /// `None` = 该尾语句未经 walk（或为错误占位符），无可声明类型。
    ///
    /// 循环体也是 `{}` 块，故 `while` / `for` 的值同此规则（spec §2.9「所有 `{}`
    /// 块的值由尾表达式给出，无例外」）。
    fn body_value_ty(
        &self,
        body_stmts: &[Stmt],
        expression_body: Option<&Expr>,
    ) -> Option<MonoType> {
        use crate::ast::StmtKind;
        if expression_body.is_some() {
            return self.last_expr_stmt_ty.clone();
        }
        let Some(last) = body_stmts.last() else {
            return Some(MonoType::Void);
        };
        match &last.kind {
            StmtKind::Expr(_) | StmtKind::If { .. } => self.last_expr_stmt_ty.clone(),
            StmtKind::Return(_) => Some(MonoType::Never),
            StmtKind::Error(_) => None,
            _ => Some(MonoType::Void),
        }
    }

    /// 块形态适配入口；循环与尾校验共用 body_value_ty 的同一实现。
    fn block_value_ty(
        &self,
        body: &Block,
    ) -> Option<MonoType> {
        self.body_value_ty(&body.stmts, None)
    }

    fn check_body_tail_type(
        &mut self,
        body_stmts: &[Stmt],
        expression_body: Option<&Expr>,
        body_span: crate::util::span::Span,
        expected_ret: Option<&MonoType>,
    ) -> Result<(), Box<Diagnostic>> {
        let Some(expected) = expected_ret else {
            return Ok(());
        };
        // 未标注或标注为 Void 时无约束
        if *expected == MonoType::Void {
            return Ok(());
        }
        // 证明函数（`(x: Int) -> Type = x > 0`）：返回位是**元类型** Type，
        // 体是一个布尔谓词而不是 Type 值——尾表达式与返回位不同域，不适用尾校验。
        if matches!(expected, MonoType::MetaType { .. }) {
            return Ok(());
        }
        // 尾语句贡献的块值类型（单一口径见 `block_value_ty`）。
        //
        // 表达式语句与 `if` 的类型由 walk 时 `check_stmt` 顺手记下——
        // 不重走 `check_expr`（那会重复声明体内局部变量，E2002），
        // 也不事后重建（旧 `peek_expr_type` 只识字面量/变量，其余返回 None 便
        // 静默跳过，#354——`if` / `match` / 调用等全部逃逸）。
        let tail_ty: MonoType = match self.body_value_ty(body_stmts, expression_body) {
            Some(t) => t,
            // 未经 walk（被短路跳过）：无可校验的类型
            None => return Ok(()),
        };
        // `return` 作尾表达式：类型 Never，爆炸原理放行
        if tail_ty == MonoType::Never {
            return Ok(());
        }
        // 先推进推断再比较：`if` 等组合表达式的类型可能还是未解的约束变量
        let tail_ty = self.solver.resolve_type(&tail_ty);
        let expected = self.solver.resolve_type(expected);
        // 出口对照统一走 `exit_type_matches`（借用形 ↔ 值形对齐后判；与显式
        // `return` 的载荷对照同一份判据，见该方法的文档）。
        if !self.exit_type_matches(&tail_ty, &expected) {
            // #353：用 E1012（尾表达式与声明返回类型不符）而非 E1002，
            // 并把位置**指向注解**——真正该改的是注解，不是体的最后一行。
            //
            // 旧诊断用 E1002 指向表达式，作者看到「这个值有问题」；
            // 而值往往是完全正确的（如 `h: () -> Int = f` 中的 `f`）。
            //
            // 无尾表达式（空块 / 末位语句）时无表达式 span 可指，退到函数名。
            let at = self
                .tail_annotation_span
                .unwrap_or_else(|| body_stmts.last().map_or(body_span, |s| s.span));
            return Err(Box::new(
                ErrorCodeDefinition::return_type_mismatch(
                    &format!("{expected}"),
                    &format!("{tail_ty}"),
                )
                .at(at)
                .build(),
            ));
        }
        Ok(())
    }

    /// 出口对照：先原样 unify，失败再做**借用形 ↔ 值形**对齐（RFC-010a 规则①②）。
    ///
    /// 判据顺序固定：
    /// 1. 原样 `unify`（成功即相容）；
    /// 2. 失败时按 [`MonoType::borrow_value_forms_match`] 判**形态**——只对**泛型位**
    ///    剥借用（`&T` 与 `T` 同形态），具体类型上的借用（`&Int` 与 `Int`）不算同形。
    ///
    /// 触发形态（合法程序）：`pick: (T: Type) -> (x: &T) -> T = (x) => x`。
    /// 体的返回值类型是 `&t`、声明的返回位是 `t`：直接 `unify(&t, t)` 会把 `t`
    /// 绑成 `&t`（occurs check 穿透借用位后改为报错）。
    ///
    /// **不是**「剥后还能统一」——那会把 `pick: (T: Type) -> (x: &T) -> Int = (x) => x`
    /// 这类真实不符也放行（`t` 被绑成 `Int`）。也不是「无条件剥借用」（见该判据的文档）。
    ///
    /// 因果链订正（WBS 6.8.3 验证轮实测）：6.8.3 之前这条对齐是**止崩的必需品**——
    /// 那时函数体形参的类型取自值级签名的替换结果，`&T` 与 `T` 都还是求解器变量，
    /// `unify(&t, t)` 会建立自指绑定 `t ↦ &t`，随后 `expand_type` 无限自递归爆栈；
    /// 只补 `contains_var` 的 `Ref` 臂（病灶 A）虽止崩但会把合法程序判成 E1012，
    /// 故当时记的是「A+B 必须同批」。6.8.3 把体内绑定改成取**声明标注原文**
    ///（`TypeRef("T")` 名义类型）之后，出口 unify 直接成功、走不到 bind ⇒ 自指绑定
    /// 与 `expand_type` 自递归都不可达（验证轮实测：关掉本对齐后 2950 条用例全过、
    /// 57 格借用矩阵零差异）。因此：**A 仍有承重**（`contains_var` / `contains_type_vars`
    /// 各有一条单元判据），**B 是防御性对齐**——它保住「借用形与值形同形态」这条语义
    ///（`&T` 与 `T` 在值位是同一个值），并拦住具体类型上的形态不符；承重判据在单元级
    ///（`types::tests::mono` 的真值表），端到端区分不了这一层。
    fn exit_type_matches(
        &mut self,
        found: &MonoType,
        expected: &MonoType,
    ) -> bool {
        if decide(
            &mut self.solver,
            found,
            expected,
            None,
            &self.type_defs,
            Some(&self.dep_env),
        )
        .is_ok()
        {
            return true;
        }
        // 判定前先解析到当前形态：`unify` 可能已部分绑定，形态判据看的是解析后的样子。
        let (found, expected) = (
            self.solver.resolve_type(found),
            self.solver.resolve_type(expected),
        );
        MonoType::borrow_value_forms_match(&found, &expected)
    }
    /// 清空尾表达式类型记录（进入新函数体前调用）。
    fn clear_tail_ty(&mut self) {
        self.last_expr_stmt_ty = None;
    }

    /// 检查 **return 值**与最近函数边界的值级返回位是否一致（RFC-010a 规则②）。
    ///
    /// [`Self::check_body_tail_type`] 只看块尾**语句形态**：末位是 `return` 时
    /// 块值是 `Never`（爆炸原理放行），载荷类型从不参与统一。而 lambda 尾
    /// 表达式糖（`=> expr` 解析成 `return expr`，parser/pratt/led.rs）使括号
    /// 返回声明的体末位恰是 `Return(Lambda)`——载荷类型不在此处统一就会
    /// 静默顶替声明的返回位（issue #501 形态 gb2：
    /// `g: () -> ((x: Int) -> Int) = () => () => inc` 的 `g()(1)` 运行期返回
    /// 0 参函数对象而非 `inc(1)`）。
    ///
    /// 豁免口径与 [`Self::check_body_tail_type`] 一致：
    /// - 无期望（未标注 / lambda 无调用点期望）→ 无约束；
    /// - `Void` 返回位（过程性 return）；
    /// - 元类型返回位（证明函数，体是谓词不是 Type 值）；
    /// - `Never` 载荷（solver 爆炸原理 `unify(Never, _)` 恒放行，solver.rs）。
    ///
    /// 位置：与 [`Self::check_body_tail_type`] 同款 #353 口径——优先指向声明
    /// 语句的注解（真正该改的是注解，不是体里那个值），无注解 span 时退到
    /// return 语句（lambda 体路径，`tail_annotation_span` 属最近声明）。
    fn check_return_value_type(
        &mut self,
        found: &MonoType,
        stmt_span: crate::util::span::Span,
    ) -> Result<(), Box<Diagnostic>> {
        let Some(expected) = self.expected_return_type.clone() else {
            return Ok(());
        };
        if expected == MonoType::Void || matches!(expected, MonoType::MetaType { .. }) {
            return Ok(());
        }
        // 先推进推断再比较：载荷若是组合表达式，类型可能还是未解的约束变量
        let found = self.solver.resolve_type(found);
        let expected = self.solver.resolve_type(&expected);
        // 与块尾表达式对照同一份判据（`exit_type_matches`）：借用形与值形在
        // 值位是同一个值，先对齐再判。
        if !self.exit_type_matches(&found, &expected) {
            let at = self.tail_annotation_span.unwrap_or(stmt_span);
            return Err(Box::new(
                ErrorCodeDefinition::return_type_mismatch(
                    &format!("{expected}"),
                    &format!("{found}"),
                )
                .at(at)
                .build(),
            ));
        }
        Ok(())
    }

    /// 检查语句
    pub fn check_stmt(
        &mut self,
        stmt: &Stmt,
    ) -> Result<(), Box<Diagnostic>> {
        // #324：挂当前节点 span，walk 内诊断构造自动获得位置
        let _current_span = crate::util::diagnostic::push_current_span(stmt.span);
        // 账本键：当前语句的 span（嵌套语句递归时逐层覆盖，#256）
        self.scope.set_current_stmt(stmt.span);
        match &stmt.kind {
            crate::ast::StmtKind::Expr(expr) => {
                // 记录本条表达式语句的类型——尾表达式校验要用（#354）。
                // 每次进体前由调用方清空，故末位语句写下的就是尾表达式的类型。
                let ty = self.check_expr(expr)?;
                self.last_expr_stmt_ty = Some(ty);
                Ok(())
            }
            crate::ast::StmtKind::Assign {
                target,
                type_annotation,
                value,
                is_mut,
                span: stmt_span,
                ..
            } => {
                use crate::ast::Expr;
                // 字段赋值（`s.n = v` / `s.data[i] = v`）不是变量声明/赋值：
                // 它不引入也不重赋值任何变量，spec §4.3「赋值优先」不适用。
                //
                // 此前把字段名当作变量名继续走下面的绑定判定：
                //   - 首次 `s.n = 1` 会把 `n` 注册成一个**幻影变量**；
                //   - 再次 `s.n = 2` 就命中「不可变变量重赋值」→ 误报 E2010。
                // 复现：函数内先 `s.n = 1`，再在 while 体内 `s.n = s.n + 1`。
                // 字段自身的可写性由所有权/借用层校验，此处直接返回。
                // 字段赋值（`s.n = v`）：接收者是**变量**时，不引入也不重赋值任何变量，
                // 直接返回（字段可写性由所有权层负责）。
                //
                // 但接收者是**已注册类型名**时（`Dog.fetch = ...`）是方法绑定/元绑定，
                // 必须继续走下面的注册路径——否则方法不会被登记，方法体里的
                // `self` 参数类型丢失，字段访问报 E1053。
                if let Expr::FieldAccess { expr: recv, .. } = target.as_ref() {
                    let recv_is_type = matches!(
                        recv.as_ref(),
                        Expr::Var(tn, _) if self.type_defs.contains_key(tn.as_str())
                    );
                    if !recv_is_type {
                        // 6.9.5-B.1c / 5A：witness-bearing 记录整体不可变——字段赋值
                        // 拒绝。接收者只做无副作用查表（变量）；拿不到静态类型时不
                        // 误报（嵌套接收者留 B.2 探针）。
                        if let Expr::Var(recv_name, _) = recv.as_ref() {
                            if let Some(poly) = self.get_var(recv_name) {
                                if crate::frontend::core::sema::inference::mono_type_is_witness_bearing(
                                    &poly.body,
                                    &self.type_defs,
                                    Some(&self.type_identity_index),
                                ) {
                                    return Err(Box::new(
                                        ErrorCodeDefinition::witness_record_immutable(&format!(
                                            "{}",
                                            poly.body
                                        ))
                                        .at(*stmt_span)
                                        .build(),
                                    ));
                                }
                            }
                        }
                        if let Some(v) = value.as_deref() {
                            self.check_expr(v)?;
                        }
                        return Ok(());
                    }
                }
                // 索引赋值（`a[i] = v`）同理：不引入变量。
                if let Expr::Index {
                    expr: base, index, ..
                } = target.as_ref()
                {
                    // 容器与索引表达式都要检查（类型正确性 + 借用）
                    let _ = self.check_expr(base);
                    let _ = self.check_expr(index);
                    if let Some(v) = value.as_deref() {
                        self.check_expr(v)?;
                    }
                    return Ok(());
                }
                let (name, name_span, type_name) = match target.as_ref() {
                    Expr::Var(n, s) => (n.clone(), Some(*s), None),
                    Expr::FieldAccess {
                        expr, field, span, ..
                    } => {
                        if let Expr::Var(tn, _) = expr.as_ref() {
                            (field.clone(), Some(*span), Some(tn.clone()))
                        } else {
                            (field.clone(), Some(*span), None)
                        }
                    }
                    _ => return Ok(()),
                };
                // RFC-010 类型定义绑定（`Db = unsafe { Db: Type = {...}; Db }`）
                // 是元绑定：编译期构造类型，不引入运行时变量。
                // `Type.method = ...` 是**方法绑定**（左值是类型限定名），
                // 不是变量声明/赋值——spec §4.3 不适用。
                let is_method_binding = type_name
                    .as_ref()
                    .is_some_and(|tn| self.type_defs.contains_key(tn.as_str()))
                    // RFC-010 类型定义绑定（`Db = unsafe { Db: Type = {...}; Db }`）
                    // 也是元绑定：编译期构造类型，不引入运行时变量。
                    || Expr::is_type_def_binding(value.as_deref());
                // 绑定名的声明 span（#433/D55）：定义事件与引用 resolves_to 的落点。
                // Var 左值用名字自身 span；字段/方法绑定用语句 span（声明行）。
                let def_span = name_span.unwrap_or(*stmt_span);
                // 签名形参的唯一来源：注解里的 Type::Fn 链（6.5.2：不再有并行形参表）
                let signature = type_annotation
                    .as_ref()
                    .map(crate::ast::Type::fn_params_flat)
                    .unwrap_or_default();
                // 从 value 提取 Lambda params/body。
                // RFC-010a 附录D：`name = { ... }` 无注解时按内容推断（块值是尾表达式）；
                // 非 Fn 注解→块值（交给 check_var_stmt 按普通变量审）。
                // RFC-010 §3（具名函数本质是 lambda 语法糖）：Fn 注解 +
                // 表达式体（`sum: (T: Add) -> (a: T, b: T) -> T = a + b`）
                // 合成值级 lambda，与 lambda 体走同一条 check_fn_stmt 路径——
                // 否则注册形态停留在完整柯里注解（arity 含类型位），调用点
                // arity 全错，且定义体的约束延迟派发无从发生。
                // 仅表达式体走此路：lambda 体已被上方臂提取
                if type_annotation
                    .as_ref()
                    .is_some_and(|t| matches!(t, crate::ast::Type::Fn { .. }))
                    && value
                        .as_deref()
                        .is_some_and(|v| !matches!(v, Expr::Lambda { .. }))
                {
                    let value_params: Vec<Param> = signature
                        .iter()
                        .filter(|p| match &p.ty {
                            Some(crate::ast::Type::MetaType { .. }) => false,
                            Some(crate::ast::Type::Name { name: n, .. }) => {
                                !(self.trait_table.has_trait(n)
                                    || crate::frontend::core::sema::operator_interfaces::spec(n)
                                        .is_some())
                            }
                            _ => true,
                        })
                        .cloned()
                        .collect();
                    return self.check_fn_stmt(
                        &name,
                        type_annotation.as_ref(),
                        &value_params,
                        &[],
                        value.as_deref(),
                        *stmt_span,
                        def_span,
                    );
                }

                let (params, body_stmts) = match value {
                    Some(v) => {
                        if let Expr::Lambda { params, body, .. } = v.as_ref() {
                            (params.clone(), body.stmts.clone())
                        } else if let Expr::Block(block) = v.as_ref() {
                            if crate::ast::Expr::block_binding_is_function(
                                type_annotation.as_ref(),
                                Some(v.as_ref()),
                            ) {
                                (Vec::new(), block.stmts.clone())
                            } else {
                                return self.check_var_stmt(
                                    &name,
                                    type_annotation.as_ref(),
                                    &[],
                                    Some(v.as_ref()),
                                    *is_mut,
                                    *stmt_span,
                                    def_span,
                                    is_method_binding,
                                );
                            }
                        } else {
                            return self.check_var_stmt(
                                &name,
                                type_annotation.as_ref(),
                                &[],
                                Some(v.as_ref()),
                                *is_mut,
                                *stmt_span,
                                def_span,
                                is_method_binding,
                            );
                        }
                    }
                    None => {
                        return self.check_var_stmt(
                            &name,
                            type_annotation.as_ref(),
                            &[],
                            None,
                            *is_mut,
                            *stmt_span,
                            def_span,
                            is_method_binding,
                        );
                    }
                };
                let result = self.check_fn_stmt(
                    &name,
                    type_annotation.as_ref(),
                    &params,
                    &body_stmts,
                    None,
                    *stmt_span,
                    def_span,
                );
                result
            }
            crate::ast::StmtKind::For {
                var,
                var_mut,
                iterable,
                body,
                ..
            } => self.check_for_stmt(var, *var_mut, iterable, body, stmt.span),
            crate::ast::StmtKind::If {
                condition,
                then_branch,
                else_if_branches,
                else_branch,
                span,
            } => {
                let else_if_refs: Vec<(&Expr, &Block)> = else_if_branches
                    .iter()
                    .map(|(e, b)| (e.as_ref(), b.as_ref()))
                    .collect();
                self.check_if_stmt(
                    condition,
                    then_branch,
                    &else_if_refs,
                    else_branch.as_deref(),
                    *span,
                )
                // check_if_stmt 已把 `if` 表达式的类型写入 last_expr_stmt_ty
            }
            crate::ast::StmtKind::Use {
                path,
                path_span,
                path_parts,
                items,
                alias,
                item_aliases,
                ..
            } => match self.process_use_stmt(
                path,
                *path_span,
                path_parts,
                items,
                alias,
                item_aliases,
            ) {
                Ok(()) => Ok(()),
                // #F2：模块/导出未命中不再静默——收集模式下累积，否则短路返回
                Err(err) => {
                    if self.collect_all_errors {
                        self.collect_error(*err);
                        Ok(())
                    } else {
                        Err(err)
                    }
                }
            },
            // 元组解构赋值
            crate::ast::StmtKind::DestructureAssign { names, rhs, span } => {
                let rhs_ty = self.check_expr(rhs)?;
                let resolved_ty = self.solver.resolve_type(&rhs_ty);
                match &resolved_ty {
                    MonoType::Generic { name, args } if name == "Tuple" => {
                        let elem_types = args;
                        if elem_types.len() != names.len() {
                            return Err(Box::new(
                                ErrorCodeDefinition::type_mismatch(
                                    &format!("Tuple({})", names.len()),
                                    &format!("Tuple({})", elem_types.len()),
                                )
                                .at(*span)
                                .build(),
                            ));
                        }
                        for (name, elem_ty) in names.iter().zip(elem_types.iter()) {
                            self.scope.add_var(
                                name.name.clone(),
                                PolyType::mono(elem_ty.clone()),
                                false,
                                name.span,
                            );
                        }
                        Ok(())
                    }
                    _ => {
                        // RHS 不是元组类型，为每个名称创建新类型变量
                        for name in names {
                            let ty = self.solver.new_var();
                            self.scope.add_var(
                                name.name.clone(),
                                PolyType::mono(ty),
                                false,
                                name.span,
                            );
                        }
                        Ok(())
                    }
                }
            }
            // 错误恢复占位符：报告错误但不 panic
            crate::ast::StmtKind::Error(span) => Err(Box::new(
                ErrorCodeDefinition::invalid_syntax("缺失语句")
                    .at(*span)
                    .build(),
            )),
            // #295：Return 语句此前落 _ => Ok(()) 静默跳过——lambda 体 `x + n` 的自由
            // 变量从未被检查（ir_gen 才报 E3006 / 错绑）。此处检查返回表达式。
            // RFC-010a 规则② 边界条件：`return` 退出最近的函数边界，顶层是
            // 模块初始化层、没有函数边界——编译期拒绝（E1109），不再运行期
            // 静默终止初始化、跳过后续顶层语句。
            crate::ast::StmtKind::Return(Some(expr)) => {
                if self.is_top_level {
                    return Err(Box::new(
                        ErrorCodeDefinition::return_outside_function()
                            .at(stmt.span)
                            .build(),
                    ));
                }
                let found = self.check_expr(expr)?;
                // RFC-010a 规则②：return 值与最近函数边界的值级返回位统一
                //（issue #501 形态 gb2——lambda 尾表达式糖使体末位是
                // `Return(Lambda)`，尾校验按 Never 放行，载荷类型若不在此处
                // 统一就会静默顶替声明的返回位）。
                self.check_return_value_type(&found, stmt.span)
            }
            crate::ast::StmtKind::Return(None) => {
                if self.is_top_level {
                    return Err(Box::new(
                        ErrorCodeDefinition::return_outside_function()
                            .at(stmt.span)
                            .build(),
                    ));
                }
                Ok(())
            }
            // 类型定义是模块级概念（checker.rs pass1 只扫 module.items 注册）——
            // 模块级出现合法（pass1 已注册，此处无事可做）；函数体内出现此前
            // 落 `_ => Ok(())` 静默跳过（#295），留下误导性「Unknown variable」错误。
            crate::ast::StmtKind::TypeDefinition {
                name, definition, ..
            } => {
                // RFC-010：`unsafe {}` 内允许类型定义（不透明类型封装）。
                // 故除模块级外，unsafe 块内也放行。
                if self.scope.at_module_level() || self.unsafe_depth > 0 {
                    // 字段默认值表达式检查：此前完全未检查，未绑定变量会漏到
                    // IR 生成变成 E3006 内部错误（#297 探索发现）。典型误用：
                    // 体内写方法 `get_x: (self: &T) -> R = { self.x }`——该形式被
                    // parser 解析为带默认值的字段，默认值在构造点求值，self 不在作用域。
                    // 方法应在顶层定义（`T.name: ... = ...`）或用 [positions] 绑定语法。
                    match definition {
                        crate::ast::Type::Struct { body } => {
                            for item in body {
                                if let crate::ast::TypeBodyItem::Field(f) = item {
                                    if let Some(default) = &f.default {
                                        self.check_expr(default)?;
                                    }
                                }
                            }
                        }
                        crate::ast::Type::NamedStruct { fields, .. } => {
                            for f in fields {
                                if let Some(default) = &f.default {
                                    self.check_expr(default)?;
                                }
                            }
                        }
                        _ => {}
                    }
                    Ok(())
                } else {
                    Err(Box::new(
                        ErrorCodeDefinition::type_def_only_at_module_level(name)
                            .at(stmt.span)
                            .build(),
                    ))
                }
            } // 全部变体已显式处理：无兜底（新 StmtKind 变体将编译期报非穷尽 match）
        }
    }

    /// 值级返回位的**精化应用**剥除：取基类型（RFC-027 §6 / #377 A 同源）。
    ///
    /// 精化是编译期约束，不是运行时类型——`f: (p: Int) -> IsPositive(5)` 的
    /// 值级返回类型就是 `Int`。
    ///
    /// 为何用 `proof_fn_bases` 而非 `Refined`：本函数拿到的是
    /// `self.mono_from_annotation(&ast::Type)` 的**原始**产物（`Generic{IsPositive,[5]}`），
    /// 尚未经 `resolve_type_annotation` 正格化，故看不到 `Refined`。
    /// `proof_fn_bases` 正是「返回 Type 的函数名 → 其基类型」表，与
    /// `resolve_type_annotation` 的证明函数路径同源。
    ///
    /// 注意：精化**只在变量绑定位被处理过**（statements.rs 入 scope 处）；
    /// 返回位此前从未被处理，故「返回位写精化」从未可用。
    fn strip_refined_value_type(
        &mut self,
        ty: MonoType,
    ) -> MonoType {
        strip_refined_with_proof_fns(ty, &self.proof_fn_bases, &mut self.solver)
    }

    /// 检查函数语句
    #[allow(clippy::too_many_arguments)]
    fn check_fn_stmt(
        &mut self,
        name: &str,
        type_annotation: Option<&crate::ast::Type>,
        params: &[Param],
        body_stmts: &[Stmt],
        expression_body: Option<&Expr>,
        _span: crate::util::span::Span,
        name_span: crate::util::span::Span,
    ) -> Result<(), Box<Diagnostic>> {
        // 签名形参的唯一来源：注解里的 Type::Fn 链（6.5.2：不再有并行形参表）
        let signature = type_annotation
            .map(crate::ast::Type::fn_params_flat)
            .unwrap_or_default();
        // #353：记录绑定语句的位置，供尾表达式不符时指向它（而非体的末行）。
        // 真正该改的是注解所在的声明，不是体里那个（可能完全正确的）值。
        self.tail_annotation_span = Some(_span);
        // RFC-011b：收集约束形参（`T: Add` 的标注名为接口名）——定义体内
        // 运算符延迟派发的依据
        {
            let constraints: Vec<(String, String)> = signature
                .iter()
                .filter_map(|p| match &p.ty {
                    Some(crate::ast::Type::Name { name: n, .. })
                        if self.trait_table.has_trait(n)
                            || crate::frontend::core::sema::operator_interfaces::spec(n)
                                .is_some() =>
                    {
                        Some((p.name.clone(), n.clone()))
                    }
                    _ => None,
                })
                .collect();
            self.current_fn_param_constraints = if constraints.is_empty() {
                None
            } else {
                Some(constraints.into_iter().collect())
            };
        }
        let generic_params = classify_generic_params(
            &signature,
            &|name| {
                self.trait_table.has_trait(name)
                    || crate::frontend::core::sema::operator_interfaces::spec(name).is_some()
            },
            // const 参数可接受的类型名：唯一权威在 L3 的探针（WBS 6.6.9）
            &crate::frontend::core::sema::probe::SemanticProbe,
        );

        // 检查是否与结构体重名
        if let Some(existing) = self.scope.get_var(name) {
            if let MonoType::Struct(_) = &existing.body {
                return Err(Box::new(
                    ErrorCodeDefinition::duplicate_definition(name)
                        .at(_span)
                        .build(),
                ));
            }
        }

        // 记录本函数的声明序类型参数名（调用点做类型参数替换时要用）。
        // 只登记非空的情况，避免污染普通函数。
        // #511：收名与登记口同规——Type 参数全收；Const 候选按用途精筛
        // （`const_binders` 即 `resolve_const_candidates` 的命中者）收，
        // 落空候选（值参数段的 `(n: Int)`）不得混入。块体在下方
        // `resolved`/`const_binders` 就绪后执行。
        let type_generic_params: Vec<_> = generic_params
            .iter()
            .filter(|p| matches!(p.kind, crate::ast::GenericParamKind::Type))
            .collect();

        // === 函数 const 泛型判定（量词事实） ===
        // 判定不在这里发生：唯一分类器由唯一解析源 `ast::resolve_param_quantities`
        // 调用，结论写成 `Param::quantity == Some(Zero)`（D62 / issue #533）；
        // `const_binders` 只是该事实的投影。
        let resolved_params = {
            // RFC-027a：谓词应用的实参位是编译期表达式（值）而非类型引用
            //（`Terminates(b)` 的 `b`），不得计入 const 用途——见
            // `ast::name_used_as_type` 的 `is_predicate` 参数。
            // 判据单源（3.20.9 / #522 起来源换声明级）：读 `predicate_names`——
            // checker.rs 注入点从类型级命名空间（`probe::TypeLevelNamespace`）clone
            // 传入，与 A 面（`is_predicate_application`，判据即同一 namespace 查询）
            // 同一判据源 by construction。
            //
            // 命名空间问答注入本面的「已声明类型」集合（`type_names`，与下方
            // `ParamClassifier::is_type_name` 同一事实源，也与 checker 三面的
            // `is_declared_type_name` 同一集合）：候选名解析到已声明类型 ⇒
            // 与形参无关，候选落空（SPEC §7.1 第 1、2 条）。
            //
            // 「类型位置」= 声明的**全部 `Type` 子树**（SPEC type-system §7.1）：形参标注、
            // 返回类型、内层 `Fn` 的形参类型都是同一棵树的子树。只扫「返回位 + 返回位
            // 内层 Fn 的形参标注」会**漏掉本层形参自己的标注** ⇒ `f: (N: Int, M: N) -> Int`
            // 里 `M: N` 的 `N` 从未计入用途 ⇒ `const_binders` 为空 ⇒ `M` 的标注停在裸名
            // `N`（实测 E1012「expected int64, found N」）。`Fn` 臂本就递归形参与返回位，
            // 故整棵树一次收口，不按位置分情况。
            let cls = crate::ast::ParamClassifier {
                is_const_param_type: &|n| {
                    crate::frontend::core::sema::probe::is_const_param_type_name(n)
                },
                is_type_name: &|n| self.type_names.contains(n),
                is_predicate: &|n| self.predicate_names.contains(n),
            };
            let type_positions: Vec<&crate::ast::Type> = type_annotation.iter().copied().collect();
            crate::ast::resolve_param_quantities(&signature, &type_positions, &cls)
        };

        let resolved = crate::frontend::core::sema::const_param::resolve_const_candidates(
            &generic_params,
            &resolved_params,
            type_generic_params.len(),
        );
        let const_binders: Vec<crate::frontend::core::types::const_data::ConstVarDef> =
            resolved.const_binders;

        // #511：声明序类型参数名填表（Type 全收 + 用途命中的 const 参数）。
        // 按声明序合排：`generic_params` 就是签名声明序，filter 保序即可。
        {
            let const_names: std::collections::HashSet<&str> =
                const_binders.iter().map(|c| c.name.as_str()).collect();
            let names: Vec<String> = generic_params
                .iter()
                .filter(|p| {
                    matches!(p.kind, crate::ast::GenericParamKind::Type)
                        || (matches!(p.kind, crate::ast::GenericParamKind::Const { .. })
                            && const_names.contains(p.name.as_str()))
                })
                .map(|p| p.name.clone())
                .collect();
            if !names.is_empty() {
                self.generic_fn_type_params.insert(name.to_string(), names);
            }
        }

        // 声明驱动的形参对照（WBS 6.8.2a / D54 ①④）：实现写的每一位形参都必须有
        // 声明的运行期形参位与之对应。声明侧位数 = 签名里不占编译期位的形参总数
        //（类型泛型位与用途分析命中的 const 泛型位不占运行期槽；**柯里外层位占**——
        // `gt: (t: Int) -> (x: Int) -> Bool = (x) => x > t` 的 t 在体内是可引用的
        // 运行期值，见下方的 #295 补参）。
        //
        // **口径订正（WBS 6.8.3 实测）**：曾按「实现头所绑那一层」的位数（最内层组）
        // 对照，意图让柯里与平铺同码——但柯里声明的实现头**本就该列出全部柯里值位**：
        // `add3: (a: Int) -> (b: Int) -> (c: Int) -> Int = (a, b, c) => a + b + c` 是
        // 既有可运行写法（tests/integration/curry_codegen.rs 与 curry_execution.rs 各
        // 有一条判据），按层对照会把它判成 E1112。故按**拍平**的运行期值位对照
        //（`runtime_value_params`）：它回答的正是「调用要按序给几个值」，与 E1112 的
        // 文案（declares N parameters）同义。
        //
        // 另记（既有缺口，本批不修）：**柯里声明配多形参实现头的绑定本身不通**——形参多于
        // 所绑那一层时，那几位的类型取不到声明来源。实测：
        // `(A: Int) -> (B: String) -> String = (x, y) => y` 报 E3006（变量在 IR 阶段未解析）、
        // `= (x, y) => y.len()` 报 E1053（对未解析类型变量取字段）、`= (x, y) => x` 报 E1012。
        // 故「`(x, y) => 1` 不报 E1112」不等于绑定成功：该格函数体不引用形参，仅因不暴露才
        // 静默通过；`add3` 三层同型也只是 unify 成立。E1112 维持拍平口径的理由是
        // 「元数 = 调用要按序给几个值」，与绑定是否接通无关。
        // 登记见任务 6.8.3 的提交信息
        // §八「残留」第 1 条。
        //
        // 多出的位没有值可绑：旧行为静默接受，实测 `f: () -> Int = (a: Int) => a`
        // check 绿、运行期 f() 拿到 void（`f() + 1` 到运行期才报 E6007）。
        // 反向（实现少于声明）不在此报：缺席的位由下方 #295 用声明名补齐，函数照常
        // 按声明的元数调用——那是「实现不给某个位起名」，不是「多出一个位」。
        //
        // 位置取**最早可判定点**（注册/环境变更之前）：此处报错不得留下
        // expected_return_type / result_err_stack 的半更新状态。
        if matches!(type_annotation, Some(crate::ast::Type::Fn { .. })) {
            // 运行期值位个数取**权威切法**（与 parser / ir_gen 同一 helper），
            // 不再各自用「签名剔除类型名 / const 名」另算一份。
            // **实现头绑定序列**（形参 − 类型参数 − 编译期值参数，SPEC §7.1）：调用点
            // 实参序列另算（编译期值参数仍占实参位，RFC-011 §4.1 的 factorial 例即如此）。
            let cls = crate::ast::ParamClassifier {
                is_const_param_type: &|n| {
                    crate::frontend::core::sema::probe::is_const_param_type_name(n)
                },
                is_type_name: &|n| self.type_names.contains(n),
                is_predicate: &|n| self.predicate_names.contains(n),
            };
            let declared_value_slots = type_annotation
                .map(|t| t.runtime_value_params_cls(&cls).len())
                .unwrap_or(0);
            if params.len() > declared_value_slots {
                return Err(Box::new(
                    ErrorCodeDefinition::implementation_param_count_mismatch(
                        name,
                        declared_value_slots,
                        params.len(),
                    )
                    .at(params[declared_value_slots].span)
                    .build(),
                ));
            }
        }

        // 将函数自身注册到变量环境中。
        //
        // 两个产物，别混：
        // - **注册形态**（registered，进 scope 给调用点）：类型泛型嵌套剥掉
        //   类型层（调用点由类型推断填充，RFC-011）；const 柯里化与闭包包装
        //   保持柯里形态（`f: (N: Int) -> (n: N) -> Int` 的 `f(42)(5)` 是两次
        //   应用）。
        // - **值级形态**（value_sig，给函数体）：函数体到底是哪层函数——
        //   闭包包装形态（parser 对 `-> ((b: Int) -> R) = (b) => ...` 且首组
        //   含值参数时包成「外层返回内层 lambda」）的体是**外层**函数；
        //   其余（curried 泛型、普通函数）的体是**最内层**值函数。
        //
        // 类型参数名 → 新鲜类型变量（与签名同一批变量）：函数体值位置引用
        // 类型参数（如 `Result(T, E).err(e)` 的 T/E）以此为解析依据。
        let mut value_sig: Option<(Vec<MonoType>, MonoType)> = None;
        let mut type_param_vars: std::collections::HashMap<String, MonoType> =
            std::collections::HashMap::new();
        if let Some(type_ann) = type_annotation {
            if let crate::ast::Type::Fn {
                params: param_types,
                return_type,
            } = type_ann
            {
                // RFC-027 §6.1：形参上的精化标注同样是**透明**的——`b` 的值就是
                // 它的基类型。此前这里用裸 `MonoType::from`，精化形参停在名义形态
                // `NonNegative(b)`，于是 1) 体内 `b` 当值用报 E1012/E1002，
                // 2) 任何调用方传入基类型都报 E1002（**连 `f(5)` 都被拒**，
                // 不是谓词校验，是个坏类型）。故与返回位同规剥除。
                let funnel_params: Vec<MonoType> = param_types
                    .iter()
                    .filter_map(|p| p.ty.as_ref())
                    .map(|t| self.mono_from_annotation(t))
                    .collect();
                let fn_param_types: Vec<MonoType> = funnel_params
                    .into_iter()
                    .map(|t| self.strip_refined_value_type(t))
                    .collect();
                let fn_return_type = self.mono_from_annotation(&return_type.clone());
                // RFC-027：值级返回位的精化剥除（`IsPositive(5)` → `Int`；
                // `Terminates(b)` → 新鲜变量）。不剥则 `Refined` 直接参与 return
                // 统一 → E1002。精化是编译期约束，不是运行时类型。
                let fn_return_type = self.strip_refined_value_type(fn_return_type);

                // RFC-004 括号语义：返回位注解是 `(T)` / `(r: P)` ⇔ 柯里链条
                // 终止——声明的形态是「本函数返回一个 `T` 类型的**值**」。值级
                // 分解时 `value_ret` 必须保持内层 Fn **整体**，不得被下方 while
                // 剥层吸收为参数组（issue #501 形态 A：否则 expected 被剥到
                // 最内层标量）。与 parser 的 paren_return 包装判定同源
                //（`Type::is_paren_complete`）。
                let paren_return_ann = return_type.is_paren_complete();

                // 闭包包装形态（体是外层函数本体）的三种 parser 标记：
                //
                // - `Expr(Lambda)`：parser paren_return 包装合成「外层 lambda 体
                //   = [作者 lambda]」（parser/statements/declarations.rs，#501
                //   形态 C / 语料 03-semantics/paren_return_fn.yx 的 mk）；
                // - `Return(Some(Lambda))`：裸 Fn 链柯里的 RHS 外层 lambda 体是
                //   单表达式（嵌套 lambda），parser 箭头糖把单表达式体糖成
                //   `return` 语句（parser/pratt/led.rs；#501 形态 add——
                //   integration test_curried_fn_assign_and_call，形态 gb2 的
                //   判据测试 paren_return_decomposition）；
                // - `Expr(Return(Some(Lambda)))`：作者在块体里**手写** return
                //   语句且载荷是 lambda——`parse_return_stmt`（parser/statements/
                //   control_flow.rs）的表示是 `StmtKind::Expr` 包 `Expr::Return`，
                //   与箭头糖的 `StmtKind::Return` 是两种并存表示。类型泛型 +
                //   括号返回声明（`(T: Type) -> ((v: T) -> Box(T))`）下，漏认
                //   该形态会落进下方类型泛型注册分支剥一层，expected 被剥到
                //   最内层标量，E1012 假拒绝（issue #546）。
                //
                // 三者同轴：体是外层函数本体（吃外层参数、产出内层函数值），
                // 不是最内层值函数——RFC-004 括号语义 + RFC-010 §3 的统一推论，
                // value_sig 必须取外层整体，不得被下方 while 剥层吸收（剥层把
                // expected_return_type 剥到最内层标量，与体的 return 载荷
                //（内层 Fn）错配成 E1012，#501 形态 A 同一轴）。
                let wrapped_closure = body_stmts.len() == 1
                    && match &body_stmts[0].kind {
                        crate::ast::StmtKind::Expr(e) => match e.as_ref() {
                            crate::ast::Expr::Lambda { .. } => true,
                            // 作者手写 return 的载荷 lambda（issue #546）
                            crate::ast::Expr::Return(Some(payload), _) => {
                                matches!(payload.as_ref(), crate::ast::Expr::Lambda { .. })
                            }
                            _ => false,
                        },
                        crate::ast::StmtKind::Return(Some(e)) => {
                            matches!(e.as_ref(), crate::ast::Expr::Lambda { .. })
                        }
                        _ => false,
                    };

                let mut subst = std::collections::HashMap::new();
                for gp in &type_generic_params {
                    let fresh_var = self.solver.new_var();
                    subst.insert(gp.name.clone(), fresh_var.clone());
                    type_param_vars.insert(gp.name.clone(), fresh_var);
                }
                // 6.8.7（A 路径，用户裁决 2026-11-05）：const binder **不进**注册签名的
                // 替换表——`(n: N)` 的 `TypeRef("N")` 保留为「可定点替换的记号」，
                // 由调用点的 `collect_const_arg_instantiation_request` 按
                // `Literal(42)` 定点替换（6.8.5 同一 helper）。此前在这里把 N 抹成
                // Int(64)，`n: N` 的单值约束因此从未被强制（实测 `f(42)(5)` 通过）。
                // 体内检查另有自己的 `const_subst`（见下方 check_fn_def_with_subst），
                // 不受本条影响。
                let substituted_ret = fn_return_type.clone().substitute(&subst);
                let substituted_params: Vec<MonoType> = fn_param_types
                    .iter()
                    .map(|t| t.clone().substitute(&subst))
                    .collect();

                let (registered_params, registered_ret) = if wrapped_closure {
                    // 闭包包装：整体替换后的柯里形态（体检查走外层）
                    (substituted_params, substituted_ret)
                } else if !type_generic_params.is_empty() {
                    // 类型泛型：
                    // - 嵌套形态（`(T: Type, E: Type) -> ((self: &Result(T, E)) -> Bool)`）
                    //   return_type 整体是内层 Fn，替换后剥出值级参数与返回类型；
                    // - 平铺形态（`mk: (A: Type, item: A) -> Box(A)`）**不剥也不替换**，
                    //   保持 TypeRef 名字的完整槽位形态——调用点 monomorphize 按
                    //   声明名（TypeRef）绑类型实参、split_curry 按位消化类型槽，
                    //   提前替换成 TypeVar 会断开声明名链路（generic_slot_alignment
                    //   回归实证）。
                    if let MonoType::Fn {
                        params: inner_params,
                        return_type: inner_ret,
                        ..
                    } = substituted_ret
                    {
                        (inner_params, *inner_ret)
                    } else {
                        (fn_param_types, fn_return_type)
                    }
                } else {
                    // const 柯里 / 普通函数：整体替换后的形态
                    (substituted_params, substituted_ret)
                };

                // 值级形态：闭包包装（体是外层本体，三种标记见上）与返回位
                // 括号声明的完整类型（RFC-004，链条终止）都取外层整体——
                // `value_ret` 保持内层 Fn 整体（issue #501 形态 A/B）；否则
                //（裸 Fn 链柯里且体不是外层 lambda 本体：平铺柯里、const 柯里、
                // 类型泛型柯里）体是最内层值函数，while 剥层照旧
                //（generic_slot_alignment 回归实证背书）。
                let (value_params, value_ret) = if wrapped_closure || paren_return_ann {
                    (registered_params.clone(), registered_ret.clone())
                } else {
                    let mut vp = registered_params.clone();
                    let mut vr = registered_ret.clone();
                    while let MonoType::Fn {
                        params: inner_params,
                        return_type: inner_ret,
                        ..
                    } = vr
                    {
                        vp = inner_params;
                        vr = *inner_ret;
                    }
                    (vp, vr)
                };

                value_sig = Some((value_params, value_ret));

                let fn_type = MonoType::Fn {
                    params: registered_params,
                    return_type: Box::new(registered_ret),
                };
                let poly = if const_binders.is_empty() {
                    PolyType::mono(fn_type)
                } else {
                    PolyType::new_with_const(Vec::new(), const_binders.clone(), fn_type)
                };
                self.scope.add_var(name.to_string(), poly, false, name_span);
            }
        } else {
            let param_types: Vec<MonoType> = params
                .iter()
                .map(|p| {
                    p.ty.as_ref()
                        .map(|t| self.mono_from_annotation(&t.clone()))
                        .unwrap_or_else(|| self.solver.new_var())
                })
                .collect();

            let fn_type = MonoType::Fn {
                params: param_types,
                return_type: Box::new(self.solver.new_var()),
            };
            self.scope
                .add_var(name.to_string(), PolyType::mono(fn_type), false, name_span);
        }

        // Result 错误类型（用于 `?` 运算符检查）——取值级返回类型的 E 位
        //（已替换为新鲜类型变量，不再是悬空的 TypeRef 名字）
        let fn_result_err = value_sig.as_ref().and_then(|(_, ret)| match ret {
            m if m.is_result() => {
                let args = m.generic_args().unwrap();
                Some(args[1].clone())
            }
            _ => None,
        });
        self.result_err_stack.push(fn_result_err);

        // 预期返回类型（用于 return 语句类型检查）——值级返回类型
        self.expected_return_type = value_sig.as_ref().map(|(_, ret)| ret.clone());

        // 补充 curry 后续组的值参数（如 `factorial: (N: Int) -> (n: N) -> Int` 的 `n`）。
        // 跳过：Type 泛型参数（编译期擦除）、用途分析注册的 const 泛型参数（经 const_subst 注册）。
        // 注（#295）：classify 为 Const 但用途分析未命中的参数（如 `gt: (t: Int) -> ...` 的 t
        // 仅在 body 值位置引用）是普通值参数，必须补进 params——此前两头落空，
        // body 引用报 Unknown variable。
        let type_param_names: std::collections::HashSet<&str> = type_generic_params
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        let const_binder_names: std::collections::HashSet<&str> =
            const_binders.iter().map(|cb| cb.name.as_str()).collect();

        // 实现头第 i 位的**声明来源**：按位对齐到声明里「实现头所绑那一层」的运行期
        // 值位（`ast::Type::impl_head_runtime_params`，与 parser 合成块体实现头同一个
        // helper——WBS 6.8.2 / D54 F1 收口，6.8.3 F1d）。两件事共用这一份列表，
        // 不再各切一刀：① E1011 的标注对照（声明侧类型）；② 体内形参绑定（声明标注原文）。
        //
        // **必须是声明标注原文**（不是值级签名替换后的形态）：`TypeRef("T")` 是单态化
        // 按声明名改写调用点实参的链路，替换成匿名 TypeVar 会断链（parser 停填后这是
        // 「实现头缺标注」的唯一来源；实测跨单元泛型链停在 `b.g` 未特化）。
        //
        // 只取前 N 位（N = 实现头形参数）：下方 #295 补参追加的位不走这里。个数不等时
        // 多出的实现形参没有声明位（例如柯里声明配多形参实现头——那是既有缺口，
        // 见提交信息的登记：绑定路径未接通，本批不扩面）。
        let declared_value_params: Option<Vec<Param>> = type_annotation.map(|ann| {
            let cls = crate::ast::ParamClassifier {
                is_const_param_type: &|n| {
                    crate::frontend::core::sema::probe::is_const_param_type_name(n)
                },
                is_type_name: &|n| self.type_names.contains(n),
                // 与 const 用途精筛同一事实源（`predicate_names`，3.20.8 起单点）。
                is_predicate: &|n| self.predicate_names.contains(n),
            };
            ann.impl_head_runtime_params(
                &|n| {
                    self.trait_table.has_trait(n)
                        || crate::frontend::core::sema::operator_interfaces::spec(n).is_some()
                },
                &cls,
            )
            .into_iter()
            .take(params.len())
            .collect()
        });

        let mut params: Vec<Param> = params.to_vec();
        for p in &signature {
            if !type_param_names.contains(p.name.as_str())
                && !const_binder_names.contains(p.name.as_str())
                && !params.iter().any(|ep| ep.name == p.name)
            {
                params.push(p.clone());
            }
        }

        // 如果有 const 泛型参数，构建 subst 传给 check_fn_def_with_subst
        let const_subst = if !const_binders.is_empty() {
            let mut subst = std::collections::HashMap::new();
            for cb in &const_binders {
                let base_ty = match cb.kind {
                    crate::frontend::core::types::const_data::ConstKind::Int(_) => {
                        MonoType::Int(64)
                    }
                    crate::frontend::core::types::const_data::ConstKind::Bool => MonoType::Bool,
                    crate::frontend::core::types::const_data::ConstKind::Float(_) => {
                        MonoType::Float(64)
                    }
                };
                subst.insert(cb.name.clone(), base_ty);
            }
            subst
        } else {
            std::collections::HashMap::new()
        };

        let out = self.check_fn_def_with_subst(
            name,
            &params,
            body_stmts,
            expression_body,
            _span,
            &const_subst,
            declared_value_params.as_deref(),
            &type_param_vars,
        );

        // Clear expected return type after function body checking
        self.expected_return_type = None;

        // 退出函数 Result 上下文
        let _ = self.result_err_stack.pop();
        self.current_fn_param_constraints = None;

        out
    }
    /// 检查变量声明/赋值语句（绑定失败毒化层）。
    ///
    /// issue #469 处 3：致命 RHS 错误（E1014/E1107/E1002…）使该语句的绑定
    /// 不发生，后续引用逐处报 E1001 Unknown variable——同一根因的级联噪声。
    /// 绑定失败时把被绑名以**错误类型**（既有底部类型 `Never`）登记进环境：
    /// 后续引用命中该登记不再报未定义，也不产生新的误导诊断——`unify` 的
    /// 爆炸原理（solver）、`infer_binary` 的 Never 短路、所有权层对 Never 的
    /// 值语义放行三处共同保证「毒值传播但静默」。
    /// 已有绑定的重赋值失败不覆盖旧类型；方法绑定不进变量作用域，不毒化。
    #[allow(clippy::too_many_arguments)]
    fn check_var_stmt(
        &mut self,
        name: &str,
        type_annotation: Option<&crate::ast::Type>,
        prelude_stmts: &[Stmt],
        initializer: Option<&Expr>,
        is_mut: bool,
        stmt_span: crate::util::span::Span,
        name_span: crate::util::span::Span,
        is_method_binding: bool,
    ) -> Result<(), Box<Diagnostic>> {
        match self.check_var_stmt_inner(
            name,
            type_annotation,
            prelude_stmts,
            initializer,
            is_mut,
            stmt_span,
            name_span,
            is_method_binding,
        ) {
            Ok(v) => Ok(v),
            Err(e) => {
                if !is_method_binding && self.scope.get_var_info(name).is_none() {
                    self.scope.add_var(
                        name.to_string(),
                        PolyType::mono(MonoType::Never),
                        is_mut,
                        name_span,
                    );
                }
                Err(e)
            }
        }
    }
    /// 检查变量语句
    ///
    /// 处理 Binding 类型的变量声明。
    ///
    /// `is_method_binding`：左值是 `Type.method` 形式（方法绑定），
    /// 不是变量声明/赋值——不适用 spec §4.3（否则 `Point.get_x = f[0]`
    /// 会被当成对变量 `get_x` 的重赋值）。
    #[allow(clippy::too_many_arguments)]
    fn check_var_stmt_inner(
        &mut self,
        name: &str,
        type_annotation: Option<&crate::ast::Type>,
        prelude_stmts: &[Stmt],
        initializer: Option<&Expr>,
        is_mut: bool,
        stmt_span: crate::util::span::Span,
        name_span: crate::util::span::Span,
        is_method_binding: bool,
    ) -> Result<(), Box<Diagnostic>> {
        // 处理 prelude 语句（编译期求值部分）
        for stmt in prelude_stmts {
            self.check_stmt(stmt)?;
        }

        let ty = match (initializer, type_annotation) {
            (Some(init_expr), Some(type_ann)) => {
                // 期望类型先行（方法重载按期望返回决议）：注解解析 →
                // 设为当前期望 → init 推断 → 恢复
                let ann_expected = type_annotation
                    .and_then(|t| self.try_instantiate_generic_type(t))
                    .or_else(|| type_annotation.map(|t| self.mono_from_annotation(&t.clone())));
                self.current_expected = ann_expected.clone();
                let init_ty = match self.check_expr(init_expr) {
                    Ok(t) => {
                        self.current_expected = None;
                        t
                    }
                    Err(e) => {
                        self.current_expected = None;
                        return Err(e);
                    }
                };
                // Try generic type instantiation for List(Int) → struct expansion
                let ann_ty = self
                    .try_instantiate_generic_type(type_ann)
                    .unwrap_or_else(|| self.mono_from_annotation(&type_ann.clone()));
                // RFC-027 Phase 2.5: 证明函数类型解析（从 AST Type 直接提取）
                // IsPositive(5) → Refined { base: Int(64), constraint: Call("IsPositive", [5]) }
                // 正格化判据单源（#550）：与本文件底部 `refine_binding_annotation`
                // 共用，`infer_stmt` Assign 臂（块局部绑定）同判。
                let ann_ty = refine_binding_annotation(
                    type_ann,
                    ann_ty,
                    &self.proof_fn_bases,
                    &mut self.solver,
                );
                // Check type assignment compatibility:
                // - Float cannot be assigned to Int (no implicit narrowing)
                //   Resolve TypeRef("Int") to Int(64) for comparison (§3.2: Int defaults to 8 bytes)
                // RFC-027: Refined 类型用 base 做 unify
                let resolved_ann = match &ann_ty {
                    MonoType::Refined { base, .. } => *base.clone(),
                    _ => ann_ty.clone(),
                };
                if matches!(
                    (&resolved_ann, &init_ty),
                    (MonoType::Int(_), MonoType::Float(_))
                ) {
                    return Err(Box::new(
                        ErrorCodeDefinition::type_mismatch(
                            &format!("{}", ann_ty),
                            &format!("{}", init_ty),
                        )
                        .at(stmt_span)
                        .build(),
                    ));
                }
                // Resolve TypeRef("Circle") → Struct(Circle) for the source type,
                // enabling interface assignment checks like d: Drawable = c.
                // The annotation type is NOT resolved when it's a struct/interface TypeRef,
                // so the solver can detect the Struct vs TypeRef pattern.
                let resolved_init = self.resolve_type_ref_type(&init_ty);
                // 泛型注解（`List(Int)`）统一取 **Generic 形态**：实例化后的 Struct 会丢
                // 类型实参（`List(Int)` → 只剩名字 `List`），后续传给泛型函数或取 `&` 时
                // 形参与实参表示不一致（E1002）。字段校验仍用实例化结果（ann_ty 未动）。
                // RFC-027: Refined 类型用 base 做 unify
                let resolved_ann = match &ann_ty {
                    MonoType::Refined { base, .. } => *base.clone(),
                    _ => ann_ty.clone(),
                };
                // #442：注解收泛型调用返回值的两侧表示统一。
                //
                // 泛型函数调用点（monomorphize）返回的代入形态是**应用**——
                // `Generic{Box, [Int64]}`；而同名注解（`Box(Int)`）经
                // `try_instantiate_generic_type` 展开成**记录**——
                // `Struct{Box, value: Int, tag: Int}`（与构造器直造值侧同形）。
                // 两侧语义相同、表示不同，直接 unify 必假拒绝（E1002
                // `Expected type 'Box', found type 'Box(int64)'`——`Box` 是
                // 记录名，`Box(int64)` 是应用形态）。
                //
                // 处置与值侧构造同判据同源：init 是应用、注解是同名记录、
                // 且实参全部具体（resolve 后不含未绑定参数；构造器引用实参
                // 本身就是类型实参，不算未绑定——与值构造臂同款防线）时，
                // 把 init 的应用展开成记录形态再统一。展开复用
                // `expand_ctor_applications` 唯一实现（它只对声明模板已知的
                // 用户类型做，内置容器 `Vec`/`Array` 原样保留；实参含未绑定
                // 参数的形态两侧同为应用，本就同形可统一，不进本段）。
                // 展开不改变报错文本：诊断引用的是 ann_ty / init_ty 原始形态。
                let init_is_concrete_app_of_ann_record = match (&resolved_init, &resolved_ann) {
                    (MonoType::Generic { name, args }, MonoType::Struct(s_ann)) => {
                        s_ann.name == *name
                            && args.iter().all(|t| {
                                let rt = self.solver.resolve_type(t);
                                !contains_unresolved_param(&rt)
                                    || super::expressions::is_ctor_reference(
                                        &rt,
                                        &self.generic_type_defs,
                                    )
                            })
                    }
                    _ => false,
                };
                let resolved_init = if init_is_concrete_app_of_ann_record {
                    let fully_resolved = self.solver.resolve_type(&resolved_init);
                    super::expressions::expand_ctor_applications(
                        &fully_resolved,
                        &self.generic_type_defs,
                    )
                } else {
                    resolved_init
                };
                // Check Int → Float subtype (widening conversion is always safe)
                let is_int_to_float = matches!(
                    (&resolved_ann, &resolved_init),
                    (MonoType::Float(_), MonoType::Int(_))
                );
                if !is_int_to_float {
                    // RFC-011 容器命名分层：接受 List 字面量作初始值的容器类型。
                    // - `Vec(T)`：运行时长度的可增长缓冲，语义与 List 字面量一致。
                    // - `Array(T, N)`：定长，额外校验 N 与元素个数（#300）。
                    // 两者都逐元素 unify(T)，并豁免随后的 List↔容器 unify。
                    let seed_container = if resolved_ann.is_vec() || resolved_ann.is_array() {
                        match initializer {
                            Some(crate::ast::Expr::List(elems, _)) => Some(elems),
                            _ => None,
                        }
                    } else {
                        None
                    };
                    let mut seed_matched = false;
                    // 元素按**元素槽**定型（WBS 6.8.7-3）：容器注解里的字面量实参是
                    // 长度槽（`Vec(3)` 的 3 是元素个数，不是元素类型），元素取它的
                    // 基类型——`[1, 2, 3]` 与 `[1, 2, 4]` 都按 `Int` 定型；
                    // `Vec(Int)` 的元素槽仍是 `Int`（零回归）。长度槽的校验在同段末尾。
                    if let (Some(elems), Some(elem_ann)) =
                        (seed_container, resolved_ann.container_element_slot())
                    {
                        seed_matched = true;
                        for elem in elems.iter() {
                            let elem_ty = self.check_expr(elem)?;
                            if let Err(failure) = decide(
                                &mut self.solver,
                                &elem_ty,
                                elem_ann,
                                Some(stmt_span),
                                &self.type_defs,
                                Some(&self.dep_env),
                            ) {
                                // 元素位是**接口构造器**（存在类型位）且元素是具体结构体时，
                                // 报精确的 E1101「未实现接口」，而非笼统的类型不匹配。
                                // 与 `existential::walk` 的叶子判定同源（RFC-011a §6.3）。
                                let elem_ann_resolved = self.solver.resolve_type(elem_ann);
                                if let (MonoType::Struct(s), MonoType::TypeRef(iface)) =
                                    (self.solver.resolve_type(&elem_ty), &elem_ann_resolved)
                                {
                                    if self.generic_type_defs.contains_key(iface.as_str()) {
                                        return Err(Box::new(
                                            ErrorCodeDefinition::type_does_not_implement_interface(
                                                s.name.bare(),
                                                iface.bare(),
                                            )
                                            .at(stmt_span)
                                            .build(),
                                        ));
                                    }
                                }
                                return Err(Box::new(
                                    failure.or_site(
                                        ErrorCodeDefinition::type_mismatch(
                                            &format!("{}", elem_ann),
                                            &format!("{}", elem_ty),
                                        )
                                        .at(stmt_span)
                                        .build(),
                                    ),
                                ));
                            }
                        }
                        // 长度槽：`Vec(3)` / `Array(Int, 3)` 的字面量实参比对元素个数
                        // （`Vec(Int)` 没有长度槽；`Array(Int, N)` 的 N 是符号常量时
                        // 推迟，保持既有行为）。这是「长度槽只校验长度」的落点。
                        if let Some(MonoType::Literal {
                            value: crate::frontend::core::types::const_data::ConstValue::Int(n),
                            ..
                        }) = resolved_ann.container_length_slot()
                        {
                            if *n != elems.len() as i128 {
                                // 报文体沿用 Array 长度的既有形态（容器名 + 元素槽 + 实际个数）。
                                let container = if resolved_ann.is_array() {
                                    "Array"
                                } else {
                                    "Vec"
                                };
                                return Err(Box::new(
                                    ErrorCodeDefinition::type_mismatch(
                                        &format!("{}", ann_ty),
                                        &format!("{}({}, {})", container, elem_ann, elems.len()),
                                    )
                                    .at(stmt_span)
                                    .build(),
                                ));
                            }
                        }
                    }
                    if !seed_matched {
                        let unify_result = decide(
                            &mut self.solver,
                            &resolved_init,
                            &resolved_ann,
                            Some(stmt_span),
                            &self.type_defs,
                            Some(&self.dep_env),
                        );
                        if unify_result.is_err() {
                            // Unify failed — check structural subtyping (interface assignment)
                            let is_structural_subtype = matches!(
                                (&resolved_init, &resolved_ann),
                                (MonoType::Struct(s), MonoType::TypeRef(iface)) if s.interfaces.contains(iface)
                            );
                            // 泛型类型构造：当 init 是泛型结构体（含 TypeRef 字段）且
                            // annotation 是实例化后的结构体时，跳过 unify 直接使用 annotation 类型
                            // #286: 仅限字段仍含未解析泛型参数（TypeRef/TypeVar）的悬空实例；
                            // 实参已确定具体类型而 unify 失败 = 真不匹配，不得豁免。
                            let is_generic_constructor = match (&resolved_init, &resolved_ann) {
                                (MonoType::Struct(s_init), MonoType::Struct(s_ann)) => {
                                    s_init.name == s_ann.name
                                        && self.generic_type_defs.contains_key(s_init.name.bare())
                                        && s_init
                                            .fields
                                            .iter()
                                            .any(|field| contains_unresolved_param(&field.ty))
                                }
                                _ => false,
                            };
                            if !is_structural_subtype && !is_generic_constructor {
                                // 站点报文只覆盖「真不等」；「算不出来」原样上抛（E4023）。
                                let site = || {
                                    ErrorCodeDefinition::type_mismatch(
                                        &format!("{}", ann_ty),
                                        &format!("{}", init_ty),
                                    )
                                    .at(stmt_span)
                                    .build()
                                };
                                return Err(Box::new(match unify_result {
                                    Err(failure) => failure.or_site(site()),
                                    Ok(()) => site(),
                                }));
                            }
                        }
                    }
                }
                // RFC-011a §6: 存在类型强制点收集——具体值进入存在类型位置
                //（含列表字面量逐元素成员检查，主 unify 只作用首个元素）
                {
                    let (mut coercions, errors) = super::existential::collect_existential_coercions(
                        &self.solver,
                        &self.scope,
                        &self.type_defs,
                        &self.generic_type_defs,
                        init_expr,
                        &resolved_ann,
                    );
                    if let Some(err) = errors.into_iter().next() {
                        return Err(Box::new(err));
                    }
                    self.existential_coercions.append(&mut coercions);
                }
                // 类型构造器：当 type_ann 是 Type(MetaType) 且 init_ty 是 Struct 时，
                // 存 Struct 类型而不是 MetaType，使 Point(1.0, 2.0) 自然工作
                if matches!(ann_ty, MonoType::MetaType { .. })
                    && matches!(resolved_init, MonoType::Struct(_))
                {
                    resolved_init
                } else if let MonoType::Refined { base, .. } = &ann_ty {
                    // RFC-027 §6 / #377 A：精化变量入 scope 的必须是其 **base**。
                    //
                    // 精化是编译期约束，不是运行时类型——`y: IsPositive(5)` 的运行时
                    // 类型就是 `Int`。此前走到下面的 Generic 臂，存回
                    // `Generic{name:"IsPositive"}`，于是下游每个「期望 base」的位置
                    // （`z: Int = y`、`return y`、作实参）都撞 E1002。
                    //
                    // 约束本身不在此消费：`IsPositive(5)` 校验的是**注解里的字面量
                    // 5**（静态命题「5 > 0」），与变量后续取值无关——`y: IsPositive(5)
                    // = -9999` 亦不报错，故「重赋值是否违反约束」不是本层能判定的事。
                    // 该命题为假时已由注解处的证明调用报 E4018（pipeline.rs）。
                    //
                    // 依赖型精化（`s: SumUpTo(n, 6)`，n 变更后重验证）是另一条独立
                    // 缺口：VC 生成器查 env 得 None 而静默跳过，见 #379。
                    (**base).clone()
                } else if let crate::ast::Type::Generic { .. } = type_ann {
                    // 泛型注解（`L(Int)`）：存回 **Generic 形态**而非展开后的 Struct。
                    //
                    // 展开后的 Struct 只能携带字段布局，**丢掉类型实参**（`L(Int)` → 只余
                    // 名字 `L`）——后续把该变量传给泛型函数或取 `&` 时，实参类型变成裸
                    // `L`，与形参 `L(T)` 不匹配（E1002）。
                    // 实例化后的 Struct 仍用于上方字段/元素校验，但入 scope 的须是带参形式。
                    //
                    // 例外：实参含未绑定类型参数（泛型方法体内引用自身参数）时，
                    // try_instantiate 已返回 None，ann_ty 本就是 Generic，取之即可。
                    //
                    // 此前这里的手写构造与 `self.mono_from_annotation(&ast::Type::Generic)` 同形
                    // （同义重复）——#403 起统一走 From：源名落点归一（`List` 落
                    // `Vec` 面，判据单源 `MonoType::source_container_face`）只
                    // 在 From 一处生效，不再各写一份名字直传。
                    if matches!(ann_ty, MonoType::Generic { .. }) {
                        ann_ty
                    } else {
                        self.mono_from_annotation(&type_ann.clone())
                    }
                } else {
                    ann_ty
                }
            }
            (Some(init_expr), None) => self.check_expr(init_expr)?,
            (None, Some(type_ann)) => self
                .try_instantiate_generic_type(type_ann)
                .unwrap_or_else(|| self.mono_from_annotation(&type_ann.clone())),
            (None, None) => self.solver.new_var(),
        };

        // spec §4.3「赋值优先」：声明还是赋值？由 `ScopeManager::classify_binding`
        // 统一判定（与 `ExpressionInferrer` 同一实现，不再各写一份）。
        //
        // 方法绑定（`Type.method = ...`）不走此判定：左值是类型限定名，
        // 不引入也不重赋值任何变量。
        if is_method_binding {
            // 方法绑定（左值是类型限定名）不产定义事件：方法调用经
            // method_bindings 表解析，不经变量引用链（span 保持 dummy）
            self.scope.add_var(
                name.to_string(),
                PolyType::mono(ty),
                is_mut,
                crate::util::span::Span::default(),
            );
            return Ok(());
        }
        use crate::frontend::core::sema::inference::scope::BindingAction;
        match self
            .scope
            .classify_binding(name, is_mut, initializer.is_none())
        {
            BindingAction::ImmutableReassign => {
                return Err(Box::new(
                    ErrorCodeDefinition::immutable_assignment(name)
                        .at(stmt_span)
                        .build(),
                ));
            }
            BindingAction::DuplicateDefinition => {
                return Err(Box::new(
                    ErrorCodeDefinition::duplicate_definition(name)
                        .at(stmt_span)
                        .build(),
                ));
            }
            BindingAction::Shadowing => {
                return Err(Box::new(
                    ErrorCodeDefinition::variable_shadowing(name)
                        .at(stmt_span)
                        .build(),
                ));
            }
            BindingAction::Reassign => {
                // mut 变量被重新赋值 → kill Γ 中依赖该变量的假设
                if let Some(gamma) = &mut self.gamma {
                    gamma.kill(name);
                }
                // 仅全局（std/模块导出）撞名时不强制统一（保持旧覆写），见 assign_var 文档
                self.assign_var(
                    name,
                    ty,
                    stmt_span,
                    initializer.is_some() && self.scope.var_in_local_scopes(name),
                )?;
                return Ok(());
            }
            BindingAction::Declare => {
                // 新声明：落到本 match 之后的 `add_var` 登记，并紧接着由 D-6 段
                // （`set_type_identity`：写出注解 → 构造器名 → 导入面）记下绑定的
                // 类型身份。两条都在下面，本臂不再重复登记。
            }
        }

        self.scope
            .add_var(name.to_string(), PolyType::mono(ty), is_mut, name_span);
        // D-6：绑定的**类型身份**（写出注解优先，其次构造器名）经导入面落表。
        // 跨单元同名类型的接收者靠它区分——静态类型名是定义侧裸名，导入面里可能歧义。
        let written = type_annotation
            .and_then(Self::written_type_name)
            .or_else(|| initializer.and_then(Self::constructor_type_name));
        if let Some(path) = written.as_deref().and_then(|written| {
            self.import_face.type_path(
                crate::frontend::core::sema::import_face::WrittenTypeName::from_ast(written),
            )
        }) {
            self.scope.set_type_identity(name, path);
        }
        // 6.8.5-2a 值环境：非 mut 绑定 + 初始化式是字面量 ⇒ 值编译期已知。
        //
        // 「不来自外部输入」这一条由「初始化式就是字面量」直接保证（字面量不可能
        // 是 stdin / FFI / 宿主注入）。表达式常量折叠与跨函数传播不在本卡；
        // 未命中的绑定只是**不登记**，后续按既有运行期传参，不是静默改判。
        //
        // 只对非 mut 登记：mut 绑定随时可被改写，其「初始化值」不再是它的值。
        if !is_mut {
            if let Some(value) = initializer
                .and_then(crate::frontend::core::sema::const_param::const_literal_of_expr)
            {
                self.scope.set_const_value(name, value);
            }
        }
        Ok(())
    }

    /// 写出注解里的**类型名**（注解原文，不做解析）：`p: TempA` → `TempA`。
    ///
    /// 只看能无歧义还原出类型名的形态（裸名 / 括号）；泛型应用、元组、函数类型
    /// 返回 None——它们不是「某个用户类型的裸名」，不构成 D-6 的身份来源。
    pub(super) fn written_type_name(ty: &crate::ast::Type) -> Option<String> {
        match ty {
            crate::ast::Type::Name { name, .. } => Some(name.clone()),
            crate::ast::Type::Paren(inner) => Self::written_type_name(inner),
            crate::ast::Type::NamedParen { inner, .. } => Self::written_type_name(inner),
            _ => None,
        }
    }

    /// 构造器表达式写出的**类型名**：`TempA(..)` → `TempA`；`b.Temp(..)` → `b.Temp`。
    pub(super) fn constructor_type_name(expr: &Expr) -> Option<String> {
        let Expr::Call { func, .. } = expr else {
            return None;
        };
        match func.as_ref() {
            Expr::Var(name, _) => Some(name.clone()),
            Expr::FieldAccess { .. } => {
                crate::frontend::core::sema::inference::expressions::extract_namespace_path(func)
            }
            _ => None,
        }
    }

    /// 检查 for 语句
    ///
    /// 在收集模式下，循环体内的错误会被收集而非短路。
    fn check_for_stmt(
        &mut self,
        var: &str,
        var_mut: bool,
        iterable: &Expr,
        body: &Block,
        var_span: crate::util::span::Span,
    ) -> Result<(), Box<Diagnostic>> {
        let iter_ty = self.check_expr(iterable)?;
        let elem_ty = match iter_ty {
            m if m.is_list() => m.generic_args().unwrap()[0].clone(),
            m if m.is_array() => m.generic_args().unwrap()[0].clone(),
            m if m.is_range() && m.generic_args().map(|a| a.len() == 1).unwrap_or(false) => {
                m.generic_args().unwrap()[0].clone()
            }
            m if m.is_string() => MonoType::Char,
            m if m.is_dict() => {
                let args = m.generic_args().unwrap();
                MonoType::make_tuple(vec![args[0].clone(), args[1].clone()])
            }
            m if m.is_tuple() => self.solver.new_var(),
            // 类型层不认的可迭代对象宁拒不静默：fresh var 兜底会让
            // `for x in 5` 纸面通过、循环体类型检查形同虚设
            m => {
                return Err(Box::new(
                    ErrorCodeDefinition::type_mismatch(
                        "List/Array/Range/String/Dict/Tuple（可迭代）",
                        &format!("{m}"),
                    )
                    .at(iterable.span())
                    .build(),
                ))
            }
        };

        self.scope.enter_block();

        // 遮蔽检查
        if self.scope.var_in_any_scope(var) {
            self.scope.exit_block();
            return Err(Box::new(
                ErrorCodeDefinition::variable_shadowing(var).build(),
            ));
        }

        self.scope.add_var(
            var.to_string(),
            PolyType::mono(elem_ty.clone()),
            var_mut,
            var_span,
        );
        // #303：循环变量类型同步进 function_local_vars——块作用域 exit 即销毁，
        // 活不到函数退出时的统一保存，lower 的 get_expr_mono_type(Var) 会查不到。
        // 同名嵌套循环内层覆盖外层（与块作用域遮蔽语义一致）。
        self.function_local_vars
            .insert(var.to_string(), PolyType::mono(elem_ty));

        // #311：进入可 break/continue 的循环上下文（语句级 for 由本 walker 递归走体）
        self.loop_depth += 1;

        if self.collect_all_errors {
            let mut first_err = None;
            for stmt in &body.stmts {
                if let Err(e) = self.check_stmt(stmt) {
                    if first_err.is_none() {
                        first_err = Some(e.clone());
                    }
                    self.collect_error(*e);
                }
            }
            self.scope.exit_block();
            self.loop_depth -= 1;
            match first_err {
                Some(e) => Err(e),
                None => Ok(()),
            }
        } else {
            let mut err = None;
            for stmt in &body.stmts {
                if let Err(e) = self.check_stmt(stmt) {
                    err = Some(e);
                    break;
                }
            }
            self.scope.exit_block();
            self.loop_depth -= 1;
            match err {
                Some(e) => Err(e),
                None => Ok(()),
            }
        }
    }

    /// `if` 守卫事实的分解（6.9.4 P4 唯一收集点的配套判据）：合取逐项展开，
    /// 其余形态整条作为一个事实；不可转换的守卫（调用 / 字段访问等）不产值。
    ///
    /// 「合取只分解」：`a and b` 成立蕴含 a 与 b 各自成立；`or` / `not` 不展开
    /// （析取不产能；取反走既有 `negate_guard` 的形态）。
    fn guard_facts(condition: &Expr) -> Vec<crate::frontend::core::types::const_data::ConstExpr> {
        if let Expr::BinOp {
            op: crate::ast::BinOp::And,
            left,
            right,
            ..
        } = condition
        {
            let mut facts = Self::guard_facts(left);
            facts.extend(Self::guard_facts(right));
            return facts;
        }
        crate::frontend::core::types::eval::const_eval::convert_expr_to_const_expr(condition)
            .into_iter()
            .collect()
    }

    /// 6.9.4 P4：开一个 `if` 分支的 Γ 守卫帧并注入该分支的守卫事实。
    ///
    /// 无 Γ（直构测试 / 未启用证明管道）时整体 no-op，与 `gamma_pop_guard` 成对。
    fn gamma_push_guard(
        &mut self,
        facts: Vec<crate::frontend::core::types::const_data::ConstExpr>,
    ) {
        if self.gamma.is_none() {
            return;
        }
        // F-1：先按**此刻的绑定**取快照（此时分支体尚未进入，同名遮蔽还不存在；
        // `match` 臂/嵌套体里的同名绑定会在读取侧让这些事实失效），再交给 Γ。
        // 快照与读取侧同一条解析链（`scope_binding_key`），故分两步而非一个调用。
        let snapshots: Vec<crate::frontend::core::sema::proof::assumptions::BindingSnapshot> =
            facts
                .iter()
                .map(|fact| {
                    crate::frontend::core::sema::proof::assumptions::binding_snapshot(
                        &self.scope,
                        fact,
                    )
                })
                .collect();
        let Some(gamma) = self.gamma.as_mut() else {
            return;
        };
        gamma.enter_scope();
        for (fact, bindings) in facts.into_iter().zip(snapshots) {
            gamma.inject_boundings(fact, bindings);
        }
    }

    /// 6.9.4 P4：退出 `if` 分支的 Γ 守卫帧。
    ///
    /// 分支体报错时也必须走到（否则 Γ 的 scope 深度失衡，后续分支的可见性判错）。
    fn gamma_pop_guard(&mut self) {
        if let Some(gamma) = self.gamma.as_mut() {
            gamma.exit_scope();
        }
    }

    /// 检查 if 语句
    fn check_if_stmt(
        &mut self,
        condition: &Expr,
        then_branch: &Block,
        else_if_branches: &[(&Expr, &Block)],
        else_branch: Option<&Block>,
        _stmt_span: crate::util::span::Span,
    ) -> Result<(), Box<Diagnostic>> {
        let cond_ty = self.check_expr(condition)?;
        if cond_ty != MonoType::Bool {
            return Err(Box::new(
                ErrorCodeDefinition::type_mismatch("bool", &format!("{cond_ty}"))
                    .at(_stmt_span)
                    .build(),
            ));
        }

        // `if` 作为**尾表达式**时其自有类型 = 各分支块值类型的 join（#354）。
        //
        // 本函数在 walk 体内会覆写 `last_expr_stmt_ty`，故先取回每个分支的值类型，
        // 开完后再写回“if 整个表达式的类型”。无 else 分支时 if 的值恒为 Void。
        let saved_tail = self.last_expr_stmt_ty.take();

        // 6.9.4 P4（Γ 的**唯一收集点**）：分支入口把守卫事实注入流敏感 Γ，分支出口
        // 出栈——分支内 `y == 42` 因此成为 q=0 槽的第四证据源（`frame_term_env` 把
        // 等式并入 `TermEnv` 值侧），合流后事实不残留。只注入**成立**的事实：
        // then/else-if 取自身守卫（合取逐项分解），else 取条件取反。
        // 不做 match / while / 早返回的收集（本批边界）；谓词守卫照常注入但
        // `const_equalities()` 只采用等式形态。
        self.gamma_push_guard(Self::guard_facts(condition));
        let then_result = self.check_block(then_branch);
        self.gamma_pop_guard();
        then_result?;
        let mut branch_tys: Vec<MonoType> =
            vec![self.last_expr_stmt_ty.take().unwrap_or(MonoType::Void)];

        for (else_if_cond, _) in else_if_branches {
            let else_if_cond_ty = self.check_expr(else_if_cond)?;
            if else_if_cond_ty != MonoType::Bool {
                return Err(Box::new(
                    ErrorCodeDefinition::type_mismatch("bool", &format!("{else_if_cond_ty}"))
                        .at(_stmt_span)
                        .build(),
                ));
            }
        }

        for (else_if_cond, else_if_block) in else_if_branches {
            self.gamma_push_guard(Self::guard_facts(else_if_cond));
            let else_if_result = self.check_block(else_if_block);
            self.gamma_pop_guard();
            else_if_result?;
            branch_tys.push(self.last_expr_stmt_ty.take().unwrap_or(MonoType::Void));
        }

        let if_ty = if let Some(else_block) = else_branch {
            self.gamma_push_guard(
                crate::frontend::core::sema::layers::termination::negate_guard(condition)
                    .into_iter()
                    .collect(),
            );
            let else_result = self.check_block(else_block);
            self.gamma_pop_guard();
            else_result?;
            branch_tys.push(self.last_expr_stmt_ty.take().unwrap_or(MonoType::Void));
            // 各分支类型必须互相兼容（取首个非 Never 分支为基准）
            let base = branch_tys.iter().find(|t| **t != MonoType::Never).cloned();
            if let Some(base) = &base {
                for other in branch_tys.iter().filter(|t| **t != MonoType::Never) {
                    let a = self.solver.resolve_type(base);
                    let b = self.solver.resolve_type(other);
                    if let Err(failure) = decide(
                        &mut self.solver,
                        &a,
                        &b,
                        Some(_stmt_span),
                        &self.type_defs,
                        Some(&self.dep_env),
                    ) {
                        return Err(Box::new(
                            failure.or_site(
                                ErrorCodeDefinition::type_mismatch(
                                    &format!("{a}"),
                                    &format!("{b}"),
                                )
                                .at(_stmt_span)
                                .build(),
                            ),
                        ));
                    }
                }
            }
            base.unwrap_or(MonoType::Void)
        } else {
            // 无 else：条件不成立时无值 → Void（真分支的值被丢弃）
            MonoType::Void
        };

        self.last_expr_stmt_ty = Some(if_ty);
        // 保留外层已记录的尾类型？不必——调用方（check_stmt）会以本语句的新类型覆盖，
        // 而 `saved_tail` 只在“if 不是末位语句”时才会被外层覆盖回去。
        let _ = saved_tail;
        Ok(())
    }

    /// 检查代码块（创建独立作用域）
    ///
    /// 在收集模式下，代码块内的错误会被收集而非短路。
    fn check_block(
        &mut self,
        block: &Block,
    ) -> Result<(), Box<Diagnostic>> {
        self.scope.enter_block();
        // 块内会覆写尾类型记录——先清空，让块尾表达式重新写入（#354）
        self.last_expr_stmt_ty = None;

        if self.collect_all_errors {
            let mut first_err = None;
            for stmt in &block.stmts {
                if let Err(e) = self.check_stmt(stmt) {
                    if first_err.is_none() {
                        first_err = Some(e.clone());
                    }
                    self.collect_error(*e);
                }
            }
            self.scope.exit_block();
            match first_err {
                Some(e) => Err(e),
                None => Ok(()),
            }
        } else {
            let mut err = None;
            for stmt in &block.stmts {
                if let Err(e) = self.check_stmt(stmt) {
                    err = Some(e);
                    break;
                }
            }
            self.scope.exit_block();
            match err {
                Some(e) => Err(e),
                None => Ok(()),
            }
        }
    }

    /// 检查表达式
    ///
    /// 直接使用同一个 ScopeManager 和 Solver，确保变量状态正确传递。
    /// 这是方案 C 的核心。
    /// 直接使用同一个 scope 和 solver，确保类型状态正确传递
    /// 收敛并导出调用点结果类型表（RFC-039 D20：调用点 `PlanId` 键控）。
    ///
    /// 记录点（`infer_call_expr` 的返回处）存的是**原样**推断结果——`dict.new()`
    /// 的 `Dict(K, V)` 要等后续使用点（`dict.set(d, "a", 1)`）才收敛，故 zonk
    /// 只能等模块检查走完、在导出点做一次。仍未收敛（含推断变量 `TypeVar`）的
    /// 条目不导出：IR 的显式未知是 `TypeRef("?")`，`TypeVar` 不是。
    pub fn finalize_expr_result_types(&self) -> HashMap<crate::util::plan_id::PlanId, MonoType> {
        self.expr_result_types
            .iter()
            .map(|(call, ty)| (*call, self.solver.resolve_type(ty)))
            .filter(|(_, ty)| !crate::frontend::core::types::substitute::contains_type_vars(ty))
            .collect()
    }

    pub fn check_expr(
        &mut self,
        expr: &Expr,
    ) -> Result<MonoType, Box<Diagnostic>> {
        match expr {
            // 变量：直接从 scope 中读取
            Expr::Var(name, span) => {
                // 语义引用登记（#433/D55）：与本文件 infer_expr 的 Var 臂
                // 共用 ScopeManager.record_reference 漏斗（两个遍历器、一个缓冲）
                let resolved = self
                    .scope
                    .get_var_info(name)
                    .map(|info| (info.poly.clone(), info.definition_span));
                if let Some((poly, def_span)) = resolved {
                    self.scope.record_reference(name, *span, def_span);
                    // #321 W1003：命中监视集的导入名记为已使用
                    self.note_import_use(name);
                    // 直接返回 scope 中的类型
                    Ok(poly.body)
                } else if let Some(units) = self.ambiguous_std_short_names.get(name.as_str()) {
                    // 裸名歧义的标准库短名（issue #577）：与 infer_expr 的 Var 臂
                    // 同一判定——两个遍历器共用同一构造（E1116 单源），防止一臂
                    // 拦一臂漏。顶层语句 RHS 走本臂。
                    Err(Box::new(ambiguous_std_export_diag(name, units, *span)))
                } else {
                    Err(Box::new(
                        ErrorCodeDefinition::unknown_variable(name)
                            .at(*span)
                            .build(),
                    ))
                }
            }
            // 列表字面量：直接处理
            Expr::List(elems, _) => {
                if elems.is_empty() {
                    let elem_ty = self.solver.new_var();
                    Ok(MonoType::make_list(elem_ty))
                } else {
                    let mut iter = elems.iter();
                    let first = iter.next().expect("non-empty list");
                    let mut elem_ty = self.check_expr(first)?;
                    for e in iter {
                        let ty = self.check_expr(e)?;
                        let _ = self.solver.unify(&elem_ty, &ty);
                        elem_ty = self.solver.resolve_type(&elem_ty);
                    }
                    Ok(MonoType::make_list(elem_ty))
                }
            }
            // 二元运算 = 赋值：直接处理
            Expr::BinOp {
                op,
                left,
                right,
                span,
            } => {
                use crate::ast::BinOp;
                let right_ty = self.check_expr(right)?;

                if matches!(op, BinOp::Assign) {
                    if let Expr::Var(var_name, _) = left.as_ref() {
                        self.assign_var(var_name, right_ty, *span, true)?;
                    }
                    return Ok(MonoType::Void);
                }

                // 其他二元运算：直接处理
                let left_ty = self.check_expr(left)?;

                // 底部类型 vacuous（issue #469 处 3）：绑定失败毒化登记（`Never`
                // 占位）的变量参与运算不施加类型约束——判据收敛为共享纯函数
                // `super::expressions::never_short_circuit`（issue #509 残留④，
                // 与 infer_binary 同源）。结果取另一侧的具体形态；两侧都是
                // Never 时无信息可依，由调用方发 fresh var 推迟。
                if let Some(verdict) = super::expressions::never_short_circuit(&left_ty, &right_ty)
                {
                    return Ok(match verdict {
                        super::expressions::NeverShortCircuit::Both => self.solver.new_var(),
                        super::expressions::NeverShortCircuit::TakeRight => right_ty,
                        super::expressions::NeverShortCircuit::TakeLeft => left_ty,
                    });
                }

                match op {
                    BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => {
                        // RFC-009 读透明：借用值参与算术按 inner 类型判定（读穿透）
                        let l = super::expressions::read_view(&left_ty);
                        let r = super::expressions::read_view(&right_ty);
                        if let (MonoType::Int(_), MonoType::Int(_)) = (&l, &r) {
                            Ok(l)
                        } else if let (MonoType::Float(_), MonoType::Float(_)) = (&l, &r) {
                            Ok(l)
                        } else if let (MonoType::Int(_), MonoType::Float(_))
                        | (MonoType::Float(_), MonoType::Int(_)) = (&l, &r)
                        {
                            // RFC-011b：Int~Float 混合 widening，结果恒 Float
                            Ok(MonoType::Float(64))
                        } else if l.is_string() && r.is_string() {
                            Ok(MonoType::make_string())
                        } else if l.is_list() && r.is_list() {
                            let left_elem = &l.generic_args().expect("List args")[0];
                            let right_elem = &r.generic_args().expect("List args")[0];
                            let _ = self.solver.unify(left_elem, right_elem);
                            let elem_ty = self.solver.resolve_type(left_elem);
                            Ok(MonoType::make_list(elem_ty))
                        } else {
                            // 未绑定类型变量延后判定（避免过早收敛破坏
                            // fn(Any)->Any 槽位的多态参数）
                            if matches!(left_ty, MonoType::TypeVar(_))
                                || matches!(right_ty, MonoType::TypeVar(_))
                            {
                                return Ok(self.solver.new_var());
                            }
                            // RFC-011b：登记表查询（用户实例化的运算符重载）
                            {
                                use crate::frontend::core::sema::operator_interfaces as ops;
                                if let Some(iface) = ops::arithmetic_interface(op) {
                                    if let Some((entry, remaining)) = ops::query_operator_template(
                                        &self.interface_impl_registry,
                                        &self.generic_type_defs,
                                        &mut self.solver,
                                        iface,
                                        &[l.clone(), r.clone()],
                                    ) {
                                        if !entry.native {
                                            let type_name = entry.impl_type.clone();
                                            let method = entry
                                                .methods
                                                .first()
                                                .cloned()
                                                .unwrap_or_else(|| "add".to_string());
                                            // 调用名与推断器同一实现（身份优先，D-8）
                                            let dispatch_name =
                                                super::expressions::operator_dispatch_name(
                                                    &self.scope,
                                                    Some(&self.import_face),
                                                    left,
                                                    &type_name,
                                                    &method,
                                                );
                                            self.operator_dispatches.push(ops::OperatorDispatch {
                                                span: *span,
                                                type_name,
                                                method,
                                                dispatch_name,
                                                negate: false,
                                                result_type: remaining.first().cloned(),
                                            });
                                        }
                                        if let Some(result_ty) = remaining.first() {
                                            return Ok(result_ty.clone());
                                        }
                                    }
                                }
                            }
                            // RFC-011b：约束形参延迟派发（定义体内 T 上的
                            // 运算符）——与 ExpressionInferrer 同款判定
                            if let Some(iface) =
                                crate::frontend::core::sema::operator_interfaces::arithmetic_interface(op)
                            {
                                if let Some(constraints) = &self.current_fn_param_constraints {
                                    let operands = [&l, &r];
                                    for operand in operands {
                                        if let MonoType::TypeRef(pn) = operand {
                                            if constraints.get(pn.bare()).map(|s| s.as_str())
                                                == Some(iface)
                                            {
                                                if let Some(spec) =
                                                    crate::frontend::core::sema::operator_interfaces::spec(iface)
                                                {
                                                    let method = spec.method.to_string();
                                                    // 约束形参名不是类型身份：名字就是占位 `T.add`
                                                    let dispatch_name =
                                                        format!("{pn}.{method}");
                                                    self.operator_dispatches.push(
                                                        crate::frontend::core::sema::operator_interfaces::OperatorDispatch {
                                                            span: *span,
                                                            type_name: pn.clone().bare().to_string(),
                                                            method,
                                                            dispatch_name,
                                                            negate: false,
                                                            // 约束形参延迟派发：结果位就是形参自身
                                                            result_type: Some(operand.clone()),
                                                        },
                                                    );
                                                }
                                                return Ok(operand.clone());
                                            }
                                        }
                                    }
                                }
                            }
                            // 与 infer_binary 同款纪律：类型层不认的组合宁拒不
                            // 静默，fresh var 兜底会把错译推迟到运行时 E6007
                            //
                            // D6.1：借用参与算术时默认 help（“加类型转换”）指不出
                            // 真正出路。`t = &v; t + 1` 报 “Vec(int64) 与 int64”
                            // ——读者看到的是借用后的读视图类型，但很可能以为是
                            // “Vec 和 Int 不能相加”，而实际该做的是取元素或解引用。
                            // 这里针对“一侧是借用”的情形给出具体提示。
                            // help 走 locales per-site 键（issue #469 处 1）：
                            // {l}/{r} 插值，不在发射点硬编成品串。
                            let borrowed = matches!(left_ty, MonoType::Ref { .. })
                                || matches!(right_ty, MonoType::Ref { .. });
                            let help_key: &'static str = if borrowed {
                                "E1002.borrowed_arith.help"
                            } else {
                                "E1002.binop_mismatch.help"
                            };
                            Err(Box::new(
                                ErrorCodeDefinition::type_mismatch(
                                    // 接受集文面与 infer_binary 同源（issue #509
                                    // 残留③，expressions::E1002_ARITH_EXPECTED）
                                    super::expressions::E1002_ARITH_EXPECTED,
                                    &format!("{l} 与 {r}"),
                                )
                                .at(*span)
                                .param("l", format!("{l}"))
                                .param("r", format!("{r}"))
                                .with_help_key(help_key)
                                .build(),
                            ))
                        }
                    }
                    // #300 I 项：Range 已移到 ExpressionInferrer::infer_range_expr
                    // （表达式级拦截，能看到 step 形态与字面量零）。此处删除 fast path，
                    // 落到 `_` 委托分支，保证语义唯一来源。
                    _ => {
                        // 其他操作符委托给 ExpressionInferrer
                        let current_result_err = self.current_result_err();
                        let mut inferrer =
                            super::ExpressionInferrer::with_native_signatures_and_result_err(
                                &mut self.scope,
                                &mut self.solver,
                                &self.overload_candidates,
                                &self.native_signatures,
                                current_result_err,
                            );
                        // 本委托点独有：方法绑定表随调用点传入（构造函数不带它）
                        inferrer.set_method_bindings(&self.method_bindings);
                        apply_shared_inferrer_context!(self, inferrer);
                        let result = inferrer.infer_expr(expr).map_err(Box::new);
                        self.imported_used.extend(inferrer.take_import_used());
                        self.instantiation_requests
                            .extend(inferrer.instantiation_requests);
                        self.call_ownership.extend(inferrer.call_ownership);
                        self.existential_coercions
                            .extend(inferrer.existential_coercions);
                        self.try_expr_impls.append(&mut inferrer.try_expr_impls);
                        self.overload_resolutions
                            .append(&mut inferrer.overload_resolutions);
                        self.operator_dispatches
                            .extend(inferrer.operator_dispatches);
                        // #389：match scrutinee 类型表随委托回流
                        self.match_scrutinee_types
                            .extend(inferrer.match_scrutinee_types);
                        // 调用点结果类型表随委托回流（D20 同一身份键）
                        self.expr_result_types.extend(inferrer.expr_result_types);
                        result
                    }
                }
            }
            // #313：while 体由本 walker 逐语句检查。此前 While 整体委托
            // ExpressionInferrer，其 infer_stmt 兜底臂静默跳过 If/For/TypeDefinition
            // 等语句种类，循环体内的类型错误编译通过（仅 IR 层内部错误兜底）。
            // 语义镜像 check_for_stmt：条件 Bool 校验 + 循环上下文（E1102）+ 逐语句递归。
            crate::ast::Expr::While {
                condition,
                body,
                span,
            } => {
                let cond_ty = self.check_expr(condition)?;
                if cond_ty != MonoType::Bool {
                    return Err(Box::new(
                        ErrorCodeDefinition::type_mismatch("bool", &format!("{}", cond_ty))
                            .at(*span)
                            .build(),
                    ));
                }

                self.scope.enter_block();
                // #311：进入可 break/continue 的循环上下文
                self.loop_depth += 1;
                let mut first_err: Option<Box<Diagnostic>> = None;
                for stmt in &body.stmts {
                    if let Err(e) = self.check_stmt(stmt) {
                        if first_err.is_none() {
                            first_err = Some(e.clone());
                        }
                        if !self.collect_all_errors {
                            break;
                        }
                        self.collect_error(*e);
                    }
                }
                self.loop_depth -= 1;
                self.scope.exit_block();
                match first_err {
                    Some(e) => Err(e),
                    // 循环体也是 `{}` 块 ⇒ 循环的值 = 体块的值（RFC-010a 规则① / spec §2.9）。
                    //
                    // 此前硬返回 `Void` 丢掉体块类型，与 `for`（已取体块值）不一致，
                    // 也使 RFC-027 §6.9 的 `acc: Terminates(n - i) = while …` 无从承载值类型。
                    // 取自 `block_value_ty` 单一口径，与尾校验不会分叉。
                    None => Ok(self.block_value_ty(body).unwrap_or(MonoType::Void)),
                }
            }
            // 其他表达式：委托给 ExpressionInferrer
            _ => {
                let current_result_err = self.current_result_err();
                let mut inferrer = super::ExpressionInferrer::with_full_context(
                    &mut self.scope,
                    &mut self.solver,
                    &self.overload_candidates,
                    &self.native_signatures,
                    current_result_err,
                    self.expected_return_type.clone(),
                    &self.method_bindings,
                );
                // 本委托点独有：声明注解位置随委托下传（#353 口径 / WBS
                // 6.8.2a D54 ②）——体内显式 `return X` 的类型不符与箭头糖
                // （语句形态）同一落点：指向注解，不指向体内那个值。
                inferrer.set_return_annotation_span(self.tail_annotation_span);
                apply_shared_inferrer_context!(self, inferrer);
                let result = inferrer.infer_expr(expr).map_err(Box::new);
                self.imported_used.extend(inferrer.take_import_used());
                self.instantiation_requests
                    .extend(inferrer.instantiation_requests);
                self.unevaluable_const_constraints
                    .extend(inferrer.unevaluable_const_constraints);
                self.call_ownership.extend(inferrer.call_ownership);
                self.existential_coercions
                    .extend(inferrer.existential_coercions);
                self.try_expr_impls.append(&mut inferrer.try_expr_impls);
                self.overload_resolutions
                    .append(&mut inferrer.overload_resolutions);
                self.operator_dispatches
                    .extend(inferrer.operator_dispatches);
                // #389：match scrutinee 类型表随委托回流
                self.match_scrutinee_types
                    .extend(inferrer.match_scrutinee_types);
                // 调用点结果类型表随委托回流（D20 同一身份键）
                self.expr_result_types.extend(inferrer.expr_result_types);
                result
            }
        }
    }
}

/// E1116 诊断的**单一构造实现**（issue #577）：两个 Var 臂
/// （`StatementChecker::check_expr`——顶层语句 RHS，与
/// `ExpressionInferrer::infer_expr`——函数体/调用 func 位）共用，
/// 判定条件各自取本 walker 的歧义表，构造与文案单源（#509 的
/// E1002 接受集文共享先例同款——同一行为不得两臂各写一份）。
pub(super) fn ambiguous_std_export_diag(
    name: &str,
    units: &[String],
    span: crate::util::span::Span,
) -> Diagnostic {
    crate::util::diagnostic::ErrorCodeDefinition::ambiguous_std_export(name, &units.join(", "))
        .at(span)
        .build()
}

/// #286: 检查 MonoType 是否含未解析的泛型参数（TypeRef/TypeVar）。
/// 用于区分「构造器推断的悬空泛型实例」（字段还是 TypeRef 占位，合法豁免）
/// 与「实参已确定具体类型但 unify 失败」（真不匹配，必须报错）。
pub(super) fn contains_unresolved_param(t: &MonoType) -> bool {
    match t {
        MonoType::TypeRef(_) | MonoType::TypeVar(_) => true,
        MonoType::Struct(s) => s
            .fields
            .iter()
            .any(|field| contains_unresolved_param(&field.ty)),
        MonoType::Generic { args, .. } => args.iter().any(contains_unresolved_param),
        MonoType::Fn {
            params,
            return_type,
            ..
        } => params.iter().any(contains_unresolved_param) || contains_unresolved_param(return_type),
        MonoType::Union(v) | MonoType::Intersection(v) => v.iter().any(contains_unresolved_param),
        _ => false,
    }
}

/// 精化应用剥除取基类型（RFC-027 §6）——**判据单源**的共享实现。
///
/// 两个消费面：
/// - 注册期（形参位 / 返回位）：`strip_refined_value_type`（本文件方法，
///   委托到此处）；
/// - 调用点（curry 内层参数位，#523）：`ExpressionInferrer` 逐参统一前
///   剥除——注册期只剥外层参数组，内层组的精化标注原样进入统一，不剥
///   则基类型实参被假拒绝（E1002 `Expected type 'IsPositive(N)', found
///   type 'int64'`）。
///
/// 判据（与 22def888 起的两条同源路径一致）：
/// 1. 内置谓词（`is_builtin_predicate_name`，如 `Terminates`）→ **新鲜
///    类型变量**——测度/约束不参与值统一，验证归证明管道（RFC-027a）；
/// 2. 证明函数应用 `Generic{P, ..}`（如 `IsPositive(N)`）→ 其基类型
///    （`proof_fn_bases[P]`）；
/// 3. 无参形态 `TypeRef("P")`（`b: NonNegative` 经 `MonoType::from` 的
///    产物）→ 同上；普通类型名不在 `proof_fn_bases`，不受影响。
///
/// 顶层 `Refined`（已正格化形态）不在本函数职责内——solver 的
/// `strip_refined_for_unify`（RFC-027 §6.1）在统一时已透明剥除。
pub(super) fn strip_refined_with_proof_fns(
    ty: MonoType,
    proof_fn_bases: &HashMap<String, MonoType>,
    solver: &mut TypeConstraintSolver,
) -> MonoType {
    match ty {
        MonoType::Generic { ref name, .. }
            if crate::frontend::core::sema::is_builtin_predicate_name(name.bare()) =>
        {
            solver.new_var()
        }
        MonoType::Generic { ref name, .. } if proof_fn_bases.contains_key(name.bare()) => {
            proof_fn_bases.get(name.bare()).cloned().unwrap_or(ty)
        }
        MonoType::TypeRef(ref name) if proof_fn_bases.contains_key(name.bare()) => {
            proof_fn_bases.get(name.bare()).cloned().unwrap_or(ty)
        }
        other => other,
    }
}

/// 绑定注解位的谓词精化正格化（RFC-027 Phase 2.5）——**判据单源**的共享实现。
///
/// `y: SumUpTo(1, 2) = 5` 这类绑定注解里的谓词应用，从 AST 注解直接正格化为
/// `Refined { base, constraint }`：
/// 1. 内置谓词一元形态（`Terminates(m)`，RFC-027a）→ base 取**新鲜类型变量**
///    （终止性见证不约束值类型）；
/// 2. 证明函数形态（`proof_fn_bases` 命中，即「返回 `Type` 的函数」声明，
///    本地面 `add_type_definition` Phase 2.5 臂与导入面 `register_use_export`
///    同构登记）→ base 取声明首形参类型；
/// 3. 其余形态原样返回 `ann_ty`（非谓词应用的普通泛型注解不动）。
///
/// 两个消费面（同一判据，禁令三）：
/// - `StatementChecker::check_var_stmt_inner`——顶层与带 `Fn` 注解函数体的
///   绑定（`check_stmt` 走查面）；
/// - `ExpressionInferrer::infer_stmt` 的 Assign 臂——**块局部绑定**（无注解
///   块值 / if 分支 / 循环体 / spawn 体经 `infer_block` 走查到这里）。
///   #550：此前第二处直接用 raw `Generic` 形态统一，块局部绑定注解位的谓词
///   精化未发生，可满足值被 E1002 假拒绝。
///
/// 产出的 `Refined` 对统一**透明**：`TypeConstraintSolver::unify` 入口剥基
/// （`strip_refined_for_unify`，RFC-027 §6.1），调用方无须再剥。
/// 约束本身的满足性不在此消费——由证明管道消费（顶层与函数体绑定经
/// `revalidate_refined` / proof_calls，RFC-027 §11 三处义务）。
///
/// ⚠ 测度保真缺口（T2 范围，随原实现平移）：实参只收 `Type::ConstExpr`，
/// `Terminates(b)` 的 `b` 在 AST 里是 `Type::Name`，故 `constraint_args`
/// 可能为空。与证明函数路径同型限制。
pub(super) fn refine_binding_annotation(
    type_ann: &crate::ast::Type,
    ann_ty: MonoType,
    proof_fn_bases: &HashMap<String, MonoType>,
    solver: &mut TypeConstraintSolver,
) -> MonoType {
    let crate::ast::Type::Generic { name, args, .. } = type_ann else {
        return ann_ty;
    };
    if args.is_empty() {
        return ann_ty;
    }
    // RFC-027a：`Terminates(m)` 是内置谓词（无源码声明），故不在
    // `proof_fn_bases` 里——单独分支正格化为 `Refined`。
    if crate::frontend::core::sema::is_builtin_predicate_name(name) && args.len() == 1 {
        let constraint_args = annotation_args_to_const_expr(args);
        return MonoType::Refined {
            base: Box::new(solver.new_var()),
            constraint: crate::frontend::core::types::const_data::ConstExpr::Call {
                func: "Terminates".into(),
                args: constraint_args,
            },
        };
    }
    let Some(base) = proof_fn_bases.get(name) else {
        return ann_ty;
    };
    let constraint_args = annotation_args_to_const_expr(args);
    let constraint = crate::frontend::core::types::const_data::ConstExpr::Call {
        func: name.clone(),
        args: constraint_args,
    };
    MonoType::Refined {
        base: Box::new(base.clone()),
        constraint,
    }
}

/// 绑定注解谓词应用的实参 → 编译期常量表达式（不可转换的实参被跳过）。
fn annotation_args_to_const_expr(
    args: &[crate::ast::Type]
) -> Vec<crate::frontend::core::types::const_data::ConstExpr> {
    args.iter()
        .filter_map(|a| {
            if let crate::ast::Type::ConstExpr(expr) = a {
                crate::frontend::core::types::eval::const_eval::convert_expr_to_const_expr(expr)
            } else {
                None
            }
        })
        .collect()
}
