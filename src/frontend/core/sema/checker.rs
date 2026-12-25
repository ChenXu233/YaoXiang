//! 类型检查器模块
//!
//! `TypeChecker` 的构造、状态与簿记留在本文件；其余按职责分在下列子模块：
//! - `orchestration`：模块级编排（`check_module*`）、checker 装配与导出面收割；
//! - `signature`：函数与顶层绑定的签名收集；
//! - `type_registration`：类型定义注册与和类型判定；
//! - `derive`：trait 自动派生与证据来源指纹；
//! - `predicates` / `annotations` / `refinement`：RFC-027 的声明面、注解面与执行面；
//! - `interface` / `use_import` / `record_model` / `semantic_tokens`：接口实例化、
//!   导入装配、记录模型与语义 token。

use crate::frontend::core::types::eval::written_table::TypeTable;
use std::collections::{HashMap, HashSet};

use crate::ast::{classify_generic_params, Expr, GenericParamKind, Module, TypeBodyItem};
use crate::frontend::core::sema::is_builtin_predicate_name;
use crate::frontend::core::sema::predicate_resolver::PredicateResolver;
use crate::frontend::core::sema::proof::dep_graph::{
    constraint_is_terminates, refined_free_vars, RefinedScopeUnit,
};
use crate::frontend::core::sema::proof::verdict::{ProofFailure, ProofResultExt};
use crate::frontend::core::sema::record_model::{
    RecordModel, RecordParamSpace, RecordTypeParamKind,
};
use crate::frontend::core::types::const_data::{
    BinOp, ConstExpr, ConstKind, ConstValue, ConstVarDef,
};
use crate::frontend::core::types::eval::const_eval::{convert_expr_to_const_expr, ConstFunction};
use crate::frontend::core::types::eval::dependent_types::{DependentTypeEnv, SortSpace};
use crate::frontend::core::types::mono::{Shape, StructBody, StructType};
use crate::frontend::core::types::{MonoType, PolyType, TraitTable};
use crate::std::StdModule;
use std::sync::Arc;

use super::environment::ImplementationProof;
use super::environment::TypeEnvironment;
use super::inference;
use super::semantic_db;
use super::types::TypeCheckResult;
use super::Diagnostic;
use super::{add_builtin_types, add_native_function_types, add_std_traits};
use crate::frontend::core::spawn;
use crate::frontend::core::types::identity::Nominal;
use crate::util::diagnostic::DiagnosticBuilder;
use crate::util::diagnostic::ErrorCodeDefinition;
use crate::util::plan_id::PlanId;

