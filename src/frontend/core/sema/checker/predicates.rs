//! RFC-027 声明面：谓词判定、注解解析、精化变量/测度收集 walker 与 kind oracle。
//!
//! - **谓词/类型名判定**：`is_predicate_application`（类型位置名是否编译期谓词，判据
//!   = 注入的声明级 namespace）、`is_declared_type_name`（`env.declared_type_names` 写名集合，const 用途
//!   精筛的唯一注入实现）；
//! - **注解解析**：`mono_from_annotation`（AST → `MonoType`，委托 import face）与
//!   `resolve_type_annotation`（编译期谓词正格化为 `Refined`，诊断汇入 `diags`）；
//! - **精化变量/测度的收集 walker**：`collect_refined_var_names_in_stmt` /
//!   `collect_refined_var_names_in_expr` / `collect_termination_measures_in_stmt` /
//!   `collect_termination_measures_in_expr`，以及 `terminates_measure`（测度提取）；
//! - **kind oracle**：[`RecordKindOracle`]（B.2b 族实参定种，注解面与精化 walk 面共用）。
//!
//! 执行面在 `checker/refinement.rs`；RFC-027 阶段 1 的**集成面**（`resolve_terminates_base`、
//! `lookup_proof_fn_base_type`、`mono_type_to_const_expr`、`refined_usage_diagnostic`、
//! `validate_predicate_witness_paths` 与四个 `collect_*` 驱动）在本文件末尾。
//! 状态全走 `&self` / `&mut self`
//! 的既有字段，不新增字段、不新增判据。可见面：`mono_from_annotation` 保持迁出前的
//! `pub`，其余入口 `pub(super)`——与迁出前「`checker` 模块内私有」的有效可见面等价。

use super::*;

/// B.2b 的 kind oracle：记录模型模板面用环境事实定种，调用面用 AST 定种。
///
/// proof family = 谓词应用 / 谓词定义 / Proof 空间类型族；data family = 已声明
/// 类型 / 泛型类型定义 / Data 空间类型族。未解析的名字保持 Unknown，由调用点
/// 的 E2031 或 kind 检查决定，不在这里猜。
#[derive(Clone, Copy)]
pub(super) enum RecordKindOracle<'a> {
    Environment {
        types: &'a TypeTable,
        generic_type_defs: &'a HashMap<Nominal, super::super::environment::GenericTypeDef>,
        predicate_defs: &'a HashMap<String, super::super::predicate_resolver::PredicateDef>,
        namespace_predicates: &'a HashSet<String>,
        dep_env: &'a DependentTypeEnv,
    },
}

impl<'a> RecordKindOracle<'a> {
    /// 定种一个族实参名；未解析的名字为 Unknown。
    pub(super) fn space_of(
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
    pub(super) fn family_kind_error(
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

impl TypeChecker {
    /// 判定一个类型应用名是否解析为**编译期谓词**（RFC-027 §6.9 / RFC-027a）。
    ///
    /// 谓词应用的实参位是编译期表达式（值），不是类型引用——`Terminates(b)` 的
    /// `b`、`IsPositive(n)` 的 `n` 都是值。这些位置不得参与 const 泛型用途分析。
    ///
    /// 判据（#522 起）：**声明级事实**——注入的类型级命名空间
    /// （[`super::super::probe::TypeLevelNamespace`]，内置谓词名 ∪ 全部可见单元的
    /// 谓词声明名）。此前的检查期三臂判定（内置名 / `env.predicate_defs` /
    /// `env.get_var` 的 MetaType 返回）整体退役：Registry 阶段（`collect_signatures`）
    /// 不跑第零遍且导入未并，三臂对谓词判假 ⇒ 谓词应用实参位被误计 const
    /// 用途 ⇒ E1012 假拒绝（#522）。`env.predicate_defs` 表本身保留——
    /// 它是约束求解 / 常量求值的消费面，退役的只是本判定对它的读取。
    pub(super) fn is_predicate_application(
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
    /// 持有字符串；类型表的键按归一为身份后，名字域的事实必须留在名字
    /// 域（否则别名/定义名写名会在表键改身份时被一并误判）。
    ///
    /// **不是** `TypeEnvironment::resolves_type_name`：后者回答「这名字能不能当
    /// 类型标注用」（含内置名 / 编译器容器 / 接口名 / std 导出类型），是另一个问题；
    /// 拿它当「形参名是否被类型遮蔽」判据会让 `(Bool: Int) -> Vec(Bool)` 这类病态
    /// 形态在 sema 面放行、却在 IR 面仍按编译期值参数出 IR（6.8.10 裁决：按 SPEC
    /// 字面取窄口径）。
    pub(super) fn is_declared_type_name(
        &self,
        name: &str,
    ) -> bool {
        self.env.declared_type_names.contains(name)
    }

    /// 解析类型标注：如果是编译期谓词调用，正格化为 Refined（#263：非法用法写诊断汇入 diags，不静默）
    ///
    /// `Generic("Positive", [arg])` -> 尝试 PredicateResolver::try_resolve
    /// 如果不是已知的编译期谓词，检查是否是证明函数
    /// 唯一有上下文的类型转换入口（L3-1b1a）：委托 ImportFace 单点实现。
    pub fn mono_from_annotation(
        &self,
        ty: &crate::ast::Type,
    ) -> MonoType {
        let mono = self.env.import_face.mono_from_annotation(ty);
        // SPEC type-system §7.1 的规范示例：类型位的常量函数应用在编译期求值
        // （`Array(Int, factorial(5))` 的长度槽是 120，不是「名为 factorial 的类型
        // 构造」）。判据与内建清单在 helper 内单点维护。
        crate::frontend::core::types::eval::const_eval::evaluate_const_call_in_type_position(
            &mono,
            &self.env.const_functions,
        )
    }

    pub(super) fn resolve_type_annotation(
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

    /// 递归收集单条语句中的精化变量名（含函数体内的嵌套绑定）
    pub(super) fn collect_refined_var_names_in_stmt(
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

    /// 递归收集单条语句中的显式测度（含函数体内的嵌套绑定）
    pub(super) fn collect_termination_measures_in_stmt(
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

impl TypeChecker {
    // ============ RFC-027 阶段 1：编译期谓词集成 ============

    /// 把 `Terminates` 精化的占位 base 换成**新类型变量**（RFC-027a）。
    ///
    /// `resolve_type_annotation` 是 `&self`，不能 mint 类型变量，故用 `Void`
    /// 作占位；此处（`&mut self`）就地替换，使 `Terminates` 标注**不约束**
    /// 被标注计算的值类型：`gcd` 返 `Int`、`is_even` 返 `Bool` 都能与 base 统一。
    /// 若不用占位而取固定 `Int`，返回 `Bool` 的函数会撞 E1002。
    pub(super) fn resolve_terminates_base(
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
        let oracle = predicates::RecordKindOracle::Environment {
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

    /// B.3 §五声明面：证据字段路径必须是「谓词唯一形参名 + 该记录类型的 evidence 字段」。
    ///
    /// 唯一校验点（判定面只判模型/槽，应用面判基名一致性）。D1 裁决：不新增码——
    /// 未知字段报 E1042，数据字段/非前提位置报 E1092。
    pub(super) fn validate_predicate_witness_paths(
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
                &self.env.types,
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
    pub(super) fn lookup_proof_fn_base_type(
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
    pub(super) fn mono_type_to_const_expr(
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
    pub(super) fn collect_refined_var_names(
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
    pub(super) fn collect_predicate_defs(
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
}
