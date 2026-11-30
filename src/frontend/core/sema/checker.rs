//! 类型检查器模块
//!
//! 包含 TypeChecker 的完整实现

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
use crate::frontend::core::types::{MonoType, PolyType, TraitTable};
use crate::std::StdModule;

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
    /// 本模块函数的**调用点实参序列**形参名（函数名 → 声明序名字；非类型形参，
    /// q=0 保留）。
    ///
    /// 用途（D62 / issue #533，6.9.2-B）：E1113 的槽位判据要按**调用点序列**把
    /// 实参对到形参上，而 `MonoType` 侧已丢掉形参名——名字只在声明 AST 里
    /// （`Type::runtime_value_params` 是这条序列的唯一实现）。登记面与
    /// `declared_fn_type_params` 同一次 walk（Registry 的签名收集），故正文
    /// 检查时全模块函数（含前向声明）都已在表内。
    ///
    /// 缺项 = 事实不足（未走签名收集的直构场景；方法面的**跨模块方法导入**
    /// ——#553 face ④ / #539 轴，方法槽位尚无跨界载体）：调用点因此**不判**
    /// E1113，也不得按位置猜——宁可少报，不可错猜。导入**函数**面的事实已随
    /// Export 跨界携带（#539：`Export::const_binders` + `Export::call_site_params`，
    /// 导入方 `import_binding` 按本表同构登记），不再属于缺项。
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
    /// RFC-011a: 类型体中的接口实例化待决记录（阶段 2 延迟完整性检查）。
    pending_interface_instantiations: Vec<PendingInterfaceInstantiation>,
    /// RFC-011a §3: 已声明方法签名 (类型名, 方法名) -> 签名。
    /// 同签名重复声明 = 覆盖 → E1100；不同签名 = 重载 → 放行。
    declared_methods: HashMap<(String, String), MonoType>,
    /// 7c.3：方法声明身份（声明语句 PlanId）→ 混编 IR 名。
    ///
    /// typecheck 的**唯一权威定义名映射**：与重载候选的 IR 名在同一次登记
    ///（`add_method_overload_with_params`）算出，随 `TypeCheckResult` 交给
    /// IR 生成只读消费。键取声明语句的 PlanId（AST 结构身份，D20 同款）——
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
    /// 类型级命名空间（WBS 3.20.9 / #522）：「名是不是谓词」的声明级事实。
    ///
    /// 由 `check_module` / `check_module_collect_all` / `collect_signatures`
    /// 的显式 `namespace` 参数注入——调用方 scan 自己可见的全部单元
    /// （单文件传自身；多文件传全集，过包含方向安全）。三个入口**不带
    /// 默认值**：漏接即编译错误，不存在默认空集的静默路径。
    type_level_namespace: super::probe::TypeLevelNamespace,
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

/// B.2b 的 kind oracle：记录模型模板面用环境事实定种，调用面用 AST 定种。
///
/// proof family = 谓词应用 / 谓词定义 / Proof 空间类型族；data family = 已声明
/// 类型 / 泛型类型定义 / Data 空间类型族。未解析的名字保持 Unknown，由调用点
/// 的 E2031 或 kind 检查决定，不在这里猜。
#[derive(Clone, Copy)]
pub(super) enum RecordKindOracle<'a> {
    Environment {
        types: &'a TypeTable,
        generic_type_defs: &'a HashMap<Nominal, super::environment::GenericTypeDef>,
        predicate_defs: &'a HashMap<String, super::predicate_resolver::PredicateDef>,
        namespace_predicates: &'a HashSet<String>,
        dep_env: &'a DependentTypeEnv,
    },
}

impl<'a> RecordKindOracle<'a> {
    /// 定种一个族实参名；未解析的名字为 Unknown。
    fn space_of(
        &self,
        name: &str,
    ) -> RecordParamSpace {
        let (types, generic_type_defs, predicate_defs, predicates, dep_env) = match self {
            Self::Environment {
                types,
                generic_type_defs,
                predicate_defs,
                namespace_predicates,
                dep_env,
            } => (
                *types,
                *generic_type_defs,
                *predicate_defs,
                *namespace_predicates,
                Some(*dep_env),
            ),
        };
        if predicates.contains(name)
            || predicate_defs.contains_key(name)
            || dep_env
                .and_then(|env| env.type_family_space(name))
                .is_some_and(|space| space == SortSpace::Proof)
        {
            return RecordParamSpace::Proof;
        }
        if types.contains_written(name)
            || types
                .resolve_written(name)
                .is_some_and(|identity| generic_type_defs.contains_key(&identity))
            || MonoType::from_builtin_name(name).is_some()
            || dep_env
                .and_then(|env| env.type_family_space(name))
                .is_some_and(|space| space == SortSpace::Data)
        {
            return RecordParamSpace::Data;
        }
        RecordParamSpace::Unknown
    }

    /// proof family 模板位是否绑定了 data family（kind 不符）；命中返回该实参名。
    ///
    /// `actuals` 与 `model.type_params` 逐位对齐；`None` 表示该位实参不是可解析
    /// 的类型族名（字面量 / 复合表达式），不做 kind 判定。
    fn family_kind_error(
        &self,
        model: &RecordModel,
        actuals: &[Option<String>],
    ) -> Option<String> {
        for (index, param) in model.type_params.iter().enumerate() {
            if !matches!(param.kind, RecordTypeParamKind::Family { .. }) {
                continue;
            }
            let Some(actual) = actuals.get(index).and_then(Option::as_deref) else {
                continue;
            };
            if self.space_of(actual) == RecordParamSpace::Data {
                return Some(actual.to_string());
            }
        }
        None
    }
}

/// 类型族 kind 不符统一走 E1002（D1）：两槽填**类型形态**而不是成品散文，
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

/// StatementChecker 构造差集参数（WBS 5.4.1：两处构造点的注入清单合一）。
///
/// 两处构造点（`init_body_checker` 主构造点、`body_checker_mut` 懒构造点）
/// 经 [`TypeChecker::build_statement_checker`] 走同一构造；共同注入面（8 张
/// 表，实参表达式逐字同源）在构造点内部一次登记，本结构承载两份清单的
/// **差集**——主构造点传实值，懒构造点传 `None`/`false`（= 改前懒构造点
/// 不注入、字段停在 `new()` 缺省的现状，含其已知缺陷行为；缺陷证据与修复
/// 路径见 `body_checker_mut` 懒构造分支的注释）。与既有 `SpawnCollectCtx`/
/// `TokenCollectCtx` 参数对象同型，但承载的是**拥有权**构造实参而非遍历期
/// 借用上下文；字段与 [`inference::StatementChecker`] 的 `set_*` 一一对应
/// （除 `collect_all` 对应 `set_collect_all_errors` 的条件调用）。
struct StatementCheckerBuildCtx {
    /// 收集模式（LSP 全量诊断）；懒构造点恒 `false`——现状即不注入
    collect_all: bool,
    /// RFC-014：vendor 根目录（缺依赖包 E5001 追加 install 提示）
    vendor_root: Option<std::path::PathBuf>,
    /// 泛型类型定义模板表（内建容器 Vec/Array、运算接口与 Try 由
    /// `TypeChecker::new` 登记；用户项由 pass1 登记）
    generic_type_defs: Option<HashMap<Nominal, super::environment::GenericTypeDef>>,
    /// 方法绑定表（方法身份 → MonoType，D-1/D-2）
    method_bindings: Option<HashMap<crate::frontend::core::types::identity::DefPath, MonoType>>,
    /// 方法重载候选表（RFC-011a §3；#452：候选组连声明期形参名一起注入）
    method_overloads: Option<
        HashMap<
            crate::frontend::core::types::identity::DefPath,
            super::environment::MethodOverloadCandidates,
        >,
    >,
    /// 接口实现登记表（RFC-011b；`finalize_interface_instantiations` 落用户项）
    interface_impl_registry: Option<HashMap<String, Vec<super::environment::InterfaceImplEntry>>>,
    /// 和类型登记表（RFC-010）
    sum_types: Option<HashMap<String, Vec<super::environment::SumVariantDef>>>,
    /// 类型定义表（TypeRef → Struct 解析；判等 δ 展开表同源——6.9.3d）
    type_defs: Option<TypeTable>,
    /// 类型身份派生索引（身份 → 本地键）
    type_identity_index: Option<HashMap<Nominal, String>>,
    /// 证明函数基类型表（RFC-027 Phase 2.5；主构造点从 `env.vars` 派生）
    proof_fn_bases: Option<HashMap<String, MonoType>>,
    /// 谓词排除判据单一事实源（类型级命名空间谓词名，3.20.8/3.20.9——#522）
    predicate_names: Option<HashSet<String>>,
    /// 类型命名空间（`env.types` 键集，SPEC §7.1）
    type_names: Option<HashSet<String>>,
    /// W1003 模块级导入名监视集（`set_import_watch` 是 extend 语义；
    /// 本注入点无既有消费次序可观察——变量登记族不经监视集读）
    import_watch: Option<HashMap<String, String>>,
}

/// 取顶层语句的函数**名与签名**（值/HOF 绑定也算函数）。
///
/// 签名用字符串形态：只用于等值比较，不需要结构化。
impl TypeChecker {
    fn top_level_fn_signature(
        &self,
        stmt: &crate::ast::Stmt,
    ) -> Option<(String, String)> {
        use crate::ast::{Expr, StmtKind};
        let StmtKind::Assign {
            target,
            type_annotation,
            value,
            ..
        } = &stmt.kind
        else {
            return None;
        };
        let Expr::Var(name, _) = target.as_ref() else {
            return None;
        };
        let is_fn = value.as_ref().is_some_and(|v| {
            matches!(v.as_ref(), Expr::Lambda { .. })
                || Expr::block_binding_is_function(type_annotation.as_ref(), Some(v.as_ref()))
        });
        if !is_fn {
            return None;
        }
        // 签名 = 参数类型（含返回位）。
        //
        // 形参从注解的 `Type::Fn` 链拍平（6.5.2：语句不再另存形参表），
        // 它区分 `Array(Int)` 与 `Array(Float)`；无参数时退到类型注解自身。
        // 注意：不能用 `{:?}` 格式化 `Type`——它含 `Span`，同一签名在不同
        // 位置会得到不同字符串。用 `MonoType::type_name()` 取纯类型名。
        let type_name_of = |t: &crate::ast::Type| self.mono_from_annotation(t).type_name();
        let signature = type_annotation
            .as_ref()
            .map(crate::ast::Type::fn_params_flat)
            .unwrap_or_default();
        let sig = if !signature.is_empty() {
            signature
                .iter()
                .map(|p| {
                    p.ty.as_ref()
                        .map(type_name_of)
                        .unwrap_or_else(|| "_".to_string())
                })
                .collect::<Vec<_>>()
                .join(",")
        } else {
            type_annotation
                .as_ref()
                .map(type_name_of)
                .unwrap_or_default()
        };
        Some((name.clone(), sig))
    }
}

/// RFC-011a: 类型体应用项 `Animal(Dog)` 的待决接口实例化。
struct PendingInterfaceInstantiation {
    impl_type: String,
    interface_name: String,
    args: Vec<crate::ast::Type>,
    span: crate::util::span::Span,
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

        Self {
            env,
            declared_fn_type_params: HashMap::new(),
            declared_call_site_params: HashMap::new(),
            body_checker: None,
            vendor_root: None,
            semantic_db: semantic_db::SemanticDB::new(),
            dependent_type_env,
            module_namespaces: HashMap::new(),
            pending_body_bindings: Vec::new(),
            type_definition_bodies: HashMap::new(),
            pending_interface_instantiations: Vec::new(),
            declared_methods: HashMap::new(),
            method_def_ir_names: HashMap::new(),
            imported_names: Vec::new(),
            import_watch: HashMap::new(),
            import_used: HashSet::new(),
            early_value_bindings: HashMap::new(),
            declared_top_fns: HashMap::new(),
            type_level_namespace: super::probe::TypeLevelNamespace::default(),
        }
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

    /// 检查整个模块
    ///
    /// 在收集模式下，将收集所有错误后统一返回。
    ///
    /// `namespace`：本单元可见的类型级命名空间（`probe::TypeLevelNamespace`
    /// ——「名是不是谓词」的声明级事实，WBS 3.20.9 / #522）。单文件入口传
    /// `scan_one(module)`；多文件入口传全部单元的 scan 并集。无默认值——
    /// 漏接即编译错误，不存在默认空集的静默路径。
    pub fn check_module(
        &mut self,
        module: &Module,
        namespace: &super::probe::TypeLevelNamespace,
    ) -> TypeCheckResult {
        self.type_level_namespace = namespace.clone();
        self.check_module_impl(module, false)
    }

    /// 检查整个模块（收集所有错误模式）
    ///
    /// 启用错误收集模式后，类型检查器会尽可能多地收集错误，
    /// 而不是在第一个错误处停止。适用于 LSP 诊断场景。
    pub fn check_module_collect_all(
        &mut self,
        module: &Module,
        namespace: &super::probe::TypeLevelNamespace,
    ) -> TypeCheckResult {
        self.type_level_namespace = namespace.clone();
        self.check_module_impl(module, true)
    }

    /// 仅收集模块的顶层签名（RFC-029 多文件编排）。
    ///
    /// 跑 pass1（类型定义）+ pass2（函数/绑定签名），**不检查函数体**。
    /// 用于在构建 Registry 时提取每个文件顶层绑定的真实 `MonoType`。
    /// 函数体里的跨文件引用留到完整三遍（pass3）才检查，彼时 Registry 已就绪。
    ///
    /// `namespace`：Registry 阶段的谓词名可见面（WBS 3.20.9 / #522）。
    /// 本方法**不执行第零遍**（`env.predicate_defs` 在此阶段为空）、导入
    /// 也未并——谓词判定只能走声明级 namespace，调用方（driver 的
    /// Registry 臂 / 嵌入 std）须传全部可见单元的 scan 并集。
    pub fn collect_signatures(
        &mut self,
        module: &Module,
        namespace: &super::probe::TypeLevelNamespace,
        predicate_defs: &std::collections::HashMap<
            String,
            crate::frontend::core::sema::predicate_resolver::PredicateDef,
        >,
    ) {
        self.type_level_namespace = namespace.clone();
        // 导入面先成形（WBS 4.9.10 D-5）：pass2 的方法登记要按它定身份，
        // 漏建会让签名收集把本单元类型的方法落进无模块键位（静默错配）。
        self.env.install_import_face(module);
        // H1：先补种本单元谓词表，使 pass1 的记录模型分类看到内联命题体
        //（`Pos(v)` → `v > 0`），而不是 `Call{Pos,[v]}`。
        for (name, def) in predicate_defs {
            self.env.predicate_defs.insert(name.clone(), def.clone());
        }
        // pass1: 类型定义
        for stmt in &module.items {
            // #324：模块级阶段挂当前语句 span，诊断自动获得位置
            let _module_span_guard = crate::util::diagnostic::push_current_span(stmt.span);
            if let crate::ast::StmtKind::TypeDefinition {
                name,
                type_annotation,
                definition,
                ..
            } = &stmt.kind
            {
                self.add_type_definition(name, definition, type_annotation.as_ref(), stmt.span);
            }
            // RFC-010：`unsafe {}` 内的类型定义提升到本作用域（块外可用）
            let mut hoisted = Vec::new();
            self.collect_unsafe_type_defs(stmt, &mut hoisted);
            for (name, definition, annotation, span) in hoisted {
                self.add_type_definition(&name, &definition, annotation.as_ref(), span);
            }
        }
        // pass2: 函数/绑定签名（使其可被前向引用）
        for stmt in &module.items {
            // #324：模块级阶段挂当前语句 span，诊断自动获得位置
            let _module_span_guard = crate::util::diagnostic::push_current_span(stmt.span);
            self.collect_function_signature(stmt);
        }
        // 记录本模块每个函数的**声明期类型参数名**（按声明序）。
        //
        // 放在签名收集阶段：`embedded_std_module_info` 只跑这一步（不跑函数体），
        // 却需要把名字随导出一并暴露——跨模块调用（`list.len(v)`）的单态化
        // 依赖它们绑定签名里的 `TypeRef("A")`。
        {
            use crate::ast::{GenericParamKind, StmtKind};
            for stmt in &module.items {
                if let StmtKind::Assign {
                    target,
                    type_annotation,
                    ..
                } = &stmt.kind
                {
                    if let crate::ast::Expr::Var(name, _) = target.as_ref() {
                        // 参数位来自 `Type::Fn.params`（`fn_params_flat` 是唯一
                        // 取用入口，递归拍平全部 curry 组）。判据单点：
                        // `classify_generic_params` 收全量泛型形态——
                        // MetaType `(T: Type)`、接口约束 `(T: Add)`（RFC-011b）、
                        // const 候选 `(N: Int)`、类型级函数、Tuple 全 trait——
                        // 与 `StatementChecker` 同源，不再各写一份 matches!。
                        let params = type_annotation
                            .as_ref()
                            .map(crate::ast::Type::fn_params_flat)
                            .unwrap_or_default();
                        let generic_params = crate::ast::classify_generic_params(
                            &params,
                            &|n| super::probe::is_trait_bound_name(n, |x| self.env.has_trait(x)),
                            &super::probe::SemanticProbe,
                        );
                        // Const 候选过 RFC-011 §4.1 两步判定的第二步（精筛）：
                        // fn_params_flat 把全部 curry 组拍平，值参数段的
                        // `(n: Int)` 同样是 CONST_PARAM_TYPES 候选——只有成为 q=0
                        // 绑定（`quantity == Some(Zero)`）的候选才是真 const 泛型，
                        // 落空者不得进名字表（普通函数不填表 ⇒ 跨单元走既有路径）。
                        // 谓词应用的实参位是编译期表达式不是类型引用，照 RFC-027a 排除。
                        // 扫描面 = **整棵 `type_annotation`**（SPEC type-system §7.1：
                        // 「类型位置」指声明中的全部 `Type` 子树）。此前只扫返回位 +
                        // 返回位内层 Fn 的形参，漏掉本层形参自己的标注——`f: (N: Int, M: N)
                        // -> Int` 的 `N` 因此判不出 const 用途。判定单点是唯一分类器：
                        // 本面注入命名空间（`env.types` 的键，SPEC §7.1 的「已声明类型」
                        // 口径，与函数体面 `type_names` 同一集合）与谓词（声明级类型级
                        // 命名空间）两个问答，结论落在 `Param::quantity` 上。
                        let resolved_params = {
                            let cls = crate::ast::ParamClassifier {
                                is_const_param_type: &|n| {
                                    crate::frontend::core::sema::probe::is_const_param_type_name(n)
                                },
                                is_type_name: &|n| self.is_declared_type_name(n),
                                is_predicate: &|n| self.is_predicate_application(n),
                            };
                            let type_positions: Vec<&crate::ast::Type> =
                                type_annotation.iter().collect();
                            crate::ast::resolve_param_quantities(&params, &type_positions, &cls)
                        };
                        let names: Vec<String> = generic_params
                            .iter()
                            .filter(|p| {
                                matches!(p.kind, GenericParamKind::Type)
                                    || (matches!(p.kind, GenericParamKind::Const { .. })
                                        && resolved_params.iter().any(|rp| {
                                            rp.name == p.name
                                                && rp.quantity == Some(crate::ast::Quantity::Zero)
                                        }))
                            })
                            .map(|p| p.name.clone())
                            .collect();
                        if !names.is_empty() {
                            self.declared_fn_type_params
                                .entry(name.clone())
                                .or_insert(names);
                        }
                    }
                }
            }
        }

        // RFC-004: 函数签名就位后登记类型体绑定
        self.flush_pending_body_bindings();
    }

    /// StatementChecker 唯一构造点（WBS 5.4.1）：两处构造点共用的注入清单。
    ///
    /// 共同注入面（改前两构造点逐字重复的 8 张表）在此一次登记；差集注入面
    /// 由 [`StatementCheckerBuildCtx`] 显式承载——主构造点传实值，懒构造点传
    /// `None`/`false`（= 改前懒构造点不注入、字段停在 `new()` 缺省的现状）。
    /// 除 `set_import_watch`（extend 语义）外各 setter 均为字段赋值，注入
    /// 次序不构成观察面。
    fn build_statement_checker(
        &mut self,
        ctx: StatementCheckerBuildCtx,
    ) -> inference::StatementChecker {
        // 6.9.4 P6（**唯一行为翻转点**）：生产 Γ 从 None 变 Some——分支守卫与裸
        // `assert` 的常量等式事实自此进入 q=0 槽的证据判定（此前单测可达、
        // 用户不可达）。两构造点同源（改前 init_body_checker 与 body_checker_mut
        // 的构造实参逐字相同）。
        let trait_table = self.env.trait_table.clone();
        let mut body_checker = inference::StatementChecker::new(
            self.env.solver(),
            Some(crate::frontend::core::sema::proof::assumptions::FlowSensitiveGamma::new()),
            self.dependent_type_env.clone(),
            trait_table,
        );
        // —— 共同注入面 ——
        // 方法身份的解析表（D-5）：表达式推断器的唯一身份入口
        body_checker.set_import_face(self.env.import_face.clone());
        // native 函数签名表；#577 裸名歧义短名表（Var 臂 E1116 判据）；
        // #387 arity 区间表；#454 形参名表（命名实参按名绑定的唯一来源）——
        // 四表随 `add_native_function_types` 同源灌装，随签名面同源传递
        body_checker.set_native_signatures(self.env.native_signatures.clone());
        body_checker.set_ambiguous_std_short_names(self.env.ambiguous_std_short_names.clone());
        body_checker.set_native_arities(self.env.native_arity.clone());
        body_checker.set_native_param_names(self.env.native_param_names.clone());
        // E1113（6.9.2-B）：调用点形参名表随签名面同源注入
        body_checker.set_declared_call_site_params(self.declared_call_site_params.clone());
        // 模块注册表（函数体/块作用域 use）；#396 模块别名集合——
        // 模块成员缺失报 E1043 而非 E1042
        body_checker.set_module_registry(self.env.module_registry.clone());
        body_checker.set_module_aliases(self.env.module_aliases.clone());
        // —— 差集注入面（显式参数；None = 不注入，字段停在 `new()` 缺省）——
        if let Some(vendor_root) = ctx.vendor_root {
            // RFC-014：vendor 根注入——缺依赖包的 E5001 追加 install 提示
            body_checker.set_vendor_root(vendor_root);
        }
        if let Some(defs) = ctx.generic_type_defs {
            body_checker.set_generic_type_defs(defs);
        }
        if let Some(bindings) = ctx.method_bindings {
            // 方法绑定表与方法重载候选表（键都是方法身份，D-1/D-2）
            body_checker.set_method_bindings(bindings);
        }
        if let Some(overloads) = ctx.method_overloads {
            body_checker.set_method_overloads(overloads);
        }
        if let Some(registry) = ctx.interface_impl_registry {
            // RFC-011b: 接口实现登记表（finalize_interface_instantiations 已落表）
            body_checker.set_interface_impl_registry(registry);
        }
        if let Some(sum_types) = ctx.sum_types {
            body_checker.set_sum_types(sum_types);
        }
        if let Some(type_defs) = ctx.type_defs {
            body_checker.set_type_defs(type_defs);
        }
        if let Some(index) = ctx.type_identity_index {
            body_checker.set_type_identity_index(index);
        }
        if let Some(bases) = ctx.proof_fn_bases {
            body_checker.set_proof_fn_bases(bases);
        }
        if let Some(names) = ctx.predicate_names {
            body_checker.set_predicate_names(names);
        }
        if let Some(names) = ctx.type_names {
            body_checker.set_type_names(names);
        }
        if let Some(watch) = ctx.import_watch {
            // #321 W1003：模块级导入名监视集（函数体级 use 由
            // process_use_stmt 自行登记）；extend 语义
            body_checker.set_import_watch(watch);
        }
        if ctx.collect_all {
            body_checker.set_collect_all_errors(true);
        }
        body_checker
    }

