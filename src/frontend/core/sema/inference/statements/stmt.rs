//! 语句分派族：`check_stmt` 的 `StmtKind` 全臂分派、变量 / `for` /
//! `if` 语句与块走查、Γ 守卫族、分支尾类型收集。
//!
//! 与 `super`（`statements/mod.rs`）的分界：本文件只放「逐语句走查 + Γ 守卫」；
//! 函数定义链在 `fn_def.rs`，表达式分派在 `expr.rs`，精化纯函数在 `refine.rs`。

use super::{contains_unresolved_param, refine_binding_annotation, StatementChecker};
use crate::ast::{Block, Expr, Param, Stmt};
use crate::frontend::core::sema::judgement::decide;
use crate::frontend::core::types::{MonoType, PolyType};
use crate::util::diagnostic::{Diagnostic, ErrorCodeDefinition};
use std::collections::HashMap;

impl StatementChecker {
    /// 检查语句
    pub fn check_stmt(
        &mut self,
        stmt: &Stmt,
    ) -> Result<(), Box<Diagnostic>> {
        // #324：挂当前节点 span，walk 内诊断构造自动获得位置
        let _current_span = crate::util::diagnostic::push_current_span(stmt.span);
        // 账本键：当前语句的 span（嵌套语句递归时逐层覆盖，#256）
        // 语句体里的嵌套 check_stmt（if/while/for 体、块等）会改写账本键：
        // 返回时恢复外层语句的键，否则本语句后续 add_var/update_var 会把
        // 类型账本写到内层语句的键上，所有权层按声明语句键查不到类型事实。
        let previous_stmt_key = self.scope.current_stmt_key();
        self.scope.set_current_stmt(stmt.span);
        let result = (|| match &stmt.kind {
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
                        Expr::Var(tn, _) if self.type_defs.contains_written(tn.as_str())
                    );
                    if !recv_is_type {
                        // 6.9.5-B.1c / 5A：witness-bearing 记录整体不可变——字段赋值
                        // 拒绝。接收者可嵌套，沿链推断并定位根绑定做同一判定。
                        if !matches!(recv.as_ref(), Expr::Var(..)) {
                            let _ = self.check_expr(recv);
                        }
                        if let Some(root) =
                            crate::frontend::core::sema::inference::scope::ScopeManager::receiver_root_name(recv)
                        {
                            if let Some(info) = self.scope.get_var_info(root) {
                                let def_span = info.definition_span;
                                self.scope.record_write_reference(root, *stmt_span, def_span);
                            }
                            if let Some(poly) = self.get_var(root) {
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
                    self.scope.record_receiver_chain_write(base, *stmt_span);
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
                    .is_some_and(|tn| self.type_defs.contains_written(tn.as_str()))
                    // RFC-010 类型定义绑定（`Db = unsafe { Db: Type = {...}; Db }`）
                    // 也是元绑定：编译期构造类型，不引入运行时变量。
                    || Expr::is_type_def_binding(value.as_deref());
                // 绑定名的声明 span（#433/LSP 语义索引）：定义事件与引用 resolves_to 的落点。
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
                    self.scope.mark_function_declaration(&name);
                    let result = self.check_fn_stmt(
                        &name,
                        type_annotation.as_ref(),
                        &value_params,
                        &[],
                        value.as_deref(),
                        *stmt_span,
                        def_span,
                    );
                    self.scope.mark_function_declaration(&name);
                    self.scope.set_function_target(&name, None);
                    return result;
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
                // 只有带函数类型标注的 `name: Fn = lambda` 才是函数声明；
                // 无标注的 `name = lambda` 是持有闭包的值绑定，供任务边界捕获。
                let is_function_declaration = type_annotation
                    .as_ref()
                    .is_some_and(|t| matches!(t, crate::ast::Type::Fn { .. }));
                if is_function_declaration {
                    self.scope.mark_function_declaration(&name);
                }
                let result = self.check_fn_stmt(
                    &name,
                    type_annotation.as_ref(),
                    &params,
                    &body_stmts,
                    None,
                    *stmt_span,
                    def_span,
                );
                if is_function_declaration {
                    self.scope.mark_function_declaration(&name);
                }
                self.scope.set_function_target(&name, None);
                let return_function_target = value.as_deref().and_then(|expr| {
                    super::super::function_alias::resolve_return_function_target(
                        expr,
                        &self.scope,
                        &self.generic_fn_type_bounds,
                        Some(&self.module_namespaces),
                    )
                });
                self.scope
                    .set_return_function_target(&name, return_function_target);
                let return_target_dependencies = value
                    .as_deref()
                    .map(|expr| {
                        super::super::function_alias::collect_return_target_dependencies(
                            expr,
                            &self.scope,
                        )
                    })
                    .unwrap_or_default();
                self.scope
                    .set_return_target_dependencies(&name, return_target_dependencies);
                result
            }
            crate::ast::StmtKind::For {
                var,
                var_mut,
                iterable,
                body,
                ..
            } => {
                let checkpoint = self.scope.function_target_checkpoint();
                let result = self.check_for_stmt(var, *var_mut, iterable, body, stmt.span);
                self.scope.invalidate_tentative_function_targets(checkpoint);
                result
            }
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
                self.inferred_return_types.push(found.clone());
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
                self.inferred_return_types.push(MonoType::Void);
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
        })();
        self.scope.set_current_stmt_key(previous_stmt_key);
        result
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
                    return Err(Box::new({
                        let names = crate::frontend::core::types::mono::render_type_names(&[
                            &ann_ty, &init_ty,
                        ]);
                        ErrorCodeDefinition::type_mismatch(&names[0], &names[1])
                            .at(stmt_span)
                            .build()
                    }));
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
                        s_ann.identity == *name
                            && args.iter().all(|t| {
                                let rt = self.solver.resolve_type(t);
                                !contains_unresolved_param(&rt)
                                    || super::super::expressions::is_ctor_reference(
                                        &rt,
                                        &self.generic_type_defs,
                                    )
                            })
                    }
                    _ => false,
                };
                let resolved_init = if init_is_concrete_app_of_ann_record {
                    let fully_resolved = self.solver.resolve_type(&resolved_init);
                    super::super::expressions::expand_ctor_applications(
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
                    // 元素按**元素槽**定型：容器注解里的字面量实参是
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
                                    if self.generic_type_defs.contains_key(iface) {
                                        return Err(Box::new({
                                            let names = crate::frontend::core::types::mono::render_nominal_names(&[&s.identity, iface]);
                                            ErrorCodeDefinition::type_does_not_implement_interface(
                                                &names[0], &names[1],
                                            )
                                            .at(stmt_span)
                                            .build()
                                        }));
                                    }
                                }
                                return Err(Box::new(failure.or_site({
                                    let names =
                                        crate::frontend::core::types::mono::render_type_names(&[
                                            elem_ann, &elem_ty,
                                        ]);
                                    ErrorCodeDefinition::type_mismatch(&names[0], &names[1])
                                        .at(stmt_span)
                                        .build()
                                })));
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
                                return Err(Box::new({
                                    let names =
                                        crate::frontend::core::types::mono::render_type_names(&[
                                            &ann_ty, elem_ann,
                                        ]);
                                    ErrorCodeDefinition::type_mismatch(
                                        &names[0],
                                        &format!("{}({}, {})", container, names[1], elems.len()),
                                    )
                                    .at(stmt_span)
                                    .build()
                                }));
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
                                (MonoType::Struct(s), MonoType::TypeRef(iface)) if s.interfaces().contains(iface)
                            );
                            // 泛型类型构造：当 init 是泛型结构体（含 TypeRef 字段）且
                            // annotation 是实例化后的结构体时，跳过 unify 直接使用 annotation 类型
                            // #286: 仅限字段仍含未解析泛型参数（TypeRef/TypeVar）的悬空实例；
                            // 实参已确定具体类型而 unify 失败 = 真不匹配，不得豁免。
                            let is_generic_constructor = match (&resolved_init, &resolved_ann) {
                                (MonoType::Struct(s_init), MonoType::Struct(s_ann)) => {
                                    s_init.identity == s_ann.identity
                                        && self.generic_type_defs.contains_key(&s_init.identity)
                                        && s_init
                                            .instantiated_fields()
                                            .iter()
                                            .any(|field| contains_unresolved_param(&field.ty))
                                }
                                _ => false,
                            };
                            if !is_structural_subtype && !is_generic_constructor {
                                // 站点报文只覆盖「真不等」；「算不出来」原样上抛（E4023）。
                                let site = || {
                                    let names =
                                        crate::frontend::core::types::mono::render_type_names(&[
                                            &ann_ty, &init_ty,
                                        ]);
                                    ErrorCodeDefinition::type_mismatch(&names[0], &names[1])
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
                    let (mut coercions, errors) =
                        super::super::existential::collect_existential_coercions(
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

        let function_target = initializer.and_then(|expr| {
            super::super::function_alias::resolve_function_target(
                expr,
                &self.scope,
                &self.generic_fn_type_bounds,
                Some(&self.module_namespaces),
            )
        });
        let return_function_target = initializer.and_then(|expr| {
            super::super::function_alias::resolve_return_function_target(
                expr,
                &self.scope,
                &self.generic_fn_type_bounds,
                Some(&self.module_namespaces),
            )
        });
        let return_target_dependencies = initializer
            .map(|expr| {
                super::super::function_alias::collect_return_target_dependencies(expr, &self.scope)
            })
            .unwrap_or_default();
        let element_function_targets = initializer
            .map(|expr| {
                super::super::function_alias::collect_element_function_targets(
                    expr,
                    &self.scope,
                    &self.generic_fn_type_bounds,
                    Some(&self.module_namespaces),
                )
            })
            .unwrap_or_default();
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
                if let Some(info) = self.scope.get_var_info(name) {
                    self.scope
                        .record_write_reference(name, stmt_span, info.definition_span);
                }
                // 仅全局（std/模块导出）撞名时不强制统一（保持旧覆写），见 assign_var 文档
                self.assign_var(
                    name,
                    ty,
                    stmt_span,
                    initializer.is_some() && self.scope.var_in_local_scopes(name),
                    function_target.as_deref(),
                )?;
                self.scope.set_function_target(name, function_target);
                self.scope
                    .set_return_function_target(name, return_function_target);
                self.scope
                    .set_return_target_dependencies(name, return_target_dependencies);
                self.scope
                    .set_element_function_targets(name, element_function_targets);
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
        self.scope.set_function_target(name, function_target);
        self.scope
            .set_return_function_target(name, return_function_target);
        self.scope
            .set_return_target_dependencies(name, return_target_dependencies);
        self.scope
            .set_element_function_targets(name, element_function_targets);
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
        // 键带定义位置（#601）：同名嵌套循环各是各的绑定，按名合并留给导出边界。
        self.function_local_vars
            .push(((var_span, var.to_string()), PolyType::mono(elem_ty)));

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
        let target_baseline = self.scope.function_target_baseline();
        let target_scan_start = self.scope.function_target_checkpoint();
        let mut target_segments = Vec::new();

        // 6.9.4 P4（Γ 的**唯一收集点**）：分支入口把守卫事实注入流敏感 Γ，分支出口
        // 出栈——分支内 `y == 42` 因此成为 q=0 槽的第四证据源（`frame_term_env` 把
        // 等式并入 `TermEnv` 值侧），合流后事实不残留。只注入**成立**的事实：
        // then/else-if 取自身守卫（合取逐项分解），else 取条件取反。
        // 不做 match / while / 早返回的收集（本批边界）；谓词守卫照常注入但
        // `const_equalities()` 只采用等式形态。
        self.gamma_push_guard(Self::guard_facts(condition));
        let target_start = self.scope.function_target_checkpoint();
        let then_result = self.check_block(then_branch);
        self.gamma_pop_guard();
        if !super::super::function_alias::block_definitely_terminates(then_branch) {
            target_segments.push((target_start, self.scope.function_target_checkpoint()));
        }
        then_result?;
        let mut branch_tys: Vec<MonoType> = vec![self.take_tail_ty()];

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
            let target_start = self.scope.function_target_checkpoint();
            let else_if_result = self.check_block(else_if_block);
            self.gamma_pop_guard();
            if !super::super::function_alias::block_definitely_terminates(else_if_block) {
                target_segments.push((target_start, self.scope.function_target_checkpoint()));
            }
            else_if_result?;
            branch_tys.push(self.take_tail_ty());
        }

        let if_ty = if let Some(else_block) = else_branch {
            self.gamma_push_guard(
                crate::frontend::core::sema::layers::termination::negate_guard(condition)
                    .into_iter()
                    .collect(),
            );
            let target_start = self.scope.function_target_checkpoint();
            let else_result = self.check_block(else_block);
            self.gamma_pop_guard();
            if !super::super::function_alias::block_definitely_terminates(else_block) {
                target_segments.push((target_start, self.scope.function_target_checkpoint()));
            }
            else_result?;
            branch_tys.push(self.take_tail_ty());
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
                        return Err(Box::new(failure.or_site({
                            let names =
                                crate::frontend::core::types::mono::render_type_names(&[&a, &b]);
                            ErrorCodeDefinition::type_mismatch(&names[0], &names[1])
                                .at(_stmt_span)
                                .build()
                        })));
                    }
                }
            }
            base.unwrap_or(MonoType::Void)
        } else {
            // 无 else：条件不成立时无值 → Void（真分支的值被丢弃）
            let at = self.scope.function_target_checkpoint();
            target_segments.push((at, at));
            MonoType::Void
        };

        self.scope.merge_function_target_branches(
            &target_baseline,
            &target_segments,
            target_scan_start,
        );
        self.last_expr_stmt_ty = Some(if_ty);
        // 保留外层已记录的尾类型？不必——调用方（check_stmt）会以本语句的新类型覆盖，
        // 而 `saved_tail` 只在“if 不是末位语句”时才会被外层覆盖回去。
        let _ = saved_tail;
        Ok(())
    }
    /// 检查代码块（创建独立作用域）
    ///
    /// 在收集模式下，代码块内的错误会被收集而非短路。
    /// 取走本语句的尾表达式值类型（缺省 `Void`）。
    ///
    /// 三处调用点（`if` 各分支与 `match` 臂、块尾）共用：`last_expr_stmt_ty` 在
    /// walk 体内会被逐语句覆写，故先取后存——取走即消费，不留下一条分支的值
    /// 污染下一条。
    fn take_tail_ty(&mut self) -> MonoType {
        self.last_expr_stmt_ty.take().unwrap_or(MonoType::Void)
    }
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
    /// 收敛并导出调用点结果类型表（PlanId 键控：调用点 `PlanId` 键控）。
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
}
