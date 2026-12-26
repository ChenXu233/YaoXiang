//! 表达式总分派：`infer_expr` 的 `Expr` 全臂推断。
//!
//! 与 `super`（`expressions/mod.rs`）的分界：本文件只放「按表达式形态分派」；
//! 运算符判据在 `operators.rs`，模式族在 `match.rs`，字面量/λ 在 `core.rs`，
//! 语句走查在 `stmt_walk.rs`，调用裁决在 `call/`。

//! 除调用裁决族以外的全部方法（甲案）。
//!
//! 方法体与文档注释逐字搬自原 `inference/expressions.rs`，语义未改；仅补跨模块可见性
//! （`pub(super)`）与相对路径（`super::` 改指 crate 路径）。调用裁决族见 `super::call`。

use crate::ast::BinOp;
use crate::frontend::core::sema::judgement::decide;
use crate::frontend::core::types::{MonoType, PolyType};
use crate::util::diagnostic::{ErrorCodeDefinition, Result};

use super::ExpressionInferrer;
use super::{extract_namespace_path, is_builtin_type_name};
use crate::frontend::core::types::identity::Nominal;

impl<'a> ExpressionInferrer<'a> {
    fn begin_task_boundary_probe(
        &self
    ) -> crate::frontend::core::sema::inference::task_boundary::TaskBoundaryProbe {
        let mut excluded = std::collections::HashSet::new();
        if let Some(namespaces) = self.module_namespaces {
            excluded.extend(namespaces.keys().cloned());
        }
        if let Some(aliases) = self.module_aliases {
            excluded.extend(aliases.iter().cloned());
        }
        crate::frontend::core::sema::inference::task_boundary::TaskBoundaryProbe::begin(
            self.scope, &excluded,
        )
    }

    fn record_task_boundary_captures(
        &mut self,
        captures: Vec<crate::frontend::core::sema::inference::task_boundary::CapturedBinding>,
    ) {
        let caller_scope = self.current_task_safe_scope.to_vec();
        for capture in captures {
            self.task_boundary_captures.push(
                crate::frontend::core::sema::task_safe::RecordedTaskBoundaryCapture {
                    variable: capture.name,
                    ty: capture.ty,
                    span: capture.span,
                    caller_scope: caller_scope.clone(),
                },
            );
        }
    }

    /// 记录 Spawn/SpawnFor 的结果类型，交 TypeChecker 用同一 TaskSafe 三态入口校验。
    fn record_task_boundary_result(
        &mut self,
        boundary: &str,
        ty: &MonoType,
        span: crate::util::span::Span,
    ) {
        let resolved = self.solver.resolve_type(ty);
        let caller_scope = self.current_task_safe_scope.to_vec();
        self.task_boundary_captures.push(
            crate::frontend::core::sema::task_safe::RecordedTaskBoundaryCapture {
                variable: boundary.to_string(),
                ty: resolved,
                span,
                caller_scope,
            },
        );
    }