    /// 构建并安装函数体检查器（check_module_impl 与 #397 导出面收割共用）。
    ///
    /// 检查器本体经 [`Self::build_statement_checker`] 单点构造（差集 13 表
    /// 全量传实值）；本函数在其上同步两样东西：
    /// ① `env.vars`（native 短名标注为「导入」，避免 E2010 误报）；
    /// ② T3 顶层值绑定占位（前向引用名字可见，pass3/收割执行到时覆盖）。
    /// （W1003 模块级导入名监视集随构造差集注入面传入。）
    fn init_body_checker(
        &mut self,
        collect_all: bool,
    ) {
        // 双表分工（3.20.8 收单点，3.20.9 起来源换声明级——#522）：
        //
        // 1. `proof_fn_bases`——证明函数基类型表（RFC-027 Phase 2.5）：
        //    「返回 Type 的函数名 → 其基类型」。消费者是**剥精化取基类型**
        //    （inference/statements.rs 的 `strip_refined_value_type` 与证明函数
        //    `Refined { base, .. }` 正格化），需要 MonoType 值，不是排除判据。
        // 2. `predicate_names`——谓词名字集，**谓词排除判据的单一事实源**：
        //    即注入的类型级命名空间（`probe::TypeLevelNamespace`，内置谓词
        //    名 ∪ 全部可见单元的谓词声明名）。与 A 面（`collect_signatures`
        //    与 `collect_function_signature` 两个 `used_as_const_in_annotation`
        //    调用点）同一判定（`is_predicate_application` 现即 namespace
        //    查询），by construction 同源。消费者：inference/statements.rs
        //    const 用途精筛的 `is_predicate`——谓词应用的实参位是编译期
        //    表达式（值）不是类型引用，不得计入 const 泛型用途（RFC-027a）。
        //    3.20.9 前这里是「内置谓词 / `predicate_defs` / `env.vars` 三源
        //    并集逐名过滤」的检查期计算——Registry 阶段三臂不完整导致 #522
        //    假拒绝，已整体退役。
        let proof_fn_bases: HashMap<String, MonoType> = self
            .env
            .vars
            .iter()
            .filter_map(|(name, poly)| {
                if let MonoType::Fn {
                    params,
                    return_type,
                } = &poly.body
                {
                    if matches!(return_type.as_ref(), MonoType::MetaType { .. }) {
                        return params.first().map(|base| (name.clone(), base.clone()));
                    }
                }
                None
            })
            .collect();
        let predicate_names: HashSet<String> = self.type_level_namespace.predicates.clone();
        // SPEC §7.1：「被引用按命名空间解析」——类型命名空间与谓词集同一注入点，
        // 供唯一分类器回答「名字是类型还是编译期值参数」。注入面是 `env.types`
        // （本单元可见的**已声明类型**：用户声明类型 + use 导入的类型导出）；内置标量名
        // （`Int`/`Bool`/…）不经此表解析（`MonoType::from_builtin_name` 承担），
        // 故不在注入面内——**本表不含内置名**是事实，不是遗漏（SPEC §7.1 第 2 条的
        // 字面口径；放宽的代价与未裁决点见 `const_param::used_as_const_in_annotation`）。
        // 同一集合就是 checker 三面 `is_declared_type_name` 的回答——四处同源。
        let type_names: HashSet<String> = self.env.declared_type_names.clone();
        let body_checker = self.build_statement_checker(StatementCheckerBuildCtx {
            collect_all,
            vendor_root: self.vendor_root.clone(),
            generic_type_defs: Some(self.env.generic_type_defs.clone()),
            method_bindings: Some(self.env.method_bindings.clone()),
            method_overloads: Some(self.env.method_overloads.clone()),
            interface_impl_registry: Some(self.env.interface_impl_registry.clone()),
            sum_types: Some(self.env.sum_types.clone()),
            // 类型定义表与 `env.types` **同型**（6.9.3d）：判等判定点的 δ 展开
            // 表直接复用这张注入表，不再剥成 `MonoType` 体——那样判等还得
            // 另造一张同内容表。
            type_defs: Some(self.env.types.clone()),
            type_identity_index: Some(self.env.type_identity_index().clone()),
            proof_fn_bases: Some(proof_fn_bases),
            predicate_names: Some(predicate_names),
            type_names: Some(type_names),
            import_watch: Some(self.import_watch.clone()),
        });
        *self.body_checker_mut() = body_checker;

        // 将环境中的变量同步到 body_checker。
        //
        // 标注为「导入」：`env.vars` 里既有本文件的声明，也有
        // `add_native_function_types` 注入的 std native 短名（如 `ok`/`err`）。
        // 后者不是本文件的绑定——若不区分，用户写 `ok = ...` 会被 spec §4.3
        // 判定看成「重赋值不可变变量」→ 误报 E2010。
        // #414：use 登记的本地名（imported_names）同样按导入注入——pass3 的
        // 导入冲突判定（E5006/E5008）靠 `imported` 旗标区分「本文件绑定」与
        // 「本 use 语句的 pass2 预登记」，否则首条 use 就会撞上自己的同步产物。
        let use_local_names: Vec<String> =
            self.imported_names.iter().map(|(n, _)| n.clone()).collect();
        for (name, poly) in self.env.vars.clone() {
            // #577：native 短名的全集 = native_signatures 短名键 ∪ 歧义短名表——
            // 后者是本循环「注册过短名但被 #577 跳过三表」的那部分（std.list.next
            // 等）。判定必须并上它：std 单元体内对同名顶层函数绑定的赋值目标
            // （list.yx reduce 的 `next = f(acc, ..)`）依赖 imported 旗标豁免
            // E2010（见上注释）——只查 native_signatures 会因跳过注册而把这类
            // 条目误标成本文件绑定，改判重赋值报 E2010（std 嵌入单元全红）。
            let is_native = self.env.native_signatures.contains_key(&name)
                || self.env.ambiguous_std_short_names.contains_key(&name);
            if is_native || use_local_names.iter().any(|n| n == &name) {
                self.body_checker_mut().add_imported_var(name, poly);
            } else {
                self.body_checker_mut().add_var(
                    name,
                    poly,
                    false,
                    crate::util::span::Span::default(),
                );
            }
        }

        // T3：把 pass2 收集的顶层值绑定占位也注入 body_checker，
        // 使函数体内对后置绑定的引用（前向引用）能解析到名字。
        // pass3 执行到该语句时会重新推断并覆盖占位类型。
        for (name, poly) in self.early_value_bindings.clone() {
            self.body_checker_mut().add_forward_declared_var(name, poly);
        }
    }

    /// #397：导出面收割——对无标注的顶层值绑定跑与 pass3 相同的语句检查，
    /// 使推断出的具体类型落进 `env.vars`。此前这类绑定既不在签名表（函数
    /// 专属）也无标注可读，`extract_module_info` 的导出面直接丢弃它们，
    /// 导入方只能得到误导性报错。
    ///
    /// 收割前先在 body_checker 作用域里加工 `use`（块级 use 同一入口），
    /// 使初始化式引用其他模块名字的绑定（`use other;` 后 `v = other.greet()`）
    /// 也能推断。收割期间的诊断一律丢弃：这里只取类型，错误报告属于模块
    /// 自身的完整检查。
    pub fn harvest_untyped_value_bindings(
        &mut self,
        module: &crate::ast::Module,
    ) {
        use crate::ast::{Expr, StmtKind};
        // T3 占位先行：前向引用（`b = a + 1` 中 a 在后）名字可见，
        // 且 init_body_checker 的占位同步依赖这一步
        for stmt in &module.items {
            self.collect_value_binding_signature(stmt);
        }
        self.init_body_checker(false);

        // use 加工先行：块级 use 同一入口，模块别名进 body_checker 作用域
        for stmt in &module.items {
            if let StmtKind::Use {
                path,
                path_span,
                path_parts,
                items,
                alias,
                item_aliases,
                ..
            } = &stmt.kind
            {
                let _ = self.body_checker_mut().process_use_stmt(
                    path,
                    *path_span,
                    path_parts,
                    items,
                    alias,
                    item_aliases,
                );
            }
        }

        // 收割目标：裸名、无标注、非函数、签名表里没有的顶层绑定
        let targets: Vec<&crate::ast::Stmt> = module
            .items
            .iter()
            .filter(|stmt| match &stmt.kind {
                StmtKind::Assign {
                    target,
                    type_annotation,
                    value,
                    ..
                } => {
                    let Expr::Var(name, _) = target.as_ref() else {
                        return false;
                    };
                    if type_annotation.is_some() || self.env.vars.contains_key(name) {
                        return false;
                    }
                    let is_fn = value.as_ref().is_some_and(|v| {
                        matches!(v.as_ref(), Expr::Lambda { .. })
                            || Expr::block_binding_is_function(
                                type_annotation.as_ref(),
                                Some(v.as_ref()),
                            )
                    });
                    !is_fn
                }
                _ => false,
            })
            .collect();

        for stmt in targets {
            let _module_span_guard = crate::util::diagnostic::push_current_span(stmt.span);
            // 诊断丢弃：收割只取类型；错误由模块自身编译时的完整检查报告
            let _ = self.body_checker_mut().check_stmt(stmt);
            if let StmtKind::Assign { target, .. } = &stmt.kind {
                let Expr::Var(name, _) = target.as_ref() else {
                    continue;
                };
                // 推断类型落在 body_checker 的 global 链（#295：模块级绑定）
                if let Some(poly) = self.body_checker_global_type(name) {
                    self.env.vars.entry(name.clone()).or_insert(poly);
                }
            }
        }
    }

    /// body_checker global 链上某绑定的类型（收割读回用）。
    fn body_checker_global_type(
        &self,
        name: &str,
    ) -> Option<PolyType> {
        self.body_checker
            .as_ref()
            .and_then(|bc| bc.scope_globals().get(name))
            .map(|info| info.poly.clone())
    }

    /// 检查整个模块的内部实现
    fn check_module_impl(
        &mut self,
        module: &Module,
        collect_all: bool,
    ) -> TypeCheckResult {
        // 导入面先成形（WBS 4.9.10 D-5 / L3-1b）：三遍里的方法键与类型身份
        // 都按它解析。
        self.env.install_import_face(module);

        // 第零遍：登记编译期谓词定义（#377-3）。
        // 必须先于 pass1/pass2（签名与类型定义的精化标注要能解析到谓词体），
        // 且独立成遍，使谓词的定义与使用不受声明序约束。
        self.collect_predicate_defs(module);

        // 第一遍：收集所有类型定义
        for stmt in &module.items {
            // #324：模块级阶段挂当前语句 span，诊断自动获得位置
            let _module_span_guard = crate::util::diagnostic::push_current_span(stmt.span);
            if let crate::ast::StmtKind::TypeDefinition {
                name,
                type_annotation,
                definition,
                ..
            } = &stmt.kind
            {
                self.add_type_definition(name, definition, type_annotation.as_ref(), stmt.span);
            }
            // RFC-010：`unsafe {}` 内的类型定义提升到本作用域（块外可用）
            let mut hoisted = Vec::new();
            self.collect_unsafe_type_defs(stmt, &mut hoisted);
            for (name, definition, annotation, span) in hoisted {
                self.add_type_definition(&name, &definition, annotation.as_ref(), span);
            }
        }

        // B.3 §五 声明面：证据字段路径必须是「谓词唯一形参名 + 该记录类型的 evidence 字段」。
        // 唯一校验点（判定面只判模型/槽；应用面判基名一致性）。
        self.validate_predicate_witness_paths(module.span);

        // 第二遍：收集所有函数签名（使其可被前向引用）
        for stmt in &module.items {
            // #324：模块级阶段挂当前语句 span，诊断自动获得位置
            let _module_span_guard = crate::util::diagnostic::push_current_span(stmt.span);
            self.collect_function_signature(stmt);
        }

        // 第二遍（补）：收集顶层值绑定的类型（T3 前向引用）。
        // 必须在函数签名之后（避免把函数当值绑定），且在函数体检查之前
        // （使函数体内的引用能解析到后置绑定）。
        for stmt in &module.items {
            let _module_span_guard = crate::util::diagnostic::push_current_span(stmt.span);
            self.collect_value_binding_signature(stmt);
        }

        // RFC-004: 函数签名就位后登记类型体绑定
        self.flush_pending_body_bindings();

        // RFC-011a 阶段2: 接口实例化完整性检查（Self 替换 + 签名匹配 + 实现证明）
        self.finalize_interface_instantiations();

        // 收集所有导出项

        // #371/#372：注解里的类型名校验。
        //
        // 放在此处（而非签名收集时）是因为 `use` 导入的类型、接口、泛型构造器、
        // std 导出都在前面各步才陆续进 env——提前校验会把 `Vec`/`Iterator`/
        // `Error` 这类合法名误判为未知（实测踩过）。
        //
        // 递归进函数体（B6）：此前只扫 module.items，函数体内同样的错拼
        // （`main = { g: (a: BogusType) -> Int = ... }`）完全逃逸校验。
        for stmt in &module.items {
            let _module_span_guard = crate::util::diagnostic::push_current_span(stmt.span);
            self.check_annotation_type_names(stmt);
        }

        // RFC-024: spawn 位置检查
        for err in spawn::placement::check_spawn_placement(module) {
            self.add_error(err);
        }

        // 初始化函数体检查器（构建 + 三张表同步，与导出面收割共用）
        self.init_body_checker(collect_all);

        // 第三遍：检查所有语句（包括函数体）
        for stmt in &module.items {
            // #324：模块级阶段挂当前语句 span，诊断自动获得位置
            let _module_span_guard = crate::util::diagnostic::push_current_span(stmt.span);
            if let Err(e) = self.body_checker_mut().check_stmt(stmt) {
                self.add_error(*e);
            }
        }

        // Phase 2.5: 检查精化类型绑定
        // 遍历所有语句，对变量绑定的精化类型执行证明检查
        let mut proof_calls = Vec::new();
        let refined_diags = self.collect_refined_binding_checks(module, &mut proof_calls);
        self.env.errors.extend_errors(refined_diags);

        // 收集 body_checker 中累积的错误（收集模式下产生的）
        if let Some(ref mut bc) = self.body_checker {
            for err in bc.drain_collected_errors() {
                self.env.errors.add_error(err);
            }
        }

        // RFC-027: 终止检查 — 在类型检查之后、约束求解之前运行
        // 分析循环和递归函数，自动证明终止性
        //
        // §7 验证模式门控：只有带精化标注的变量参与「度量变量」判定，裸 `while`
        // 不进验证模式。此处先收集精化变量名，再注入检查器。
        let refined_vars = self.collect_refined_var_names(module);
        // RFC-027a §2：显式测度（`Terminates(m)`）从 AST 提取后注入，供义务
        // 生成按被标注名查测度。与 `refined_vars` 同源（同一遍 AST 遍历）。
        let measures = self.collect_termination_measures(module);
        // RFC-027a §良基性：函数前置条件（形参精化代入后的约束）——良基性
        // `m >= 0` 的证据只能来自它（ℤ 上 `<` 不良基）。
        let param_assumptions = self.collect_param_refinements();
        // WBS 3.4.2：终止性义务未判定数（无求解器时 Unjudged）随结果一并取出——
        // T4「只判定并记录，不发射诊断」是静默通道，计数在 warnings 汇聚点发 W1081。
        let (term_results, unjudged_termination_obligations) =
            super::proof::smt::backend::with_shared_solver(
                super::proof::smt::backend::SolverConsumer::Termination,
                |solver| {
                    // RFC-027a T4（即 #377-1）：生产在此注入求解器后端。
                    // RFC-039 D58：注入的是进程级共享单例的借用（闭包内判定），
                    // 不再每模块新建实例——缓存计数因此跨消费点累计。
                    // `None`（Z3 初始化失败）时保持不注入：SMT 路径不执行、
                    // 判定为 Unjudged，由 W1081 计数上报（wasm 自 #435 起同带 Z3）。
                    let mut term_checker = super::layers::termination::TerminationChecker::new()
                        .set_refined_vars(refined_vars)
                        .set_measures(measures)
                        .set_param_assumptions(param_assumptions)
                        .with_solver(solver);
                    let results = term_checker.check_module(module, self.env());
                    let unjudged = super::layers::termination::count_unjudged_obligations(
                        term_checker.measure_verdicts(),
                        term_checker.well_founded_verdicts(),
                    );
                    (results, unjudged)
                },
            );
        for result in term_results {
            match result.into_result() {
                Ok(()) => {} // 证明通过，无需诊断
                Err(diag) => self.add_error(diag),
            }
        }

        // RFC-027: 所有权检查 — 在终止检查之后、约束求解之前运行
        // 分析借用令牌冲突、Move/Drop/Clone/Mut 语义（RFC-009a §系统谓词清单）
        // #256：类型账本从推断层移交，供 Move/Dup 分类
        // #265：经证明管线入口 check_ownership，分支守卫注入假设栈
        let (release_plan, escaped_refs, ownership_degradation) = {
            // WBS 4.4.3 / 02 §S5 (d)：输入取自 body_checker（#256 账本 +
            // #335 G3 调用点所有权表）。缺失即降级为空输入并留诊断（第三项），
            // 在下方 warnings 汇聚点发射——静默降级曾是「静默不动作」通道。
            let (ledger, call_ownership, degradation) = self.ownership_inputs(module.span);
            let mut proof_ctx =
                crate::frontend::core::sema::proof::context::ProofContext::new(&self.env);
            let (ownership_results, plan, escaped_refs) = super::layers::ownership::check_ownership(
                &mut proof_ctx,
                module,
                &self.env,
                &ledger,
                &call_ownership,
            );
            for result in ownership_results {
                match result {
                    Ok(()) => {}
                    Err(ProofFailure::Disproved(model)) => {
                        // SpawnCycleViolation 的检测发生在全模块 ref 图上，模型无
                        // 语句级 span——挂模块 span 兜底，避免 spanless 构造在
                        // build() 走 debug panic / release 降级 E8001（显式 .at() 仍优先）
                        let _model_guard = crate::util::diagnostic::push_current_span(module.span);
                        self.add_error(model.into_diagnostic());
                    }
                    // 02-stage-contract §漏洞证据链第 8 步（WBS 3.2.1）：所有权层
                    // Unproven 不得被空臂吞掉——记账（proof_calls 上抛，与
                    // 5179/5318/5448 三处精化分支同一契约）+ 诊断（into_result
                    // 既定转换路径，不新造第二个 Unproven→Diagnostic 实现）。
                    result @ Err(ProofFailure::Unproven { .. }) => {
                        if let Err(ProofFailure::Unproven {
                            proof_calls: calls, ..
                        }) = &result
                        {
                            proof_calls.extend(calls.iter().cloned());
                        }
                        // 同 Disproved 臂：spanless 构造前挂模块 span 兜底（#324）
                        let _model_guard = crate::util::diagnostic::push_current_span(module.span);
                        if let Err(diag) = result.into_result() {
                            self.add_error(diag);
                        }
                    }
                }
            }
            (plan, escaped_refs, degradation)
        };

        // 求解所有约束
        let solve_result = self.env.solver().solve();
        if let Err(constraint_errors) = solve_result {
            for e in constraint_errors {
                let mut diag = e.error;
                diag.span = Some(e.span);
                self.add_error(diag);
            }
        }

        // 语义收集：遍历 AST 构建 SemanticDB
        // 即便类型检查存在错误（如语法或类型错误），我们也要尽可能收集当前的语义 token，保证代码染色等功能
        self.collect_semantic_tokens(module);

        // 语义事件排空（#433/D55）：绑定期采集的定义/引用/导入事件落 SemanticDB。
        // 定义与引用经 VarInfo.definition_span 同源衔接（resolves_to → DefId），
        // dummy 定义（导入名/占位）不入列，对应引用的 resolves_to 落空 DefId，
        // 跳转按 precise-only 返回 None。同 (名字, span) 去重——同一绑定
        // 经多条路径重复登记时保第一条。
        if let Some(bc) = self.body_checker.as_mut() {
            let file_path = self.env.module_name.clone();
            let mut seen_defs: HashSet<(String, crate::util::span::Span)> = HashSet::new();
            for ev in bc.take_binding_events() {
                if seen_defs.insert((ev.name.clone(), ev.span)) {
                    let def = semantic_db::DefinitionInfo {
                        def_id: semantic_db::DefId {
                            file_path: file_path.clone(),
                            span: ev.span,
                        },
                        name: ev.name,
                        kind: ev.kind,
                        span: ev.span,
                        file_path: file_path.clone(),
                        type_info: ev.type_info,
                        signature: None,
                    };
                    self.semantic_db.add_definition(&file_path, def);
                }
            }
            let (refs, imports) = (bc.take_reference_events(), bc.take_import_events());
            // 4.6.1：跨文件导入项的 resolves_to 重定向——引用命中的绑定
            // 是 use 行导入名（定义事件落 use 行），其真实定义在定义文件里
            // 时（import_def_locations 登记表），DefId 指向真实定义位置，
            // 跨文件跳转因此命中定义而非 use 行；std/native 导入无登记，
            // 维持落 use 行的现状。
            let import_def_locations = bc.take_import_def_locations();
            for r in refs {
                let resolves_to = match import_def_locations.get(&r.resolves_to_span) {
                    Some((def_file, def_span)) => semantic_db::DefId {
                        file_path: def_file.clone(),
                        span: *def_span,
                    },
                    None => semantic_db::DefId {
                        file_path: file_path.clone(),
                        span: r.resolves_to_span,
                    },
                };
                let r#ref = semantic_db::ReferenceInfo {
                    name: r.name,
                    span: r.span,
                    file_path: file_path.clone(),
                    resolves_to,
                };
                self.semantic_db.add_reference(&file_path, r#ref);
            }
            for imp in imports {
                self.semantic_db.add_import(
                    &file_path,
                    semantic_db::ImportInfo {
                        module_path: imp.module_path,
                        imported_names: imp.imported_names,
                        span: imp.span,
                    },
                );
            }
        }

        // 收集错误（无论有无错误都收进 result.diagnostics）。
        //
        // 4.2.7 去重：同一诊断事实（同码同 span 同消息）可经多条通道重复
        // 汇入——收集点的 collected_errors/Err 双通道（pass-3 与 drain 各
        // 收一份，嵌套作用域还会经外层收集点再收）、注解校验的签名形参与
        // 整体注解双访（E1003/E1103）、所有权层同点双发（E2014/E2018）。
        // 诊断是位置事实，重复报告不携带信息——模块结果边界统一去重，
        // 保首次出现、顺序不变（4.2.5 基线实证 64 个语料条目带重复副本）。
        let mut seen: HashSet<(String, Option<crate::util::span::Span>, String)> = HashSet::new();
        let mut diagnostics = Vec::new();
        for d in self.errors() {
            if seen.insert((d.code.clone(), d.span, d.message.clone())) {
                diagnostics.push(d.clone());
            }
        }

        // 构建类型检查结果
        // 合并 StatementChecker 中的局部变量类型到 bindings
        let mut bindings = self.env.vars.clone();
        let mut local_var_types = HashMap::new();

        // 从 body_checker.vars 获取局部变量类型，并合并三链模型的 globals（#295 重构：
        // 模块级绑定（如 `result = id(42)`）在 ScopeManager.globals，不在 vars() 中）
        if let Some(ref bc) = self.body_checker {
            for (name, poly) in bc.vars() {
                // 只添加 env.vars 中不存在的局部变量类型
                if !bindings.contains_key(&name) {
                    bindings.insert(name.clone(), poly.clone());
                }
                // 收集局部变量的 MonoType（用于 IR 生成器错误消息）
                local_var_types.insert(name, poly.body);
            }
            // 补入**已退出作用域**的块内声明（#D1）。
            //
            // `vars()` 遍历的是当前存活的 `local_scopes`，而 `exit_block`
            // 会 pop 掉块层——`while`/`if` 等体内声明的变量因此不在 `vars()` 中。
            // 但 IR 生成发生在类型检查**之后**，`for` 的迭代器派发需要这些变量的
            // 静态类型（`generate_for_loop_ir` 取不到类型即报 E3004 `<unknown>`）。
            //
            // `type_ledger` 正是为此存在的机制：注释标明「作用域 pop 后条目保留，
            // 供下游按位置查询」（scope.rs）。此处据它补齐类型表，
            // 使块内声明对 IR 生成可见。
            //
            // 按语句位置排序后覆盖写入：同名变量取**最后**一条（即最内层/最强制的
            // 那次声明），与词法遮蔽的直觉一致。
            let mut ledger_entries: Vec<_> = bc.var_type_ledger().iter().collect();
            ledger_entries.sort_by_key(|((stmt_key, _), _)| *stmt_key);
            for ((_stmt_key, name), poly) in ledger_entries {
                local_var_types
                    .entry(name.clone())
                    .or_insert_with(|| poly.body.clone());
            }
            for (name, info) in bc.scope_globals() {
                if !bindings.contains_key(name) {
                    bindings.insert(name.clone(), info.poly.clone());
                }
            }
        }

        // 同时从 env.vars 收集非全局绑定（函数）的局部变量
        for (name, poly) in &self.env.vars {
            // 排除函数（函数名首字母小写或者是已知的函数）
            let is_function =
                matches!(poly.body, crate::frontend::core::types::MonoType::Fn { .. });
            if !is_function && !local_var_types.contains_key(name) {
                local_var_types.insert(name.clone(), poly.body.clone());
            }
        }

        // 注意：由于 body_checker.solver 是克隆的，无法通过 solver.resolve() 来解析类型变量。
        // 幸运的是，assign_var 方法已经将更新后的类型写回到了 scope 中，
        // 所以这里直接使用 scope 中的类型即可，不需要额外 resolve。
        // （注：如果后续需要支持更复杂的泛型推导，可能需要重新设计 solver 的共享机制）

        // 从 body_checker 收集实例化请求
        let instantiation_requests = if let Some(ref bc) = self.body_checker {
            bc.instantiation_requests.clone()
        } else {
            Vec::new()
        };

        // RFC-011a §6: 从 body_checker 收集存在类型强制点（ir_gen 包装注入用）
        let try_expr_impls = if let Some(ref bc) = self.body_checker {
            bc.try_expr_impls.clone()
        } else {
            Vec::new()
        };
        let operator_dispatches = if let Some(ref bc) = self.body_checker {
            bc.operator_dispatches.clone()
        } else {
            Vec::new()
        };
        let existential_coercions = if let Some(ref bc) = self.body_checker {
            bc.existential_coercions.clone()
        } else {
            Vec::new()
        };
        // #389：match scrutinee 推断类型（ir_gen 按 span 回查）
        let match_scrutinee_types = if let Some(ref bc) = self.body_checker {
            bc.match_scrutinee_types.clone()
        } else {
            HashMap::new()
        };
        // 调用点结果类型（RFC-039 D20：调用点 `PlanId` 键控；ir_gen 按同一身份回查）。
        // 收敛在导出点做一次：记录点存原样推断结果（`dict.new()` 一类要等使用点才收敛）。
        let expr_result_types = match self.body_checker.as_ref() {
            Some(bc) => bc.finalize_expr_result_types(),
            None => HashMap::new(),
        };

        // #321 W1003：未使用导入警告（Warning 级，不阻断编译，经 warnings 通道流出）
        let import_warnings = self.collect_unused_import_warnings(module);

        // WBS 3.4.2：求解器缺失时终止性测度义务判 Unjudged——「未判」≠「成立」，
        // 义务存在而判不了必须让用户知情（Warning 级，不阻断——同 W1003 契约）
        let mut warnings = import_warnings;
        // WBS 4.4.3 / 02 §S5 (d)：所有权层输入降级（无 body_checker）留痕——
        // 生产路径不可达（`init_body_checker` 先行），一旦发射即阶段契约被破坏。
        warnings.extend(ownership_degradation);
        if unjudged_termination_obligations > 0 {
            warnings.push(
                ErrorCodeDefinition::termination_obligations_unjudged(
                    unjudged_termination_obligations,
                )
                .build(),
            );
        }

        // WBS 3.4.1：编译期不可求值的 const 泛型约束——事实链
        //（environment → ExpressionInferrer → StatementChecker）在此汇聚，
        // 发射 W1063（Warning 级，不阻断——与 W1003 同一契约）
        if let Some(ref bc) = self.body_checker {
            for (span, constraint) in &bc.unevaluable_const_constraints {
                warnings.push(
                    ErrorCodeDefinition::const_generic_unevaluable(constraint)
                        .at(*span)
                        .build(),
                );
            }
        }

        TypeCheckResult {
            module_name: self.env.module_name.clone(),
            diagnostics,
            bindings,
            local_var_types,
            semantic_db: std::mem::take(&mut self.semantic_db),
            trait_table: self.env.trait_table.clone(),
            proof_calls, // Phase 2.5 预留：证明调用收集
            release_plan,
            escaped_refs,
            instantiation_requests,
            existential_coercions,
            try_expr_impls,
            match_scrutinee_types,
            expr_result_types,
            overload_resolutions:
                crate::frontend::core::sema::types::OverloadResolutions::from_entries(
                    self.body_checker
                        .as_ref()
                        .map(|bc| bc.overload_resolutions.clone())
                        .unwrap_or_default(),
                ),
            operator_dispatches,
            implementation_proofs: self.env.implementation_proofs.clone(),
            interface_impl_registry: self.env.interface_impl_registry.clone(),
            type_identity_index: self.env.type_identity_index().clone(),
            type_identity_by_local_key: self.env.type_identity_by_local_key().clone(),
            sum_types: self.env.sum_types.clone(),
            // 和类型参数名表按**本地键**（写名）登记：模板表已按身份键控，
            // 这里用同一个派生索引把身份映回本地键（与 sum_types 同域）。
            sum_type_param_names: self
                .env
                .generic_type_defs
                .iter()
                .filter_map(|(identity, def)| {
                    let key = self.env.local_type_key(identity)?;
                    self.env
                        .sum_types
                        .contains_key(key)
                        .then(|| (key.to_string(), def.type_param_names.clone()))
                })
                .collect(),
            module_namespaces: std::mem::take(&mut self.module_namespaces),
            method_def_ir_names: std::mem::take(&mut self.method_def_ir_names),
            record_models: self.env.record_models.clone(),
            warnings,
        }
    }

