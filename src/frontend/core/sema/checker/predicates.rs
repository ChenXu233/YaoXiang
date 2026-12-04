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
//! 执行面在 `checker/refinement.rs`，本文件只收声明面。状态全走 `&self` / `&mut self`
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
    /// 判据（WBS 3.20.9 / #522 起）：**声明级事实**——注入的类型级命名空间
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
    /// 持有字符串；类型表的键按 WBS 4.9.12 归一为身份后，名字域的事实必须留在名字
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