/// 类型检查器
///
/// 负责模块级类型检查编排，协调前置收集和函数体检查
pub struct TypeChecker {
    /// 当前环境
    env: TypeEnvironment,
    /// 本模块函数的声明期类型参数名（名字 → 按声明序的参数名）。
    /// 在签名收集阶段填充（`collect_signatures`），供 `embedded_std_module_info`
    /// 随导出暴露——跨模块单态化需要被调函数的声明名。
    declared_fn_type_params: HashMap<String, Vec<String>>,
    /// 本模块函数声明的泛型形参约束（与上面的参数名声明序对齐）。
    declared_fn_type_bounds: HashMap<String, Vec<Vec<MonoType>>>,
    /// 本模块函数的**调用点实参序列**形参名（函数名 → 声明序名字；非类型形参，
    /// q=0 保留）。
    ///
    /// 用途（量词读数 / issue #533，6.9.2-B）：E1113 的槽位判据要按**调用点序列**把
    /// 实参对到形参上，而 `MonoType` 侧已丢掉形参名——名字只在声明 AST 里
    /// （`Type::runtime_value_params` 是这条序列的唯一实现）。登记面与
    /// `declared_fn_type_params` 同一次 walk（Registry 的签名收集），故正文
    /// 检查时全模块函数（含前向声明）都已在表内。
    ///
    /// 缺项 = 事实不足（未走签名收集的直构场景）：调用点因此**不判** E1113，
    /// 也不得按位置猜——宁可少报，不可错猜。跨模块两条面都已随导出携带：
    /// **函数**面经 Export::const_binders + Export::call_site_params（#539，
    /// 导入方 import_binding 按本表同构登记）；**方法**面经
    /// ModuleInfo::method_call_site_slots（#568，与 method_bindings 同一可见面，
    /// 导入方 inject_method_call_site_slots 按首登记为准注入）。
    ///
    /// 键覆盖两个被调面：函数名（`f`）与方法键（`Box.get`，issue #538——方法
    /// 注册与函数签名收集同一次 walk，方法键与 `method_bindings` 的查找键同一
    /// 构造；外部绑定方法的条目由 `register_external_method_slots` 随绑定登记
    /// 补写——issue #553 形态③）。
    declared_call_site_params: HashMap<String, CallSiteSlots>,
    /// 语句检查器
    body_checker: Option<inference::StatementChecker>,
    /// RFC-014 §项目模式：vendor 根目录（`<project>/.yaoxiang/vendor`）。
    /// 有值时转发给 body_checker——`use` 缺依赖包的 E5001 追加 install 提示。
    vendor_root: Option<std::path::PathBuf>,
    /// 语义信息收集（typecheck 阶段同时产出）
    semantic_db: semantic_db::SemanticDB,
    /// 依赖类型环境（类型族注册与查找）
    pub dependent_type_env: DependentTypeEnv,
    /// 用户模块命名空间别名表（别名 → 模块限定键），由 `use lib` / `use lib as l` 整体导入登记。
    /// 模块解析归 typecheck 所有：IR 生成直接消费此表，不再自行从 AST 重新推导。
    module_namespaces: HashMap<String, String>,
    /// RFC-004: 类型体绑定的待登记队列（类型名, 绑定, span）。
    /// pass1 收集类型定义，此时被绑函数可能尚未注册（pass2 收集签名），
    /// 故 External/DefaultExternal 延迟到 pass2 之后统一登记。
    pending_body_bindings: Vec<(String, crate::ast::TypeBodyBinding, crate::util::span::Span)>,
    /// RFC-011a: 已注册类型定义的 AST 体项（接口展开需要原始应用项；
    /// MonoType 转换会丢弃 Expr/Binding 项，故单独留存）。
    type_definition_bodies: HashMap<String, Vec<crate::ast::TypeBodyItem>>,
    /// 本模块类型定义名 → 声明语句 span（B-01 约束校验的诊断定位）。
    type_definition_spans: HashMap<String, crate::util::span::Span>,
    /// RFC-011a: 类型体中的接口实例化待决记录（阶段 2 延迟完整性检查）。
    pending_interface_instantiations: Vec<interface::PendingInterfaceInstantiation>,
    /// RFC-011a §3: 已声明方法签名 (类型名, 方法名) -> 签名。
    /// 同签名重复声明 = 覆盖 → E1100；不同签名 = 重载 → 放行。
    declared_methods: HashMap<(String, String), MonoType>,
    /// 方法身份 → 按重载 ordinal 排列的 Type-only 参数名。
    /// 只在候选真正加入重载表时登记，避免首条声明遮蔽后续合法实现。
    declared_method_type_params: HashMap<String, Vec<Vec<String>>>,
    /// 7c.3：方法声明身份（声明语句 PlanId）→ 混编 IR 名。
    ///
    /// typecheck 的**唯一权威定义名映射**：与重载候选的 IR 名在同一次登记
    ///（`add_method_overload_with_params`）算出，随 `TypeCheckResult` 交给
    /// IR 生成只读消费。键取声明语句的 PlanId（AST 结构身份，PlanId 键控同款）——
    /// `DefId` 在 lowering 尾部 `assign_defs` 才分配，typecheck 侧不存在；
    /// 按定义遍历序二次推导（旧 `method_def_ordinals` 计数器）已删。
    method_def_ir_names: HashMap<PlanId, String>,
    /// #321 W1003: 导入的本地名 → use 语句位置（pass2 use elaboration 登记，
    /// 供模块尾统一判定未使用导入；重复登记由发射处去重）。
    imported_names: Vec<(String, crate::util::span::Span)>,
    /// #321 W1003: 导入名监视集（本地名 → 报告名）。整体导入的导出成员
    /// （如 `use std.io` 后裸调 `print`）同样映射到模块别名，命中即视为导入已使用。
    import_watch: HashMap<String, String>,
    /// #321 W1003: pass2 解析路径标记的已使用名（类型/方法外部绑定等
    /// 不经 body_checker Var 推断臂的引用点），发射时与 body 侧并集。
    import_used: HashSet<String>,
    /// T3：pass2 收集的顶层值绑定占位类型（名字 → 类型）。
    ///
    /// 仅用于**函数体内的前向引用解析**——注入 body_checker 使后置绑定名可见。
    /// 不写入 `env.vars`：那里会被当作最终 `bindings` 输出，而占位类型
    /// （TypeVar）会遮蔽 pass3 推断出的真实类型。
    early_value_bindings: HashMap<String, PolyType>,
    /// #358：已声明的顶层函数名 → 签名（用于区分重复定义与合法重载）。
    declared_top_fns: HashMap<String, String>,
    /// 类型级命名空间（#522）：「名是不是谓词」的声明级事实。
    ///
    /// 由 `check_module` / `check_module_collect_all` / `collect_signatures`
    /// 的显式 `namespace` 参数注入——调用方 scan 自己可见的全部单元
    /// （单文件传自身；多文件传全集，过包含方向安全）。三个入口**不带
    /// 默认值**：漏接即编译错误，不存在默认空集的静默路径。
    type_level_namespace: super::probe::TypeLevelNamespace,
    /// 静态验证分层（L0 免 Z3 / L1 默认惰性精化+显式测度 / L2 完整精化循环终止检查）
    verify_level: crate::frontend::config::VerifyLevel,
}