    /// 取所有权层输入：类型账本（#256）+ 调用点所有权解析表（#335 G3）。
    ///
    /// `body_checker` 缺失 ⇒ 空输入——所有权分析退化为「什么都不冲突」
    /// （**静默不动作**，RFC-039 D59 C 类 / 02 §S5 (d)）。返回值第三项即该降级的
    /// 留痕诊断（WBS 4.4.3），调用方经 warnings 通道发射（不阻断编译）。
    ///
    /// 抽成方法而非就地 `unwrap_or_default()`：生产路径上 `init_body_checker`
    /// 先于所有权阶段执行、输入恒存在，降级分支**不可达**——只有把判据抽出来
    /// 才能用钉测试钉住它（见 `tests/checker.rs`）。
    pub(super) fn ownership_inputs(
        &self,
        span: crate::util::span::Span,
    ) -> (
        HashMap<(usize, String), PolyType>,
        super::inference::call_ownership::CallOwnershipTable,
        Option<Diagnostic>,
    ) {
        match self.body_checker.as_ref() {
            Some(body_checker) => (
                body_checker.var_type_ledger().clone(),
                body_checker.call_ownership.clone(),
                None,
            ),
            // WBS 4.4.3：降级必须留痕——空账本照跑（保守方向不变），
            // 但诊断随 warnings 通道上抛（02 §S5 (d) 的「无警告」缺口）
            None => (
                HashMap::new(),
                Default::default(),
                Some(
                    ErrorCodeDefinition::ownership_analysis_degraded()
                        .at(span)
                        .build(),
                ),
            ),
        }
    }

    /// 获取 body_checker 的可变引用
    fn body_checker_mut(&mut self) -> &mut inference::StatementChecker {
        if self.body_checker.is_none() {
            // 懒构造点：不经 check_module/harvest 的 check_stmt 直达入口
            //（仓库内幸存消费者 = tests/ambiguous_std_short_names.rs 的裸名
            // 歧名钉测试）。差集 13 表传 `None`/`false` = 改前现状：字段停在
            // `new()` 缺省。已核实的缺口（行为缺陷，另行处置）：类型/方法/
            // 运算条目表在此入口缺失——同一源码
            // `use std.result; main: () -> Void = { r = Result(Int, String).ok(5) }`
            // 经 `check_module` 全绿，经本入口逐条 `check_stmt` 报
            // E1001 "Unknown variable: 'Result'"（`Result` 只在主路径 pass2 的
            // use 合并后才进 `env.types`，且差集表在此不注入）。修复 = 翻转本
            // 调用点实参（env 侧 use 合并需一并评估），不存在第二份清单需要同步。
            let body_checker = self.build_statement_checker(StatementCheckerBuildCtx {
                collect_all: false,
                vendor_root: None,
                generic_type_defs: None,
                method_bindings: None,
                method_overloads: None,
                interface_impl_registry: None,
                sum_types: None,
                type_defs: None,
                type_identity_index: None,
                proof_fn_bases: None,
                predicate_names: None,
                type_names: None,
                import_watch: None,
            });
            self.body_checker = Some(body_checker);
        }
        self.body_checker.as_mut().unwrap()
    }

    /// 收集函数签名（第一遍扫描）
    /// 收集 `unsafe { ... }` 块内直接嵌套的类型定义（RFC-010：块内类型定义
    /// 交给上一作用域，使其在块外可用）。
    ///
    /// 递归处理嵌套的 unsafe 块；只取块体**直接**包含的 TypeDefinition
    /// （更深层的块由各自的父块负责）。返回 (name, definition, 签名注解, span)
    /// 以便调用方在 pass1 中统一注册。
    fn collect_unsafe_type_defs(
        &self,
        stmt: &crate::ast::Stmt,
        out: &mut Vec<(
            String,
            crate::ast::Type,
            Option<crate::ast::Type>,
            crate::util::span::Span,
        )>,
    ) {
        fn walk_expr(
            e: &crate::ast::Expr,
            out: &mut Vec<(
                String,
                crate::ast::Type,
                Option<crate::ast::Type>,
                crate::util::span::Span,
            )>,
        ) {
            use crate::ast::{Expr, StmtKind};
            match e {
                Expr::Unsafe { body, .. } => {
                    for s in &body.stmts {
                        if let StmtKind::TypeDefinition {
                            name,
                            type_annotation,
                            definition,
                            ..
                        } = &s.kind
                        {
                            out.push((
                                name.clone(),
                                definition.clone(),
                                type_annotation.clone(),
                                s.span,
                            ));
                        }
                        collect_unsafe_type_defs_pub(s, out);
                    }
                }
                Expr::If {
                    then_branch,
                    else_if_branches,
                    else_branch,
                    ..
                } => {
                    for s in &then_branch.stmts {
                        collect_unsafe_type_defs_pub(s, out);
                    }
                    for (_, b) in else_if_branches {
                        for s in &b.stmts {
                            collect_unsafe_type_defs_pub(s, out);
                        }
                    }
                    if let Some(b) = else_branch {
                        for s in &b.stmts {
                            collect_unsafe_type_defs_pub(s, out);
                        }
                    }
                }
                Expr::Block(b) => {
                    for s in &b.stmts {
                        collect_unsafe_type_defs_pub(s, out);
                    }
                }
                _ => {}
            }
        }
        fn collect_unsafe_type_defs_pub(
            stmt: &crate::ast::Stmt,
            out: &mut Vec<(
                String,
                crate::ast::Type,
                Option<crate::ast::Type>,
                crate::util::span::Span,
            )>,
        ) {
            use crate::ast::StmtKind;
            match &stmt.kind {
                StmtKind::Expr(e) => walk_expr(e, out),
                StmtKind::Assign { value: Some(v), .. } => walk_expr(v, out),
                StmtKind::If {
                    then_branch,
                    else_if_branches,
                    else_branch,
                    ..
                } => {
                    for s in &then_branch.stmts {
                        collect_unsafe_type_defs_pub(s, out);
                    }
                    for (_, b) in else_if_branches {
                        for s in &b.stmts {
                            collect_unsafe_type_defs_pub(s, out);
                        }
                    }
                    if let Some(b) = else_branch {
                        for s in &b.stmts {
                            collect_unsafe_type_defs_pub(s, out);
                        }
                    }
                }
                StmtKind::For { body, .. } => {
                    for s in &body.stmts {
                        collect_unsafe_type_defs_pub(s, out);
                    }
                }
                _ => {}
            }
        }

        collect_unsafe_type_defs_pub(stmt, out);
    }

