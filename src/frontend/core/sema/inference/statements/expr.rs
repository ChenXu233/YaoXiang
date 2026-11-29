//! 表达式分派族（WBS S13.6）：`check_expr` 的各级表达式走查与二元算术判据面。
//!
//! 与 `super`（`statements/mod.rs`）的分界：本文件只放表达式分派；语句分派在
//! `stmt.rs`，函数定义链在 `fn_def.rs`。S15「BinOp 算术判据合流」的落点就是本文件
//! 与 `expressions/operators.rs` 的同判据两份实现。

use super::{ambiguous_std_export_diag, StatementChecker};
use crate::ast::Expr;
use crate::frontend::core::types::MonoType;
use crate::util::diagnostic::{Diagnostic, ErrorCodeDefinition};

impl StatementChecker {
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
                // `super::super::expressions::never_short_circuit`（issue #509 残留④，
                // 与 infer_binary 同源）。结果取另一侧的具体形态；两侧都是
                // Never 时无信息可依，由调用方发 fresh var 推迟。
                if let Some(verdict) =
                    super::super::expressions::never_short_circuit(&left_ty, &right_ty)
                {
                    return Ok(match verdict {
                        super::super::expressions::NeverShortCircuit::Both => self.solver.new_var(),
                        super::super::expressions::NeverShortCircuit::TakeRight => right_ty,
                        super::super::expressions::NeverShortCircuit::TakeLeft => left_ty,
                    });
                }

                match op {
                    BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => {
                        // RFC-009 读透明：借用值参与算术按 inner 类型判定（读穿透）
                        let l = super::super::expressions::read_view(&left_ty);
                        let r = super::super::expressions::read_view(&right_ty);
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
                                                super::super::expressions::operator_dispatch_name(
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
                                    super::super::expressions::E1002_ARITH_EXPECTED,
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
                            super::super::ExpressionInferrer::with_native_signatures_and_result_err(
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
                let mut inferrer = super::super::ExpressionInferrer::with_full_context(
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
