//! 语句与循环走查族：`infer_stmt`、块、`for`、`if`、`try` 与容器族判定。
//!
//! 与 `super`（`expressions/mod.rs`）的分界：本文件放「语句级走查与容器族判定」；
//! 表达式分派在 `dispatch.rs`，字面量/λ 在 `core.rs`。

//! 除调用裁决族以外的全部方法（甲案）。
//!
//! 方法体与文档注释逐字搬自原 `inference/expressions.rs`，语义未改；仅补跨模块可见性
//! （`pub(super)`）与相对路径（`super::` 改指 crate 路径）。调用裁决族见 `super::call`。

use crate::frontend::core::sema::judgement::decide;
use crate::frontend::core::types::{MonoType, PolyType};
use crate::util::diagnostic::{ErrorCodeDefinition, Result};

use super::ExpressionInferrer;
use crate::frontend::core::sema::inference::statements;
use crate::frontend::core::sema::operator_interfaces;

impl<'a> ExpressionInferrer<'a> {
    /// `e?` 的类型判定（自 `infer_expr` 的 Try 臂抽出）。
    ///
    /// RFC-011b 阶段 2：`?` 由 `Try` 接口驱动——接收者须实现 Try，
    /// 外层函数返回类型也须实现，且 E 位接得住残余类型。
    pub(super) fn infer_try_expr(
        &mut self,
        expr: &crate::ast::Expr,
        span: crate::util::span::Span,
    ) -> Result<MonoType> {
        let inner_ty = self.infer_expr(expr)?;
        let mut resolved = self.solver.resolve_type(&inner_ty);
        while let MonoType::Ref { inner, .. } = resolved {
            resolved = *inner;
        }
        let resolved = self.solver.resolve_type(&resolved);

        // 1) 接收者类型必须实现 Try（登记表查询，Self 位名义匹配 +
        //    抽象条目按 scrutinee 实参实例化）
        let Some((impl_name, ok_ty, err_ty)) =
            operator_interfaces::query_try_impl(self.interface_impl_registry, &resolved)
        else {
            return Err(
                ErrorCodeDefinition::try_requires_result(&resolved.to_string())
                    .at(span)
                    .build(),
            );
        };

        // 2) 外层函数返回类型必须也实现 Try，且 E 位接得住 err_ty
        //    （`?` 的失败值经 from_error 桥沿返回类型传播）
        let Some(expected_ret) = self.expected_return_type.clone() else {
            return Err(ErrorCodeDefinition::try_only_allowed_in_result()
                .at(span)
                .build());
        };
        let mut expected = self.solver.resolve_type(&expected_ret);
        while let MonoType::Ref { inner, .. } = expected {
            expected = *inner;
        }
        let expected = self.solver.resolve_type(&expected);
        match operator_interfaces::query_try_impl(self.interface_impl_registry, &expected) {
            Some((_, _, ret_err_ty)) => {
                if let Err(failure) = decide(
                    self.solver,
                    &ret_err_ty,
                    &err_ty,
                    Some(span),
                    self.type_defs,
                    self.dep_env,
                ) {
                    return Err(failure.or_site({
                        let names = crate::frontend::core::types::mono::render_type_names(&[
                            &self.solver.resolve_type(&ret_err_ty),
                            &self.solver.resolve_type(&err_ty),
                        ]);
                        ErrorCodeDefinition::try_error_type_mismatch(&names[0], &names[1])
                            .at(span)
                            .build()
                    }));
                }
            }
            None => {
                return Err(ErrorCodeDefinition::try_only_allowed_in_result()
                    .at(span)
                    .build());
            }
        }

        // 记录实现的**类型身份**与两个载荷位（ir_gen 按同一 AST span 查表命名
        // 四方法调用并落它们的结果类型）：接收者类型自身携带名义头（跨模块同名
        // Try 类型按定义模块限定），拿不到名义头时才退回登记名（接口实现表的
        // impl_type 是定义侧裸名）。三样同出 `query_try_impl` 的一次结算。
        let impl_identity = match &resolved {
            MonoType::Generic { name, .. } => Some(name.clone()),
            MonoType::Struct(s) => Some(s.identity.clone()),
            MonoType::TypeRef(n) => Some(n.clone()),
            _ => None,
        }
        .unwrap_or_else(|| self.nominal_for(&impl_name));
        self.try_expr_impls.push((
            span,
            operator_interfaces::TryExprInfo {
                impl_identity,
                ok_ty: ok_ty.clone(),
                err_ty,
            },
        ));

        Ok(ok_ty)
    }
    /// #394：容器族判定——泛型容器构造器及其借用形态（`&Dict(K, V)` 等）。
    /// 期望为 Fn 的块作值形态（`main = { ... }`）天然排除在外。
    pub(super) fn is_container_family(ty: &MonoType) -> bool {
        match ty {
            MonoType::Generic { name, .. } => {
                matches!(
                    name.as_str(),
                    "Dict" | "List" | "Vec" | "Array" | "Set" | "Tuple"
                )
            }
            MonoType::Ref { inner, .. } => Self::is_container_family(inner),
            _ => false,
        }
    }
    /// 推断代码块的类型
    ///
    /// 语义（RFC-010）：
    /// - `{}` 块的值 = 块内 `return expr` 的 `expr` 的值
    /// - 没有 `return` = Void
    /// - 尾随表达式不影响块的返回类型
    pub fn infer_block(
        &mut self,
        block: &crate::ast::Block,
        _allow_unit: bool,
        _expected_type: Option<&MonoType>,
    ) -> Result<MonoType> {
        // spec §2.15：每个 `{}` 块创建一个作用域——
        // 内层可读外层，**外层不可读内层**。
        //
        // 此前本函数不开作用域，导致内层块变量泄漏到外层可见
        //（`{ inner = 1 }; print(inner)` 不报未定义），进而使 spec §4.3 的
        // 跨作用域规则（E2010 / E2013）无从判定。
        self.scope.enter_block();
        let result = (|| {
            // RFC-010a 规则①：块的值 = 尾表达式（唯一出口）。
            // 空块 `{}` → Void；末位为语句（如赋值）→ Void；否则为尾表达式类型。
            //
            // 与 `return` 的关系（规则②）：`return : Never`。带 `return` 的分支经
            // `join` 被忽略（`Never` 不参与合并），故不再需要单独收集 `return` 类型。
            let mut block_ty: MonoType = MonoType::Void;

            let last_idx = block.stmts.len().checked_sub(1);
            for (i, stmt) in block.stmts.iter().enumerate() {
                let ty = self.infer_stmt(stmt)?;
                if Some(i) == last_idx {
                    block_ty = ty;
                }
            }

            Ok(block_ty)
        })();
        self.scope.exit_block();
        result
    }
    /// #313：for 循环推断——`Expr::For`（表达式位置）与 `StmtKind::For`
    /// （infer_stmt，spawn 体/循环体内）共用，保证两条路径的元素类型推导
    /// 与循环上下文（E1102）一致。
    pub(super) fn infer_for_loop(
        &mut self,
        var: &str,
        var_mut: bool,
        iterable: &crate::ast::Expr,
        body: &crate::ast::Block,
        span: crate::util::span::Span,
    ) -> Result<MonoType> {
        let iter_ty = self.infer_expr(iterable)?;

        let element_type = self.iteration_element_type(&iter_ty);

        self.loop_depth += 1;

        self.scope.enter_block();
        let result = self
            .try_add_var(var.to_string(), PolyType::mono(element_type), span, var_mut)
            .and_then(|_| self.infer_block(body, true, None));

        // 退出循环作用域时，将内部变量提升到外层，避免变量丢失
        self.promote_loop_vars_to_parent_scope();

        self.loop_depth -= 1;
        result
    }
    /// #313：if 推断——`Expr::If`（表达式位置）与 `StmtKind::If`
    /// （infer_stmt，spawn 体/循环体内）共用。
    pub(super) fn infer_if_expr(
        &mut self,
        condition: &crate::ast::Expr,
        then_branch: &crate::ast::Block,
        else_if_branches: &[(Box<crate::ast::Expr>, Box<crate::ast::Block>)],
        else_branch: Option<&crate::ast::Block>,
    ) -> Result<MonoType> {
        let cond_ty = self.infer_expr(condition)?;
        if cond_ty != MonoType::Bool {
            return Err(
                ErrorCodeDefinition::condition_type_mismatch(&format!("{}", cond_ty)).build(),
            );
        }

        let target_baseline = self.scope.function_target_baseline();
        let target_scan_start = self.scope.function_target_checkpoint();
        let mut target_segments = Vec::new();
        self.scope.enter_block();
        let target_start = self.scope.function_target_checkpoint();
        let then_result = self.infer_block(then_branch, true, None);
        self.scope.exit_block();
        if !super::super::function_alias::block_definitely_terminates(then_branch) {
            target_segments.push((target_start, self.scope.function_target_checkpoint()));
        }
        let _then_ty = then_result?;

        for (else_if_cond, else_if_block) in else_if_branches {
            let else_if_cond_ty = self.infer_expr(else_if_cond)?;
            if else_if_cond_ty != MonoType::Bool {
                return Err(ErrorCodeDefinition::condition_type_mismatch(&format!(
                    "{}",
                    else_if_cond_ty
                ))
                .build());
            }
            self.scope.enter_block();
            let target_start = self.scope.function_target_checkpoint();
            let else_if_result = self.infer_block(else_if_block, true, None);
            self.scope.exit_block();
            if !super::super::function_alias::block_definitely_terminates(else_if_block) {
                target_segments.push((target_start, self.scope.function_target_checkpoint()));
            }
            let _ = else_if_result?;
        }

        let result = if let Some(else_block) = else_branch {
            self.scope.enter_block();
            let target_start = self.scope.function_target_checkpoint();
            let else_result = self.infer_block(else_block, true, None);
            self.scope.exit_block();
            if !super::super::function_alias::block_definitely_terminates(else_block) {
                target_segments.push((target_start, self.scope.function_target_checkpoint()));
            }
            else_result
        } else {
            Ok(MonoType::Void)
        };
        if else_branch.is_none() {
            let at = self.scope.function_target_checkpoint();
            target_segments.push((at, at));
        }
        self.scope.merge_function_target_branches(
            &target_baseline,
            &target_segments,
            target_scan_start,
        );
        result
    }
    /// 推断语句的类型
    ///
    /// RFC-010a 规则①：返回该语句作为块尾表达式时贡献的值类型——
    /// 表达式语句取表达式类型；赋值语句为 `Void`；`return` 为 `Never`（规则②）；
    /// 控制流语句取其块值。
    pub fn infer_stmt(
        &mut self,
        stmt: &crate::ast::Stmt,
    ) -> Result<MonoType> {
        // 与 StatementChecker::check_stmt 同规：类型账本键是当前语句的 span
        // offset。嵌套块经表达式 walker 推断时也必须逐语句切换并把绑定写到
        // 自己的声明语句下；退出后恢复外层键，否则外层后续绑定会记错位置，
        // 所有权层按声明键查不到类型事实（Drop 契约退化成无类型 generic Drop）。
        let previous_stmt_key = self.scope.current_stmt_key();
        self.scope.set_current_stmt(stmt.span);
        let result = self.infer_stmt_inner(stmt);
        self.scope.set_current_stmt_key(previous_stmt_key);
        result
    }