    fn collect_function_signature(
        &mut self,
        stmt: &crate::ast::Stmt,
    ) {
        // E1113（6.9.2-B）的槽位表（见字段文档）：本函数的**调用点实参序列**
        // 形参名（非类型形参、q=0 保留）。两条签名收集路径（`check_module_impl`
        // 的 pass2 与 `collect_signatures`）都经这里，故登记只有这一处。
        // 函数条目的 `const_params` 留空——函数面的 q=0 事实以
        // `PolyType::const_binders` 为声明期登记口（见 `CallSiteSlots` 文档）。
        if let crate::ast::StmtKind::Assign {
            target,
            type_annotation,
            ..
        } = &stmt.kind
        {
            if let (crate::ast::Expr::Var(name, _), Some(ann)) =
                (target.as_ref(), type_annotation.as_ref())
            {
                let names: Vec<String> = ann
                    .runtime_value_params()
                    .into_iter()
                    .map(|p| p.name)
                    .collect();
                if !names.is_empty() {
                    self.declared_call_site_params
                        .entry(name.clone())
                        .or_insert(CallSiteSlots {
                            names,
                            const_params: Vec::new(),
                        });
                }
            }
        }
        // #358：顶层函数**重复定义**检测（同名**同签名**才是重复）。
        //
        // 此前只有「与结构体重名」会报 E2002——同一文件写两次 `main`（或任何
        // 顶层函数）两个定义都留在函数表里，静默取第一个。下游按名解析
        //（`CallStatic` / vtable / `find_entry_point`）可能取到非预期的那个，
        // 而用户看不到任何提示。
        //
        // 重载（RFC-011 §3.15）是合法特性：`sum: (Array(Int)) -> Int` 与
        // `sum: (Array(Float)) -> Float` 共存不报——故只在**签名完全相同**时判重。
        if let Some((dup_name, sig)) = self.top_level_fn_signature(stmt) {
            match self.declared_top_fns.get(&dup_name) {
                Some(prev) if *prev == sig => {
                    let diag = ErrorCodeDefinition::duplicate_definition(&dup_name)
                        .at(stmt.span)
                        .build();
                    self.env.errors.add_error(diag);
                }
                Some(_) => {} // 不同签名 → 重载，放行
                None => {
                    self.declared_top_fns.insert(dup_name, sig);
                }
            }
        }
        match &stmt.kind {
            crate::ast::StmtKind::Expr(expr) => {
                // 处理叠加在表达式语句上的赋值 (name = value)；
                // 函数定义即 value 上的 Lambda（RFC-039 6.5）
                if let crate::ast::Expr::BinOp {
                    op: crate::ast::BinOp::Assign,
                    left,
                    right,
                    ..
                } = expr.as_ref()
                {
                    if let crate::ast::Expr::Var(name, _) = left.as_ref() {
                        if let crate::ast::Expr::Lambda { params, .. } = right.as_ref() {
                            let fn_ty = MonoType::Fn {
                                params: params
                                    .iter()
                                    .map(|p| {
                                        p.ty.as_ref()
                                            .map(|t| self.mono_from_annotation(&t.clone()))
                                            .unwrap_or_else(|| self.env.solver().new_var())
                                    })
                                    .collect(),
                                return_type: Box::new(self.env.solver().new_var()),
                            };

                            // RFC-027: 解析类型标注中的编译期谓词
                            let mut refined_diags = Vec::new();
                            let fn_ty =
                                match fn_ty {
                                    MonoType::Fn {
                                        params,
                                        return_type,
                                    } => MonoType::Fn {
                                        params: params
                                            .into_iter()
                                            .map(|p| {
                                                self.resolve_type_annotation(&p, &mut refined_diags)
                                            })
                                            .collect(),
                                        return_type: Box::new(self.resolve_type_annotation(
                                            &return_type,
                                            &mut refined_diags,
                                        )),
                                    },
                                    other => other,
                                };
                            self.env.errors.extend_errors(refined_diags);

                            self.env.add_var(name.clone(), PolyType::mono(fn_ty));
                        }
                    }
                }
            }
            crate::ast::StmtKind::Assign {
                target,
                type_annotation,
                value,
                ..
            } if value.as_ref().is_some_and(|v| {
                matches!(v.as_ref(), crate::ast::Expr::Lambda { .. })
                    || crate::ast::Expr::block_binding_is_function(
                        type_annotation.as_ref(),
                        Some(v.as_ref()),
                    )
            }) || (value.is_none() && type_annotation.is_some()) =>
            {
                // 签名形参的唯一来源：注解里的 Type::Fn 链（6.5.2）
                let signature = type_annotation
                    .as_ref()
                    .map(crate::ast::Type::fn_params_flat)
                    .unwrap_or_default();
                // 从 target 提取 name 和 type_name
                let (name, type_name) = match target.as_ref() {
                    crate::ast::Expr::Var(n, _) => (n.clone(), None),
                    crate::ast::Expr::FieldAccess { expr, field, .. } => {
                        if let crate::ast::Expr::Var(tn, _) = expr.as_ref() {
                            {
                                // 语义分流（issue #180 F 组）：base 是类型才是方法定义；
                                // base 是值（实例）→ 字段赋值，pass3 处理，不当方法定义收集。
                                let ty_name = matches!(
                                    self.env.resolve_base_kind(tn),
                                    crate::frontend::core::sema::environment::BaseKind::TypeSpace
                                )
                                .then(|| tn.clone());
                                (field.clone(), ty_name)
                            }
                        } else {
                            (field.clone(), None)
                        }
                    }
                    _ => {
                        // 无法从 target 提取名字，跳过
                        return;
                    }
                };
                // 从 value 提取 params 和 body（Lambda 形式）
                let (params, _): (Vec<_>, Vec<_>) = match value {
                    Some(expr) => {
                        if let crate::ast::Expr::Lambda {
                            params: p, body: b, ..
                        } = expr.as_ref()
                        {
                            (p.clone(), b.stmts.clone())
                        } else if let crate::ast::Expr::Block(b) = expr.as_ref() {
                            (Vec::new(), b.stmts.clone())
                        } else {
                            (Vec::new(), Vec::new())
                        }
                    }
                    None => (Vec::new(), Vec::new()),
                };
                let method_type = type_annotation.as_ref();
                let generic_params = classify_generic_params(
                    &signature,
                    // RFC-011b: 运算符接口名也是合法约束名（T: Add）——
                    // 约束求解在实例化点查接口实现登记表
                    &|name| super::probe::is_trait_bound_name(name, |x| self.env.has_trait(x)),
                    // const 参数可接受的类型名：唯一权威在 L3 的探针（WBS 6.6.9）
                    &super::probe::SemanticProbe,
                );
                // 处理统一函数语法
                // 方法绑定使用 method_type，普通函数使用 type_annotation
                let (param_types, return_type) = if let Some(meth_ty) = method_type {
                    // 方法绑定：优先使用 method_type 中的签名
                    if let crate::ast::Type::Fn {
                        params: param_tys,
                        return_type,
                    } = meth_ty
                    {
                        let pts: Vec<MonoType> = param_tys
                            .iter()
                            .filter_map(|p| p.ty.as_ref())
                            .map(|t| self.mono_from_annotation(t))
                            .collect();
                        (pts, self.mono_from_annotation(&return_type.clone()))
                    } else {
                        // method_type 不是 Fn 类型，回退到 type_annotation 或 params
                        if let Some(type_ann) = type_annotation {
                            if let crate::ast::Type::Fn {
                                params: param_tys,
                                return_type,
                            } = type_ann
                            {
                                let pts: Vec<MonoType> = param_tys
                                    .iter()
                                    .filter_map(|p| p.ty.as_ref())
                                    .map(|t| self.mono_from_annotation(t))
                                    .collect();
                                (pts, self.mono_from_annotation(&return_type.clone()))
                            } else {
                                let pts: Vec<MonoType> = params
                                    .iter()
                                    .map(|p| {
                                        p.ty.as_ref()
                                            .map(|t| self.mono_from_annotation(&t.clone()))
                                            .unwrap_or_else(|| self.env.solver().new_var())
                                    })
                                    .collect();
                                (pts, self.env.solver().new_var())
                            }
                        } else {
                            let pts: Vec<MonoType> = params
                                .iter()
                                .map(|p| {
                                    p.ty.as_ref()
                                        .map(|t| self.mono_from_annotation(&t.clone()))
                                        .unwrap_or_else(|| self.env.solver().new_var())
                                })
                                .collect();
                            (pts, self.env.solver().new_var())
                        }
                    }
                } else if let Some(type_ann) = type_annotation {
                    if let crate::ast::Type::Fn {
                        params: param_tys,
                        return_type,
                    } = type_ann
                    {
                        let pts: Vec<MonoType> = param_tys
                            .iter()
                            .filter_map(|p| p.ty.as_ref())
                            .map(|t| self.mono_from_annotation(t))
                            .collect();
                        (pts, self.mono_from_annotation(&return_type.clone()))
                    } else {
                        let pts: Vec<MonoType> = params
                            .iter()
                            .map(|p| {
                                p.ty.as_ref()
                                    .map(|t| self.mono_from_annotation(&t.clone()))
                                    .unwrap_or_else(|| self.env.solver().new_var())
                            })
                            .collect();
                        (pts, self.env.solver().new_var())
                    }
                } else {
                    let pts: Vec<MonoType> = params
                        .iter()
                        .map(|p| {
                            p.ty.as_ref()
                                .map(|t| self.mono_from_annotation(&t.clone()))
                                .unwrap_or_else(|| self.env.solver().new_var())
                        })
                        .collect();
                    (pts, self.env.solver().new_var())
                };

                // 泛型函数处理：
                // 当 generic_params 包含 Type 级别的参数时，外层 Fn 的前 N 个参数
                // 是类型级参数（如 (T: Type)），return_type 才是实际的值级函数类型。
                // 需要剥离类型级参数，并将 TypeRef("T") 替换为新的类型变量。
                let type_generic_params: Vec<_> = generic_params
                    .iter()
                    .filter(|p| matches!(p.kind, crate::ast::GenericParamKind::Type))
                    .collect();

                // === 函数 const 泛型判定（量词事实） ===
                // 判定不在这里发生：唯一分类器 `ast::classify_compile_time_value_params`
                // 由唯一解析源 `ast::resolve_param_quantities` 调用，结论写成
                // `Param::quantity == Some(Zero)`（D62 / issue #533）。本面只注入两个问答。
                //
                // 扫描面 = **整棵 `type_annotation`**（SPEC type-system §7.1：
                // 「类型位置」指声明中的全部 `Type` 子树——形参标注、返回类型、
                // 内层 `Fn` 的形参与返回位都是同一棵树的子树）。此前只扫返回位 +
                // 返回位内层 Fn 的形参，漏掉本层形参自己的标注：`f: (N: Int, M: N)
                // -> Int` 里 `M: N` 的 `N` 从未计入用途 ⇒ `const_binders` 为空
                // ⇒ `M` 的标注停在裸名 → E1012。
                //
                // RFC-027a：扫描需排除**谓词应用的实参位置**——`Terminates(b)`
                // 的 `b`、`IsPositive(n)` 的 `n` 是编译期表达式（值），不是类型
                // 引用。不排除则形参名被误判为 const 泛型参数并替换成底层类型，
                // 精化约束/测度在到达消费端之前就丢了（E1092）。
                //
                // 命名空间问答注入 `is_declared_type_name`（`env.types` 的键 ——
                // SPEC §7.1 第 2 条的「已声明类型」，与函数体面 `type_names` 同一集合）：
                // 候选名解析到已声明类型 ⇒ 与形参无关。
                let resolved_params = {
                    let cls = crate::ast::ParamClassifier {
                        is_const_param_type: &|n| {
                            crate::frontend::core::sema::probe::is_const_param_type_name(n)
                        },
                        is_type_name: &|n| self.is_declared_type_name(n),
                        is_predicate: &|n| self.is_predicate_application(n),
                    };
                    let type_positions: Vec<&crate::ast::Type> = type_annotation.iter().collect();
                    crate::ast::resolve_param_quantities(&signature, &type_positions, &cls)
                };

                let resolved_const =
                    crate::frontend::core::sema::const_param::resolve_const_candidates(
                        &generic_params,
                        &resolved_params,
                        type_generic_params.len(),
                    );
                let const_binders: Vec<ConstVarDef> = resolved_const.const_binders;

                let (final_param_types, final_return_type) = if !type_generic_params.is_empty()
                    && param_types.len() >= type_generic_params.len()
                {
                    // 为每个泛型类型参数创建新的类型变量
                    let mut subst = HashMap::new();
                    for gp in &type_generic_params {
                        let fresh_var = self.env.solver().new_var();
                        subst.insert(gp.name.clone(), fresh_var);
                    }

                    // 添加 const 参数名到 subst，使内层 Fn 中的 TypeRef("N") 解析为底层类型
                    for cb in &const_binders {
                        let base_ty = match cb.kind {
                            ConstKind::Int(_) => MonoType::Int(64),
                            ConstKind::Bool => MonoType::Bool,
                            ConstKind::Float(_) => MonoType::Float(64),
                        };
                        subst.insert(cb.name.clone(), base_ty);
                    }

                    // 剥离类型级参数，使用 return_type 作为实际函数类型
                    let inner_fn_ty = return_type.clone().substitute(&subst);

                    match inner_fn_ty {
                        MonoType::Fn {
                            params: inner_params,
                            return_type: inner_ret,
                            ..
                        } => (inner_params, *inner_ret),
                        // return_type 不是 Fn（可能是单值泛型），保持原样
                        _ => (param_types, return_type),
                    }
                } else {
                    // 6.8.7（A 路径，用户裁决 2026-11-05）：**不再**把 const binder
                    // 抹成基类型。`factorial: (N: Int) -> (k: N) -> Int` 的返回位保留
                    // `TypeRef("N")`——它就是「可定点替换的记号」：调用点从 const 实参
                    // 得到 `int64::42` 后，由 6.8.5 的
                    // `collect_const_arg_instantiation_request` 按名把它替换成
                    // `Literal(42)`（单值类型）。旧行为（N→Int(64)）让内层形参变成
                    // 裸基类型，`n: N` 因此从未被强制（实测 `f(42)(5)` 通过）。
                    //
                    // 只影响**类型检查面的注册签名**：IR 的形参渲染本就走 AST 标注
                    // （`n: N` → `TypeRef("N")`，见语料快照），不经过这里。
                    (param_types, return_type)
                };

                let fn_ty = MonoType::Fn {
                    params: final_param_types.clone(),
                    return_type: Box::new(final_return_type),
                };
                // RFC-027: 解析类型标注中的编译期谓词（如 Positive(5) -> Refined）
                let mut refined_diags = Vec::new();
                let fn_ty = match fn_ty {
                    MonoType::Fn {
                        params,
                        return_type,
                    } => MonoType::Fn {
                        params: params
                            .into_iter()
                            .map(|p| self.resolve_type_annotation(&p, &mut refined_diags))
                            .collect(),
                        return_type: Box::new(
                            self.resolve_type_annotation(&return_type, &mut refined_diags),
                        ),
                    },
                    other => other,
                };
                let fn_ty = self.resolve_terminates_base(fn_ty);
                self.env.errors.extend_errors(refined_diags);

                // 如果有 type_name（显式方法绑定），使用 add_fn_binding
                if type_name.is_some() {
                    // RFC-011a §3: 同签名重复声明 = 覆盖 → E1100；不同签名 = 重载 → 放行
                    let tn = type_name.as_deref().unwrap_or_default();
                    // E1113（6.9.2-B / issue #538）：方法面的**槽位名与 q=0 事实**。
                    // 键与方法绑定同构（`{type}.{method}`——与 `add_method_binding`、
                    // 调用点 FieldAccess 臂的 `method_bindings` 查找键同一构造）。
                    // 此前方法注册整段丢弃 `const_binders`，调用点无事实可查、
                    // 静默不判——#538 的缺口。条目按首登记为准（与函数面的
                    // `or_insert` 同口径：重载方法不互相覆盖槽位事实）。
                    let call_site_names: Vec<String> = type_annotation
                        .as_ref()
                        .map(|ann| {
                            ann.runtime_value_params()
                                .into_iter()
                                .map(|p| p.name)
                                .collect()
                        })
                        .unwrap_or_default();
                    if !const_binders.is_empty() && !call_site_names.is_empty() {
                        // 键 = 方法身份的**投影**（`DefPath::project` 是唯一拼接实现）
                        let key = self
                            .env
                            .resolve_method_key(tn, &name)
                            .map(|key| key.project());
                        if let Some(key) = key {
                            self.declared_call_site_params
                                .entry(key)
                                .or_insert(CallSiteSlots {
                                    names: call_site_names,
                                    const_params: const_binders
                                        .iter()
                                        .map(|b| b.name.clone())
                                        .collect(),
                                });
                        }
                    }
                    let key = (tn.to_string(), name.clone());
                    if let Some(prev) = self.declared_methods.get(&key) {
                        if *prev == fn_ty {
                            self.add_error(
                                ErrorCodeDefinition::interface_method_duplicate(tn, &name)
                                    .at(stmt.span)
                                    .build(),
                            );
                        }
                    }
                    self.declared_methods.insert(key, fn_ty.clone());
                    self.env
                        .add_fn_binding(&name, type_name.as_deref(), fn_ty.clone());
                    // RFC-011b: 重载候选表（接口完整性检查按候选集匹配）；
                    // #452 连形参名一并登记——命名实参入决议要靠它（登记期的
                    // 声明序形参名是本阶段唯一可信来源，调用点再无 AST 可查）。
                    if let Some(tn) = type_name.as_deref() {
                        let param_names: Vec<String> =
                            signature.iter().map(|p| p.name.clone()).collect();
                        // 键由 env 单点解析（D-5）；返回值是该身份在 IR 函数表里的名字（D-8）
                        let registered = self.env.add_method_overload_with_params(
                            tn,
                            &name,
                            fn_ty.clone(),
                            param_names,
                        );
                        if let Some(ir_name) = registered {
                            // 定义身份（声明语句 PlanId）→ IR 最终函数名，唯一权威来源。
                            self.method_def_ir_names.insert(stmt.plan_id, ir_name);
                        }
                    }
                } else {
                    // 如果函数有 const 泛型参数，存进 PolyType.const_binders
                    let poly = if const_binders.is_empty() {
                        PolyType::mono(fn_ty.clone())
                    } else {
                        // type_binders 从 solver 的新变量管理，PolyType 中 type_binders 留空
                        // （函数类型 Level 的泛型由 solver 处理，PolyType 仅存 const_binders）
                        PolyType::new_with_const(Vec::new(), const_binders.clone(), fn_ty.clone())
                    };
                    self.env.add_var(name.clone(), poly);
                }
            }
            crate::ast::StmtKind::Use {
                path,
                items,
                alias,
                item_aliases,
                ..
            } => {
                // 计算导入模式
                // use std.io → register as "io.print"
                // use std.io as str → register as "str.print"
                // use std.{print} → register as "print"
                // use std.{print as p} → register as "p"（#245 内联别名）
                // use std.{print, read} → register as "print", "read"
                let import_all = items.is_none();
                let aliases = alias.as_ref();

                // 通过 ModuleRegistry 查找模块导出，不再硬编码特定模块
                if let Some(module) = self.env.module_registry.get(path).cloned() {
                    let items_ref = items.as_ref();

                    // 收集需要导入的导出
                    let mut exports_to_import: Vec<&crate::frontend::module::Export> = Vec::new();
                    for export in module.exports.values() {
                        let should_import = import_all
                            || items_ref.is_some_and(|i| i.iter().any(|s| s.name == export.name));
                        if should_import {
                            exports_to_import.push(export);
                        }
                    }

                    // 根据别名情况注册
                    match (items.as_ref(), aliases) {
                        // use path (无 items，无 alias) → 提取 path 最后部分作为模块别名
                        (None, None) => {
                            let module_alias = path.split('.').next_back().unwrap_or(path);
                            // #321 W1003：登记导入本地名与导出成员监视
                            self.record_import_name(module_alias, stmt.span);
                            self.watch_import_members(module_alias, &module);
                            // 登记用户模块命名空间别名（std 走 is_std_submodule 机制，不入此表）
                            if !(path == "std" || path.starts_with("std.")) {
                                self.module_namespaces
                                    .insert(module_alias.to_string(), path.clone());
                            }
                            // 首先将模块本身注册为 Struct 类型（包含所有导出作为字段）
                            self.register_module_as_struct(path, module_alias, &module);
                            // 然后注册每个导出。带载荷的类型导出额外按**自身名**
                            // 补镜像：整体导入此前只注册模块 Struct，类型裸名
                            // （`use std.result` 后写 `Result(Int, String)`）不可用。
                            // 仅限 type_payload 非空的导出——native 类型家族桩
                            // （mono_type None）经 with_std 预载已有解析路径，
                            // 用宽松类型注册成值变量会污染值位置的类型名解析。
                            for export in exports_to_import {
                                if matches!(export.kind, crate::frontend::module::ExportKind::Type)
                                    && export.type_payload.is_some()
                                {
                                    self.register_use_export(
                                        &export.name,
                                        export,
                                        false,
                                        stmt.span,
                                    );
                                }
                                self.register_use_export(module_alias, export, true, stmt.span);
                            }
                        }
                        // use path as alias → 整个模块用别名注册
                        // #414：单/多别名统一走此臂——每个别名各绑一份模块 record
                        (None, Some(aliases)) => {
                            for alias in aliases {
                                let alias_name = alias.name.as_str();
                                // #321 W1003：登记导入本地名与导出成员监视
                                self.record_import_name(alias_name, stmt.span);
                                self.watch_import_members(alias_name, &module);
                                // 命名空间别名登记。#410：std 路径不再豁免——裸子模块名由
                                // is_std_submodule 兜住，别名只有这张表能救；漏登记则
                                // ir_gen 把 `m.sqrt` 当闭包值调用 → E8001 ICE
                                self.module_namespaces
                                    .insert(alias_name.to_string(), path.clone());
                                for export in &exports_to_import {
                                    if matches!(
                                        export.kind,
                                        crate::frontend::module::ExportKind::Type
                                    ) && export.type_payload.is_some()
                                    {
                                        self.register_use_export(
                                            &export.name,
                                            export,
                                            false,
                                            stmt.span,
                                        );
                                    }
                                    self.register_use_export(alias_name, export, true, stmt.span);
                                }
                            }
                        }
                        // use path.{a, b} / use path.{a as x}（#245：仅内联别名）。
                        // 按 item 名查导出——exports 是 HashMap 无序，zip 会错配。
                        (Some(item_names), _) => {
                            for (i, item) in item_names.iter().enumerate() {
                                let Some(export) = module.exports.get(&item.name) else {
                                    continue;
                                };
                                let local_name = item_aliases
                                    .as_ref()
                                    .and_then(|v| v.get(i))
                                    .and_then(|a| a.as_ref())
                                    .map(|a| a.name.as_str());
                                // #415：子模块导出经内联别名绑定时（`use std.{io as printer}`），
                                // is_std_submodule 只认裸子模块名，别名必须入 namespace 表，
                                // 否则 ir_gen 解析 `printer.print` → E3006。非别名条目入表与
                                // 既有机制重合（io → std.io），无害。
                                if matches!(
                                    export.kind,
                                    crate::frontend::module::ExportKind::SubModule
                                ) {
                                    let ns_name = local_name.unwrap_or(&item.name);
                                    self.module_namespaces
                                        .insert(ns_name.to_string(), export.full_path.clone());
                                }
                                // #321 W1003：登记导入本地名（内联别名优先）
                                match local_name {
                                    Some(local) => self.record_import_name(local, stmt.span),
                                    None => self.record_import_name(&item.name, stmt.span),
                                }
                                match local_name {
                                    Some(local) => {
                                        self.register_use_export(local, export, true, stmt.span)
                                    }
                                    None => self
                                        .register_use_export(&item.name, export, false, stmt.span),
                                }
                            }
                        }
                    }
                }
            }
            // 外部绑定: Type.method = function 或 Type.method = function[pos]
            crate::ast::StmtKind::Assign {
                target,
                value: Some(val),
                span,
                ..
            } => {
                let (type_name, method_name) = match target.as_ref() {
                    Expr::FieldAccess { expr, field, .. } => {
                        if let Expr::Var(tn, _) = expr.as_ref() {
                            (tn.clone(), field.clone())
                        } else {
                            return;
                        }
                    }
                    _ => return,
                };
                // 语义分流（issue #180 F 组）：base 必须是已注册类型才在 pass2 登记类型空间方法。
                // base 是值（实例）→ 不在此登记，由 pass3 check_stmt 做 schema 校验。
                if !matches!(
                    self.env.resolve_base_kind(&type_name),
                    crate::frontend::core::sema::environment::BaseKind::TypeSpace
                ) {
                    return;
                }
                // 从 value 提取 func_name 和位置提取结果（#563 甲案：提取器对
                // 超 i64 表示域的位置字面量返回 Err，渲染串供 E1064 文面）
                let (func_name, extracted) = match val.as_ref() {
                    Expr::Var(fn_name, _) => (fn_name.clone(), Ok(vec![0])),
                    Expr::Index {
                        expr: inner, index, ..
                    } => {
                        let fn_name = if let Expr::Var(n, _) = inner.as_ref() {
                            n.clone()
                        } else {
                            return;
                        };
                        (fn_name, crate::ast::Expr::extract_binding_positions(index))
                    }
                    _ => return,
                };
                let found = self.env.get_var(&func_name).map(|poly| poly.body.clone());
                if let Some(fn_ty) = found {
                    // #321 W1003：绑定为方法的导入函数视为已使用（pass2 解析，
                    // 不经 body_checker 的 Var 推断臂）
                    self.note_import_use(&func_name);
                    let total = self.binding_position_total(&func_name, &fn_ty);
                    let positions = match extracted {
                        Ok(positions) => positions,
                        Err(rendered) => {
                            self.add_error(
                                ErrorCodeDefinition::invalid_binding_position(&rendered, total)
                                    .at(*span)
                                    .build(),
                            );
                            return;
                        }
                    };
                    if let Some(positions) =
                        self.normalize_binding_positions(&positions, total, *span)
                    {
                        let method_ty = Self::method_type_after_binding(&fn_ty, &positions);
                        self.env
                            .add_method_binding(&type_name, &method_name, method_ty);
                        // E1113（6.9.2-B / issue #553 形态③）：外部绑定的槽位事实
                        self.register_external_method_slots(
                            &type_name,
                            &method_name,
                            &func_name,
                            &positions,
                        );
                    }
                }
            }
            _ => {}
        }
    }

    /// T3：pass2 收集**顶层值绑定**的类型（含非函数的 `name = expr`）。
    ///
    /// 此前 pass2 只收函数签名，值绑定只在 pass3 执行到语句时才入 scope——
    /// 导致前向引用（`main` 中引用后置绑定、`b = a + 1` 且 `a` 在后）报 E1001。
    /// 现在值绑定也在 pass2 登记，使其在整个模块内可见。
    ///
    /// 类型来源优先级：显式标注 > 初始化表达式的字面量类型 > 类型变量（待 pass3 统一）。
    fn collect_value_binding_signature(
        &mut self,
        stmt: &crate::ast::Stmt,
    ) {
        use crate::ast::{Expr, StmtKind};
        let StmtKind::Assign {
            target,
            type_annotation,
            value,
            ..
        } = &stmt.kind
        else {
            return;
        };
        // 只处理裸名绑定（`Type.method` 归方法路径）
        let Expr::Var(name, _) = target.as_ref() else {
            return;
        };
        // 函数绑定已在 collect_function_signature 登记，不重复
        let is_fn = value.as_ref().is_some_and(|v| {
            matches!(v.as_ref(), Expr::Lambda { .. })
                || Expr::block_binding_is_function(type_annotation.as_ref(), Some(v.as_ref()))
        });
        if is_fn {
            return;
        }
        // 已有该名字（函数签名或前面登记的值）则不覆盖
        if self.env.vars.contains_key(name) || self.early_value_bindings.contains_key(name) {
            return;
        }
        // 类型：显式标注优先；否则从字面量初始化推断一个保守类型
        let ty = match type_annotation {
            Some(t) => self.mono_from_annotation(&t.clone()),
            None => match value.as_deref() {
                Some(Expr::Lit(lit, _)) => match lit {
                    crate::frontend::core::lexer::tokens::Literal::Int(_) => MonoType::Int(64),
                    crate::frontend::core::lexer::tokens::Literal::Float(_) => MonoType::Float(64),
                    crate::frontend::core::lexer::tokens::Literal::String(_) => {
                        MonoType::make_string()
                    }
                    crate::frontend::core::lexer::tokens::Literal::Char(_) => MonoType::Char,
                    crate::frontend::core::lexer::tokens::Literal::Bool(_) => MonoType::Bool,
                    _ => self.env.solver().new_var(),
                },
                // 其余形态（块值、调用、引用、运算）：类型变量。
                // pass3 执行到该语句时统一出具体类型；这里只求「名字可见」。
                _ => self.env.solver().new_var(),
            },
        };
        self.early_value_bindings
            .insert(name.clone(), PolyType::mono(ty));
    }

    /// RFC-004: 归一化绑定位置（负索引从末尾计数，[-1] = 最后一个参数）并校验有效性。
    /// total 为被绑函数参数个数。无效位置报 E1064。
    ///
    /// #563 甲案：total=0 校验窗口收口——total 为 0（真零元函数 / 非 Fn 值 /
    /// 元数未知）时，RFC-004 条款 `pos < func.params.len()` 下任何显式位置都不
    /// 可能合法，报 E1064 而非原先的静默放行（原先可进 ir_gen 重排）。
    fn normalize_binding_positions(
        &mut self,
        positions: &[i64],
        total: usize,
        span: crate::util::span::Span,
    ) -> Option<Vec<i64>> {
        if total == 0 {
            if positions.is_empty() {
                return Some(Vec::new());
            }
            self.add_error(
                ErrorCodeDefinition::invalid_binding_position(&format!("{:?}", positions), total)
                    .at(span)
                    .build(),
            );
            return None;
        }
        let total_i = total as i64;
        let normalized: Vec<i64> = positions
            .iter()
            .map(|&p| if p < 0 { p + total_i } else { p })
            .collect();
        if normalized.iter().any(|&p| p < 0 || p >= total_i) {
            self.add_error(
                ErrorCodeDefinition::invalid_binding_position(&format!("{:?}", positions), total)
                    .at(span)
                    .build(),
            );
            return None;
        }
        Some(normalized)
    }