/// 调用点形参名表的**条目**（E1113 的槽位判据，6.9.2-B；issue #538）。
///
/// - `names`：被调方**调用点实参序列**的形参名（声明序、拍平口径，
///   `Type::runtime_value_params`——q=0 位保留）；
/// - `const_params`：其中 **q=0（编译期值）位的名字子集**。
///
/// 两个面的 q=0 事实来源不同（判据单源指**消费点**同一，登记口各随其签名面）：
/// - 函数面的 q=0 事实以 `PolyType::const_binders` 为声明期登记口（本表登记点
///   早于 `const_binders` 解出，故函数条目的 `const_params` 留空、不被消费）；
/// - 方法面此前整段丢弃 `const_binders` ⇒ 调用点无事实可查、静默不判
///   （issue #538 的缺口），现随方法注册把 q=0 子集写进本表；外部绑定方法
///   （`Type.method = f` / 类型体 `get = f`——issue #553 形态③）的条目由
///   `register_external_method_slots` 随绑定登记补写（直读被绑函数的已登记
///   形态），显式接收者形态的实参对位偏移在判定侧按 `method_binding_call_key`
///   的接收者校验对齐（issue #553 形态①）。
/// - 导入**函数**面（issue #539）：两样事实随 Export 跨界携带
///   （`Export::const_binders` + `Export::call_site_params`，定义方已登记形态
///   直读），导入方 `import_binding` 按函数条目同款登记（`const_params`
///   留空、q=0 名以导入重建的 `PolyType::const_binders` 为登记口）。
#[derive(Debug, Clone, Default)]
pub struct CallSiteSlots {
    /// 调用点实参序列的形参名（声明序、拍平口径；q=0 位保留）
    pub names: Vec<String>,
    /// q=0（编译期值）位的名字子集（方法面消费；函数条目留空）
    pub const_params: Vec<String>,
}

/// 类型族 kind 不符统一走 E1002：两槽填**类型形态**而不是成品散文，
/// 用户可见句子全部由 locales 渲染（发射点不硬编任一语言的文案）。
fn record_family_kind_error(found: &str) -> DiagnosticBuilder {
    ErrorCodeDefinition::type_mismatch(
        "proof family (T -> Proposition)",
        &format!("data family {found}"),
    )
}

/// 未实例化模板保持 Unproven：E2031（RFC-027 §14.3）。
fn record_uninstantiated_obligation(
    record: &str,
    field: &str,
    constraint: &str,
) -> DiagnosticBuilder {
    ErrorCodeDefinition::refined_unproven(record, field, constraint)
}