    fn infer_stmt_inner(
        &mut self,
        stmt: &crate::ast::Stmt,
    ) -> Result<MonoType> {
        // #324：挂当前节点 span，walk 内诊断构造自动获得位置
        let _current_span = crate::util::diagnostic::push_current_span(stmt.span);
        match &stmt.kind {
            // RFC-010a 规则①：语句的值——表达式语句取其表达式类型；赋值语句为
            // Void；`return` 为 Never（规则②）；控制流语句取其块值/运算值。
            crate::ast::StmtKind::Expr(expr) => self.infer_expr(expr),
            crate::ast::StmtKind::Assign {
                target,
                type_annotation,
                value,
                is_mut,
                span: stmt_span,
                ..
            } => {
                use crate::ast::Expr;
                // 字段/下标赋值不是变量声明或重赋值：推断接收者链与写入值，
                // 记录根绑定写事件供任务边界捕获分析。
                if let Expr::FieldAccess { expr: recv, .. } = target.as_ref() {
                    let _ = self.infer_expr(recv)?;
                    self.scope.record_receiver_chain_write(recv, *stmt_span);
                    if let Some(v) = value.as_deref() {
                        let _ = self.infer_expr(v)?;
                    }
                    return Ok(MonoType::Void);
                }
                if let Expr::Index {
                    expr: base, index, ..
                } = target.as_ref()
                {
                    let _ = self.infer_expr(base)?;
                    let _ = self.infer_expr(index)?;
                    self.scope.record_receiver_chain_write(base, *stmt_span);
                    if let Some(v) = value.as_deref() {
                        let _ = self.infer_expr(v)?;
                    }
                    return Ok(MonoType::Void);
                }
                let name = match target.as_ref() {
                    Expr::Var(n, _) => n.clone(),
                    _ => return Ok(MonoType::Void),
                };
                // 如果 value 是 Lambda，走函数推断
                if let Some(v) = value {
                    if let Expr::Lambda { params, .. } = v.as_ref() {
                        // 函数类型标注描述完整 lambda 类型；沿用声明类型而不是把
                        // 整个注解再塞成返回位，避免局部 `f: (x: Int) -> Int` 的
                        // 调用结果被推成函数类型。无函数标注时保持原有推断。
                        let fn_type = match type_annotation.as_ref() {
                            Some(annot @ crate::ast::Type::Fn { .. }) => annot.clone().into(),
                            _ => {
                                let param_types: Vec<MonoType> =
                                    params.iter().map(|_| self.solver.new_var()).collect();
                                let return_type = type_annotation
                                    .as_ref()
                                    .map_or(MonoType::Void, |t| t.clone().into());
                                MonoType::Fn {
                                    params: param_types,
                                    return_type: Box::new(return_type),
                                }
                            }
                        };
                        self.try_add_var(
                            name.clone(),
                            PolyType::mono(fn_type),
                            *stmt_span,
                            *is_mut,
                        )?;
                        self.scope.set_function_target(&name, None);
                        // #313：注册后仍需推断 lambda 体（Lambda 臂带 enter_fn/参数/
                        // 函数边界语义）——此前直接 return，spawn 体/循环体内嵌套
                        // lambda 的体从未被类型检查。注册类型来自注解，保持不变。
                        let _ = self.infer_expr(v)?;
                        return Ok(MonoType::Void);
                    }
                    // RFC-010a 附录D：`name = { ... }` 无注解时按内容推断（块值是尾表达式）；
                    // 非 Fn 注解→块值（立即求值，变量绑定块值类型）。
                    // 此前不论注解一律注册为 0 参函数，与 ir_gen 分流脱节（#343）。
                    if let Expr::Block(..) = v.as_ref() {
                        if crate::ast::Expr::block_binding_is_function(
                            type_annotation.as_ref(),
                            Some(v.as_ref()),
                        ) {
                            let fn_type = MonoType::Fn {
                                params: vec![],
                                return_type: Box::new(
                                    type_annotation
                                        .as_ref()
                                        .map_or(MonoType::Void, |t| t.clone().into()),
                                ),
                            };
                            self.try_add_var(
                                name.clone(),
                                PolyType::mono(fn_type),
                                *stmt_span,
                                *is_mut,
                            )?;
                            self.scope.set_function_target(&name, None);
                            // #313：匿名绑定体仍须检查
                            let _ = self.infer_expr(v)?;
                            return Ok(MonoType::Void);
                        }
                        // 块值：走普通变量路径（下方按 value 推断 init_ty）
                    }
                }
                // 普通变量
                let init_ty = if let Some(expr) = value {
                    self.infer_expr(expr)?
                } else {
                    type_annotation
                        .as_ref()
                        .map_or_else(|| self.solver.new_var(), |t| t.clone().into())
                };
                let function_target = value.as_deref().and_then(|expr| {
                    super::super::function_alias::resolve_function_target(
                        expr,
                        self.scope,
                        self.generic_fn_type_bounds,
                        self.module_namespaces,
                    )
                });
                let return_function_target = value.as_deref().and_then(|expr| {
                    super::super::function_alias::resolve_return_function_target(
                        expr,
                        self.scope,
                        self.generic_fn_type_bounds,
                        self.module_namespaces,
                    )
                });
                let return_target_dependencies = value
                    .as_deref()
                    .map(|expr| {
                        super::super::function_alias::collect_return_target_dependencies(
                            expr, self.scope,
                        )
                    })
                    .unwrap_or_default();
                let element_function_targets = value
                    .as_deref()
                    .map(|expr| {
                        super::super::function_alias::collect_element_function_targets(
                            expr,
                            self.scope,
                            self.generic_fn_type_bounds,
                            self.module_namespaces,
                        )
                    })
                    .unwrap_or_default();
                // #313：注解与初值的 unify 校验（镜像 checker 侧 enforce_unify 语义）。
                // 此前 inferrer 侧丢弃注解，spawn 体/循环体内 `t: Int = "hello"`
                // 静默通过并按推断类型注册。
                if let (Some(ann), Some(_)) = (type_annotation, value) {
                    let ann_mono: MonoType = ann.clone().into();
                    // RFC-027 Phase 2.5：绑定注解位的谓词精化正格化——与
                    // `check_var_stmt_inner` 共用同一转换（refine_binding_annotation
                    // 判据单源）。#550：此前本臂直接用 raw Generic 统一，块局部
                    // 绑定（无注解块值 / if 分支 / 循环体 / spawn 体经 infer_block
                    // 走查到这里）的谓词注解不发生 Refined 转换，可满足值被 E1002
                    // 假拒绝。Refined 对统一透明（unify 入口剥基，RFC-027 §6.1）。
                    let ann_mono = statements::refine_binding_annotation(
                        ann,
                        ann_mono,
                        self.proof_fn_bases,
                        self.solver,
                    );
                    decide(
                        self.solver,
                        &init_ty,
                        &ann_mono,
                        Some(*stmt_span),
                        self.type_defs,
                        self.dep_env,
                    )
                    .map_err(|failure| {
                        failure.or_site({
                            let names = crate::frontend::core::types::mono::render_type_names(&[
                                &ann_mono, &init_ty,
                            ]);
                            ErrorCodeDefinition::type_mismatch(&names[0], &names[1])
                                .at(*stmt_span)
                                .build()
                        })
                    })?;
                }
                // spec §4.3「赋值优先」：与 `StatementChecker` 同一判定
                // （`ScopeManager::classify_binding`）——此前两处各写一份，
                // 导致规则不一致（E2010/E2013 在这里有、在那里没有）。
                use crate::frontend::core::sema::inference::scope::BindingAction;
                match self.scope.classify_binding(&name, *is_mut, value.is_none()) {
                    BindingAction::ImmutableReassign => {
                        return Err(ErrorCodeDefinition::immutable_assignment(&name)
                            .at(*stmt_span)
                            .build());
                    }
                    BindingAction::DuplicateDefinition => {
                        return Err(ErrorCodeDefinition::duplicate_definition(&name)
                            .at(*stmt_span)
                            .build());
                    }
                    BindingAction::Shadowing => {
                        return Err(ErrorCodeDefinition::variable_shadowing(&name)
                            .at(*stmt_span)
                            .build());
                    }
                    BindingAction::Reassign => {
                        // 6.9.4 P7 的镜像执行点：本 walker（spawn / lambda 体内的语句）
                        // 与 `StatementChecker::check_var_stmt` 共用**同一** `classify_binding`
                        // 判定，重赋值的 kill 也必须同口径——否则体内自产的等式事实在
                        // `y = …` 之后仍被当作证据（旧值证新值）。
                        if let Some(gamma) = self.gamma.as_deref_mut() {
                            gamma.kill(&name);
                        }
                        if let Some(info) = self.scope.get_var_info(&name) {
                            self.scope.record_write_reference(
                                &name,
                                *stmt_span,
                                info.definition_span,
                            );
                        }
                        self.assign_var(
                            &name,
                            init_ty,
                            *stmt_span,
                            true,
                            function_target.as_deref(),
                        )?;
                        self.scope.set_function_target(&name, function_target);
                        self.scope
                            .set_return_function_target(&name, return_function_target);
                        self.scope
                            .set_return_target_dependencies(&name, return_target_dependencies);
                        self.scope
                            .set_element_function_targets(&name, element_function_targets);
                        return Ok(MonoType::Void);
                    }
                    BindingAction::Declare => {}
                }
                self.try_add_var(name.clone(), PolyType::mono(init_ty), *stmt_span, *is_mut)?;
                self.scope.set_function_target(&name, function_target);
                self.scope
                    .set_return_function_target(&name, return_function_target);
                self.scope
                    .set_return_target_dependencies(&name, return_target_dependencies);
                self.scope
                    .set_element_function_targets(&name, element_function_targets);
                Ok(MonoType::Void)
            }
            // #313：以下语句种类此前落 `_ => Ok(())` 静默跳过——spawn 体/循环体经
            // infer_block 走到这里，If/For 中的语句从未被类型检查（类型错误编译通过，
            // 仅 IR 层内部错误兜底）。语义与 StatementChecker::check_stmt 对齐；
            // 无兜底臂：新增 StmtKind 变体将编译期报非穷尽 match。
            crate::ast::StmtKind::For {
                var,
                var_mut,
                iterable,
                body,
                ..
            } => {
                let checkpoint = self.scope.function_target_checkpoint();
                let result = self.infer_for_loop(var, *var_mut, iterable, body, stmt.span);
                self.scope.invalidate_tentative_function_targets(checkpoint);
                result?;
                Ok(MonoType::Void)
            }
            crate::ast::StmtKind::If {
                condition,
                then_branch,
                else_if_branches,
                else_branch,
                ..
            } => self.infer_if_expr(
                condition,
                then_branch,
                else_if_branches,
                else_branch.as_deref(),
            ),
            // 元组解构赋值（镜像 StatementChecker::check_stmt 的 DestructureAssign 臂）
            crate::ast::StmtKind::DestructureAssign { names, rhs, span } => {
                let rhs_ty = self.infer_expr(rhs)?;
                let resolved_ty = self.solver.resolve_type(&rhs_ty);
                match &resolved_ty {
                    MonoType::Generic { name, args } if name == "Tuple" => {
                        if args.len() != names.len() {
                            return Err(ErrorCodeDefinition::type_mismatch(
                                &format!("Tuple({})", names.len()),
                                &format!("Tuple({})", args.len()),
                            )
                            .at(*span)
                            .build());
                        }
                        for (name, elem_ty) in names.iter().zip(args.iter()) {
                            self.try_add_var(
                                name.name.clone(),
                                PolyType::mono(elem_ty.clone()),
                                *span,
                                false,
                            )?;
                        }
                        Ok(MonoType::Void)
                    }
                    _ => {
                        for name in names {
                            let ty = self.solver.new_var();
                            self.try_add_var(name.name.clone(), PolyType::mono(ty), *span, false)?;
                        }
                        Ok(MonoType::Void)
                    }
                }
            }
            // RFC-010a 规则②：return : (T) -> Never（非局部退出，退出最近的函数边界）。
            // 值本身仍被推断（与 expected_return_type 统一），但语句类型是 Never，
            // 使其在 join 中被忽略。
            crate::ast::StmtKind::Return(Some(expr)) => {
                self.infer_expr(expr)?;
                Ok(MonoType::Never)
            }
            crate::ast::StmtKind::Return(None) => Ok(MonoType::Never),
            // 类型定义仅模块级合法（E1071，#295）；infer_stmt 只会在 spawn 体/
            // 循环体内遇到它——必为函数上下文，一律报错。
            // 例外（RFC-010）：`unsafe {}` 内允许类型定义（不透明类型封装）。
            crate::ast::StmtKind::TypeDefinition { name, .. } => {
                if self.unsafe_depth > 0 {
                    Ok(MonoType::Void)
                } else {
                    Err(ErrorCodeDefinition::type_def_only_at_module_level(name)
                        .at(stmt.span)
                        .build())
                }
            }
            // use 语句的模块注册依赖 StatementChecker 的环境（process_use_stmt），
            // inferrer 无模块上下文。真实代码中 use 已由 checker 处理；表达式位置的
            // 循环体内出现时显式接受，import 未注册时下游报 E1001（响亮失败）。
            crate::ast::StmtKind::Use { .. } => Ok(MonoType::Void),
            // 错误恢复占位符：报告错误但不 panic（镜像 StatementChecker::check_stmt）
            crate::ast::StmtKind::Error(span) => {
                Err(ErrorCodeDefinition::invalid_syntax("缺失语句")
                    .at(*span)
                    .build())
            }
        }
    }
}