    /// RFC-004: 绑定后的方法类型——单位绑定时保留全签名（实例占住绑定参数位），
    /// 多位绑定时挖掉被绑参数，剩余参数由调用点填充。
    fn method_type_after_binding(
        fn_ty: &MonoType,
        positions: &[i64],
    ) -> MonoType {
        if positions.len() <= 1 {
            return fn_ty.clone();
        }
        match fn_ty {
            MonoType::Fn {
                params,
                return_type,
            } => {
                let new_params: Vec<MonoType> = params
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| !positions.contains(&(*i as i64)))
                    .map(|(_, p)| p.clone())
                    .collect();
                MonoType::Fn {
                    params: new_params,
                    return_type: return_type.clone(),
                }
            }
            other => other.clone(),
        }
    }

    /// RFC-004: 登记类型体绑定的待处理队列（须在函数签名收集 pass2 之后调用）。
    pub fn flush_pending_body_bindings(&mut self) {
        let pending = std::mem::take(&mut self.pending_body_bindings);
        for (type_name, binding, span) in pending {
            match &binding.kind {
                crate::ast::BindingKind::External {
                    function,
                    positions,
                } => {
                    self.register_external_method_binding(
                        &type_name,
                        &binding.name,
                        function,
                        positions,
                        span,
                    );
                }
                crate::ast::BindingKind::DefaultExternal { function } => {
                    self.register_external_method_binding(
                        &type_name,
                        &binding.name,
                        function,
                        &[0],
                        span,
                    );
                }
                crate::ast::BindingKind::Anonymous { .. } => {}
            }
        }
    }

    /// RFC-011a 阶段1: 判断类型体应用项是否为接口实例化形态——
    /// head 命中已注册类型构造器（generic_type_defs）且实参全为类型形态。
    fn is_interface_application(
        &self,
        ty: &crate::ast::Type,
    ) -> bool {
        use crate::ast::Type;
        if let Type::Generic {
            name: head, args, ..
        } = ty
        {
            let all_type_args = args.iter().all(|a| {
                matches!(
                    a,
                    Type::Name { .. }
                        | Type::Generic { .. }
                        | Type::MetaType { .. }
                        | Type::Ref { .. }
                )
            });
            return all_type_args && self.env.has_generic_def(head);
        }
        false
    }

    /// RFC-011a: 类型实参是否引用给定参数名（抽象引用 → 继承链接，不记待决实例化）
    fn type_arg_references(
        ty: &crate::ast::Type,
        params: &[String],
    ) -> bool {
        use crate::ast::Type;
        match ty {
            Type::Name { name, .. } => params.contains(name),
            Type::Generic { args, .. } => args.iter().any(|a| Self::type_arg_references(a, params)),
            Type::Ref { inner, .. } => Self::type_arg_references(inner, params),
            _ => false,
        }
    }

    /// RFC-011a 阶段2: 接口实例化完整性检查（须在 pass2 与类型体绑定登记之后调用）。
    /// 五步流程（§1）：识别（pass1 已记录）→ Self 替换展开 → 签名匹配 →
    /// 通过则登记 ImplementationProof → 失败报编译错误。
    pub fn finalize_interface_instantiations(&mut self) {
        let pending = std::mem::take(&mut self.pending_interface_instantiations);
        for inst in pending {
            let args: Vec<MonoType> = inst
                .args
                .iter()
                .map(|a| self.mono_from_annotation(&a.clone()))
                .collect();
            let _ = self.check_interface_instantiation(
                &inst.impl_type,
                &inst.interface_name,
                &args,
                inst.span,
            );
        }
    }

    /// 构造类型定义导出载荷（跨模块类型传播）。
    ///
    /// 在**签名收集期**的 checker env 上读取三张表：泛型模板、和类型变体、
    /// 类型体接口应用。接口应用条目与 `pending_interface_instantiations`
    /// 同源同构（AST `Expr(Generic)` 应用项，`is_interface_application` 判定），
    /// 区别仅在签名期不做完整性检查（那要在方法绑定齐备后进行，属定义方
    /// 模块自身的 finalize 职责）——分发查询只匹配 impl_type + args，导入方
    /// 据此恢复登记表即可。三张表全空的普通记录类型返回 None（导出退化为
    /// 既有 mono_type 快照，零开销）。
    /// 类型表达式是否引用指定类型名（模板 Self 位判定：
    /// `Index(Box(T), Int, T)` 的 `Box(T)` 引用 Box 自身）
    fn type_mentions_type(
        ty: &crate::ast::Type,
        name: &str,
    ) -> bool {
        use crate::ast::Type;
        match ty {
            Type::Name { name: n, .. } => n == name,
            Type::Generic { name: n, args, .. } => {
                n == name || args.iter().any(|a| Self::type_mentions_type(a, name))
            }
            Type::Ref { inner, .. } => Self::type_mentions_type(inner, name),
            _ => false,
        }
    }

    /// 模板条目的成员名：编译器侧规格接口取固定方法名，用户接口取
    /// 声明体的函数字段名（best-effort——完整性检查在方法定义处另行把关）
    fn interface_template_methods(
        head: &str,
        env: &TypeEnvironment,
    ) -> Vec<String> {
        if let Some(spec) = super::operator_interfaces::spec(head) {
            return vec![spec.method.to_string()];
        }
        env.generic_def(head)
            .map(|d| match &d.poly.body {
                MonoType::Struct(s) => s
                    .fields
                    .iter()
                    .filter(|f| matches!(f.ty, MonoType::Fn { .. }))
                    .map(|f| f.name.clone())
                    .collect(),
                _ => Vec::new(),
            })
            .unwrap_or_default()
    }

    pub fn type_def_export_payload(
        &self,
        name: &str,
        definition: &crate::ast::Type,
    ) -> Option<crate::frontend::module::TypeDefPayload> {
        use crate::ast::{Type, TypeBodyItem};
        let type_def = self.env.generic_def(name).cloned();
        let sum_variants = self.env.sum_types.get(name).cloned().unwrap_or_default();
        let mut interface_impls: Vec<(String, super::environment::InterfaceImplEntry)> = Vec::new();
        if let Type::Struct { body } = definition {
            for item in body {
                let TypeBodyItem::Expr(ty) = item else {
                    continue;
                };
                if !self.is_interface_application(ty) {
                    continue;
                }
                let Type::Generic {
                    name: head,
                    args: ast_args,
                    ..
                } = ty
                else {
                    continue;
                };
                let mono_args: Vec<MonoType> = ast_args
                    .iter()
                    .map(|a| self.mono_from_annotation(&a.clone()))
                    .collect();
                // 尽力收集成员名（接口模板体的函数字段名）；完整性检查
                // 仍由定义方 finalize 负责，分发查询只匹配 impl_type + args
                let methods = self
                    .env
                    .generic_def(head)
                    .map(|d| match &d.poly.body {
                        MonoType::Struct(s) => s
                            .fields
                            .iter()
                            .filter(|f| matches!(f.ty, MonoType::Fn { .. }))
                            .map(|f| f.name.clone())
                            .collect(),
                        _ => Vec::new(),
                    })
                    .unwrap_or_default();
                interface_impls.push((
                    head.clone(),
                    super::environment::InterfaceImplEntry {
                        impl_type: name.to_string(),
                        args: mono_args,
                        methods,
                        native: false,
                    },
                ));
            }
        }
        // B.4 §三.2：仅含证据字段或自引用精化字段的记录携带模型；纯数据记录 None。
        let carrier = self
            .env
            .record_models
            .get(name)
            .filter(|model| model.has_evidence() || !model.admission_fields.is_empty())
            .cloned();
        if type_def.is_none()
            && sum_variants.is_empty()
            && interface_impls.is_empty()
            && carrier.is_none()
        {
            return None;
        }
        let record_model = carrier.map(|mut model| {
            model.libraries = self.derive_libraries(&model);
            model
        });
        let signature_hash = record_model
            .as_ref()
            .map(|model| model.signature_hash())
            .unwrap_or_else(|| crate::util::content_hash::ContentHash::of_text(""));
        Some(crate::frontend::module::TypeDefPayload {
            type_def,
            sum_variants,
            interface_impls,
            record_model,
            signature_hash,
        })
    }

    /// B.4 §八.1：从义务/证据槽的 `Call` 头派生证据来源清单。
    ///
    /// 过滤 proof family 参数与内置谓词（`probe::is_builtin_predicate_name` 单源），
    /// 按 id 字典序去重；来源规范文本由 `proof_source_digest`（与导入前置检查同源）。
    fn derive_libraries(
        &self,
        model: &crate::frontend::core::sema::record_model::RecordModel,
    ) -> Vec<crate::frontend::core::sema::record_model::LibraryRef> {
        let mut heads: Vec<&str> = Vec::new();
        for obligation in &model.obligations {
            heads.extend(obligation.proposition.constraint.call_heads());
        }
        for slot in &model.evidence {
            if let Some(proposition) = &slot.proposition {
                heads.extend(proposition.constraint.call_heads());
            }
        }
        let family_params: std::collections::HashSet<&str> = model
            .type_params
            .iter()
            .filter(|param| {
                matches!(
                    param.kind,
                    crate::frontend::core::sema::record_model::RecordTypeParamKind::Family { .. }
                )
            })
            .map(|param| param.name.as_str())
            .collect();
        // 来源身份 = **(定义名, 规范文本指纹)**：同名不同绑定必须各自成条。
        // 按名去重（旧实现）会把第二条绑定静默丢掉——导入面于是看不到「同名不同
        // 绑定」，前置检查就只能按名字匹配（T23 的按名不按绑定，F-1 同病史）。
        let mut refs: Vec<crate::frontend::core::sema::record_model::LibraryRef> = Vec::new();
        for head in heads {
            if family_params.contains(head)
                || crate::frontend::core::sema::probe::is_builtin_predicate_name(head)
            {
                continue;
            }
            let hash = self.proof_source_digest(head).unwrap_or_else(|| {
                crate::util::content_hash::ContentHash::of_text(&format!("unresolved:{head}"))
            });
            refs.push(crate::frontend::core::sema::record_model::LibraryRef {
                kind: crate::frontend::core::sema::record_model::LibraryKind::Proof,
                id: head.to_string(),
                hash,
            });
        }
        refs.sort_by(|a, b| (a.id.as_str(), a.hash).cmp(&(b.id.as_str(), b.hash)));
        refs.dedup_by(|a, b| a.id == b.id && a.hash == b.hash);
        refs
    }

    /// B.4 §六.2：来源定义的规范文本指纹（导出口与导入构造前置检查的**单源**）。
    ///
    /// 谓词 → `PredicateDef` 三元；证明函数 → 形参/返回 + 约束体表达式。
    /// 无约束体可辨（Assign 形证明函数）⇒ `None`（导出登记 unresolved 哨兵）。
    fn proof_source_digest(
        &self,
        name: &str,
    ) -> Option<crate::util::content_hash::ContentHash> {
        if let Some(def) = self.env.predicate_defs.get(name) {
            // 来源必须是**本地声明**的绑定：导入的谓词只并进 `predicate_defs`
            // （`register_use_export` 按 use 门控并入），没有本地定义体。用它的三元
            // 做指纹等于把「别处定义的同名绑定」当成自己的来源（按名不按绑定）——
            // 失败闭合，交给前置检查报 E4020。
            if !self.type_definition_bodies.contains_key(name) {
                return None;
            }
            return Some(crate::util::content_hash::ContentHash::of_text(&format!(
                "predicate {} {} {}",
                def.param_name, def.param_type, def.constraint
            )));
        }
        let var = self.env.vars.get(name)?;
        let crate::frontend::core::types::mono::MonoType::Fn {
            params,
            return_type,
            ..
        } = &var.body
        else {
            return None;
        };
        if !matches!(
            **return_type,
            crate::frontend::core::types::mono::MonoType::MetaType { .. }
        ) {
            return None;
        }
        let body = self.type_definition_bodies.get(name)?;
        let constraint = body.iter().find_map(|item| match item {
            crate::ast::TypeBodyItem::Expr(crate::ast::Type::ConstExpr(expr)) => {
                crate::frontend::core::types::eval::const_eval::convert_expr_to_const_expr(expr)
            }
            _ => None,
        })?;
        let params_text = params
            .iter()
            .map(|param| param.to_string())
            .collect::<Vec<_>>()
            .join(",");
        Some(crate::util::content_hash::ContentHash::of_text(&format!(
            "prooffn ({params_text}) -> {} body {}",
            return_type, constraint
        )))
    }

    /// RFC-011a: 展开接口成员列表（递归支持接口继承，Self 延迟替换）。
    /// 返回 (方法名, 替换后签名)；同名成员后者覆盖前者。
    fn expand_interface_members(
        &mut self,
        interface_name: &str,
        args: &[MonoType],
        visiting: &mut Vec<String>,
        span: crate::util::span::Span,
    ) -> Result<Vec<(String, MonoType)>, ()> {
        use crate::ast::Type;
        if visiting.iter().any(|v| v == interface_name) {
            // 循环继承：终止该分支展开
            return Ok(Vec::new());
        }
        visiting.push(interface_name.to_string());

        // RFC-011b 阶段 2: Try 接口（四成员）编译器侧展开
        if interface_name == super::operator_interfaces::TRY_NAME {
            if args.len() != 3 {
                self.add_error(
                    ErrorCodeDefinition::interface_arity_mismatch(interface_name, 3, args.len())
                        .at(span)
                        .build(),
                );
                return Err(());
            }
            visiting.pop();
            return Ok(super::operator_interfaces::expand_try_members(args));
        }

        // RFC-011b: 七个运算符接口走编译器侧规格（成员签名模板），
        // 不依赖用户源码声明体；其余接口照旧从 generic_type_defs + 声明体展开
        if let Some(spec) = super::operator_interfaces::spec(interface_name) {
            let param_names: Vec<String> = spec.params.iter().map(|s| s.to_string()).collect();
            if param_names.len() != args.len() {
                self.add_error(
                    ErrorCodeDefinition::interface_arity_mismatch(
                        interface_name,
                        param_names.len(),
                        args.len(),
                    )
                    .at(span)
                    .build(),
                );
                return Err(());
            }
            let sig = super::operator_interfaces::member_signature(spec);
            let substituted = TypeEnvironment::replace_type_params(&sig, &param_names, args);
            visiting.pop();
            return Ok(vec![(spec.method.to_string(), substituted)]);
        }

        let Some(param_names) = self
            .env
            .generic_def(interface_name)
            .map(|d| d.type_param_names.clone())
        else {
            self.add_error(
                ErrorCodeDefinition::unknown_interface(interface_name)
                    .at(span)
                    .build(),
            );
            return Err(());
        };
        if param_names.len() != args.len() {
            self.add_error(
                ErrorCodeDefinition::interface_arity_mismatch(
                    interface_name,
                    param_names.len(),
                    args.len(),
                )
                .at(span)
                .build(),
            );
            return Err(());
        }
        let Some(body) = self.type_definition_bodies.get(interface_name).cloned() else {
            visiting.pop();
            return Ok(Vec::new());
        };

        let mut members: Vec<(String, MonoType)> = Vec::new();
        for item in &body {
            match item {
                TypeBodyItem::Field(f) => {
                    let ty = self.mono_from_annotation(&f.ty.clone());
                    let ty = TypeEnvironment::replace_type_params(&ty, &param_names, args);
                    if !matches!(ty, MonoType::Fn { .. }) {
                        // RFC-011a §1: 接口成员必须是方法（函数类型字段）
                        self.add_error(
                            ErrorCodeDefinition::interface_method_mismatch(
                                interface_name,
                                &f.name,
                                "函数类型",
                                &ty.to_string(),
                            )
                            .at(span)
                            .build(),
                        );
                        return Err(());
                    }
                    members.push((f.name.clone(), ty));
                }
                TypeBodyItem::Expr(Type::Generic {
                    name: head,
                    args: nested_args,
                    ..
                }) => {
                    // 接口继承：先替换当前接口类型参数再递归展开（Self 延迟替换）
                    let nested: Vec<MonoType> = nested_args
                        .iter()
                        .map(|a| {
                            let m = self.mono_from_annotation(&a.clone());
                            TypeEnvironment::replace_type_params(&m, &param_names, args)
                        })
                        .collect();
                    match self.expand_interface_members(head, &nested, visiting, span) {
                        Ok(sub) => members.extend(sub),
                        Err(()) => return Err(()),
                    }
                }
                _ => {}
            }
        }
        visiting.pop();
        Ok(members)
    }

    /// RFC-011a 阶段2: 对单个接口实例化做完整性检查并登记实现证明。
    fn check_interface_instantiation(
        &mut self,
        impl_type: &str,
        interface_name: &str,
        args: &[MonoType],
        span: crate::util::span::Span,
    ) -> Result<(), ()> {
        // RFC-011b 孤儿规则：实现跟随类型的定义模块。类型体内实例化的
        // impl_type 恒为外层类型，执法落点因此在 Self 位——运算符接口
        // `Add(X, R, O)` 的 X 必须与声明类型名义相同，用户无法借自己
        // 类型体的实例化给内建类型（Int/List 等）当 Self 补运算符。
        // （native 登记走 register_native_entries，不经此检查。）
        if super::operator_interfaces::spec(interface_name).is_some() {
            let self_head = args.first().and_then(|a| match a {
                MonoType::Struct(s) => Some(s.name.clone()),
                MonoType::TypeRef(n) => Some(n.clone()),
                MonoType::Generic { name, .. } => Some(name.clone()),
                // 内建标量经 from_builtin_name 物化（Add(Int,..) 的 Int → Int(64)）
                MonoType::Int(_) => Some(
                    Nominal::flat(AsRef::<str>::as_ref(&("Int")))
                        .expect("type name must be bare and non-empty"),
                ),
                MonoType::Float(_) => Some(
                    Nominal::flat(AsRef::<str>::as_ref(&("Float")))
                        .expect("type name must be bare and non-empty"),
                ),
                MonoType::Bool => Some(
                    Nominal::flat(AsRef::<str>::as_ref(&("Bool")))
                        .expect("type name must be bare and non-empty"),
                ),
                MonoType::Char => Some(
                    Nominal::flat(AsRef::<str>::as_ref(&("Char")))
                        .expect("type name must be bare and non-empty"),
                ),
                MonoType::Void => Some(
                    Nominal::flat(AsRef::<str>::as_ref(&("Void")))
                        .expect("type name must be bare and non-empty"),
                ),
                _ => None,
            });
            if self_head.as_ref().map(|n| n.bare()) != Some(impl_type) {
                let shown = self_head.unwrap_or_else(|| {
                    Nominal::flat(AsRef::<str>::as_ref(&("?")))
                        .expect("type name must be bare and non-empty")
                });
                self.add_error(
                    ErrorCodeDefinition::interface_impl_outside_defining_module(
                        shown.bare(),
                        interface_name,
                    )
                    .at(span)
                    .build(),
                );
                return Err(());
            }
        }
        let mut visiting = Vec::new();
        let members = self.expand_interface_members(interface_name, args, &mut visiting, span)?;

        // §1.2 命名空间共享：接口方法名与实现类型已有字段同名 → 冲突
        let impl_field_names: Vec<String> = match self.env.types.get(impl_type) {
            Some(poly) => match &poly.body {
                MonoType::Struct(s) => s.fields.iter().map(|f| f.name.clone()).collect(),
                _ => Vec::new(),
            },
            None => Vec::new(),
        };
        for (member, _) in &members {
            if impl_field_names.contains(member) {
                self.add_error(
                    ErrorCodeDefinition::interface_member_conflict(impl_type, member)
                        .at(span)
                        .build(),
                );
                return Err(());
            }
        }

        // 完整性检查：每个接口成员须有同名实现且 Self 替换后签名一致。
        // RFC-011b: 按重载候选集匹配——同名方法存在多个签名（实例化级重载）
        // 时任一匹配即可；method_bindings 单值表会互相覆盖，不可用。
        let mut methods: Vec<String> = Vec::new();
        for (member, expected) in &members {
            // 键由 env 单点解析（D-5）：接口成员是方法身份，不是拼出来的字符串
            let candidates = self
                .env
                .resolve_method_key(impl_type, member)
                .and_then(|key| self.env.get_method_overloads(&key).cloned())
                .unwrap_or_default();
            if candidates.is_empty() {
                self.add_error(
                    ErrorCodeDefinition::interface_method_missing(
                        impl_type,
                        interface_name,
                        member,
                    )
                    .at(span)
                    .build(),
                );
                return Err(());
            }
            // impl 签名中的 Self 是 impl 类型的别名（RFC-011a §3）——
            // 两侧用同一实参替换后再比较，impl 写 &Self 或 &Dog 均匹配
            let mut matched = false;
            let mut last_found = None;
            for candidate in &candidates {
                let found =
                    TypeEnvironment::replace_type_params(candidate, &["Self".to_string()], args);
                if &found == expected {
                    matched = true;
                    break;
                }
                last_found = Some(found);
            }
            if !matched {
                let found = last_found.unwrap_or_else(|| candidates[0].clone());
                self.add_error(
                    ErrorCodeDefinition::interface_method_mismatch(
                        impl_type,
                        member,
                        &expected.to_string(),
                        &found.to_string(),
                    )
                    .at(span)
                    .build(),
                );
                return Err(());
            }
            methods.push(member.clone());
        }

        // 通过 → 生成实现证明（纯编译期概念，运行时擦除，§5.3/§6.4）
        self.env.implementation_proofs.push(ImplementationProof {
            type_name: impl_type.to_string(),
            interface_name: interface_name.to_string(),
            methods: methods.clone(),
        });

        // RFC-011b: 写入接口实现登记表（带类型实参维度）——
        // 运算符查询与约束求解的唯一判据，与 proof 同步落表
        self.env.add_interface_impl(
            interface_name,
            super::environment::InterfaceImplEntry {
                impl_type: impl_type.to_string(),
                args: args.to_vec(),
                methods,
                native: false,
            },
        );

        // 接口名追加进实现类型的 interfaces 面（LSP/阶段3 类型收集消费）。
        // types 与 vars 必须同步：构造器调用（Dog("Rex")）返回的是 vars 里的
        // StructType，只改 types 会让 structured-subtyping 臂（solver.rs:626）
        // 拿到空 interfaces，List(Animal)/标量存在类型赋值全部 E1002。
        let poly = self.env.types.get(impl_type);
        if let Some(poly) = poly {
            if let MonoType::Struct(s) = &poly.body {
                let mut s = s.clone();
                // 接口名是名义名位（D64）：与注解里的接口写法同一解析器升格为身份
                // （本单元声明的接口 = 本单元模块键；native 接口/幻名保持平路径）。
                // 只压平路径会让 Animal(Dog) 的实现面与 a: Animal 的注解面分属
                // 两种编码，结构化子型/存在类型成员判定判异（E1101）。
                let iface_identity = self
                    .env
                    .import_face
                    .type_identity(
                        crate::frontend::core::sema::import_face::WrittenTypeName::from_ast(
                            interface_name,
                        ),
                    )
                    .unwrap_or_else(|| {
                        Nominal::flat(AsRef::<str>::as_ref(&(interface_name)))
                            .expect("type name must be bare and non-empty")
                    });
                if !s.interfaces.iter().any(|i| i == &iface_identity) {
                    s.interfaces.push(iface_identity);
                    let updated = PolyType {
                        type_binders: poly.type_binders.clone(),
                        const_binders: poly.const_binders.clone(),
                        body: MonoType::Struct(s),
                    };
                    self.env
                        .types
                        .insert(impl_type.to_string(), updated.clone());
                    self.env.vars.insert(impl_type.to_string(), updated);
                }
            }
        }
        Ok(())
    }

    /// RFC-004: 将 `Type.method = fn[pos]` 形态的绑定登记到 method_bindings。
    /// 函数尚未注册（前向引用）时静默跳过——与既有宽松行为一致。
    fn register_external_method_binding(
        &mut self,
        type_name: &str,
        method_name: &str,
        func_name: &str,
        positions: &[i64],
        span: crate::util::span::Span,
    ) {
        let found = self.env.get_var(func_name).map(|poly| poly.body.clone());
        let Some(fn_ty) = found else {
            return;
        };
        // #321 W1003：类型体外部绑定解析的导入函数视为已使用（pass2 解析）
        self.note_import_use(func_name);
        let total = self.binding_position_total(func_name, &fn_ty);
        if let Some(positions) = self.normalize_binding_positions(positions, total, span) {
            let method_ty = Self::method_type_after_binding(&fn_ty, &positions);
            self.env
                .add_method_binding(type_name, method_name, method_ty.clone());
            // E1113（6.9.2-B / issue #553 形态③）：类型体外部绑定的槽位事实
            self.register_external_method_slots(type_name, method_name, func_name, &positions);
            // RFC-011b: 绑定形态同样进重载候选表（接口完整性检查按候选集匹配）。
            // #452：外部绑定的形参名在 typecheck 侧拿不到（被绑函数只留签名、
            // 不留名字），留空 = 调用点不按名匹配（不冒充「名字已核对」）。
            // 外部绑定不生成方法体 IR，没有定义身份可登记——只维护调用侧候选表。
            let _ = self.env.add_method_overload_with_params(
                type_name,
                method_name,
                method_ty,
                Vec::new(),
            );
        }
    }

    /// RFC-004 绑定位置范围判定的元数基数（#563 甲案：total=0 窗口的事实源修正）。
    ///
    /// 被绑函数的 MonoType 参数个数在 RFC-007 无标注形参（`ty: None`，如
    /// `(Int, Int) -> Int` 的匿名风格）下会被签名登记期的 `filter_map(|p| p.ty)`
    /// 丢弃而虚减为 0——该 0 不是真零元，此时以 `declared_call_site_params`
    /// 的声明序值形参名表（**同一注解 AST** 的 `runtime_value_params`，签名
    /// 收集阶段登记于此——collect_function_signature，宿主循环即 pass2）为
    /// 元数事实源。仍取到 0 = 真零元 / 非 Fn 值 / 元数未知，交
    /// `normalize_binding_positions` 的窗口收口臂判 E1064。
    fn binding_position_total(
        &self,
        func_name: &str,
        mono_body: &MonoType,
    ) -> usize {
        let mono_total = match mono_body {
            MonoType::Fn { params, .. } => params.len(),
            _ => 0,
        };
        if mono_total > 0 {
            return mono_total;
        }
        self.declared_call_site_params
            .get(func_name)
            .map(|slots| slots.names.len())
            .unwrap_or(0)
    }

    /// E1113（6.9.2-B / issue #553 形态③）：外部绑定方法的**槽位事实**登记。
    ///
    /// 两条方法绑定登记口——顶层 `Type.method = f[pos]`（`collect_function_signature`
    /// 的 Assign 臂）与类型体 External/DefaultExternal（`register_external_method_
    /// binding`）——此前只登记 `method_bindings`，调用点槽位查表缺项 ⇒ 静默不判。
    /// 本帮助函数把事实补进 `declared_call_site_params`：键与 `add_method_binding`
    /// 同一构造（`{type}.{method}`），`names` 直读被绑函数**签名收集期已登记**的
    /// 槽位条目、q=0 子集直读其 `PolyType::const_binders`（定义方已登记形态直读，
    /// 不从签名形态反推——#539 同纪律），判定函数零改动。
    ///
    /// 名字集合同步 `method_type_after_binding` 的挖位规则：单位绑定保留全签名
    /// （实例占住被绑位——接收者位由判定侧 `recv_offset` 对齐 `method_binding_
    /// call_key` 的接收者校验），多位绑定挖掉被绑位。q=0 名单与名字集合求交
    /// （被绑位恰是 q=0 槽的多位绑定语义归 6.6.x 绑定面，不在此猜）。
    /// 被绑函数无 q=0 事实（`const_binders` 空）时不登记——空 `const_params`
    /// 条目在判定侧恒 `NotTarget`，登记了也无行为面。条目按**首登记为准**
    ///（`or_insert`，与方法声明口 #538 的登记同口径：重载方法不互相覆盖槽位事实）。
    fn register_external_method_slots(
        &mut self,
        type_name: &str,
        method_name: &str,
        func_name: &str,
        positions: &[i64],
    ) {
        let Some(slots) = self.declared_call_site_params.get(func_name) else {
            return;
        };
        let Some(poly) = self.env.get_var(func_name) else {
            return;
        };
        let q0_names: Vec<String> = poly.const_binders.iter().map(|b| b.name.clone()).collect();
        if q0_names.is_empty() {
            return;
        }
        let names: Vec<String> = if positions.len() <= 1 {
            slots.names.clone()
        } else {
            slots
                .names
                .iter()
                .enumerate()
                .filter(|(i, _)| !positions.contains(&(*i as i64)))
                .map(|(_, n)| n.clone())
                .collect()
        };
        let const_params: Vec<String> =
            q0_names.into_iter().filter(|n| names.contains(n)).collect();
        if const_params.is_empty() {
            return;
        }
        // 键 = 方法身份的投影（与 `add_method_binding` 同一解析入口）
        let Some(key) = self.env.resolve_method_key(type_name, method_name) else {
            return;
        };
        self.declared_call_site_params
            .entry(key.project())
            .or_insert(CallSiteSlots {
                names,
                const_params,
            });
    }

    /// 将模块注册为 Struct 类型（包含所有导出作为字段）
    /// native/未知导出的宽松类型占位（fresh var -> Void）。
    ///
    /// ponytail: std native FFI 边界本就丢类型精度，用宽松占位是诚实的永久状态，
    /// 不是临时 hack。用户模块走 export.mono_type 的完整真实类型。
    fn loose_native_type(&mut self) -> MonoType {
        MonoType::Fn {
            params: vec![self.env.solver().new_var()],
            return_type: Box::new(MonoType::Void),
        }
    }

    /// 导出的注册类型：有真实类型用真实的（用户模块），否则走宽松占位（native）。
    fn export_register_type(
        &mut self,
        export: &crate::frontend::module::Export,
    ) -> MonoType {
        export
            .mono_type
            .clone()
            .unwrap_or_else(|| self.loose_native_type())
    }

    fn register_module_as_struct(
        &mut self,
        _module_path: &str,
        module_alias: &str,
        module: &crate::frontend::module::ModuleInfo,
    ) {
        let mut fields = Vec::new();
        for export in module.exports.values() {
            let field_ty = self.export_register_type(export);
            // 命名空间成员不是构造参数：旧表示用**空**默认值向量表达（required=0，
            // 任意实参数被接受）。单列无法表达长度不匹配，故逐字段写 `has_default`
            // 以保持旧 arity 行为（零行为；见提交信息的报告）。
            fields.push(crate::frontend::core::types::mono::StructFieldInfo {
                name: export.name.clone(),
                ty: field_ty,
                quantity: None,
                is_mut: false,
                has_default: true,
            });
        }
        let module_ty = MonoType::Struct(crate::frontend::core::types::mono::StructType {
            name: Nominal::flat(AsRef::<str>::as_ref(&(module_alias)))
                .expect("type name must be bare and non-empty"),
            fields,
            methods: HashMap::new(),
            interfaces: vec![],
        });
        self.env.module_aliases.insert(module_alias.to_string());
        self.env
            .add_var(module_alias.to_string(), PolyType::mono(module_ty));
    }

    /// 注册单个导出
    /// - `use_alias`: 是否使用别名模式，为 true 时注册名为 prefix，否则为 export.name
    fn register_use_export(
        &mut self,
        prefix: &str,
        export: &crate::frontend::module::Export,
        use_alias: bool,
        span: crate::util::span::Span,
    ) {
        let register_name = if use_alias {
            prefix.to_string()
        } else {
            export.name.clone()
        };

        match export.kind {
            crate::frontend::module::ExportKind::SubModule => {
                // 子模块作为命名空间
                let sub_module_path = export.full_path.clone();
                let mut fields = Vec::new();
                let mut payload_type_exports = Vec::new();
                if let Some(sub_module) = self.env.module_registry.get(&sub_module_path).cloned() {
                    for sub_export in sub_module.exports.values() {
                        let field_ty = self.export_register_type(sub_export);
                        // 同命名空间口径（旧表示为空默认值向量 ⇒ required=0）。
                        fields.push(crate::frontend::core::types::mono::StructFieldInfo {
                            name: sub_export.name.clone(),
                            ty: field_ty,
                            quantity: None,
                            is_mut: false,
                            has_default: true,
                        });
                        // 分组 use（`use std.{result}`）与整模块 use 同权：子模块内
                        // 带载荷的 Type 导出按裸名补镜像——裸名构造
                        // （`Result(Int, String)`）与 match 变体解构的变体集
                        // （sum_types）都依赖这份注册，与整模块导入臂同一规则。
                        if matches!(sub_export.kind, crate::frontend::module::ExportKind::Type)
                            && sub_export.type_payload.is_some()
                        {
                            payload_type_exports.push(sub_export.clone());
                        }
                    }
                }
                let module_ty = MonoType::Struct(crate::frontend::core::types::mono::StructType {
                    name: Nominal::flat(AsRef::<str>::as_ref(&(export.name.clone())))
                        .expect("type name must be bare and non-empty"),
                    fields,
                    methods: HashMap::new(),
                    interfaces: vec![],
                });
                // 分组导入的子模块命名空间（`use std.{result}` 后 `result.nope`）
                // 同样按模块语义报 E1043。
                self.env.module_aliases.insert(register_name.clone());
                self.env.add_var(register_name, PolyType::mono(module_ty));
                for sub_export in &payload_type_exports {
                    self.register_use_export(&sub_export.name, sub_export, false, span);
                }
            }
            crate::frontend::module::ExportKind::Type => {
                // 类型导出：镜像本地类型定义，同时注册到类型空间与值空间，
                // 使构造（Point(...)）与字段访问（p.x）能解析结构体。
                // 类型空间已有同名（native 类型家族经 with_std 预载，如 std.result
                // 的 Error）时不得用宽松类型覆盖值空间——否则该名字在值位置
                // 不再解析为类型名，和类型实参报 E1002。
                if self.env.get_var(&register_name).is_some()
                    || self.env.types.contains_written(&register_name)
                {
                    return;
                }
                // 量词必须随导入类型表示一起落地（在 add_type/add_var **之前**）：
                // Registry 签名可能丢字段量词，构造 arity 与字段访问读的是这里。
                let ty = self.export_register_type(export);
                let ty = match export
                    .type_payload
                    .as_ref()
                    .and_then(|p| p.record_model.as_ref())
                {
                    Some(model) => {
                        crate::frontend::core::sema::record_model::apply_quantities(ty, Some(model))
                    }
                    None => ty,
                };
                let poly = PolyType::mono(ty);
                self.env.add_type(register_name.clone(), poly.clone());
                // 定义名同源镜像：IR/构造 arity 按定义名查（B.4 §五.4）。
                if let Some(model) = export
                    .type_payload
                    .as_ref()
                    .and_then(|payload| payload.record_model.as_ref())
                {
                    if model.name != register_name {
                        self.env.add_type(model.name.clone(), poly.clone());
                    }
                }
                // #524 甲案：谓词 def 随导出携带、按 use 门控在此并入导入方
                // `env.predicate_defs`（模板面：正格化 `IsPositive(N)` → `N > 0`），
                // 并同构登记 proof-fn 形态变量（剥基类型面：`proof_fn_bases` 的
                // 判据源）——两样与本地面 `add_type_definition` 的登记产物完全
                // 同权（vars 最终值同为 Fn 形态，Struct poly 只留类型空间）。
                // 门控即调用面：本函数只被 use 语句选中的导出调用，未导入的
                // 谓词不进表 ⇒ 解析失败（正确行为，2026-11-03 用户裁决）。
                if let Some(def) = &export.predicate_def {
                    // 模板面（#524 甲案，语义不变）：def 按 use 门控并入
                    // `env.predicate_defs`——正格化（`try_resolve` 阶段 1 /
                    // `refine_predicate_from_ast_args` 臂 1）的唯一模板源。
                    self.env
                        .predicate_defs
                        .insert(register_name.clone(), def.clone());
                }
                if let Some(params) = &export.proof_fn_params {
                    // #527/#551：单参数与多参数谓词**同通道**——形参清单随导出
                    // 携带（定义方 vars 的已登记形态直读，`orchestrator::
                    // extract_module_info`）。经形态构造单源 `proof_fn_type`
                    // 重建**与本地面 `add_type_definition`（RFC-027 Phase 2.5
                    // 分支）完全同构**的 proof-fn 形态变量——「导入谓词与本地面
                    // 同权」（#524 甲案）在全部 proof-fn 形态成立。
                    // #551 前单参数形态曾按 `def.param_type` 重建：无标注形参时
                    // `collect_predicate_defs` 的 Int(64) 默认值会造出本地面没有
                    // 的形参表（本地面 Phase 2.5 臂丢弃无标注形参）——两臂构造
                    // 的 Fn 形态分歧，本地拒绝、导入放行。
                    // **不并入 `env.predicate_defs`**（上面的 def 臂才是模板面
                    // 入口）：多参数谓词在本地面的第零遍同样不登记——导入面
                    // 照抄即同权，E1093 设计面不扩权（多参数的元数检查走
                    // `lookup_proof_fn_base_type` 按全形参判）。
                    self.env.add_var(
                        register_name.clone(),
                        PolyType::mono(
                            crate::frontend::core::sema::predicate_resolver::PredicateDef::proof_fn_type(
                                params,
                            ),
                        ),
                    );
                } else if let Some(def) = &export.predicate_def {
                    // 兜底（#524 原构造）：vars 直读拿不到形态的路径（导出面
                    // 未走 `extract_module_info` 的构造点——现网导出面全部经它
                    // 或显式双 None，常态不达）按 def.param_type 重建。
                    // 第三类（不达本臂，列于此防误读）：Assign 形态谓词的
                    // Function/Constant 导出——kind 非 Type 不进 Type 臂，
                    // `proof_fn_params` 恒 None，其 proof-fn 形态变量由导出
                    // `mono_type` 直读携带（下方 `_ =>` 臂 `export_register_type`
                    // 原样入值空间），def 并入模板面即同权，无需重建。
                    self.env
                        .add_var(
                            register_name.clone(),
                            PolyType::mono(crate::frontend::core::sema::predicate_resolver::PredicateDef::proof_fn_type(
                                std::slice::from_ref(&def.param_type),
                            )),
                        );
                } else {
                    self.env.add_var(register_name.clone(), poly);
                }
                // 跨模块类型传播：恢复定义方三张表（泛型模板 / 和类型变体 /
                // 接口实现登记）——变体构造、match 变体解构、`?` 与运算符
                // 分发的唯一判据都在这三张表里
                self.register_type_payload(&register_name, export, span);
            }
            _ => {
                // 如果变量已存在（比如已经是 Struct 类型），则跳过
                if self.env.get_var(&register_name).is_some() {
                    return;
                }
                let ty = self.export_register_type(export);
                self.env.add_var(register_name.clone(), PolyType::mono(ty));
                // #524 甲案：Assign 形态谓词（Function 导出，mono_type 已是
                // proof-fn 形态）只差约束体模板——def 同样按 use 门控并入，
                // 模板面与 TypeDefinition 形态同权，不降级为不透明 Call。
                if let Some(def) = &export.predicate_def {
                    self.env.predicate_defs.insert(register_name, def.clone());
                }
            }
        }
    }

    /// 跨模块类型传播：把类型导出载荷写入导入方 env 的三张表
    /// （`generic_type_defs` / `sum_types` / `interface_impl_registry`）。
    /// 无载荷（普通记录类型导出、native 导出）为空操作。
    fn register_type_payload(
        &mut self,
        name: &str,
        export: &crate::frontend::module::Export,
        span: crate::util::span::Span,
    ) {
        let Some(payload) = &export.type_payload else {
            return;
        };
        // B.4 §五.1①：完整性校验——重算模型指纹，不符即硬错误且不注册。
        if let Some(model) = &payload.record_model {
            if model.signature_hash() != payload.signature_hash {
                self.add_error(
                    crate::util::diagnostic::ErrorCodeDefinition::import_error(
                        &export.full_path,
                        "证据载荷指纹不一致",
                    )
                    .at(span)
                    .build(),
                );
                return;
            }
        }
        if let Some(def) = &payload.type_def {
            self.env.add_generic_type_def(name.to_string(), def.clone());
        }
        if !payload.sum_variants.is_empty() {
            self.env
                .sum_types
                .insert(name.to_string(), payload.sum_variants.clone());
        }
        for (interface_name, entry) in &payload.interface_impls {
            self.env.add_interface_impl(interface_name, entry.clone());
        }
        // B.4 §五.1②：恢复记录模型（本地名键 + 定义名同源双键）。
        if let Some(model) = &payload.record_model {
            let mut imported = model.clone();
            imported.from_payload = true;
            self.env
                .record_models
                .insert(name.to_string(), imported.clone());
            if name != model.name {
                self.env
                    .record_models
                    .entry(model.name.clone())
                    .or_insert(imported);
            }
            // 量词同源（B.2/B.4）：导入类型表示可能来自 Registry 签名（字段
            // quantity 未随模型携带）；用刚恢复的模型把 witness 量词写回
            // `types`/`vars` 的同名 Struct，构造 arity 与字段访问共享这一份。
            for key in [name, model.name.as_str()] {
                for poly in [self.env.types.get_mut(key), self.env.vars.get_mut(key)]
                    .into_iter()
                    .flatten()
                {
                    if let crate::frontend::core::types::mono::MonoType::Struct(structure) =
                        &mut poly.body
                    {
                        for (index, field) in structure.fields.iter_mut().enumerate() {
                            if model.is_witness(index) {
                                field.quantity = Some(crate::ast::Quantity::Zero);
                            }
                        }
                    }
                }
            }
        }
    }

    /// #321 W1003：登记导入的本地名（pass2 use elaboration 处调用；
    /// 重复登记由发射处按名去重，首次出现的位置优先呈现）
    fn record_import_name(
        &mut self,
        name: &str,
        span: crate::util::span::Span,
    ) {
        self.imported_names.push((name.to_string(), span));
        self.import_watch.insert(name.to_string(), name.to_string());
    }

    /// #321 W1003：整体导入（`use std.io` / `use std.io as i`）的成员监视——
    /// 导出成员名（print 等）解析命中同样使模块别名视为已使用，
    /// 覆盖"导入模块后裸调导出函数"的常见形态（native 注册路径）。
    fn watch_import_members(
        &mut self,
        alias: &str,
        module: &crate::frontend::module::ModuleInfo,
    ) {
        for name in module.exports.keys() {
            self.import_watch.insert(name.clone(), alias.to_string());
        }
    }

    /// #321 W1003：pass2 解析点命中监视集时标记对应导入已使用
    fn note_import_use(
        &mut self,
        name: &str,
    ) {
        if let Some(report_as) = self.import_watch.get(name) {
            let report_as = report_as.clone();
            self.import_used.insert(report_as);
        }
    }

    /// #321 W1003：汇总未使用导入（模块级 + 函数体级），产出 Warning 诊断。
    ///
    /// 使用判定三层并集：① 表达式解析（body_checker 导入监视集命中，作用域
    /// 感知）；② pass2 解析点（外部绑定等）；③ 语法级兜底
    /// [`DeadCodeAnalyzer::collect_ident_refs`]——match 模式、spawn 体、类型
    /// 注解等 Var 推断臂看不到的引用位置，宁多收（漏报方向）不漏收（误报方向）。
    /// 诊断进 TypeCheckResult.warnings 通道——混入 diagnostics 会被管线按错误
    /// 计数，破坏非阻断契约。
    fn collect_unused_import_warnings(
        &mut self,
        module: &crate::ast::Module,
    ) -> Vec<Diagnostic> {
        let (body_imports, used_refs) = match self.body_checker.as_mut() {
            Some(bc) => bc.drain_import_tracking(),
            None => (Vec::new(), HashSet::new()),
        };
        let mut used = used_refs;
        // pass2 解析点（外部绑定等）标记的已使用名与 body 侧并集
        used.extend(std::mem::take(&mut self.import_used));
        // 语法级兜底：模式/类型注解/spawn 体等位置的标识符引用
        used.extend(super::passes::dead_code::DeadCodeAnalyzer::collect_ident_refs(module));
        let mut seen = HashSet::new();
        let mut warnings = Vec::new();
        for (name, span) in self.imported_names.iter().chain(body_imports.iter()) {
            if used.contains(name) || !seen.insert(name.clone()) {
                continue;
            }
            warnings.push(ErrorCodeDefinition::unused_import(name).at(*span).build());
        }
        warnings
    }

    /// 添加类型定义
    fn add_type_definition(
        &mut self,
        name: &str,
        definition: &crate::ast::Type,
        type_annotation: Option<&crate::ast::Type>,
        span: crate::util::span::Span,
    ) {
        // 泛型形参从声明注解的 Type::Fn 链拍平（6.5.2：类型定义不再另存形参表）
        let signature = type_annotation
            .map(crate::ast::Type::fn_params_flat)
            .unwrap_or_default();
        let generic_params = classify_generic_params(
            &signature,
            // RFC-011b: 运算符接口名也是合法约束名（T: Add）——
            // 约束求解在实例化点查接口实现登记表
            &|name| super::probe::is_trait_bound_name(name, |x| self.env.has_trait(x)),
            // const 参数可接受的类型名：唯一权威在 L3 的探针（WBS 6.6.9）
            &super::probe::SemanticProbe,
        );
        let param_names: Vec<String> = generic_params.iter().map(|p| p.name.clone()).collect();
        // RFC-010 Easter Egg: Type: Type = Type
        // 当用户尝试定义 Type 自身时，触发彩蛋
        if name == "Type" {
            // 检查 definition 是否引用了 Type
            let is_type_self_ref = match definition {
                // 情况1: definition 是 MetaType（Type: Type = ...）
                crate::ast::Type::MetaType { .. } => true,
                // 情况2: definition 是 Name("Type")（Type: Type = Type）
                crate::ast::Type::Name { name, .. } => name == "Type",
                // 情况3: definition 是 Generic { name: "Type", ... }（Type: Type = Type[T]）
                crate::ast::Type::Generic {
                    name: type_name, ..
                } => type_name == "Type",
                // 情况4: definition 是 NamedStruct { name: "Type", ... }
                crate::ast::Type::NamedStruct {
                    name: type_name, ..
                } => type_name == "Type",
                _ => false,
            };

            if is_type_self_ref {
                // 检查 type_annotation 是否有泛型参数（这表示 Type: Type[T] = ...）
                if !generic_params.is_empty() {
                    let decl = format!("Type: Type({}) = ...", param_names.join(", "));
                    self.add_error(
                        ErrorCodeDefinition::invalid_generic_self_reference(&decl)
                            .at(span)
                            .build(),
                    );
                    return;
                }
                // 无泛型参数 → 静默跳过（#161 宇宙分层决策）
                return;
            }
        }

        // 6.9.5-B.2 声明期一遍（RFC-027 §14.1）：space → position → category。
        // 记录模型是唯一产出；量词经 `apply_quantities` 写进 `poly`，命题只进模型
        // （字段的 `MonoType` 不改写——下游 unify/投影语义因此不受影响）。
        let record_model = self.classify_record(name, definition, &signature, span);
        let declared_fields: Vec<&crate::ast::StructField> = match definition {
            crate::ast::Type::Struct { .. } => definition.struct_fields(),
            crate::ast::Type::NamedStruct { fields, .. } => fields.iter().collect(),
            _ => Vec::new(),
        };
        // 6.9.5-B.1c / 5A：witness-bearing 记录整体不可变——声明面拒绝 mut 字段。
        // 判据读记录模型的量词（B.2 起生产路径产出 witness）。
        if let Some(model) = &record_model {
            if model.has_evidence() && declared_fields.iter().any(|field| field.is_mut) {
                self.add_error(
                    ErrorCodeDefinition::witness_record_immutable(name)
                        .at(span)
                        .build(),
                );
            }
        }

        let poly = PolyType::mono(self.mono_from_annotation(&definition.clone()));
        // 定义侧身份注入（RFC-039 D64）：本单元声明的类型名带 own_module 身份
        // （多文件 = 单元键，单文件 = 空串/平路径，与 ImportFace::build 同开关）。
        // 名义头是**定义侧**的唯一身份来源：Struct/Enum 记录名、以及泛型模板
        // 的头部都在这里定格，引用侧（注解/构造器/变体/运算符）经导入面解析到
        // 同一身份——两侧从同一个事实派生，不按名重绑。
        let own_module = if self.env.qualify_methods {
            self.env.unit_key.clone()
        } else {
            String::new()
        };
        // 仅把**平路径**升格为身份：`Type::NamedStruct` 等已带名字的形态保留
        // 原样（匿名引用位由导入面解析，见 resolve_nominal_identities 的幂等口径）。
        let identity = Nominal::from_def_path(
            &crate::frontend::core::types::identity::DefPath::item(&own_module, name),
        );
        let poly = PolyType::mono(match &poly.body {
            MonoType::Struct(s) if s.name.bare().is_empty() || s.name.module().is_empty() => {
                MonoType::Struct(crate::frontend::core::types::mono::StructType {
                    name: identity.clone().unwrap_or_else(|| s.name.clone()),
                    fields: s.fields.clone(),
                    methods: s.methods.clone(),
                    interfaces: s.interfaces.clone(),
                })
            }
            _ => poly.body.clone(),
        });
        let poly = PolyType::mono(crate::frontend::core::sema::record_model::apply_quantities(
            poly.body.clone(),
            record_model.as_ref(),
        ));
        if let Some(model) = record_model {
            self.env.record_models.insert(name.to_string(), model);
        }
        self.env.add_type(name.to_string(), poly.clone());
        // 同时注册到 vars，使类型名可以在表达式中使用（如 Point(1.0, 2.0) 构造器调用）
        self.env.add_var(name.to_string(), poly.clone());

        // RFC-004: 类型体内的方法绑定登记到 method_bindings（与语句级 Type.method = fn[pos]
        // 同一语义）。此前类型体 Binding 项只有 IR 侧登记，方法调用在类型检查层报 E1042。
        if let crate::ast::Type::Struct { body } = definition {
            for item in body {
                if let crate::ast::TypeBodyItem::Binding(b) = item {
                    match &b.kind {
                        crate::ast::BindingKind::External { .. }
                        | crate::ast::BindingKind::DefaultExternal { .. } => {
                            // 被绑函数可能在其后定义，延迟到 pass2 之后登记
                            self.pending_body_bindings
                                .push((name.to_string(), b.clone(), span));
                        }
                        crate::ast::BindingKind::Anonymous {
                            params,
                            return_type,
                            positions,
                            ..
                        } => {
                            // 匿名绑定：函数类型来自内置声明的注解
                            let fn_ty = MonoType::Fn {
                                params: params
                                    .iter()
                                    .filter_map(|p| p.ty.as_ref())
                                    .map(|t| self.mono_from_annotation(&t.clone()))
                                    .collect(),
                                return_type: Box::new(
                                    self.mono_from_annotation(&(**return_type).clone()),
                                ),
                            };
                            if let Some(positions) =
                                self.normalize_binding_positions(positions, params.len(), span)
                            {
                                let method_ty = Self::method_type_after_binding(&fn_ty, &positions);
                                self.env.add_method_binding(name, &b.name, method_ty);
                            }
                        }
                    }
                }
            }
        }

        // RFC-027 Phase 2.5: 带约束表达式的类型定义同时注册为 proof 函数
        // IsPositive: (x: Int) -> Type = { x > 0 }
        // → 注册 `IsPositive` 为 `Fn { params: [Int], return_type: MetaType }`
        // #441：约束项判据单源 `probe::is_constraint_body_item`——内核形态
        // （ConstExpr）行为不变，调用形态（`{ check_nn(x) }` 纯断言体）同批
        // 登记 proof-fn 形态变量：单参数谓词的既有双登记形状（模板面 def +
        // 本变量）对调用形态与内核形态同构，`is_predicate_head`（注解实参位
        // 值/类型分类）、`proof_fn_bases`、导出 payload 三面因此同判。
        if let crate::ast::Type::Struct { body } = definition {
            let has_constraint = body.iter().any(|item| {
                crate::frontend::core::sema::probe::is_constraint_body_item(item, body)
            });
            if has_constraint && !signature.is_empty() {
                // 形参精化与 Assign 臂同一归一化管线（`resolve_type_annotation`）：
                // `Check: (n: Int, p: Eq(n, 0)) -> Type` 的 p 位必须正格化为
                // `Refined { constraint: Call Eq(n, 0) }`，否则嵌套义务的判定面
                // （证明执行器 `expand_callee_param_refinements` 读 `bindings`）
                // 看到的形参位是裸 `Generic`，义务链在第一层嵌套处断裂——
                // `Eq(7, 0)` 为假却零诊断（issue #537 的上游根因）。#263 口径
                // 同步生效：非法用法（元数不符 / 实参不可转）写诊断，不静默。
                let mut refined_diags = Vec::new();
                let param_types: Vec<MonoType> = signature
                    .iter()
                    .filter_map(|p| p.ty.as_ref().map(|t| self.mono_from_annotation(&t.clone())))
                    .map(|ty| self.resolve_type_annotation(&ty, &mut refined_diags))
                    .collect();
                self.env.errors.extend_errors(refined_diags);
                // 形态构造单源（#524）：与导入面 register_use_export 共用
                let fn_ty =
                    crate::frontend::core::sema::predicate_resolver::PredicateDef::proof_fn_type(
                        &param_types,
                    );
                self.env.add_var(name.to_string(), PolyType::mono(fn_ty));
            }
        }

        // RFC-011a 阶段1: 类型体 AST 项留存（接口展开需要原始应用项，MonoType 转换会丢弃）
        if let crate::ast::Type::Struct { body } = definition {
            self.type_definition_bodies
                .insert(name.to_string(), body.clone());
        }

        // RFC-011a 阶段1: 类型体应用项语义改判。
        // `Name(args)`（Expr(Generic)）命中已注册类型构造器且实参全为类型 → 接口实例化，
        // 记入待决队列，阶段 2 统一做 Self 替换 + 完整性检查；实参引用本声明的类型参数
        // （如接口继承体内的 Animal(Self)）为抽象链接，不记待检查（展开时延迟替换）。
        // 其余应用项维持 const 约束路径（Assert(N > 0) 等），行为不变。
        if let crate::ast::Type::Struct { body } = definition {
            let enclosing_params: Vec<String> =
                generic_params.iter().map(|p| p.name.clone()).collect();
            for item in body {
                if let crate::ast::TypeBodyItem::Expr(ty) = item {
                    if self.is_interface_application(ty) {
                        if let crate::ast::Type::Generic {
                            name: head, args, ..
                        } = ty
                        {
                            let abstract_ref = args
                                .iter()
                                .any(|a| Self::type_arg_references(a, &enclosing_params));
                            // Self 位引用类型自身名字（`Index(Box(T), Int, T)` 的
                            // `Box(T)`）→ 泛型类型**自身的**接口实例化：注册为模板
                            // 条目（TypeRef 形参原样保留，派发查询按 scrutinee
                            // 实参结构对齐绑定后替换）。abstract_ref 的原本判定
                            // 是为接口继承链接（`Animal(Self)`）设计的，会误伤
                            // 此形态——Box(T) index 端到端缺口（#341）的根因。
                            let self_is_own_shape = args
                                .first()
                                .is_some_and(|a| Self::type_mentions_type(a, name));
                            if !abstract_ref {
                                self.pending_interface_instantiations.push(
                                    PendingInterfaceInstantiation {
                                        impl_type: name.to_string(),
                                        interface_name: head.clone(),
                                        args: args.clone(),
                                        span,
                                    },
                                );
                            } else if self_is_own_shape {
                                let mono_args: Vec<MonoType> = args
                                    .iter()
                                    .map(|a| self.mono_from_annotation(&a.clone()))
                                    .collect();
                                let methods = Self::interface_template_methods(head, &self.env);
                                self.env.add_interface_impl(
                                    head,
                                    super::environment::InterfaceImplEntry {
                                        impl_type: name.to_string(),
                                        args: mono_args,
                                        methods,
                                        native: false,
                                    },
                                );
                            }
                        }
                    }
                }
            }
        }

        // 如果是泛型类型构造器（有泛型参数），存储模板信息用于类型实例化
        if !generic_params.is_empty() {
            use crate::frontend::core::sema::environment::GenericTypeDef;
            use crate::frontend::core::types::var::TypeVar;

            let type_param_names: Vec<String> = generic_params
                .iter()
                .filter(|p| matches!(p.kind, GenericParamKind::Type))
                .map(|p| p.name.clone())
                .collect();

            // 量词事实的唯一解析源（D62 / issue #533）：构造器面的扫描面 = 定义体
            // （SPEC §7.1 的「类型位置」在构造器面就是类型体里的全部 `Type` 子树），
            // 与函数三面**同一分类器**；命名空间问答同样注入 `is_declared_type_name`
            // （各处同源）。本面不做谓词短路：类型体里的应用项（`Assert(N > 0)` /
            // 接口实例化）不是谓词应用的实参位语义——历史判据也从不排除（`Assert`
            // 不是谓词），改动会平移 E1094 的发射面。
            let resolved_params = {
                let cls = crate::ast::ParamClassifier {
                    is_const_param_type: &|n| {
                        crate::frontend::core::sema::probe::is_const_param_type_name(n)
                    },
                    is_type_name: &|n| self.is_declared_type_name(n),
                    is_predicate: &|_| false,
                };
                crate::ast::resolve_param_quantities(&signature, &[definition], &cls)
            };

            let resolved_const = crate::frontend::core::sema::const_param::resolve_const_candidates(
                &generic_params,
                &resolved_params,
                type_param_names.len(),
            );

            // #297/F：落空 const 候选（标注具体类型但未在类型体任何类型位置引用）
            // 不能静默丢弃——否则实例化 arity 对不上，调用侧报风马牛不相及的 E1010。
            // 按 RFC-011 §4.1：声明侧直接报错。判据是**绑定事实**
            // （`quantity != Some(Zero)` 派生），不再有第二条「落空通道」。
            for p in crate::frontend::core::sema::const_param::fallen_const_candidates(
                &generic_params,
                &resolved_params,
            ) {
                self.add_error(
                    ErrorCodeDefinition::unused_const_param(&p.name, name)
                        .at(span)
                        .build(),
                );
            }

            let mut const_binders: Vec<ConstVarDef> = resolved_const.const_binders;

            // 从类型体收集待定证明义务到 const 参数
            // （接口实例化应用项已被分流，不走 const 约束路径）
            if let crate::ast::Type::Struct { body } = definition {
                for item in body {
                    match item {
                        TypeBodyItem::Expr(ty) if !self.is_interface_application(ty) => {
                            process_body_expr_item(ty, &mut const_binders);
                        }
                        TypeBodyItem::Expr(_) => {}
                        TypeBodyItem::Field(f) => {
                            process_body_expr_item(&f.ty, &mut const_binders);
                        }
                        _ => {}
                    }
                }
            }

            let type_binders: Vec<TypeVar> =
                (0..type_param_names.len()).map(TypeVar::new).collect();

            let def = GenericTypeDef {
                poly: PolyType {
                    type_binders,
                    const_binders,
                    body: poly.body.clone(),
                },
                type_param_names,
            };
            self.env.add_generic_type_def(name.to_string(), def);
        }

        // 自动为 Record 类型派生标准库 traits（evidence 字段不参与派生，SPEC §11.2）
        let derive_model = self.env.record_models.get(name).cloned();
        self.auto_derive_traits(name, definition, derive_model.as_ref());

        // RFC-010: 记录式和类型判定（全有或全无，见「变体构造（权威定义）」节）
        if let Some(variants) = self.detect_sum_type(name, &param_names, definition) {
            self.env.sum_types.insert(name.to_string(), variants);
            // 和类型的泛型模板 body 归一化为 Generic 自身形态：值表示是
            // tagged union，不是函数字段 Struct——保留定义体会让注解实例化
            // `Option(Arc(Int))` 展开成构造器字段 Struct，与 Enum 值形态
            // 冲突（坑⑦，预置登记时代同一约定）。非泛型和类型无模板，跳过。
            if let Some(def) = self.env.generic_def_mut(name) {
                def.poly.body = MonoType::Generic {
                    // 身份与定义侧同一事实（D64）：模板头是**注解实例化**的来源，
                    // 平路径头会让 `Result(T, E)` 注解与变体构造产物分属两种身份。
                    name: identity.clone().unwrap_or_else(|| {
                        Nominal::flat(AsRef::<str>::as_ref(&(name)))
                            .expect("type name must be bare and non-empty")
                    }),
                    args: def
                        .type_param_names
                        .iter()
                        .map(|p| {
                            MonoType::TypeRef(
                                Nominal::flat(AsRef::<str>::as_ref(&(p.clone())))
                                    .expect("type name must be bare and non-empty"),
                            )
                        })
                        .collect(),
                };
            }
        }
    }
}