/// StatementChecker 构造参数（参数对象化；#598 起**唯一构造点**）。
///
/// 字段与 [`inference::StatementChecker`] 的 `set_*` 一一对应（除 `collect_all`
/// 对应 `set_collect_all_errors` 的条件调用）。**全部注入字段必填**：删掉懒构造点
/// 后只剩一个构造调用方（`init_body_checker`），再保留 `Option` 包裹就留下了
/// 「传 None 即静默不注入」的第二形态——那正是 #598 的缺陷形状。
struct StatementCheckerBuildCtx {
    /// 收集模式（LSP 全量诊断）
    collect_all: bool,
    /// RFC-014：vendor 根目录（缺依赖包 E5001 追加 install 提示）；无项目根时为空
    vendor_root: Option<std::path::PathBuf>,
    /// 泛型类型定义模板表（内建容器 Vec/Array、运算接口与 Try 由
    /// `TypeChecker::new` 登记；用户项由 pass1 登记）
    generic_type_defs: HashMap<Nominal, super::environment::GenericTypeDef>,
    /// 方法绑定表（方法身份 → MonoType，D-1/D-2）
    method_bindings: HashMap<crate::frontend::core::types::identity::DefPath, MonoType>,
    /// 方法重载候选表（RFC-011a §3；#452：候选组连声明期形参名一起注入）
    method_overloads: HashMap<
        crate::frontend::core::types::identity::DefPath,
        super::environment::MethodOverloadCandidates,
    >,
    /// 接口实现登记表（RFC-011b；`finalize_interface_instantiations` 落用户项）
    interface_impl_registry: HashMap<String, Vec<super::environment::InterfaceImplEntry>>,
    /// 和类型登记表（RFC-010）
    sum_types: HashMap<Nominal, Vec<super::environment::SumVariantDef>>,
    /// 类型定义表（TypeRef → Struct 解析；判等 δ 展开表同源——6.9.3d）
    type_defs: TypeTable,
    /// 类型身份派生索引（身份 → 本地键）
    type_identity_index: HashMap<Nominal, String>,
    /// 证明函数基类型表（RFC-027 Phase 2.5；从 `env.vars` 派生）
    proof_fn_bases: HashMap<String, MonoType>,
    /// 谓词排除判据单一事实源（类型级命名空间谓词名，3.20.8/3.20.9——#522）
    predicate_names: HashSet<String>,
    /// 类型命名空间（`env.types` 键集，SPEC §7.1）
    type_names: HashSet<String>,
    /// 预定义常量函数表（`env.const_functions`；类型位常量函数应用的求值判据）
    const_functions: HashMap<String, crate::frontend::core::types::eval::const_eval::ConstFunction>,
    /// W1003 模块级导入名监视集（`set_import_watch` 是 extend 语义；
    /// 本注入点无既有消费次序可观察——变量登记族不经监视集读）
    import_watch: HashMap<String, String>,
}

impl TypeChecker {
    /// 创建新的类型检查器
    pub fn new(module_name: &str) -> Self {
        let mut env = TypeEnvironment::new_with_module(module_name.to_string());
        add_builtin_types(&mut env);
        add_std_traits(&mut env);
        // RFC-011b: 运算符接口声明（接口构造器形态）+ 核心默认登记
        super::operator_interfaces::register_interface_defs(&mut env);
        super::operator_interfaces::register_native_entries(&mut env);
        // RFC-011b 阶段 2: `?` 传播接口（四方法）
        super::operator_interfaces::register_try_interface_def(&mut env);
        // #391：std 签名是编译器静态资产，注册期对畸形签名硬失败——
        // 签名静态编译进二进制，坏签名等价于编译器自身 invariant 被破坏，
        // 任何测试/运行路径都必须立即大声失败，绝不静默退化。
        add_native_function_types(&mut env)
            .unwrap_or_else(|d| panic!("std native 签名注册失败: {} {}", d.code, d.message));
        super::register_native_lifecycle_traits(&mut env);
        Self::register_builtin_container_defs(&mut env);

        // std 注册表的方法绑定注入（与 orchestrator 逐文件注入同一规则）：
        // 嵌入 yx std 模块的方法（`Result.is_failure` 等）在单文件模式下
        // 也按方法调用解析。
        for (key, ty) in env.module_registry.all_method_bindings() {
            env.method_bindings.insert(key, ty);
        }

        // 注册预定义的 const 函数
        Self::register_predefined_const_functions(&mut env);

        // 初始化依赖类型环境并通过 std::assert 注册类型族
        let mut dependent_type_env = DependentTypeEnv::new();
        crate::std::assert::AssertModule.register_type_families(&mut dependent_type_env);
        // 6.9.4：裸 `assert` 的 **GammaAssume 效应**与类型族同源登记（同一
        // `AssertModule` 声明面）。生产 Γ 自本批起为 Some，效应未登记则
        // `dep_env.get_effect_spec("assert")` 恒 None——体断言事实永不注入（静默不动作）。
        // 此前只有直构测试手工建 dep_env，生产端从未接过这条线。
        for spec in crate::std::assert::AssertModule.effect_specs() {
            dependent_type_env.register_effect_spec(spec);
        }

        // 方法面的调用点槽位事实（#568）：与上面 all_method_bindings 同一可见面。
        // 单文件模式下只有 std 模块有方法条目；多文件模式由 driver 按注册表快照
        // 注入（inject_method_call_site_slots），两处同一判据。
        let mut declared_call_site_params = HashMap::new();
        for (key, slots) in env.module_registry.all_method_call_site_slots() {
            declared_call_site_params.entry(key).or_insert(slots);
        }

        Self {
            env,
            declared_fn_type_params: HashMap::new(),
            declared_fn_type_bounds: HashMap::new(),
            declared_call_site_params,
            body_checker: None,
            vendor_root: None,
            semantic_db: semantic_db::SemanticDB::new(),
            dependent_type_env,
            module_namespaces: HashMap::new(),
            pending_body_bindings: Vec::new(),
            type_definition_bodies: HashMap::new(),
            type_definition_spans: HashMap::new(),
            pending_interface_instantiations: Vec::new(),
            declared_methods: HashMap::new(),
            declared_method_type_params: HashMap::new(),
            method_def_ir_names: HashMap::new(),
            imported_names: Vec::new(),
            import_watch: HashMap::new(),
            import_used: HashSet::new(),
            early_value_bindings: HashMap::new(),
            declared_top_fns: HashMap::new(),
            type_level_namespace: super::probe::TypeLevelNamespace::default(),
            verify_level: crate::frontend::config::VerifyLevel::default(),
        }
    }