    /// 推断表达式的类型
    pub fn infer_expr(
        &mut self,
        expr: &crate::ast::Expr,
    ) -> Result<MonoType> {
        // #324：挂当前节点 span，walk 内诊断构造自动获得位置
        let _current_span = crate::util::diagnostic::push_current_span(expr.span());
        match expr {
            // 字面量
            crate::ast::Expr::Lit(lit, _) => self.infer_literal(lit),

            // 变量
            crate::ast::Expr::Var(name, span) => self.infer_var_expr(name, span),

            // 二元运算
            crate::ast::Expr::BinOp {
                op,
                left,
                right,
                span,
            } => {
                // #300 I 项：Range 构造在表达式层拦截（需要看表达式形状，不只是类型）
                if matches!(op, BinOp::Range) {
                    return self.infer_range_expr(left, right, *span);
                }
                let right_ty = self.infer_expr(right)?;

                if matches!(op, BinOp::Assign) {
                    if let crate::ast::Expr::Var(var_name, _) = left.as_ref() {
                        // 局部程序变量重赋值强制统一（E1002）；仅全局（std/模块导出）
                        // 撞名时保持旧覆写行为，见 assign_var 文档
                        let enforce = self.scope.var_in_local_scopes(var_name);
                        if let Some(info) = self.scope.get_var_info(var_name) {
                            self.scope.record_write_reference(
                                var_name,
                                *span,
                                info.definition_span,
                            );
                        }
                        let function_target = super::super::function_alias::resolve_function_target(
                            right,
                            self.scope,
                            self.generic_fn_type_bounds,
                            self.module_namespaces,
                        );
                        let return_function_target =
                            super::super::function_alias::resolve_return_function_target(
                                right,
                                self.scope,
                                self.generic_fn_type_bounds,
                                self.module_namespaces,
                            );
                        let return_target_dependencies =
                            super::super::function_alias::collect_return_target_dependencies(
                                right, self.scope,
                            );
                        let element_function_targets =
                            super::super::function_alias::collect_element_function_targets(
                                right,
                                self.scope,
                                self.generic_fn_type_bounds,
                                self.module_namespaces,
                            );
                        self.assign_var(
                            var_name,
                            right_ty,
                            *span,
                            enforce,
                            function_target.as_deref(),
                        )?;
                        self.scope.set_function_target(var_name, function_target);
                        self.scope
                            .set_return_function_target(var_name, return_function_target);
                        self.scope
                            .set_return_target_dependencies(var_name, return_target_dependencies);
                        self.scope
                            .set_element_function_targets(var_name, element_function_targets);
                        return Ok(MonoType::Void);
                    }
                    // 字段/下标赋值不是变量重赋值：推断接收者链并记录根绑定写事件。
                    match left.as_ref() {
                        crate::ast::Expr::FieldAccess { expr: recv, .. } => {
                            let _ = self.infer_expr(recv)?;
                            self.scope.record_receiver_chain_write(recv, *span);
                        }
                        crate::ast::Expr::Index {
                            expr: base, index, ..
                        } => {
                            let _ = self.infer_expr(base)?;
                            let _ = self.infer_expr(index)?;
                            self.scope.record_receiver_chain_write(base, *span);
                        }
                        _ => {}
                    }
                    return Ok(MonoType::Void);
                }

                let left_ty = self.infer_expr(left)?;
                // RFC-011b: `==`/`!=` 走相等判定（记录类型参与时查 Equal 接口
                // 或结构推导，并记录显式派发点）；其余比较保持既有行为
                if matches!(op, BinOp::Eq | BinOp::Neq) {
                    return self.infer_equality(op, &left_ty, &right_ty, *span, left);
                }
                self.infer_binary(op, &left_ty, &right_ty, *span, left)
            }

            // 一元运算
            crate::ast::Expr::UnOp { op, expr, .. } => {
                let expr_ty = self.infer_expr(expr)?;
                self.infer_unary(op, &expr_ty)
            }

            // 元组
            crate::ast::Expr::Tuple(elems, _) => {
                let types: Result<Vec<_>> = elems.iter().map(|e| self.infer_expr(e)).collect();
                Ok(MonoType::make_tuple(types?))
            }

            // 列表
            crate::ast::Expr::List(elems, _) => {
                if elems.is_empty() {
                    let elem_ty = self.solver.new_var();
                    Ok(MonoType::make_list(elem_ty))
                } else {
                    let mut iter = elems.iter();
                    let first = iter.next().expect("non-empty list must have first element");
                    let mut elem_ty = self.infer_expr(first)?;
                    for e in iter {
                        let ty = self.infer_expr(e)?;
                        let _ = self.solver.unify(&elem_ty, &ty);
                        elem_ty = self.solver.resolve_type(&elem_ty);
                    }
                    Ok(MonoType::make_list(elem_ty))
                }
            }

            // 字典
            crate::ast::Expr::Dict(pairs, _) => {
                if pairs.is_empty() {
                    let key_ty = self.solver.new_var();
                    let value_ty = self.solver.new_var();
                    Ok(MonoType::make_dict(key_ty, value_ty))
                } else {
                    let mut key_ty = None;
                    let mut value_ty = None;
                    for (k, v) in pairs {
                        let k_type = self.infer_expr(k)?;
                        let v_type = self.infer_expr(v)?;
                        if key_ty.is_none() {
                            key_ty = Some(k_type);
                        }
                        if value_ty.is_none() {
                            value_ty = Some(v_type);
                        }
                    }
                    Ok(MonoType::make_dict(
                        key_ty.unwrap_or_else(|| self.solver.new_var()),
                        value_ty.unwrap_or_else(|| self.solver.new_var()),
                    ))
                }
            }

            // 下标访问
            // #299 §3: membership 谓词 `elem in container` → Bool
            // 右操作数：List/Array/Dict(键)/Tuple/String 子串/Range 区间
            crate::ast::Expr::In {
                elem,
                container,
                span,
            } => self.infer_in_expr(elem, container, span),
            crate::ast::Expr::Index {
                expr: container,
                index,
                span: idx_span,
            } => self.infer_index_expr(container, index, idx_span),

            // 字段访问（值位置：不允许把内置 `.len` 方法当成一等函数值取走）
            crate::ast::Expr::FieldAccess {
                expr: obj,
                field,
                span,
            } => self.infer_field_access_expr(obj, field, span, false),

            // 函数调用
            crate::ast::Expr::Call {
                func,
                args,
                named_args,
                span,
                plan_id,
            } => {
                let ty = self.infer_call_expr(func, args, named_args, *span, *plan_id)?;
                // 调用点结果类型落表（PlanId 键控：与 `overload_resolutions` 同一身份）。
                // 限定名 / native / 方法 / 泛型调用的**最终**类型只有 sema 有：IR 侧按
                // 被调名反查原生签名取不到，值表遂落显式未知。
                //
                // 这里存**原样**推断结果：此刻 zonk 太早——`dict.new()` 的
                // `Dict(K, V)` 要等后续使用点（`dict.set(d, "a", 1)`）才收敛。收敛
                // 与「未收敛即不落」的过滤在导出点
                // （`StatementChecker::finalize_expr_result_types`）做一次；身份未分配
                // 的合成调用（`PlanId::UNPLANNED`）不进表。
                if plan_id.is_planned() {
                    self.expr_result_types.insert(*plan_id, ty.clone());
                }
                Ok(ty)
            }

            // If 表达式
            crate::ast::Expr::If {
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

            // While 表达式
            crate::ast::Expr::While {
                condition, body, ..
            } => {
                let cond_ty = self.infer_expr(condition)?;
                if cond_ty != MonoType::Bool {
                    return Err(ErrorCodeDefinition::condition_type_mismatch(&format!(
                        "{}",
                        cond_ty
                    ))
                    .build());
                }

                self.loop_depth += 1;

                let checkpoint = self.scope.function_target_checkpoint();
                self.scope.enter_block();
                let result = self.infer_block(body, true, None);
                // 退出循环作用域时，将内部变量提升到外层，避免变量丢失
                self.promote_loop_vars_to_parent_scope();
                self.scope.invalidate_tentative_function_targets(checkpoint);

                self.loop_depth -= 1;

                result?;
                Ok(MonoType::Void)
            }

            // For 循环
            crate::ast::Expr::For {
                var,
                var_mut,
                iterable,
                body,
                span,
            } => {
                let checkpoint = self.scope.function_target_checkpoint();
                let result = self.infer_for_loop(var, *var_mut, iterable, body, *span);
                self.scope.invalidate_tentative_function_targets(checkpoint);
                result
            }

            // Return 表达式
            crate::ast::Expr::Return(expr, span) => self.infer_return_expr(expr, span),

            // Break 表达式
            crate::ast::Expr::Break(span) => {
                // #311：循环控制流仅允许在 while/for 体内（spawn for 体在函数边界已重置深度）
                if self.loop_depth == 0 {
                    return Err(ErrorCodeDefinition::break_outside_loop("break")
                        .at(*span)
                        .build());
                }
                Ok(MonoType::Void)
            }

            // Continue 表达式
            crate::ast::Expr::Continue(span) => {
                if self.loop_depth == 0 {
                    return Err(ErrorCodeDefinition::break_outside_loop("continue")
                        .at(*span)
                        .build());
                }
                Ok(MonoType::Void)
            }

            // Cast 表达式
            crate::ast::Expr::Cast {
                expr, target_type, ..
            } => {
                let _ = self.infer_expr(expr)?;
                let target_mono: MonoType = target_type.clone().into();
                Ok(target_mono)
            }

            // Block 表达式
            crate::ast::Expr::Block(block) => {
                // #394：空块 `{}` 落入容器期望位——B 方案定案 `{}` = 空块（值
                // Void），空字典钦定写法是 `dict.new()`（SPEC syntax §1.6.4）。
                // 期望类型可得不匹配时直接给出引导，不让用户在
                // E1002 "found void" 上空转（期望非容器时不干预）。
                if block.stmts.is_empty() {
                    if let Some(expected) = &self.current_expected {
                        if Self::is_container_family(&self.solver.resolve_type(expected)) {
                            return Err(ErrorCodeDefinition::empty_block_as_container()
                                .at(block.span)
                                .build());
                        }
                    }
                }
                self.infer_block(block, true, None)
            }

            // Lambda 表达式
            crate::ast::Expr::Lambda {
                params,
                body,
                span: _span,
                plan_id,
                ..
            } => {
                let ty = self.infer_lambda(params, body, None)?;
                self.record_lambda_result_type(*plan_id, &ty);
                Ok(ty)
            }

            // Match 表达式
            crate::ast::Expr::Match { expr, arms, span } => {
                self.check_match_expr(expr, arms, *span)
            }

            // Try 表达式: expr?（RFC-011b 阶段 2 定案：接口驱动，不硬绑 Result）
            crate::ast::Expr::Try { expr, span } => self.infer_try_expr(expr, *span),

            // Ref 表达式
            crate::ast::Expr::Ref { expr, .. } => {
                let expr_ty = self.infer_expr(expr)?;
                Ok(MonoType::Generic {
                    name: Nominal::flat(AsRef::<str>::as_ref(&("Arc")))
                        .expect("type name must be bare and non-empty"),
                    args: vec![expr_ty],
                })
            }

            // Unsafe 块
            crate::ast::Expr::Unsafe { body, .. } => {
                // RFC-010：块内定义的类型名提升到当前作用域（供尾表达式引用），
                // 须在检查块体**之前**注册，否则 `T` 报 E1001。
                for st in &body.stmts {
                    if let crate::ast::StmtKind::TypeDefinition { name, .. } = &st.kind {
                        if self.scope.get_var(name).is_none() {
                            // 类型值的运行时表示是 Void（编译期构造）
                            self.scope.add_var(
                                name.clone(),
                                PolyType::mono(MonoType::Void),
                                false,
                                st.span,
                            );
                        }
                    }
                }
                self.unsafe_depth += 1;
                let r = self.infer_block(body, true, None);
                self.unsafe_depth -= 1;
                r
            }

            // spawn 块：spawn { ... }
            crate::ast::Expr::Spawn { body, span, .. } => {
                let boundary_probe = self.begin_task_boundary_probe();
                // `spawn {}` 引入**新的函数边界**：块内 `return` 退出的是 spawn 体
                // 而非外层函数（运行时已验证：`r = spawn { return 3 + 4 }` 得 r == 7）。
                //
                // 此前 `expected_return_type` 未隔离，保持外层函数声明的类型，
                // 导致 `f: () -> Void = { r = spawn { return 1 + 2 } }` 误报
                // E1002（把 spawn 体的 return 当外层 void 函数的 return）。
                let saved = self.expected_return_type.take();
                // spawn 体的 return 也不属外层声明：注解位置随之隔离（同 expected）
                let saved_ann_span = self.return_annotation_span.take();
                // spawn 体是函数边界（RFC-010a 规则②）：体内 return 退出 spawn（E1109 判定）
                let saved_fn_depth = self.fn_depth;
                self.fn_depth += 1;
                // 6.9.4 P5 / T17(c)：spawn 体也是**Γ 证据边界**（新函数边界，体内
                // return 退出的是 spawn 体）——外层守卫事实不入体，体内自产事实随体亡。
                let saved_gamma_barrier =
                    self.gamma.as_deref_mut().map(|gamma| gamma.enter_barrier());
                let result = self.infer_block(body, true, None);
                let captures = boundary_probe.finish(&mut *self.scope, self.solver);
                self.record_task_boundary_captures(captures);
                if let (Some(gamma), Some(saved)) = (self.gamma.as_deref_mut(), saved_gamma_barrier)
                {
                    gamma.restore_barrier(saved);
                }
                self.fn_depth = saved_fn_depth;
                self.expected_return_type = saved;
                self.return_annotation_span = saved_ann_span;
                if let Ok(result_ty) = &result {
                    self.record_task_boundary_result("spawn result", result_ty, *span);
                }
                result
            }

            // ListComp 表达式
            // #401：按生成器子句顺序绑定——第 i 个子句的 iterable/condition
            // 可引用先前子句的迭代变量；过滤条件强制 Bool（同 if 推断）
            crate::ast::Expr::ListComp {
                element,
                generators,
                ..
            } => self.infer_list_comp_expr(element, generators),

            // RFC-012: F-string 类型推断
            // f-string 总是返回 String 类型
            crate::ast::Expr::FString { segments, .. } => {
                // 验证每个插值表达式的类型
                for segment in segments {
                    if let crate::ast::FStringSegment::Interpolation { expr, .. } = segment {
                        let _expr_ty = self.infer_expr(expr)?;
                        // 所有类型都支持转换为 String（通过 format()）
                    }
                }
                Ok(MonoType::make_string())
            }

            // 错误恢复占位符：返回新类型变量，不会导致 panic
            crate::ast::Expr::Error(span) => Err(ErrorCodeDefinition::invalid_syntax("缺失表达式")
                .at(*span)
                .build()),

            // 借用表达式：&expr 或 &mut expr
            // TODO: 详细类型检查将在后续任务中实现
            crate::ast::Expr::Borrow {
                mutable,
                expr: inner,
                span,
            } => {
                let inner_ty = self.infer_expr(inner)?;
                // 6.9.4 P7：`&mut name` 把名字借出去做可变访问 ⇒ 该名的常量等式事实不再
                // 成立（保守方向：kill 多了只需重新 assert，不会用旧证明保证新值）。
                // 只有直接写形态（Var）进 kill set；索引/字段/别名的写面不在本批。
                if *mutable {
                    if let crate::ast::Expr::Var(name, _) = inner.as_ref() {
                        if let Some(gamma) = self.gamma.as_deref_mut() {
                            gamma.kill(name);
                        }
                    }
                }
                // 6.9.5-B.1c / 5A：witness-bearing 记录整体不可变——`&mut` 拒绝。
                // witness 记录的证据依赖「构造后字段不变」；可变借出即可写回。
                if *mutable && self.is_witness_bearing_type(&inner_ty) {
                    return Err(ErrorCodeDefinition::witness_record_immutable(&format!(
                        "{}",
                        inner_ty
                    ))
                    .at(*span)
                    .build());
                }
                Ok(MonoType::Ref {
                    mutable: *mutable,
                    inner: Box::new(inner_ty),
                })
            }

            // spawn for 数据并行循环（RFC-024 §2.4）
            crate::ast::Expr::SpawnFor {
                var,
                var_mut,
                iterable,
                body,
                span,
                ..
            } => {
                // 1. 检查 iterable 类型，推导元素类型
                let iter_ty = self.infer_expr(iterable)?;

                let element_type = self.iteration_element_type(&iter_ty);

                let boundary_probe = self.begin_task_boundary_probe();
                // 2. 进入循环作用域，注册迭代变量
                // #311：spawn for 体是逐元素闭包执行，不是可 break/continue 的循环上下文
                self.scope.enter_block();
                let body_ty = self
                    .try_add_var(var.clone(), PolyType::mono(element_type), *span, *var_mut)
                    .and_then(|_| self.infer_block(body, true, None));
                let captures = boundary_probe.finish(&mut *self.scope, self.solver);
                self.record_task_boundary_captures(captures);

                self.promote_loop_vars_to_parent_scope();

                let result = match body_ty {
                    Ok(ty) => {
                        // spawn for 返回 List(T)，T 是循环体返回类型
                        if matches!(ty, MonoType::Void) {
                            Ok(MonoType::make_list(MonoType::Void))
                        } else {
                            Ok(MonoType::make_list(ty))
                        }
                    }
                    Err(e) => Err(e),
                };
                if let Ok(result_ty) = &result {
                    self.record_task_boundary_result("spawn for result", result_ty, *span);
                }
                result
            }
        }
    }
    fn infer_var_expr(
        &mut self,
        name: &str,
        span: &crate::util::span::Span,
    ) -> Result<MonoType> {
        // 语义引用登记（#433/LSP 语义索引）：get_var_info 一次拿全类型与定义位置，
        // resolves_to 与定义侧 BindingEvent 同源（同走 VarInfo.definition_span）
        let resolved = self
            .scope
            .get_var_info(name)
            .map(|info| (info.poly.clone(), info.definition_span));
        if let Some((poly, def_span)) = resolved {
            // RFC-010 元类型层级：泛型类型构造器名在**值位置**表示构造器
            // 本身（Type1 值），其类型是类型级函数 (T: Type, ...) -> Type，
            // 而不是它构造出的记录类型。kind_of(Box) 把构造器当高阶参数
            // 传递时，实参 Box 必须匹配形参 (T: Type) -> Type。
            // 只改写「类型名自身的记录镜像」；同名真值变量优先。
            let ctor_value = self
                .type_ctor_value_type(name)
                .filter(|_| Self::is_self_type_mirror(name, &poly.body));
            self.scope.record_reference(name, *span, def_span);
            // #321 W1003：命中监视集的导入名记为已使用
            self.note_import_use(name);
            // 关键：直接使用 scope 中存储的类型！
            // 因为 assign_var 已经将更新后的类型写入了 scope
            // 不需要再通过 solver 解析（solver 不知道 scope 的更新）
            Ok(ctor_value.unwrap_or(poly.body))
        } else if self.sum_variants(&self.nominal_for(name)).is_some() {
            // RFC-010: 和类型名在表达式位置 — Type 宇宙的值
            // （`Result(Int, String)` 的内层 Var；构造分派在 Call 臂）
            Ok(crate::frontend::core::types::MonoType::MetaType {
                universe_level: crate::frontend::core::types::mono::UniverseLevel::type0(),
                type_params: Vec::new(),
            })
        } else if is_builtin_type_name(name) {
            // 内置类型名在表达式位置 — 当作 Type 宇宙的值
            Ok(crate::frontend::core::types::MonoType::MetaType {
                universe_level: crate::frontend::core::types::mono::UniverseLevel::type0(),
                type_params: Vec::new(),
            })
        } else if let Some(units) = self
            .ambiguous_std_short_names
            .as_ref()
            .and_then(|table| table.get(name))
        {
            // 裸名歧义的标准库短名（issue #577，用户裁决乙案）：该短名被
            // ≥2 个 Std 单元同时导出，短名注册已在生产端跳过（没有权威
            // 赢家就不该有静默赢家），走到这里的裸名必然未被本地定义、
            // 未被 use 项导入、未限定——check 面直接拒绝，不再放行到
            // lower 侧臂④按 HashMap 迭代序随机派发（静默错值 / E6007）。
            // 构造单源：与 StatementChecker::check_expr 的同名分支共用
            // ambiguous_std_export_diag（禁令三：同一行为不得两臂各写一份）。
            Err(super::super::statements::ambiguous_std_export_diag(
                name, units, *span,
            ))
        } else {
            Err(ErrorCodeDefinition::unknown_variable(name)
                .at(*span)
                .build())
        }
    }

    fn infer_in_expr(
        &mut self,
        elem: &crate::ast::Expr,
        container: &crate::ast::Expr,
        span: &crate::util::span::Span,
    ) -> Result<MonoType> {
        let elem_ty = self.infer_expr(elem)?;
        let container_ty = self.infer_expr(container)?;
        // #300 A 项：真校验替代三臂同返 Bool 的摆设 match。
        // 元素-容器兼容性："a" in [1,2,3]（String 探 Int 列表）编译期拒绝。
        // Range 字面量（1..10）类型是 Generic{"Range"}，区间检查合法
        // #300 决策4：Set 除名——无运行时表示（HeapValue/std.set 均不存在），
        // 待真实需求出现时照 Dict 模式补全
        let member_ty: Option<MonoType> = match &container_ty {
            MonoType::Generic { name, .. } => match name.as_str() {
                "List" | "Vec" | "Array" | "Dict" => Self::container_key_type(&container_ty),
                // ponytail: Tuple 异构成员，精确检查需逐成员回退试探，
                // 真实误报面极小，需要时再加
                "Tuple" => return Ok(MonoType::Bool),
                "Range" => Some(MonoType::Int(64)),
                "String" => Some(MonoType::make_string()),
                // 其他泛型（Struct 实例化等）不是容器
                _ => None,
            },
            // 未解析类型变量：推迟到后续绑定，不拦
            MonoType::TypeVar(_) => return Ok(MonoType::Bool),
            _ => None,
        };
        match member_ty {
            Some(member) => {
                if let Err(failure) = decide(
                    self.solver,
                    &elem_ty,
                    &member,
                    Some(*span),
                    self.type_defs,
                    self.dep_env,
                ) {
                    return Err(failure.or_site({
                        let names = crate::frontend::core::types::mono::render_type_names(&[
                            &member, &elem_ty,
                        ]);
                        ErrorCodeDefinition::type_mismatch(&names[0], &names[1])
                            .at(*span)
                            .build()
                    }));
                }
                Ok(MonoType::Bool)
            }
            None => Err(ErrorCodeDefinition::type_mismatch(
                "List/Array/Dict/Tuple/String/Range",
                &format!("{}", container_ty),
            )
            .at(*span)
            .build()),
        }
    }

    fn infer_index_expr(
        &mut self,
        container: &crate::ast::Expr,
        index: &crate::ast::Expr,
        idx_span: &crate::util::span::Span,
    ) -> Result<MonoType> {
        let container_ty = self.infer_expr(container)?;
        // 剥掉 Ref 层：`&Vec(T)` 上下标读取合法（RFC-009 §2.8 读透明，
        // 与 `r.n` 字段读同款）。此前未剥离，带借用的形参里
        // `list[i]` 报「不可索引」。
        let mut container_ty = container_ty;
        while let MonoType::Ref { inner, .. } = container_ty {
            container_ty = *inner;
        }
        let container_ty = self.solver.resolve_type(&container_ty);
        // δ 展开（#623）：别名与本体同义——`IntList: Type = List(Int)` 的值
        // 必须能像 `List(Int)` 一样下标，否则「能赋值、不能索引」。只作用于
        // 分发，诊断仍用用户写的名字。
        let container_ty = self.expand_alias_chain(container_ty);
        // 元素面单点（List / Vec / Array / Set 首参、Dict 值参）——与键面分开：
        // `k in d` 判键、`d[k]` 取值，两张脸不能合并。
        if let Some(elem) = Self::container_element_type(&container_ty) {
            return Ok(elem);
        }
        match container_ty {
            MonoType::Generic { name, args } if name == "Tuple" => {
                if let crate::ast::Expr::Lit(
                    crate::frontend::core::lexer::tokens::Literal::Int(i),
                    _,
                ) = index
                {
                    if *i >= 0 && (*i as usize) < args.len() {
                        Ok(args[*i as usize].clone())
                    } else {
                        Err(ErrorCodeDefinition::index_out_of_bounds(args.len(), *i as i64).build())
                    }
                } else {
                    Ok(self.solver.new_var())
                }
            }
            // #385 定案 D3：String 下标放开——标量值（码点）下标，
            // 产出单字符 String（定案 C：单字符只用 String 表示，
            // 与 chars()/substring 同域）；越界/负索引由运行时
            // StringGetChar 报 E6003（索引失败契约）。此前 String
            // 落入下方 Index 接口查询臂被整体静态拒绝。
            MonoType::Generic { name, .. } if name == "String" => {
                self.infer_expr(index)?;
                Ok(MonoType::make_string())
            }
            MonoType::Fn { .. } => {
                // RFC-004 多位置绑定语法 f[0] / f[1,2]：索引结果由语句层
                // 方法绑定机制消费，此处类型不收敛（既有宽松语义，非兜底洞）
                Ok(self.solver.new_var())
            }
            // RFC-011b：登记表查询——实现 Index 接口的用户容器。
            // 命中用户实例化时记录 OperatorDispatch（ir_gen 派发
            // `Call "Type.index"`），native 容器不受影响（走上面快路径）。
            other => {
                use crate::frontend::core::sema::operator_interfaces as ops;
                let key_ty = self.infer_expr(index)?;
                let key_ty = self.solver.resolve_type(&key_ty);
                let (entry, remaining) = match ops::query_operator_template(
                    self.interface_impl_registry,
                    self.generic_type_defs,
                    self.solver,
                    ops::INDEX_INTERFACE,
                    &[other.clone(), key_ty],
                ) {
                    Some(hit) => hit,
                    None => {
                        return Err(ErrorCodeDefinition::type_mismatch(
                            "List/Array/Dict/Tuple/String（可索引）或实现 Index 接口",
                            &format!("{other}"),
                        )
                        .at(container.span())
                        .build())
                    }
                };
                let Some(value_ty) = remaining.first() else {
                    return Err(ErrorCodeDefinition::type_mismatch(
                        "Index 接口需要三实参 (Self, Key, Value)",
                        &format!("{}", other),
                    )
                    .at(container.span())
                    .build());
                };
                if !entry.native {
                    let type_name = entry.impl_type.clone();
                    let method = entry
                        .methods
                        .first()
                        .cloned()
                        .unwrap_or_else(|| "index".to_string());
                    let dispatch_name = super::operator_dispatch_name(
                        self.scope,
                        self.import_face,
                        container,
                        &type_name,
                        &method,
                    );
                    self.operator_dispatches.push(ops::OperatorDispatch {
                        span: *idx_span,
                        type_name,
                        method,
                        dispatch_name,
                        negate: false,
                        result_type: Some(value_ty.clone()),
                    });
                }
                Ok(value_ty.clone())
            }
        }
    }

    pub(super) fn infer_field_access_expr(
        &mut self,
        obj: &crate::ast::Expr,
        field: &str,
        span: &crate::util::span::Span,
        allow_builtin_len_method: bool,
    ) -> Result<MonoType> {
        // 方法绑定键状态位（`last_method_binding_key`）：本臂是它唯一的
        // 写入点——进体先清空，命中方法绑定的每个返回点写入。消费在
        // 调用边界：`infer_call_expr` 在 `infer_expr(func)` 之后立即快照
        // （take）并经参数传入本次调用的证据判定（E1113 方法面，
        // issue #538）；实参推断对状态位的覆盖不参与判定，非
        // FieldAccess 被调方在调用边界丢弃并清残留。
        self.last_method_binding_key = None;
        self.last_builtin_len_kind = None;
        let obj_ty = self.infer_expr(obj)?;
        let obj_ty = self.solver.resolve_type(&obj_ty);

        // 解包所有 Ref 层，用于字段/方法查找
        // 例如 &Point -> Point, &&Point -> Point
        let mut resolved = obj_ty.clone();
        while let MonoType::Ref { inner, .. } = resolved {
            resolved = *inner;
        }
        // δ 展开（#623）：别名逐跳展开到本体，字段/方法查找与本体同一口径。
        // 展开前的 `obj_ty` 仍是诊断用语（用户看到的还是自己写的别名名）。
        let resolved = self.expand_alias_chain(self.solver.resolve_type(&resolved));

        let namespace_path = extract_namespace_path(obj);

        // RFC-010: 和类型的字段访问拒绝——变体名升格（全有或全无），
        // 运行时 tagged union 不携带字段表；构造用 `类型.变体(...)`（在
        // Call 臂拦截），取回载荷用 match 变体解构（RFC-039）。
        // 方法调用（`r.is_failure()`，Try 接口方法）除外：先查方法绑定表
        // （含跨模块导入的 yx std 方法），命中即按方法返回，不落字段拒绝。
        if let MonoType::Generic { name: sum_name, .. } = &resolved {
            if let Some(sum_variants) = self.sum_variants(sum_name).cloned() {
                if sum_variants.iter().any(|v| v.name == *field) {
                    return Err(
                        ErrorCodeDefinition::variant_used_as_field(sum_name.bare(), field).build(),
                    );
                }
                // 方法身份由导入面解析（D-5）：拼字符串不再产生身份，无身份即不查表
                if let Some(key) = self.receiver_method_key(obj, sum_name, field) {
                    if let Some(method_ty) = self.method_bindings.get(&key) {
                        self.last_method_binding_key = Some(key);
                        return Ok(method_ty.clone());
                    }
                }
                return Err(ErrorCodeDefinition::field_not_found(field, sum_name.bare()).build());
            }
        }

        // 泛型类型实例展开：`Box(T)` 是 `Generic{name:"Box", args:[T]}`，
        // 字段定义存在 generic_type_defs 里而非 struct 表。若目标名命中
        // 泛型类型定义，先实例化成 Struct 再做字段/方法查找——
        // 非泛型结构体（Point）走原有 Struct 路径不受影响。
        let resolved = match &resolved {
            MonoType::Generic { name, args } if self.generic_type_defs.contains_key(name) => {
                match crate::frontend::core::sema::TypeEnvironment::instantiate_generic_type(
                    &self.generic_type_defs[name],
                    args,
                ) {
                    Ok(inst) => {
                        // 3.4.1：不可求值 const 约束事实上达（W1063 汇聚链）
                        self.unevaluable_const_constraints.extend(
                            inst.unevaluable_constraints
                                .iter()
                                .map(|c| (*span, c.clone())),
                        );
                        self.solver.resolve_type(&inst.ty)
                    }
                    Err(_) => resolved,
                }
            }
            _ => resolved,
        };
        if let Some(ns_path) = namespace_path {
            let full_path = format!("{}.{}", ns_path, field);
            if let Some(sig) = self.native_signatures.get(&full_path).cloned() {
                return Ok(sig);
            }
            if self
                .native_signatures
                .keys()
                .any(|k| k.starts_with(&full_path))
            {
                let fn_ty = MonoType::Fn {
                    params: vec![self.solver.new_var()],
                    return_type: Box::new(MonoType::Void),
                };
                return Ok(fn_ty);
            }
        }

        // 底部类型 vacuous（issue #469 处 3）：毒化登记（`Never` 占位）的
        // 变量上取字段不施加约束——与 infer_binary 的 Never 短路同款，
        // 防止 E1001 消了、E1053「non-struct type 'never'」又冒出来
        // （实测 generic_ctor_type_mismatch_err 语料的 `a.value`）。
        // 字段类型无信息可依，取 fresh 推迟。
        if matches!(resolved, MonoType::Never) {
            return Ok(self.solver.new_var());
        }

        match resolved {
            // 元组下标：`t.0` / `t.1`。解析期已把数字下标转成十进制字段名，
            // 这里按下标取元素类型。此前只支持 `t[0]` 形态（见索引表达式臂）。
            MonoType::Generic { ref name, ref args } if name == "Tuple" => {
                match field.parse::<usize>() {
                    Ok(i) if i < args.len() => Ok(args[i].clone()),
                    _ => Err(ErrorCodeDefinition::index_out_of_bounds(
                        args.len(),
                        field.parse::<i64>().unwrap_or(-1),
                    )
                    .build()),
                }
            }
            // RFC-011 容器命名分层：容器与字符串成员面单点（见 container_member_type）。
            // `Array(T, N)` 的 N 编译期已知但统一走同一读取路径，避免两套语义；
            // `.len()` 仅在调用形态（`allow_builtin_len_method == true`）放行，
            // 防止 `f = xs.len` 当作一等函数值逃逸到 IR 报 E3005。
            MonoType::Generic { .. }
                if Self::container_member_type(&resolved, field).is_some_and(|ty| {
                    allow_builtin_len_method || !matches!(ty, MonoType::Fn { .. })
                }) =>
            {
                let member_ty =
                    Self::container_member_type(&resolved, field).expect("guard 已判定");
                if matches!(member_ty, MonoType::Fn { .. }) && field == "len" {
                    let kind = if resolved.is_string() {
                        crate::frontend::core::sema::types::BuiltinLenKind::String
                    } else {
                        crate::frontend::core::sema::types::BuiltinLenKind::Container
                    };
                    self.last_builtin_len_kind = Some(kind);
                }
                Ok(member_ty)
            }
            // #302：Range 具名字段（start/end/step）
            MonoType::Generic { ref name, .. } if name == "Range" => {
                if matches!(field, "start" | "end" | "step") {
                    Ok(MonoType::Int(64))
                } else {
                    // 回退方法查找（std.range 协议面）
                    // 方法身份由导入面解析（D-5）：拼字符串不再产生身份
                    if let Some(key) = self.receiver_method_key(obj, name, field) {
                        if let Some(method_ty) = self.method_bindings.get(&key) {
                            self.last_method_binding_key = Some(key);
                            return Ok(method_ty.clone());
                        }
                    }
                    Err(ErrorCodeDefinition::field_not_found(field, "Range").build())
                }
            }
            MonoType::Struct(struct_type) => {
                for field_info in struct_type.instantiated_fields() {
                    if field_info.name == field {
                        // 6.9.5-B.1b：witness 字段无运行期数据槽，值级读取
                        // 一律拒绝（E1114）；类型级投影留 B.3。
                        if field_info.is_witness() {
                            return Err(ErrorCodeDefinition::witness_field_not_readable(
                                struct_type.identity.bare(),
                                field,
                            )
                            .at(*span)
                            .build());
                        }
                        return Ok(field_info.ty.clone());
                    }
                }
                // Field not found in struct — try method lookup
                // 方法身份由导入面解析（D-5）：拼字符串不再产生身份，无身份即不查表
                if let Some(key) = self.receiver_method_key(obj, &struct_type.identity, field) {
                    if let Some(method_ty) = self.method_bindings.get(&key) {
                        self.last_method_binding_key = Some(key);
                        return Ok(method_ty.clone());
                    }
                }
                // #396/#289：模块别名上取成员失败——模块不是 struct，
                // 报 E1043（模块语义 + 可用导出清单），不得借道 E1042。
                if self
                    .module_aliases
                    .is_some_and(|aliases| aliases.contains(struct_type.identity.bare()))
                {
                    let available = struct_type
                        .instantiated_fields()
                        .iter()
                        .map(|f| f.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    return Err(ErrorCodeDefinition::module_has_no_export(
                        struct_type.identity.bare(),
                        field,
                        &available,
                    )
                    .build());
                }
                Err(
                    ErrorCodeDefinition::field_not_found(field, struct_type.identity.bare())
                        .build(),
                )
            }
            MonoType::TypeRef(ref type_name) => {
                // Try to resolve TypeRef → Struct via type_defs for field lookup
                // 定义体直接读（S5）：字段名/量词由 `instantiated_fields()` 现算，
                // 不再把定义体送进字段重写入口。
                if let Some(MonoType::Struct(struct_type)) =
                    self.type_def(type_name).map(|p| &p.body)
                {
                    for field_info in struct_type.instantiated_fields() {
                        if field_info.name == field {
                            // 6.9.5-B.1b：注解类型通常是 TypeRef，经
                            // type_defs 解析后才看得到字段量词；witness
                            // 字段同样在值级拒绝。
                            if field_info.is_witness() {
                                return Err(ErrorCodeDefinition::witness_field_not_readable(
                                    struct_type.identity.bare(),
                                    field,
                                )
                                .at(*span)
                                .build());
                            }
                            return Ok(field_info.ty.clone());
                        }
                    }
                    // Field not found in resolved struct — try method lookup
                    // 方法身份由导入面解析（D-5）：拼字符串不再产生身份，无身份即不查表
                    if let Some(key) = self.receiver_method_key(obj, &struct_type.identity, field) {
                        if let Some(method_ty) = self.method_bindings.get(&key) {
                            self.last_method_binding_key = Some(key);
                            return Ok(method_ty.clone());
                        }
                    }
                    return Err(ErrorCodeDefinition::field_not_found(
                        field,
                        struct_type.identity.bare(),
                    )
                    .build());
                }
                // Try method lookup on TypeRef (generic type or forward reference)
                // 方法身份由导入面解析（D-5）：拼字符串不再产生身份，无身份即不查表
                if let Some(key) = self.receiver_method_key(obj, type_name, field) {
                    if let Some(method_ty) = self.method_bindings.get(&key) {
                        self.last_method_binding_key = Some(key);
                        return Ok(method_ty.clone());
                    }
                }
                Err(ErrorCodeDefinition::field_access_on_non_struct(&format!("{}", obj_ty)).build())
            }
            _ => {
                Err(ErrorCodeDefinition::field_access_on_non_struct(&format!("{}", obj_ty)).build())
            }
        }
    }

    fn infer_return_expr(
        &mut self,
        expr: &Option<Box<crate::ast::Expr>>,
        span: &crate::util::span::Span,
    ) -> Result<MonoType> {
        // RFC-010a 规则② 边界条件：模块初始化层（Script 顶层）没有函数
        // 边界可退——编译期拒绝（E1109），不再运行期静默终止初始化、
        // 跳过后续顶层语句
        if self.fn_depth == 0 {
            return Err(ErrorCodeDefinition::return_outside_function()
                .at(*span)
                .build());
        }
        if let Some(e) = expr {
            let ret_ty = self.infer_expr(e)?;
            // If we know the expected return type, check that the return
            // expression type matches it via unification.
            let expected = self.expected_return_type.clone();
            if let Some(ref expected) = expected {
                // 诊断口径与语句形态的 return 收一叉：
                // `return X` 有两个 AST 形状——箭头糖 `=> X` 成 StmtKind::Return
                //（parser/pratt/led.rs），显式 `return X` 成 StmtKind::Expr(Expr::Return)
                //（parser/statements/control_flow.rs）。两者是**同一语义**，却各走
                // 一个检查函数：语句形态报 E1012（指向注解，check_return_value_type），
                // 表达式形态此前报 E1002（指向载荷）。实测同一 `f: () -> Int = ...`
                // 的 `{ "hello" }` / `{ return "hello" }` 两格：一个 E1012、一个
                // E1002。此处改用 E1012 并把位置指向**注解**（#353 口径：真正该改的是
                // 声明，不是体里那个可能完全正确的值）。
                let at = self.return_annotation_span.unwrap_or(*span);
                // 返回位若含**未绑定的类型参数**（`List(TypeRef "A")`，A 是所在
                // 泛型的参数），先按名把该参数绑定到实际返回类型，再做常规 unify。
                // 否则 `unify(List(Int), List(TypeRef "A"))` 因「TypeRef 与具体类型
                // 无统一规则」而报错——而这里 A := Int 是合法的。
                let bound_expected = Self::bind_type_params_from(expected, &ret_ty);
                if bound_expected != *expected {
                    decide(
                        self.solver,
                        &ret_ty,
                        &bound_expected,
                        Some(at),
                        self.type_defs,
                        self.dep_env,
                    )
                    .map_err(|failure| {
                        failure.or_site({
                            let names = crate::frontend::core::types::mono::render_type_names(&[
                                &bound_expected,
                                &ret_ty,
                            ]);
                            ErrorCodeDefinition::return_type_mismatch(&names[0], &names[1])
                                .at(at)
                                .build()
                        })
                    })?;
                } else {
                    decide(
                        self.solver,
                        &ret_ty,
                        expected,
                        Some(at),
                        self.type_defs,
                        self.dep_env,
                    )
                    .map_err(|failure| {
                        failure.or_site({
                            let names = crate::frontend::core::types::mono::render_type_names(&[
                                expected, &ret_ty,
                            ]);
                            ErrorCodeDefinition::return_type_mismatch(&names[0], &names[1])
                                .at(at)
                                .build()
                        })
                    })?;
                }
                // RFC-011a §6: 具体值返回进存在类型返回位 → 检查实现并记录包装点
                self.collect_existential_coercions(e, expected)?;
            }
            Ok(ret_ty)
        } else {
            Ok(MonoType::Void)
        }
    }

    fn infer_list_comp_expr(
        &mut self,
        element: &crate::ast::Expr,
        generators: &[crate::ast::ListCompGenerator],
    ) -> Result<MonoType> {
        self.scope.enter_block();

        for gen in generators {
            let iter_ty = self.infer_expr(&gen.iterable)?;
            // 循环变量类型从可迭代对象取（此前硬编码 Char，靠
            // 算术 fresh-var 兜底蒙混；硬化后按 check_for_stmt 同款分发）
            let loop_var_ty = match &iter_ty {
                m if m.is_list() || m.is_vec() || m.is_array() => {
                    m.generic_args().unwrap()[0].clone()
                }
                m if m.is_string() => MonoType::Char,
                m if m.is_dict() => {
                    let args = m.generic_args().unwrap();
                    MonoType::make_tuple(vec![args[0].clone(), args[1].clone()])
                }
                _ => self.solver.resolve_type(&iter_ty),
            };

            self.scope.add_var(
                gen.var.clone(),
                PolyType::mono(loop_var_ty),
                false,
                gen.span,
            );

            if let Some(cond) = &gen.condition {
                let cond_ty = self.infer_expr(cond)?;
                if cond_ty != MonoType::Bool {
                    return Err(ErrorCodeDefinition::condition_type_mismatch(&format!(
                        "{}",
                        cond_ty
                    ))
                    .build());
                }
            }
        }

        let elem_ty = self.infer_expr(element)?;

        self.scope.exit_block();

        Ok(MonoType::make_list(elem_ty))
    }
}