impl TypeChecker {
    /// RFC-010 记录式和类型判定：字段全为函数且返回自身 → 变体定义表（声明序）。
    /// 全有或全无——存在绑定项即不判定；任一字段返回非自身 → 普通记录（零诊断）。
    ///
    /// 变体载荷类型经**唯一有上下文的入口**（TypeChecker::mono_from_annotation）
    /// 转换（L3-1b）：载荷里的名义引用与注解/构造器同一身份；MonoType::from 的
    /// 平路径只服务无上下文的点，不得在这里当第二套转换。
    fn detect_sum_type(
        &self,
        name: &str,
        param_names: &[String],
        definition: &crate::ast::Type,
    ) -> Option<Vec<super::environment::SumVariantDef>> {
        use crate::ast::{Type, TypeBodyItem};
        let body = match definition {
            Type::Struct { body } => body,
            _ => return None,
        };
        let mut fields = Vec::new();
        for item in body {
            match item {
                TypeBodyItem::Field(f) => fields.push(f),
                // 方法绑定 = 携带行为的普通记录，不判定
                TypeBodyItem::Binding(_) => return None,
                _ => {}
            }
        }
        if fields.is_empty() {
            return None;
        }
        // ast 名字提取（只认裸名；形参引用在声明处即裸名）
        fn head_name(t: &Type) -> Option<&str> {
            match t {
                Type::Name { name, .. } => Some(name),
                _ => None,
            }
        }
        // 「返回自身」：return 的实参名字序列与形参表一致
        let returns_self = |ret: &Type| -> bool {
            let params_match = |args: &[Type]| -> bool {
                args.len() == param_names.len()
                    && args
                        .iter()
                        .zip(param_names.iter())
                        .all(|(a, p)| head_name(a) == Some(p.as_str()))
            };
            match ret {
                Type::Generic { name: n, args, .. } => n == name && params_match(args),
                // 非泛型：`Color` 或 `Self`
                Type::Name { name: n, .. } => param_names.is_empty() && (n == name || n == "Self"),
                _ => false,
            }
        };
        let mut variants = Vec::new();
        for f in fields {
            let Type::Fn {
                params,
                return_type,
            } = &f.ty
            else {
                return None;
            };
            if !returns_self(return_type) {
                return None;
            }
            variants.push(super::environment::SumVariantDef {
                name: f.name.clone(),
                params: params
                    .iter()
                    .filter_map(|p| p.ty.clone())
                    .map(|t| self.mono_from_annotation(&t))
                    .collect(),
            });
        }
        Some(variants)
    }
}