    /// 设置静态验证分层（L0 / L1 / L2）。
    pub fn set_verify_level(
        &mut self,
        level: crate::frontend::config::VerifyLevel,
    ) {
        self.verify_level = level;
    }

    /// RFC-011a: 已通过的接口实现证明（编译期，运行时擦除）。
    /// LSP/阶段 3 动态分发的类型收集据此枚举某接口的全部实现类型。
    pub fn implementation_proofs(&self) -> &[ImplementationProof] {
        &self.env.implementation_proofs
    }

    /// RFC-011b: 接口实现登记表（带类型实参维度）。
    /// 运算符查询与约束求解的唯一判据。
    pub fn interface_impl_registry(
        &self
    ) -> &HashMap<String, Vec<super::environment::InterfaceImplEntry>> {
        &self.env.interface_impl_registry
    }

    /// 注册预定义的 const 函数
    /// 这些函数用于值依赖类型的编译期求值
    /// 注册内置泛型容器的类型构造器定义（RFC-011）。
    ///
    /// `Vec(T)` / `Array(T, N)` 是**内建**类型（与 `Int`/`String` 同类），
    /// 但它们带类型参数，且值位置可当构造器用（`Vec(Int)()`、`Vec(Int)(1,2,3)`）。
    /// 此前它们既不在 `env.types`（标量表）也不在 `generic_type_defs`
    ///（只由用户 `Type` 定义填充）——于是值位置的 `Vec(Int)()` 报
    /// E1001 unknown variable 'Vec'（D6.2），类型推断也拿不到构造器形参
    /// （`Vec(Int)(1,2,3)` 不写注解时 `func_ty` 悬空成 `t49`）。
    ///
    /// 构造器体的字段表只承担一个作用：让实例化能展开成 `Generic{name,args}`。
    fn register_builtin_container_defs(env: &mut TypeEnvironment) {
        use crate::frontend::core::sema::environment::GenericTypeDef;
        use crate::frontend::core::types::mono::PolyType;
        // `Vec(T)`：运行时长度的最小地基。无具名字段（长度是内建属性）。
        for (name, params) in [("Vec", vec!["T"]), ("Array", vec!["T", "N"])] {
            let type_binders: Vec<crate::frontend::core::types::TypeVar> = (0..params.len())
                .map(crate::frontend::core::types::TypeVar::new)
                .collect();
            let body = MonoType::Generic {
                name: Nominal::flat(AsRef::<str>::as_ref(&(name)))
                    .expect("type name must be bare and non-empty"),
                args: params
                    .iter()
                    .map(|p| {
                        MonoType::TypeRef(
                            Nominal::flat(AsRef::<str>::as_ref(&(p)))
                                .expect("type name must be bare and non-empty"),
                        )
                    })
                    .collect(),
            };
            let def = GenericTypeDef {
                poly: PolyType {
                    type_binders,
                    const_binders: Vec::new(),
                    body,
                },
                type_param_names: params.iter().map(|p| p.to_string()).collect(),
                type_param_bounds: vec![Vec::new(); params.len()],
            };
            env.add_generic_type_def(name.to_string(), def);
        }
    }

