//! 函数签名收集：`collect_function_signature` 族与顶层绑定签名。
//!
//! 职责边界见父模块 `checker` 的模块文档；状态全走 `&self` / `&mut self` 的既有字段。

use super::*;

impl TypeChecker {
    /// 取顶层语句的函数**名与签名**（值/HOF 绑定也算函数）。
    ///
    /// 签名用字符串形态：只用于等值比较，不需要结构化。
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
    /// #624：把**用户声明**的常量函数登记进类型位求值表。
    ///
    /// 判据：RFC-011 §「编译期确定性保证」——「编译器会自动：1. 检测类型位置上的函数
    /// 调用 … 3. 在编译期执行求值 4. 将结果嵌入生成的类型」。此前求值表只有
    /// `register_predefined_const_functions` 灌的两条硬编码条目，用户函数一律落到
    /// 「未知类型」出口（E1003）。
    ///
    /// 登记条件（全部满足才收，宁可少收）：
    ///
    /// 1. 顶层 `name: <签名> = <lambda | block>`；
    /// 2. 形参全部有**标量**注解（`Int` / `Bool`——常量值的定义域），无名形参不收；
    /// 3. 体可转换成 `ConstExpr`（单语句 `return` / 单表达式块 / `if` 链 / 裸名调用，
    ///    见 `convert_block_to_const_expr`）；多语句块、`match`、柯里化参数组一律不收。
    ///
    /// 递归由求值器自己的深度闸兜底（`ConstGenericEval::max_depth`），本函数不判终止。
    ///
    /// **覆盖内建**：用户写了同名函数就以用户的为准——内建表本来只是「求值入口出现
    /// 之前」的过渡事实，让内建赢会把用户函数静默算成另一个结果。
    fn register_user_const_function(
        &mut self,
        stmt: &crate::ast::Stmt,
    ) {
        use crate::ast::{Expr, StmtKind, Type};
        let StmtKind::Assign {
            target,
            type_annotation: Some(annotation),
            value: Some(value),
            ..
        } = &stmt.kind
        else {
            return;
        };
        let Expr::Var(name, _) = target.as_ref() else {
            return;
        };
        // 形参：全部有名、且注解是常量值定义域里的标量。
        let mut params = Vec::new();
        for param in annotation.runtime_value_params() {
            if param.name.is_empty() {
                return;
            }
            let scalar = matches!(
                param.ty.as_ref(),
                Some(Type::Name { name, .. }) if matches!(name.as_str(), "Int" | "Bool")
            );
            if !scalar {
                return;
            }
            params.push(param.name);
        }
        if params.is_empty() {
            return;
        }
        // 返回位必须是**值类型**（`Int` / `Bool`）：`(x: Int) -> Type` 是谓词/证明
        // 函数（`IsPositive: (x: Int) -> Type = x > 0`），它在类型位的应用是**谓词
        // 判定**，不是常量函数求值——收进来会把 `IsPositive(-1)` 算成 `false` 字面量，
        // 精化与证明管道整体失效（实测：`test_e2e_proof_fn_expression_form_fails_on_false`）。
        let mut return_ty: &Type = annotation;
        while let Type::Fn { return_type, .. }
        | Type::Paren(return_type)
        | Type::NamedParen {
            inner: return_type, ..
        } = return_ty
        {
            return_ty = return_type.as_ref();
        }
        let value_return = matches!(
            return_ty,
            Type::Name { name, .. } if matches!(name.as_str(), "Int" | "Bool")
        );
        if !value_return {
            return;
        }
        // 函数体：lambda 体或裸块（`name: <签名> = { ... }`）。
        let body = match value.as_ref() {
            Expr::Lambda { body, .. } => body.as_ref(),
            Expr::Block(block) => block,
            _ => return,
        };
        let Some(const_body) =
            crate::frontend::core::types::eval::const_eval::convert_block_to_const_expr(body)
        else {
            return;
        };
        self.env.add_const_function(
            name.clone(),
            crate::frontend::core::types::eval::const_eval::ConstFunction::new(
                name.clone(),
                params,
                const_body,
            ),
        );
    }
    pub(super) fn collect_function_signature(
        &mut self,
        stmt: &crate::ast::Stmt,
    ) {
        // E1113（6.9.2-B）的槽位表（见字段文档）：本函数的**调用点实参序列**
        // 形参名（非类型形参、q=0 保留）。两条签名收集路径（`check_module_impl`
        // 的 pass2 与 `collect_signatures`）都经这里，故登记只有这一处。
        // 函数条目的 `const_params` 留空——函数面的 q=0 事实以
        // `PolyType::const_binders` 为声明期登记口（见 `CallSiteSlots` 文档）。
        // #624：用户声明的常量函数登记（类型位应用的求值面）。放在签名收集的
        // **唯一入口**里，两条签名收集路径（`collect_signatures` 与 pass2）同源。
        self.register_user_const_function(stmt);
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
                    &|name| {
                        crate::frontend::core::sema::probe::is_trait_bound_name(name, |x| {
                            self.env.has_trait(x)
                        })
                    },
                    // const 参数可接受的类型名：唯一权威在 L3 的探针
                    &crate::frontend::core::sema::probe::SemanticProbe,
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
                // `Param::quantity == Some(Zero)`（量词读数 / issue #533）。本面只注入两个问答。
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
    pub(super) fn collect_value_binding_signature(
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
    pub(super) fn normalize_binding_positions(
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
    pub(super) fn method_type_after_binding(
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
    /// RFC-011a: 类型实参是否引用给定参数名（抽象引用 → 继承链接，不记待决实例化）
    pub(super) fn type_arg_references(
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
}