/// 处理类型体中的类型表达式项，收集 const 约束到对应的 const binder。
/// 遍历类型表达式中的 Generic 类型（如 Assert(N < 100)），
/// 将含自由 const 变量的 ConstExpr 参数关联到对应 const binder 的 constraints。
fn process_body_expr_item(
    ty: &crate::ast::Type,
    const_binders: &mut [ConstVarDef],
) {
    use crate::ast::Type;
    if let Type::Generic { args, .. } = ty {
        for arg in args {
            if let Type::ConstExpr(expr) = arg {
                if let Some(const_expr) = convert_expr_to_const_expr(expr) {
                    if let Some(cv) = find_const_var_in_expr(expr, const_binders) {
                        const_binders[cv.index()].constraints.push(const_expr);
                    }
                }
            }
        }
    }
}

/// 在 Expr 树中查找引用的 const 变量名，返回对应的 ConstVar index
fn find_const_var_in_expr(
    expr: &Expr,
    const_binders: &[ConstVarDef],
) -> Option<crate::frontend::core::types::var::ConstVar> {
    match expr {
        Expr::Var(name, _) => const_binders
            .iter()
            .position(|b| b.name == *name)
            .map(crate::frontend::core::types::var::ConstVar::new),
        Expr::BinOp { left, right, .. } => find_const_var_in_expr(left, const_binders)
            .or_else(|| find_const_var_in_expr(right, const_binders)),
        Expr::UnOp { expr, .. } => find_const_var_in_expr(expr, const_binders),
        _ => None,
    }
}

impl TypeChecker {
    /// 为 Record 类型自动派生标准库 traits
    ///
    /// 规则：
    /// 1. Record 的所有字段都实现了某 trait → 自动派生该 trait
    /// 2. 显式定义的方法会覆盖自动派生
    fn auto_derive_traits(
        &mut self,
        type_name: &str,
        definition: &crate::ast::Type,
        record_model: Option<&crate::frontend::core::sema::record_model::RecordModel>,
    ) {
        // 提取字段列表
        let fields: Vec<crate::ast::StructField> = match definition {
            crate::ast::Type::NamedStruct { fields, .. } => fields.clone(),
            crate::ast::Type::Struct { body } => body
                .iter()
                .filter_map(|it| {
                    if let crate::ast::TypeBodyItem::Field(f) = it {
                        Some(f.clone())
                    } else {
                        None
                    }
                })
                .collect(),
            _ => return,
        };
        // SPEC §11.2：evidence 字段不参与 Dup 派生（派生视图只看数据字段）
        let fields: Vec<crate::ast::StructField> = match record_model {
            Some(model) => fields
                .into_iter()
                .enumerate()
                .filter(|(index, _)| !model.is_witness(*index))
                .map(|(_, field)| field)
                .collect(),
            None => fields,
        };

        // 获取 trait 表的引用（用于检查）
        let trait_table = &self.env.trait_table;

        // 为每个内置可派生 trait 尝试自动派生
        let mut impls_to_add = Vec::new();

        for trait_name in TraitTable::BUILTIN_DERIVES {
            // 检查是否可以自动派生
            let can_derive = trait_table.can_auto_derive(trait_name, &fields);

            if can_derive {
                // 检查是否已有显式实现
                if !self.env.has_trait_impl(trait_name, type_name) {
                    // 生成自动派生实现
                    if let Some(impl_) = TraitTable::generate_auto_derive(type_name, trait_name) {
                        impls_to_add.push(impl_);
                    }
                }
            }
        }

        // 批量添加实现（避免借用冲突）
        for impl_ in impls_to_add {
            // auto_derive 已有 has_trait_impl 前置检查，这里不会冲突
            let _ = self.env.add_trait_impl(impl_);
        }
    }

    // ============ 语义信息收集 ============

    /// 从已完成类型检查的 AST 收集语义 tokens
    ///
    /// 利用 typecheck 阶段已有的类型信息，一次遍历产出语义数据。
    /// 收集规则：
    /// - StmtKind::Binding   → Function/Type (定义，区分 type_annotation)
    /// - StmtKind::Var       → Variable (定义)
    /// - StmtKind::Binding   → Method/Type/Function (通过字段区分)
    /// - StmtKind::Use       → Namespace (引用)
    /// - Param               → Parameter (定义)
    /// - Expr::Var           → Variable (引用)
    /// - Expr::Call          → Function (引用)
    /// - Expr::FieldAccess   → Property (引用)
    /// - Expr::Cast          → Type (引用)
    fn constructor_names_from_module(_module: &Module) -> HashSet<String> {
        // Variant 语法已废弃（RFC-010，issue #203）。
        // 类型定义的构造器识别由下游类型系统统一处理，此处保留空集合作占位，
        // 避免破坏 semantic_tokens 中 EnumMember 识别链路。
        HashSet::new()
    }

    fn add_use_module_root(
        &self,
        imported_module_roots: &mut HashSet<String>,
        path: &str,
        items: &Option<Vec<crate::ast::SpannedIdent>>,
        alias: &Option<Vec<crate::ast::SpannedIdent>>,
    ) {
        if items.is_some() {
            return;
        }

        if self.env.module_registry.has_module(path) {
            if let Some(aliases) = alias {
                if aliases.len() == 1 {
                    imported_module_roots.insert(aliases[0].name.clone());
                    return;
                }
            }

            if let Some(last) = path.split('.').next_back() {
                if !last.is_empty() {
                    imported_module_roots.insert(last.to_string());
                }
            }
            return;
        }

        // use std.io.print / use std.io.print as p 属于符号导入，不是命名空间根
        if let Some(dot_pos) = path.rfind('.') {
            let module_path = &path[..dot_pos];
            if self.env.module_registry.has_module(module_path) {
                return;
            }
        }

        // 回退策略：未知路径按旧行为处理
        if let Some(aliases) = alias {
            if aliases.len() == 1 {
                imported_module_roots.insert(aliases[0].name.clone());
                return;
            }
        }
        if let Some(last) = path.split('.').next_back() {
            if !last.is_empty() {
                imported_module_roots.insert(last.to_string());
            }
        }
    }
    // ============ RFC-027 阶段 1：编译期谓词集成 ============

    /// 判定一个类型应用名是否解析为**编译期谓词**（RFC-027 §6.9 / RFC-027a）。
    ///
    /// 谓词应用的实参位是编译期表达式（值），不是类型引用——`Terminates(b)` 的
    /// `b`、`IsPositive(n)` 的 `n` 都是值。这些位置不得参与 const 泛型用途分析。
    ///
    /// 判据（WBS 3.20.9 / #522 起）：**声明级事实**——注入的类型级命名空间
    /// （[`super::probe::TypeLevelNamespace`]，内置谓词名 ∪ 全部可见单元的
    /// 谓词声明名）。此前的检查期三臂判定（内置名 / `env.predicate_defs` /
    /// `env.get_var` 的 MetaType 返回）整体退役：Registry 阶段（`collect_signatures`）
    /// 不跑第零遍且导入未并，三臂对谓词判假 ⇒ 谓词应用实参位被误计 const
    /// 用途 ⇒ E1012 假拒绝（#522）。`env.predicate_defs` 表本身保留——
    /// 它是约束求解 / 常量求值的消费面，退役的只是本判定对它的读取。
    fn is_predicate_application(
        &self,
        name: &str,
    ) -> bool {
        self.type_level_namespace.predicates.contains(name)
    }

    /// 「名字是否解析到**已声明类型**」——SPEC type-system §7.1 第 2 条的字面口径：
    /// 已声明类型 = `env.declared_type_names`（本地类型定义 + `use` 导入的
    /// 类型导出的**写名**；与 [`TypeEnvironment::add_type`] 同笔写入）。
    ///
    /// 这是 const 用途精筛 `is_type_name` 的**唯一注入实现**：Registry 面 / 签名面 /
    /// 构造器面三处共用本方法，函数体面注入 `StatementChecker::type_names`
    /// （同一 `declared_type_names` 的快照）——四处回答同一问题，与唯一分类器
    /// `classify_compile_time_value_params` 的 `ParamClassifier::is_type_name` 同源。
    ///
    /// 为什么读名字集合而不是类型表：§7.1 问的是**写出来的名字**，纯函数分类器只
    /// 持有字符串；类型表的键按 WBS 4.9.12 归一为身份后，名字域的事实必须留在名字
    /// 域（否则别名/定义名写名会在表键改身份时被一并误判）。
    ///
    /// **不是** `TypeEnvironment::resolves_type_name`：后者回答「这名字能不能当
    /// 类型标注用」（含内置名 / 编译器容器 / 接口名 / std 导出类型），是另一个问题；
    /// 拿它当「形参名是否被类型遮蔽」判据会让 `(Bool: Int) -> Vec(Bool)` 这类病态
    /// 形态在 sema 面放行、却在 IR 面仍按编译期值参数出 IR（6.8.10 裁决：按 SPEC
    /// 字面取窄口径）。
    fn is_declared_type_name(
        &self,
        name: &str,
    ) -> bool {
        self.env.declared_type_names.contains(name)
    }

    /// 把 `Terminates` 精化的占位 base 换成**新类型变量**（RFC-027a）。
    ///
    /// `resolve_type_annotation` 是 `&self`，不能 mint 类型变量，故用 `Void`
    /// 作占位；此处（`&mut self`）就地替换，使 `Terminates` 标注**不约束**
    /// 被标注计算的值类型：`gcd` 返 `Int`、`is_even` 返 `Bool` 都能与 base 统一。
    /// 若不用占位而取固定 `Int`，返回 `Bool` 的函数会撞 E1002。
    fn resolve_terminates_base(
        &mut self,
        ty: MonoType,
    ) -> MonoType {
        match ty {
            MonoType::Refined { base, constraint } => {
                let is_terminates = matches!(
                    &constraint,
                    ConstExpr::Call { func, .. } if is_builtin_predicate_name(func)
                );
                if is_terminates && matches!(base.as_ref(), MonoType::Void) {
                    return MonoType::Refined {
                        base: Box::new(self.env.solver().new_var()),
                        constraint,
                    };
                }
                MonoType::Refined { base, constraint }
            }
            MonoType::Fn {
                params,
                return_type,
            } => MonoType::Fn {
                params: params
                    .into_iter()
                    .map(|p| self.resolve_terminates_base(p))
                    .collect(),
                return_type: Box::new(self.resolve_terminates_base(*return_type)),
            },
            other => other,
        }
    }