    fn register_predefined_const_functions(env: &mut TypeEnvironment) {
        // 注册 factorial 函数
        let factorial = ConstFunction::new(
            "factorial".to_string(),
            vec!["n".to_string()],
            ConstExpr::If {
                condition: Box::new(ConstExpr::BinOp {
                    op: BinOp::Le,
                    left: Box::new(ConstExpr::NamedVar("n".to_string())),
                    right: Box::new(ConstExpr::Lit(ConstValue::Int(1))),
                }),
                then_branch: Box::new(ConstExpr::Lit(ConstValue::Int(1))),
                else_branch: Box::new(ConstExpr::BinOp {
                    op: BinOp::Mul,
                    left: Box::new(ConstExpr::NamedVar("n".to_string())),
                    right: Box::new(ConstExpr::Call {
                        func: "factorial".to_string(),
                        args: vec![ConstExpr::BinOp {
                            op: BinOp::Sub,
                            left: Box::new(ConstExpr::NamedVar("n".to_string())),
                            right: Box::new(ConstExpr::Lit(ConstValue::Int(1))),
                        }],
                    }),
                }),
            },
        );
        env.add_const_function("factorial".to_string(), factorial);

        // 注册 fibonacci 函数
        let fibonacci = ConstFunction::new(
            "fibonacci".to_string(),
            vec!["n".to_string()],
            ConstExpr::If {
                condition: Box::new(ConstExpr::BinOp {
                    op: BinOp::Le,
                    left: Box::new(ConstExpr::NamedVar("n".to_string())),
                    right: Box::new(ConstExpr::Lit(ConstValue::Int(1))),
                }),
                then_branch: Box::new(ConstExpr::NamedVar("n".to_string())),
                else_branch: Box::new(ConstExpr::BinOp {
                    op: BinOp::Add,
                    left: Box::new(ConstExpr::Call {
                        func: "fibonacci".to_string(),
                        args: vec![ConstExpr::BinOp {
                            op: BinOp::Sub,
                            left: Box::new(ConstExpr::NamedVar("n".to_string())),
                            right: Box::new(ConstExpr::Lit(ConstValue::Int(1))),
                        }],
                    }),
                    right: Box::new(ConstExpr::Call {
                        func: "fibonacci".to_string(),
                        args: vec![ConstExpr::BinOp {
                            op: BinOp::Sub,
                            left: Box::new(ConstExpr::NamedVar("n".to_string())),
                            right: Box::new(ConstExpr::Lit(ConstValue::Int(2))),
                        }],
                    }),
                }),
            },
        );
        env.add_const_function("fibonacci".to_string(), fibonacci);
    }

    /// 获取环境引用
    /// 本模块声明的**函数类型参数名表**快照（名字 → 按声明序的参数名）。
    ///
    /// 跨模块调用的单态化需要被调函数的声明名（否则签名里的 `TypeRef("A")`
    /// 无人绑定）；`embedded_std_module_info` 借此把名字随导出一并暴露。
    pub fn generic_fn_type_params_snapshot(&self) -> HashMap<String, Vec<String>> {
        // 签名收集阶段（`collect_signatures`）填的是 `declared_fn_type_params`；
        // 函数体检查后 `body_checker` 里也有一份更全的。两处合并，后者优先。
        let mut out = self.declared_fn_type_params.clone();
        if let Some(c) = self.body_checker.as_ref() {
            out.extend(c.generic_fn_type_params_snapshot());
        }
        out
    }

    /// 本模块函数泛型形参约束的快照（名字 → 与 type_params 对齐的 bounds）。
    pub fn generic_fn_type_bounds_snapshot(&self) -> HashMap<String, Vec<Vec<MonoType>>> {
        let mut out = self.declared_fn_type_bounds.clone();
        if let Some(c) = self.body_checker.as_ref() {
            out.extend(c.generic_fn_type_bounds_snapshot());
        }
        out
    }

    /// 调用点槽位名表的**导出面读取口**（E1113 跨模块接线，issue #539）。
    ///
    /// 只读本表已登记形态（`collect_function_signature` 的产物），不重新推导
    /// ——与 `generic_fn_type_params_snapshot` 同一条「导出面直读登记形态」
    /// 纪律。`None` = 该名字没有槽位条目（无参绑定 / 常量 / 方法键不在此表）。
    pub fn call_site_slot(
        &self,
        name: &str,
    ) -> Option<CallSiteSlots> {
        self.declared_call_site_params.get(name).cloned()
    }

    /// 方法面的**调用点槽位事实**出口（#568）：方法身份投影 → 槽位表。
    ///
    /// 只导出**方法条目**：方法集合以 env.method_bindings 的键为权威（方法身份
    /// 的单一登记口），再按同一投影回查槽位表——不按字符串拆名、不新增平行表。
    /// 消费面 = Registry 的方法可见面（ModuleInfo::method_call_site_slots →
    /// 导入方 inject_method_call_site_slots）。
    pub fn method_call_site_slots(&self) -> HashMap<String, CallSiteSlots> {
        self.env
            .method_bindings
            .keys()
            .filter_map(|key| {
                let projected = key.project();
                self.declared_call_site_params
                    .get(&projected)
                    .map(|slots| (projected, slots.clone()))
            })
            .collect()
    }

    /// 导入方注入方法面的调用点槽位事实（#568）。
    ///
    /// 可见面与 method_bindings 相同（注册表全部模块）；条目按**首登记为准**
    /// （与本地声明口 or_insert 同口径：重载方法不互相覆盖槽位事实）。
    pub fn inject_method_call_site_slots(
        &mut self,
        facts: HashMap<String, CallSiteSlots>,
    ) {
        for (key, slots) in facts {
            self.declared_call_site_params.entry(key).or_insert(slots);
        }
    }

    pub fn env(&mut self) -> &mut TypeEnvironment {
        &mut self.env
    }

    /// 注入 vendor 根目录（RFC-014 §项目模式）。
    ///
    /// 须在 `check_module` 前调用；`check_module` 初始化 body_checker 时
    /// 转发，`use` 缺依赖包的 E5001 据此追加 `yaoxiang install` 提示。
    pub fn set_vendor_root(
        &mut self,
        root: std::path::PathBuf,
    ) {
        self.vendor_root = Some(root);
    }

    /// 获取模块名称
    pub fn module_name(&self) -> &str {
        &self.env.module_name
    }

    /// 添加错误
    fn add_error(
        &mut self,
        error: Diagnostic,
    ) {
        self.env.errors.add_error(error);
    }

    /// 检查是否有错误
    pub fn has_errors(&self) -> bool {
        self.env.errors.has_errors()
    }

    /// 添加变量绑定
    pub fn add_var(
        &mut self,
        name: String,
        poly: PolyType,
    ) {
        self.env.add_var(name, poly);
    }

    /// 获取错误列表
    pub fn errors(&self) -> &[Diagnostic] {
        self.env.errors.errors()
    }

    /// 检查单个语句（委托给 StatementChecker）
    pub fn check_stmt(
        &mut self,
        stmt: &crate::ast::Stmt,
    ) -> Result<(), Box<Diagnostic>> {
        self.body_checker_mut().check_stmt(stmt)
    }
}

/// 提取绑定值的函数体（判定已由调用方完成，这里只取形态）：
/// `Lambda` 恒为函数体；`Block` 在是函数定义时才是（值块返回 None）。
/// `pub(crate)`：probe.rs 的谓词声明形态识别（`predicate_decl_shape`，
/// 第零遍与 namespace scan 的共享单点）同样消费。
pub(crate) fn extract_fn_body(value: Option<&crate::ast::Expr>) -> Option<&crate::ast::Block> {
    match value? {
        crate::ast::Expr::Lambda { body, .. } => Some(body.as_ref()),
        crate::ast::Expr::Block(block) => Some(block),
        _ => None,
    }
}

mod annotations;
mod derive;
mod interface;
mod orchestration;
mod predicates;
mod record_model;
mod refinement;
mod semantic_tokens;
mod signature;
mod type_registration;
mod use_import;

#[cfg(test)]
mod tests;