    /// 注解面的 B.2b kind 检查：泛型记录的 proof family 位绑定 data family 时发 E1002。
    ///
    /// 构造面在 refined walk 里用同一 oracle 判定（那里是 kind 的唯一发射点）；
    /// 未知名不在这里预判——实例化不到构造点才发 E2031。
    fn check_record_family_kind_annotation(
        &self,
        ty: &MonoType,
        diags: &mut Vec<Diagnostic>,
    ) {
        let MonoType::Generic { name, args, .. } = ty else {
            return;
        };
        let Some(model) = self.env.record_model_by_nominal(name) else {
            return;
        };
        let actuals: Vec<Option<String>> = args
            .iter()
            .map(|arg| match arg {
                MonoType::TypeRef(actual) => Some(actual.bare().to_string()),
                MonoType::Generic { name, .. } => Some(name.bare().to_string()),
                _ => None,
            })
            .collect();
        if actuals.len() != model.type_params.len() {
            return;
        }
        let oracle = RecordKindOracle::Environment {
            types: &self.env.types,
            generic_type_defs: &self.env.generic_type_defs,
            predicate_defs: &self.env.predicate_defs,
            namespace_predicates: &self.type_level_namespace.predicates,
            dep_env: &self.dependent_type_env,
        };
        if let Some(actual) = oracle.family_kind_error(model, &actuals) {
            diags.push(record_family_kind_error(&actual).build());
        }
    }

    /// 解析类型标注：如果是编译期谓词调用，正格化为 Refined（#263：非法用法写诊断汇入 diags，不静默）
    ///
    /// Generic("Positive", [arg]) -> 尝试 PredicateResolver::try_resolve
    /// 如果不是已知的编译期谓词，检查是否是证明函数
    /// 唯一有上下文的类型转换入口（L3-1b1a）：委托 ImportFace 单点实现。
    pub fn mono_from_annotation(
        &self,
        ty: &crate::ast::Type,
    ) -> MonoType {
        self.env.import_face.mono_from_annotation(ty)
    }

    fn resolve_type_annotation(
        &self,
        ty: &MonoType,
        diags: &mut Vec<Diagnostic>,
    ) -> MonoType {
        self.check_record_family_kind_annotation(ty, diags);
        match ty {
            MonoType::Generic { name, args } if !args.is_empty() => {
                // RFC-027a：`Terminates(m)` —— 终止测度标注（一元形态）。
                //
                // `Terminates` 本身不是类型，而是**内置谓词**（RFC-027 §6.9，与
                // `Int`/`Never` 同属核心原语）：它把测度 `m` 绑定到所在类型位标注的
                // 那段计算上，声明该计算终止。故正格化为 `Refined`，基类型取
                // **`Void`**——测度是编译期见证，随 witness 擦除，不参与运行时类型。
                //
                // 为何是 `Void` 而非 `Int`：测度返回类型不受限（RFC-027a §非目标：
                // 不强制自然数），且 `Terminates` 标注的计算**不产出值**
                // （函数形态下它就是函数自身的终止性声明）。取 `Int` 会让
                // `gcd(...) -> Terminates(b)` 的函数返回类型错变成 Int。
                //
                // 归档到 `Refined` 的收益：`resolves_type_name` 不必再特判，
                // 且下游已有「`Refined` 取 `base` 做 unify」的成熟路径
                // （inference/statements.rs），无需新机制。
                if is_builtin_predicate_name(name.bare()) {
                    if args.len() != 1 {
                        // 元数不对：二元形态（`Terminates(fn_ty, m)`）尚未实现
                        // （见 RFC-027a D1 park），多余实参不得静默忽略。
                        // 复用 E1093（精化类型实参个数不匹配）——同为「精化谓词
                        // 实参数量不对」类，不新增码位。
                        diags.push(
                            ErrorCodeDefinition::refined_arity_mismatch(
                                "Terminates",
                                1,
                                args.len(),
                            )
                            .build(),
                        );
                        return ty.clone();
                    }
                    // 测度实参转 `ConstExpr`（与证明函数路径同一转换）
                    let const_args: Option<Vec<ConstExpr>> = args
                        .iter()
                        .map(|a| self.mono_type_to_const_expr(a))
                        .collect();
                    let Some(const_args) = const_args else {
                        // 实参形态不可转换（如嵌套泛型）——与证明函数路径同码 #263
                        diags
                            .push(ErrorCodeDefinition::refined_arg_not_const("Terminates").build());
                        return ty.clone();
                    };
                    return MonoType::Refined {
                        // 占位 base：`Terminates(b)` 写在返回位时**没有**声明值类型
                        //（测度只是终止性见证，不约束返回值——RFC-027 §6.9：
                        // `Terminates(m)` 精化的是「该计算的值类型」自身）。
                        // 调用方（`collect_function_signature`）会把此占位 base
                        // 换成新类型变量，使其可与函数体的真实返回类型统一。
                        base: Box::new(MonoType::Void),
                        constraint: ConstExpr::Call {
                            func: "Terminates".into(),
                            args: const_args,
                        },
                    };
                }
                // 尝试原有 PredicateResolver（三值结果，#263）
                match PredicateResolver::try_resolve(&self.env, name.bare(), args) {
                    Some(Ok(refined)) => return refined,
                    Some(Err(err)) => {
                        // #263：已注册谓词非法用法——汇入诊断，绝不静默放行
                        diags.push(Self::refined_usage_diagnostic(name.bare(), &err));
                        return ty.clone();
                    }
                    None => {} // 不是谓词——继续证明函数路径
                }
                // Phase 2.5: 检查是否是证明函数（源码定义的返回 Type 的函数）
                match self.lookup_proof_fn_base_type(name.bare(), args) {
                    Some(Ok(base)) => {
                        // 将参数转换为 ConstExpr
                        let const_args: Option<Vec<ConstExpr>> = args
                            .iter()
                            .map(|a| self.mono_type_to_const_expr(a))
                            .collect();
                        match const_args {
                            Some(const_args) => {
                                let constraint = ConstExpr::Call {
                                    func: name.bare().to_string(),
                                    args: const_args,
                                };
                                MonoType::Refined {
                                    base: Box::new(base),
                                    constraint,
                                }
                            }
                            None => {
                                // #263：证明函数实参形态不可转换——约束无法生成，汇入诊断（E1092）
                                diags.push(
                                    ErrorCodeDefinition::refined_arg_not_const(name.bare()).build(),
                                );
                                ty.clone()
                            }
                        }
                    }
                    Some(Err(err)) => {
                        // #263：证明函数实参个数不匹配——汇入诊断（E1093）
                        diags.push(Self::refined_usage_diagnostic(name.bare(), &err));
                        ty.clone()
                    }
                    None => ty.clone(), // 非证明函数——保持原样
                }
            }
            _ => ty.clone(),
        }
    }

    /// 将谓词/证明函数用法非法映射为诊断（#263：结构化错误，i18n 文案不混排）
    fn refined_usage_diagnostic(
        name: &str,
        err: &crate::frontend::core::sema::predicate_resolver::PredicateResolveError,
    ) -> Diagnostic {
        use crate::frontend::core::sema::predicate_resolver::PredicateResolveError;
        match err {
            PredicateResolveError::ArityMismatch { expected, found } => {
                ErrorCodeDefinition::refined_arity_mismatch(name, *expected, *found).build()
            }
            PredicateResolveError::ArgNotConst => {
                ErrorCodeDefinition::refined_arg_not_const(name).build()
            }
            // D1 裁决：不新增码，沿用 E1092（类型位的字段路径不是可判定的证据前提）
            PredicateResolveError::WitnessPathBaseMismatch => {
                ErrorCodeDefinition::refined_arg_not_const(name).build()
            }
        }
    }

    /// B.3 §五 声明面：证据字段路径必须是「谓词唯一形参名 + 该记录类型的 evidence 字段」。
    ///
    /// 唯一校验点（判定面只判模型/槽，应用面判基名一致性）。D1 裁决：不新增码——
    /// 未知字段报 E1042，数据字段/非前提位置报 E1092。
    fn validate_predicate_witness_paths(
        &mut self,
        module_span: crate::util::span::Span,
    ) {
        use crate::frontend::core::types::const_data::ConstExpr;
        // 整棵树含 FieldPath 的条目都进校验（不是只看根形态）：与 SMT gate 共用
        // predicate.rs 的单一收集器（禁令一 B，不写第二份遍历）。
        let entries: Vec<(String, String, MonoType, ConstExpr)> = self
            .env
            .predicate_defs
            .iter()
            .filter(|(_, def)| {
                crate::frontend::core::sema::layers::predicate::contains_field_path(&def.constraint)
            })
            .map(|(name, def)| {
                (
                    name.clone(),
                    def.param_name.clone(),
                    def.param_type.clone(),
                    def.constraint.clone(),
                )
            })
            .collect();
        let _span_guard = crate::util::diagnostic::push_current_span(module_span);
        for (name, param_name, param_type, constraint) in entries {
            // 契约 §五：整条 constraint 必须**恰为** FieldPath{ base == 唯一形参名, field ∈ evidence }。
            let ConstExpr::FieldPath { base, field } = &constraint else {
                // 含路径但不满足「整条恰为 FieldPath」的形态 ⇒ 硬诊断，不落到判定面。
                self.add_error(ErrorCodeDefinition::refined_arg_not_const(&name).build());
                continue;
            };
            let base_is_param = matches!(base.as_ref(), ConstExpr::NamedVar(n) if n == &param_name);
            let Some(model) = crate::frontend::core::sema::record_model::resolve_record_model(
                &self.env.record_models,
                &param_type,
            )
            .cloned() else {
                self.add_error(ErrorCodeDefinition::refined_arg_not_const(&name).build());
                continue;
            };
            if !base_is_param {
                self.add_error(ErrorCodeDefinition::refined_arg_not_const(&name).build());
                continue;
            }
            let Some(index) = model.field_index(field) else {
                self.add_error(ErrorCodeDefinition::field_not_found(field, &model.name).build());
                continue;
            };
            if !model.evidence.iter().any(|slot| slot.field == index) {
                self.add_error(ErrorCodeDefinition::refined_arg_not_const(&name).build());
            }
        }
    }

    /// 查找证明函数的基类型（三值结果，#263）
    ///
    /// 检查 `name` 是否在环境中定义为返回 Type 的函数：
    /// - `None`：不是证明函数（调用方继续其他解析路径）
    /// - `Some(Ok(base))`：是证明函数，返回第一个参数的类型作为基类型
    /// - `Some(Err(err))`：是证明函数但实参个数不匹配（#263：不得静默放行）
    fn lookup_proof_fn_base_type(
        &self,
        name: &str,
        args: &[MonoType],
    ) -> Option<
        Result<MonoType, crate::frontend::core::sema::predicate_resolver::PredicateResolveError>,
    > {
        // 查找函数定义
        let poly = self.env.get_var(name)?;
        let fn_ty = &poly.body;

        // 检查是否是函数类型，且返回类型是 MetaType（Type）
        if let MonoType::Fn {
            params,
            return_type,
        } = fn_ty
        {
            // 检查返回类型是否是 MetaType（表示返回 Type）
            if matches!(return_type.as_ref(), MonoType::MetaType { .. })
                || matches!(return_type.as_ref(), MonoType::TypeRef(ref name) if name == "Type")
            {
                // #263：实参个数不匹配是非法用法，不得与「不是证明函数」混淆
                if params.len() != args.len() {
                    return Some(Err(
                        crate::frontend::core::sema::predicate_resolver::PredicateResolveError::ArityMismatch {
                            expected: params.len(),
                            found: args.len(),
                        },
                    ));
                }
                // 返回第一个参数的类型作为基类型（此处 params 与 args 等长且非空）
                return Some(Ok(params[0].clone()));
            }
        }
        None
    }

    /// 将 MonoType 转换为 ConstExpr
    ///
    /// 用于将类型参数转换为约束表达式中的常量表达式。
    fn mono_type_to_const_expr(
        &self,
        ty: &MonoType,
    ) -> Option<ConstExpr> {
        match ty {
            // 字面量值
            MonoType::Literal { value, .. } => Some(ConstExpr::Lit(value.clone())),
            // 变量引用
            MonoType::TypeRef(name) => Some(ConstExpr::NamedVar(name.clone().bare().to_string())),
            // 递归处理 Generic 中的参数
            MonoType::Generic { name: _, args } if args.len() == 1 => {
                self.mono_type_to_const_expr(&args[0])
            }
            _ => None,
        }
    }

    /// 两阶段精化类型检查（RFC-027 Phase 3.1）
    ///
    /// 阶段 1：遍历模块，构建 TypeDepGraph + 检查初始化绑定
    /// 阶段 2：遍历赋值点，查询依赖图，生成 VC
    /// 收集带精化标注的**变量名**（RFC-027 §7 验证模式的判据）
    ///
    /// 只做「该绑定是否解析为精化类型」的判定，不复用
    /// `collect_refined_binding_checks`——后者会顺带执行证明调用与依赖图构建，
    /// 此处重复调用会产生两遍副作用。故独立走一遍轻量遍历。
    ///
    /// 只处理变量绑定（`y: T = ...`）与函数签名（参数/返回类型精化，供递归
    /// 终止使用）。判据是 `resolve_type_annotation` 的结果为 `Refined`——与
    /// 生成 E4018 的那条路径同一真相源。
    fn collect_refined_var_names(
        &self,
        module: &Module,
    ) -> std::collections::HashSet<String> {
        let mut names = std::collections::HashSet::new();
        for stmt in &module.items {
            // #324：本遍历会调用 resolve_type_annotation，它会发 E1092/E1093 类
            // 需 span 的诊断。这些诊断此处丢弃（另一遍负责报出），但**构造**过程
            // 在 debug 下会因缺 span 而 panic——故须挂 walk 上下文，与
            // collect_refined_binding_checks 同款。
            let _span_guard = crate::util::diagnostic::push_current_span(stmt.span);
            self.collect_refined_var_names_in_stmt(stmt, &mut names);
        }
        names
    }

    /// 递归收集单条语句中的精化变量名（含函数体内的嵌套绑定）
    fn collect_refined_var_names_in_stmt(
        &self,
        stmt: &crate::ast::Stmt,
        names: &mut std::collections::HashSet<String>,
    ) {
        use crate::ast::{Expr, StmtKind};

        // 轻量解析：只关心「注解是否解析为 Refined」，诊断丢弃（另一遍会报）
        let mut sink = Vec::new();

        match &stmt.kind {
            StmtKind::Assign {
                target,
                type_annotation: Some(type_ann),
                value,
                ..
            } => {
                if let Expr::Var(name, _) = target.as_ref() {
                    let mono_ty = self.mono_from_annotation(&type_ann.clone());
                    let resolved = self.resolve_type_annotation(&mono_ty, &mut sink);
                    if matches!(resolved, MonoType::Refined { .. }) {
                        names.insert(name.clone());
                    }
                }
                // 函数体内的嵌套精化绑定同样计入
                if let Some(expr) = value.as_deref() {
                    self.collect_refined_var_names_in_expr(expr, names);
                }
            }
            StmtKind::Expr(expr) => self.collect_refined_var_names_in_expr(expr, names),
            StmtKind::If {
                then_branch,
                else_if_branches,
                else_branch,
                ..
            } => {
                for s in &then_branch.stmts {
                    self.collect_refined_var_names_in_stmt(s, names);
                }
                for (_, body) in else_if_branches {
                    for s in &body.stmts {
                        self.collect_refined_var_names_in_stmt(s, names);
                    }
                }
                if let Some(eb) = else_branch {
                    for s in &eb.stmts {
                        self.collect_refined_var_names_in_stmt(s, names);
                    }
                }
            }
            _ => {}
        }
    }

    /// 递归收集表达式内的精化绑定（块/循环体/函数体）
    fn collect_refined_var_names_in_expr(
        &self,
        expr: &crate::ast::Expr,
        names: &mut std::collections::HashSet<String>,
    ) {
        use crate::ast::Expr;

        match expr {
            Expr::Block(block) => {
                for s in &block.stmts {
                    self.collect_refined_var_names_in_stmt(s, names);
                }
            }
            Expr::While { body, .. } | Expr::For { body, .. } => {
                for s in &body.stmts {
                    self.collect_refined_var_names_in_stmt(s, names);
                }
            }
            Expr::Lambda { body, .. } => {
                for s in &body.stmts {
                    self.collect_refined_var_names_in_stmt(s, names);
                }
            }
            _ => {}
        }
    }

    /// 收集全模块的**显式测度**表：被标注的绑定/函数名 → 测度表达式（RFC-027a §2）。
    ///
    /// 从 **AST** 提取而不从已解析的 `MonoType` 取：`MonoType::from` 是有损
    /// 转换，T1 调查中它把 `Terminates(b)` 的测度解析成 `Int(64)`，测度表达式
    /// 在到达消费端前就丢了。AST 是测度的无损来源。
    ///
    /// 两种标注位都收（RFC-027a §2.1）：
    /// - 函数返回类型位 `gcd: (a: Int, b: Int) -> Terminates(b)` → 键 `gcd`
    /// - 变量绑定位 `acc: Terminates(n - i) = ...` → 键 `acc`
    ///
    /// 无 `Terminates` 标注时返回空表。
    /// 收集函数**前置条件**：各函数带精化的形参约束（RFC-027a §良基性）。
    ///
    /// 源是 env 里已解析的函数类型——形参位已由 `resolve_type_annotation` 规范化
    /// 为 `Refined`，且谓词定义注册后约束是**谓词体**（`b: NonNegative(b)` →
    /// `b >= 0`）。故这里取的与判定同一份形态，不必再从 AST 提取。
    ///
    /// 键 = 函数名，值 = 其精化形参的约束；`Terminates` 除外（那是终止测度，
    /// 不是值约束）。
    pub(crate) fn collect_param_refinements(
        &self
    ) -> std::collections::HashMap<String, Vec<crate::frontend::core::types::const_data::ConstExpr>>
    {
        let mut out: std::collections::HashMap<String, Vec<_>> = std::collections::HashMap::new();
        for (name, poly) in &self.env.vars {
            let MonoType::Fn { params, .. } = &poly.body else {
                continue;
            };
            let constraints: Vec<_> = params
                .iter()
                .filter(|p| matches!(p, MonoType::Refined { .. }) && !constraint_is_terminates(p))
                .filter_map(|p| match p {
                    MonoType::Refined { constraint, .. } => Some(constraint.clone()),
                    _ => None,
                })
                .collect();
            if !constraints.is_empty() {
                out.insert(name.clone(), constraints);
            }
        }
        out
    }

    /// 登记编译期谓词定义（#377-3）。
    ///
    /// 谓词 = 返回 `Type` 的**单参数**声明，其体表达式即约束模板：
    ///
    /// ```text
    /// IsPositive: (x: Int) -> Type = { x > 0 }
    /// ```
    ///
    /// 登记后 `IsPositive(-5)` 解析为 `Refined { constraint: -5 > 0 }` 而非
    /// 不透明应用 `IsPositive(-5)`。这是精化约束第一次**可符号推理**的前提
    /// （SMT 与假设合证；终止检查良基性 `b >= 0` 就依赖它）。
    ///
    /// def 构建（形态识别、单参数收窄、参数默认口径）已提纯为自由函数
    /// `predicate_resolver::collect_predicate_defs`（#524：Registry 导出
    /// 提取是第二个委托方，判据不得出现第二份）；本遍只负责并入本单元的
    /// `env.predicate_defs`。
    fn collect_predicate_defs(
        &mut self,
        module: &Module,
    ) {
        for (name, def) in
            crate::frontend::core::sema::predicate_resolver::collect_predicate_defs(module)
        {
            self.env.predicate_defs.insert(name, def);
        }
    }
    pub(crate) fn collect_termination_measures(
        &self,
        module: &Module,
    ) -> std::collections::HashMap<String, crate::frontend::core::types::const_data::ConstExpr>
    {
        let mut measures = std::collections::HashMap::new();
        for stmt in &module.items {
            self.collect_termination_measures_in_stmt(stmt, &mut measures);
        }
        measures
    }

    /// 递归收集单条语句中的显式测度（含函数体内的嵌套绑定）
    fn collect_termination_measures_in_stmt(
        &self,
        stmt: &crate::ast::Stmt,
        measures: &mut std::collections::HashMap<
            String,
            crate::frontend::core::types::const_data::ConstExpr,
        >,
    ) {
        use crate::ast::{Expr, StmtKind, Type};

        match &stmt.kind {
            StmtKind::Assign {
                target,
                type_annotation: Some(type_ann),
                value,
                ..
            } => {
                if let Expr::Var(name, _) = target.as_ref() {
                    // 函数签名形态：测度在返回类型位
                    let annotated = match type_ann {
                        Type::Fn { return_type, .. } => return_type.as_ref(),
                        other => other,
                    };
                    if let Some(measure) = Self::terminates_measure(annotated) {
                        measures.insert(name.clone(), measure);
                    }
                }
                // 函数体内的嵌套绑定同样计入
                if let Some(expr) = value.as_deref() {
                    self.collect_termination_measures_in_expr(expr, measures);
                }
            }
            StmtKind::Expr(expr) => self.collect_termination_measures_in_expr(expr, measures),
            StmtKind::If {
                then_branch,
                else_if_branches,
                else_branch,
                ..
            } => {
                for s in &then_branch.stmts {
                    self.collect_termination_measures_in_stmt(s, measures);
                }
                for (_, body) in else_if_branches {
                    for s in &body.stmts {
                        self.collect_termination_measures_in_stmt(s, measures);
                    }
                }
                if let Some(eb) = else_branch {
                    for s in &eb.stmts {
                        self.collect_termination_measures_in_stmt(s, measures);
                    }
                }
            }
            _ => {}
        }
    }

    /// 递归收集表达式内的显式测度（块/循环体/函数体）
    fn collect_termination_measures_in_expr(
        &self,
        expr: &crate::ast::Expr,
        measures: &mut std::collections::HashMap<
            String,
            crate::frontend::core::types::const_data::ConstExpr,
        >,
    ) {
        use crate::ast::Expr;

        match expr {
            Expr::Block(block) => {
                for s in &block.stmts {
                    self.collect_termination_measures_in_stmt(s, measures);
                }
            }
            Expr::While { body, .. } | Expr::For { body, .. } => {
                for s in &body.stmts {
                    self.collect_termination_measures_in_stmt(s, measures);
                }
            }
            Expr::Lambda { body, .. } => {
                for s in &body.stmts {
                    self.collect_termination_measures_in_stmt(s, measures);
                }
            }
            _ => {}
        }
    }

    /// 从类型注解中取出 `Terminates(m)` 的测度表达式 `m`（RFC-027a §2）。
    ///
    /// 只认一元形态；非 `Terminates` 或元数不符返回 `None`（元数错误由
    /// `resolve_type_annotation` 报 E1093，此处不重复报）。
    ///
    /// 测度实参在 AST 里两种形态（探针实测）：
    /// - `Type::Name` —— 单变量测度（`Terminates(b)`）
    /// - `Type::ConstExpr` —— 表达式测度（`Terminates(n - i)`）
    ///
    /// `Type::Generic` 形态（`Terminates(f(n))`，解析器读作类型应用）不是测度
    /// 表达式，需要 const fn 求值才能定值，暂不支持——返回 `None` 而非猜一个值。
    fn terminates_measure(
        ty: &crate::ast::Type
    ) -> Option<crate::frontend::core::types::const_data::ConstExpr> {
        use crate::ast::Type;
        use crate::frontend::core::types::const_data::ConstExpr;
        use crate::frontend::core::types::eval::const_eval::convert_expr_to_const_expr;

        let Type::Generic { name, args, .. } = ty else {
            return None;
        };
        if name != "Terminates" || args.len() != 1 {
            return None;
        }
        match &args[0] {
            Type::Name { name, .. } => Some(ConstExpr::NamedVar(name.clone())),
            Type::ConstExpr(expr) => convert_expr_to_const_expr(expr),
            _ => None,
        }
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
mod record_model;
mod refinement;
mod semantic_tokens;
