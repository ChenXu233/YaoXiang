//! 控制流表达式（if / match / 模式编译 / return / break / continue / for）
//!
//! 方法体逐字搬自原 `middle/ir/ir_gen.rs`，语义未改。

use crate::ast;
use crate::ast::Expr;
use crate::ast::Literal;
use crate::frontend::core::sema::MonoType;
use crate::middle::ir::ir::{ConstValue, Instruction, Operand};
use crate::middle::lower::AstToIrGenerator;
use crate::util::diagnostic::{Diagnostic, ErrorCodeDefinition};
use crate::util::span::Span;
use std::collections::HashMap;

impl AstToIrGenerator {
    /// 生成 if 表达式的 IR
    #[allow(clippy::too_many_arguments)]
    pub(in crate::middle) fn generate_if_expr_ir(
        &mut self,
        condition: &ast::Expr,
        then_branch: &ast::Block,
        else_if_branches: &[(Box<ast::Expr>, Box<ast::Block>)],
        else_branch: Option<&ast::Block>,
        result_reg: Operand,
        instructions: &mut Vec<Instruction>,
        constants: &mut Vec<ConstValue>,
    ) -> Result<(), Diagnostic> {
        // 进入新的作用域
        self.enter_scope();

        // RFC-010a 规则③：`if` 无 `else` → 值为 `Void`。
        // 此时分支的值不写入 result_reg（改写 scratch），最后统一写 Void；
        // 否则 `x = if true { 19 }` 会拿到 19，与 typecheck 判定的 `x : Void` 矛盾（#346）。
        let value_reg = if else_branch.is_some() {
            result_reg.clone()
        } else {
            self.next_temp_reg()
        };

        // 1. 评估条件
        let condition_reg = self.next_temp_reg();
        self.generate_expr_ir(condition, condition_reg.clone(), instructions, constants)?;

        // 2. 跳转到下一个分支的占位符 (JmpIfNot to next)
        let jump_to_next_idx = instructions.len();
        instructions.push(Instruction::JmpIfNot {
            cond: condition_reg.clone(),
            target: 0,
            span: self.cur_span,
        }); // 占位符

        // 3. then 分支
        let then_result_reg = self.next_temp_reg();
        self.generate_block_ir(
            then_branch,
            Some(then_result_reg.clone()),
            instructions,
            constants,
        )?;
        instructions.push(Instruction::Move {
            dst: value_reg.clone(),
            src: then_result_reg.clone(),
            span: self.cur_span,
        });

        // 4. 跳转到结束 (Jmp to end)
        let mut jumps_to_end = Vec::new();
        let jmp_idx = instructions.len();
        instructions.push(Instruction::Jmp {
            target: 0,
            span: self.cur_span,
        }); // 占位符
        jumps_to_end.push(jmp_idx);

        // 5. 修复条件跳转
        let len = instructions.len();
        if let Instruction::JmpIfNot {
            cond: _,
            ref mut target,
            span: _,
        } = instructions[jump_to_next_idx]
        {
            *target = len;
        }

        // 6. else if 分支
        for (else_if_condition, else_if_body) in else_if_branches.iter() {
            let else_if_cond_reg = self.next_temp_reg();
            self.generate_expr_ir(
                else_if_condition,
                else_if_cond_reg.clone(),
                instructions,
                constants,
            )?;

            let jump_idx = instructions.len();
            instructions.push(Instruction::JmpIfNot {
                cond: else_if_cond_reg.clone(),
                target: 0,
                span: self.cur_span,
            });

            let else_if_res = self.next_temp_reg();
            self.generate_block_ir(
                else_if_body,
                Some(else_if_res.clone()),
                instructions,
                constants,
            )?;
            instructions.push(Instruction::Move {
                dst: value_reg.clone(),
                src: else_if_res.clone(),
                span: self.cur_span,
            });

            let jmp_end_idx = instructions.len();
            instructions.push(Instruction::Jmp {
                target: 0,
                span: self.cur_span,
            });
            jumps_to_end.push(jmp_end_idx);
            let len = instructions.len();
            if let Instruction::JmpIfNot {
                cond: _,
                ref mut target,
                span: _,
            } = instructions[jump_idx]
            {
                *target = len;
            }
        }

        // 7. Else 分支
        if let Some(else_body) = else_branch {
            let else_res = self.next_temp_reg();
            self.generate_block_ir(else_body, Some(else_res.clone()), instructions, constants)?;
            instructions.push(Instruction::Move {
                dst: value_reg.clone(),
                src: else_res.clone(),
                span: self.cur_span,
            });
        }

        // 8. 修复所有跳转到结束的指令
        let end_len = instructions.len();
        for idx in jumps_to_end {
            if let Instruction::Jmp {
                ref mut target,
                span: _,
            } = instructions[idx]
            {
                *target = end_len;
            }
        }

        // 9. 无 else：值为 Void（RFC-010a 规则③）
        if else_branch.is_none() {
            instructions.push(Instruction::Load {
                dst: result_reg.clone(),
                src: Operand::Const(ConstValue::Void),
                span: self.cur_span,
            });
        }

        self.exit_scope();
        Ok(())
    }

    pub(super) fn generate_return_expr_ir(
        &mut self,
        expr: &Option<Box<Expr>>,
        result_reg: Operand,
        instructions: &mut Vec<Instruction>,
        constants: &mut Vec<ConstValue>,
    ) -> Result<(), Diagnostic> {
        // 返回表达式的生成可能经过分支块并改写 current_plan_id（体尾语句的 plan），
        // 必须先用返回语句自身的 plan id 取走 return Drop 计划。
        let return_plan = self.current_plan_id;
        // 生成返回指令
        if let Some(e) = expr {
            self.generate_expr_ir(e, result_reg.clone(), instructions, constants)?;
            self.emit_early_release_drops(return_plan, instructions)?;
            instructions.push(Instruction::Ret {
                value: Some(result_reg.clone()),
                span: self.cur_span,
            });
        } else {
            self.emit_early_release_drops(return_plan, instructions)?;
            instructions.push(Instruction::Ret {
                value: None,
                span: self.cur_span,
            });
        }
        Ok(())
    }

    pub(super) fn generate_break_expr_ir(
        &mut self,
        span: &Span,
        instructions: &mut Vec<Instruction>,
    ) -> Result<(), Diagnostic> {
        self.emit_early_exit_drops(*span, instructions)?;
        // #311: break → 跳出最近一层循环；出口生成期未知，占位后由
        // exit_loop_targets 回填。#314：标签语法已移除（Python 风格定案），
        // break 恒指最近一层循环。
        match self.loop_stack.last_mut() {
            Some(top) => {
                let fixup = instructions.len();
                instructions.push(Instruction::Jmp {
                    target: 0,
                    span: self.cur_span,
                });
                top.break_fixups.push(fixup);
            }
            None => {
                // 不变式：typecheck 已用 E1102 拦截循环外 break，走到这里说明层间失联
                return Err(ErrorCodeDefinition::ir_internal_error(
                    "break reached IR generation without enclosing loop",
                )
                .at(*span)
                .build());
            }
        }
        Ok(())
    }

    pub(super) fn generate_continue_expr_ir(
        &mut self,
        span: &Span,
        instructions: &mut Vec<Instruction>,
    ) -> Result<(), Diagnostic> {
        self.emit_early_exit_drops(*span, instructions)?;
        // #311: continue → 跳回最近一层循环的条件重判点（生成时即知）
        match self.loop_stack.last() {
            Some(top) => {
                let target = top.continue_target;
                instructions.push(Instruction::Jmp {
                    target,
                    span: self.cur_span,
                });
            }
            None => {
                return Err(ErrorCodeDefinition::ir_internal_error(
                    "continue reached IR generation without enclosing loop",
                )
                .at(*span)
                .build());
            }
        }
        Ok(())
    }

    pub(super) fn generate_match_expr_ir(
        &mut self,
        match_expr: &Expr,
        arms: &Vec<ast::MatchArm>,
        match_span: crate::util::span::Span,
        result_reg: Operand,
        instructions: &mut Vec<Instruction>,
        constants: &mut Vec<ConstValue>,
    ) -> Result<(), Diagnostic> {
        // Match 表达式 IR 生成（RFC-010b：递归模式编译器）
        //
        // 每臂统一结构：测试链（compile_pattern 递归发射，失败跳下一臂）→
        // 守卫（可选，失败同样跳下一臂）→ 体 → Move 结果 → Jmp end。
        // 绑定进臂专属 scope（遮蔽外层，出臂恢复外层槽位映射——否则后续
        // match 以该名为 scrutinee 会读到从未写入的载荷槽 → 运行时 Void）。
        //
        //  实测缺陷修复：结果槽先显式预置 Void——末臂守卫失败的
        // 容错落点（fail_jumps 全跳到 end）此前依赖帧 Void 预初始化（隐式，
        // frames.rs:55），汇合点读在 CFG 上存在无定义路径（verify_loose 支配性
        // 判定无法覆盖隐式语义）。显式预置使定义显式化。行为等价：容错路径
        // 读到的值同为 Void，非容错路径被臂内 Move 覆盖。
        // （Load 而非 Move：translate_move 的 src 走寄存器解析，Const 会触发
        // E3017；translate_load 的 Const 臂走 LOAD_CONST 常量表）
        instructions.push(Instruction::Load {
            dst: result_reg.clone(),
            src: Operand::Const(ConstValue::Void),
            span: match_span,
        });
        //
        // 1. 评估 scrutinee（类型信息驱动嵌套模式的载荷/字段/元组类型解析）
        let scrutinee_reg = self.next_temp_reg();
        self.generate_expr_ir(match_expr, scrutinee_reg.clone(), instructions, constants)?;
        // #389：scrutinee 类型优先回查 checker 落的 span 表（推断权威），
        // miss（无 type_result 的路径）回退 AST 猜测器。猜测器对调用/内联
        // 构造/字段访问形态返回 None，Union 模式会被 #330 安全网误拦。
        let scrutinee_ty = self
            .type_result
            .as_ref()
            .and_then(|tr| tr.match_scrutinee_types.get(&match_span))
            .cloned()
            .or_else(|| self.get_expr_mono_type(match_expr));

        let mut jumps_to_end: Vec<usize> = Vec::new();

        for arm in arms {
            // RFC-010b：守卫解包——`pat if cond => body`
            let (pat, guard): (&ast::Pattern, Option<&Expr>) = match &arm.pattern {
                ast::Pattern::Guard { pattern, condition } => (pattern, Some(condition)),
                p => (p, None),
            };

            let mut fail_jumps: Vec<usize> = Vec::new();
            let mut binds: Vec<(String, usize)> = Vec::new();
            // 预分配绑定寄存器：或模式各备选对同名绑定的载荷提取落到
            // 同一寄存器（体读到的必然是命中备选写入的值）
            let bind_names = Self::collect_binding_names(pat);
            let mut pre: HashMap<String, usize> = HashMap::new();
            for bn in &bind_names {
                pre.insert(bn.clone(), self.next_local_slot());
            }
            let needs_scope = !bind_names.is_empty();
            if needs_scope {
                self.enter_scope();
            }
            self.compile_pattern(
                scrutinee_reg.clone(),
                pat,
                scrutinee_ty.as_ref(),
                &pre,
                &mut fail_jumps,
                &mut binds,
                instructions,
                constants,
            )?;
            for (bn, reg) in &binds {
                self.register_local(bn, *reg);
                self.initialize_ownership_flag(bn, *reg, instructions)?;
            }

            // 守卫：绑定已注册（对守卫可见），失败同样落到下一臂
            if let Some(cond) = guard {
                let g_reg = self.next_temp_reg();
                self.generate_expr_ir(cond, g_reg.clone(), instructions, constants)?;
                if self.release_plan.early_drops.contains_key(&arm.span) {
                    // 守卫为假时先释放本臂已取得的资源绑定，再转下一臂；
                    // 守卫为真则越过清理段直接进入臂体。
                    let j_false = instructions.len();
                    instructions.push(Instruction::JmpIfNot {
                        cond: g_reg.clone(),
                        target: 0,
                        span: self.cur_span,
                    });
                    let j_over_cleanup = instructions.len();
                    instructions.push(Instruction::Jmp {
                        target: 0,
                        span: self.cur_span,
                    });
                    let cleanup_pos = instructions.len();
                    if let Instruction::JmpIfNot { ref mut target, .. } = instructions[j_false] {
                        *target = cleanup_pos;
                    }
                    self.emit_early_exit_drops(arm.span, instructions)?;
                    let j_next_arm = instructions.len();
                    instructions.push(Instruction::Jmp {
                        target: 0,
                        span: self.cur_span,
                    });
                    fail_jumps.push(j_next_arm);
                    let body_pos = instructions.len();
                    if let Instruction::Jmp { ref mut target, .. } = instructions[j_over_cleanup] {
                        *target = body_pos;
                    }
                } else {
                    let j = instructions.len();
                    instructions.push(Instruction::JmpIfNot {
                        cond: g_reg.clone(),
                        target: 0,
                        span: self.cur_span,
                    });
                    fail_jumps.push(j);
                }
            }

            // 生成 arm body，结果放入 result_reg
            let arm_result_reg = self.next_temp_reg();
            self.generate_block_ir(
                &arm.body,
                Some(arm_result_reg.clone()),
                instructions,
                constants,
            )?;
            instructions.push(Instruction::Move {
                dst: result_reg.clone(),
                src: arm_result_reg.clone(),
                span: self.cur_span,
            });

            // 跳转到 match 结束
            let jmp_end_idx = instructions.len();
            instructions.push(Instruction::Jmp {
                target: 0,
                span: self.cur_span,
            });
            jumps_to_end.push(jmp_end_idx);

            // 绑定作用域结束（恢复外层槽位映射）
            if needs_scope {
                self.exit_scope();
            }

            // 修复本臂全部失败跳转 → 下一臂起点
            let next_arm_pos = instructions.len();
            for j in fail_jumps {
                match &mut instructions[j] {
                    Instruction::JmpIfNot { target, .. } | Instruction::Jmp { target, .. } => {
                        *target = next_arm_pos
                    }
                    _ => {}
                }
            }
        }

        // 修复所有跳转到结束的指令
        let end_pos = instructions.len();
        for idx in jumps_to_end {
            if let Instruction::Jmp {
                ref mut target,
                span: _,
            } = instructions[idx]
            {
                *target = end_pos;
            }
        }
        Ok(())
    }

    /// 测试专用入口：把模式编译（含 Union 臂的边界身份解析）暴露给 `lower::tests`
    /// 的守卫——守卫必须真的驱动模式臂，而不是只查表（生产可见性不变）。
    #[cfg(test)]
    pub(in crate::middle::lower) fn compile_pattern_for_test(
        &mut self,
        reg: Operand,
        pattern: &ast::Pattern,
        ty: Option<&MonoType>,
        instructions: &mut Vec<Instruction>,
        constants: &mut Vec<ConstValue>,
    ) -> Result<(), Diagnostic> {
        let pre = std::collections::HashMap::new();
        let mut fail: Vec<usize> = Vec::new();
        let mut binds: Vec<(String, usize)> = Vec::new();
        self.compile_pattern(
            reg,
            pattern,
            ty,
            &pre,
            &mut fail,
            &mut binds,
            instructions,
            constants,
        )
    }

    /// 结构体模式 scrutinee 的实例化实参（泛型记录模式用）。
    ///
    /// `Box { v }` 于 `Box(Int)` 值：被匹配值的静态类型是
    /// `MonoType::Generic { name: Box, args: [Int] }`（或已实例化的
    /// `MonoType::Struct { identity: Box, args: [Int] }`），两种形态都携带实参。
    /// 名义头先按 lower 的写名边界归一成登记身份再比对（`flat(name)` 与模块化
    /// 身份不能按串猜）。不匹配 / 无实参 → 空表（非泛型模式恒等路径）。
    fn struct_pattern_type_args(
        &self,
        ty: Option<&MonoType>,
        identity: &crate::frontend::core::types::identity::Nominal,
    ) -> Vec<MonoType> {
        let mut current = ty;
        while let Some(MonoType::Ref { inner, .. }) = current {
            current = Some(inner.as_ref());
        }
        let Some(ty) = current else {
            return Vec::new();
        };
        let Some(nominal) = Self::mono_nominal(ty) else {
            return Vec::new();
        };
        let matches_identity = if nominal == identity {
            true
        } else if nominal.module().is_empty() {
            self.nominal_for_written(nominal.bare()).as_ref() == Some(identity)
        } else {
            false
        };
        if !matches_identity {
            return Vec::new();
        }
        match ty {
            MonoType::Generic { args, .. } => args.clone(),
            MonoType::Struct(s) => s.args.clone(),
            _ => Vec::new(),
        }
    }

    /// RFC-010b：递归模式编译——按 `pattern` 匹配 `reg` 中的值。
    ///
    /// 失败路径：每处比较发射 JmpIfNot 占位，调用方回填 target = 下一臂起点；
    /// 绑定：`(名字, 寄存器)` 收集进 `binds`，由调用方统一 register_local
    ///（守卫与体都在注册后生成，绑定对两者可见）。
    /// `ty`：被匹配值的静态类型——Union 载荷 / 元组元素 / 结构体字段的
    /// 嵌套模式类型由此解析；None 时仅 Wildcard/Identifier/Literal 可用。
    #[allow(clippy::too_many_arguments)]
    fn compile_pattern(
        &mut self,
        reg: Operand,
        pattern: &ast::Pattern,
        ty: Option<&MonoType>,
        pre: &HashMap<String, usize>,
        fail: &mut Vec<usize>,
        binds: &mut Vec<(String, usize)>,
        instructions: &mut Vec<Instruction>,
        constants: &mut Vec<ConstValue>,
    ) -> Result<(), Diagnostic> {
        let cur_span = self.cur_span;
        let unsupported = |label: &str| {
            ErrorCodeDefinition::ir_unsupported_pattern(label)
                .at(cur_span)
                .build()
        };
        match pattern {
            ast::Pattern::Wildcard => Ok(()),
            ast::Pattern::Identifier(bn) => {
                if let Some(r) = pre.get(bn) {
                    // 或模式共享寄存器：把值拷进臂级预分配槽（仅命中路径执行）
                    instructions.push(Instruction::Move {
                        dst: Operand::Local(*r),
                        src: reg.clone(),
                        span: self.cur_span,
                    });
                    binds.push((bn.clone(), *r));
                } else {
                    // 绑定复用该值的槽（只登记名字，不加指令）：`Local` 直接复用；
                    // `Value` 的槽由 7b.4 分配器**晚分配**，故按「值钉子」把该值
                    // 固定在从具名计数器领到的槽上（提交信息）。
                    let slot = match self.slot_for_operand(&reg) {
                        Some(slot) => Some(slot),
                        None => self.pin_value_to_local_slot(&reg),
                    }
                    .ok_or_else(|| {
                        ErrorCodeDefinition::ir_internal_error("模式绑定的值没有可复用的寄存器槽")
                            .at(self.cur_span)
                            .build()
                    })?;
                    binds.push((bn.clone(), slot));
                }
                Ok(())
            }
            ast::Pattern::Literal(lit) => {
                let const_val = match lit {
                    ast::Literal::Int(n) => ConstValue::Int(*n),
                    ast::Literal::Float(f) => ConstValue::Float(*f),
                    ast::Literal::Bool(b) => ConstValue::Bool(*b),
                    ast::Literal::String(s) => ConstValue::String(s.clone()),
                    ast::Literal::Char(c) => ConstValue::Char(*c),
                    ast::Literal::Void => ConstValue::Void,
                };
                constants.push(const_val.clone());
                let cmp_reg = self.next_temp_reg();
                instructions.push(Instruction::Load {
                    dst: cmp_reg.clone(),
                    src: Operand::Const(const_val),
                    span: self.cur_span,
                });
                let eq_reg = self.next_temp_reg();
                instructions.push(Instruction::Eq {
                    dst: eq_reg.clone(),
                    lhs: reg.clone(),
                    rhs: cmp_reg.clone(),
                    span: self.cur_span,
                });
                let j = instructions.len();
                instructions.push(Instruction::JmpIfNot {
                    cond: eq_reg.clone(),
                    target: 0,
                    span: self.cur_span,
                });
                fail.push(j);
                Ok(())
            }
            ast::Pattern::Range { lo, hi } => {
                // issue #405：范围模式——双闭区间判定链
                // `Ge(reg, lo) && Le(reg, hi)`（端点语义见 SPEC syntax §2.8：
                // 模式位 `lo..hi` 含两端；表达式位 Range 值仍为左闭右开，两处
                // 分立）。端点已由 typecheck 限定 Int 字面量，此处防御性兜底
                // #330 安全网同款（正常程序不可达）。
                let (Literal::Int(lo_v), Literal::Int(hi_v)) = (lo, hi) else {
                    return Err(unsupported("range pattern bound (non-int literal)"));
                };
                let lo_reg = self.next_temp_reg();
                instructions.push(Instruction::Load {
                    dst: lo_reg.clone(),
                    src: Operand::Const(ConstValue::Int(*lo_v)),
                    span: self.cur_span,
                });
                let ge_reg = self.next_temp_reg();
                instructions.push(Instruction::Ge {
                    dst: ge_reg.clone(),
                    lhs: reg.clone(),
                    rhs: lo_reg.clone(),
                    span: self.cur_span,
                });
                let j = instructions.len();
                instructions.push(Instruction::JmpIfNot {
                    cond: ge_reg.clone(),
                    target: 0,
                    span: self.cur_span,
                });
                fail.push(j);
                let hi_reg = self.next_temp_reg();
                instructions.push(Instruction::Load {
                    dst: hi_reg.clone(),
                    src: Operand::Const(ConstValue::Int(*hi_v)),
                    span: self.cur_span,
                });
                let le_reg = self.next_temp_reg();
                instructions.push(Instruction::Le {
                    dst: le_reg.clone(),
                    lhs: reg.clone(),
                    rhs: hi_reg.clone(),
                    span: self.cur_span,
                });
                let j = instructions.len();
                instructions.push(Instruction::JmpIfNot {
                    cond: le_reg.clone(),
                    target: 0,
                    span: self.cur_span,
                });
                fail.push(j);
                Ok(())
            }
            ast::Pattern::Tuple(ps) => {
                let Some(MonoType::Generic { name, args }) = ty else {
                    return Err(unsupported("tuple"));
                };
                if name != "Tuple" {
                    return Err(unsupported("tuple"));
                }
                if args.len() != ps.len() {
                    return Err(unsupported("tuple arity"));
                }
                for (i, p) in ps.iter().enumerate() {
                    let elem_reg = self.next_temp_reg();
                    instructions.push(Instruction::LoadField {
                        dst: elem_reg.clone(),
                        src: reg.clone(),
                        field: i,
                        span: self.cur_span,
                    });
                    self.compile_pattern(
                        elem_reg,
                        p,
                        Some(&args[i]),
                        pre,
                        fail,
                        binds,
                        instructions,
                        constants,
                    )?;
                }
                Ok(())
            }
            ast::Pattern::Struct { name, fields, .. } => {
                // 结构体字段位置按**声明序**从 struct_definitions 取（模板字段表，
                // 泛型实参不会重排字段）；只对写出的字段发 LoadField——末尾
                // `..` 省略的字段不读取、不绑定（RFC-010b）。
                let Some(identity) = self.nominal_for_written(name) else {
                    return Err(unsupported(name));
                };
                let Some(decl_fields) = self.struct_definitions.get(&identity).cloned() else {
                    return Err(unsupported(name));
                };
                // 泛型记录模式 `Box { v }` 于 `Box(Int)` 值：模板字段类型里的
                // 类型形参（`v: T`）要按 scrutinee 实参代入，嵌套模式才能继续解析
                // 更深层的被匹配类型（`Box { v: Box { v } }`）。形参名表与字段表
                // 同点登记；实参取自值类型的 Generic / Struct 两种实例形态。
                let type_param_names: Vec<String> = self
                    .struct_type_params
                    .get(&identity)
                    .cloned()
                    .unwrap_or_default();
                let type_args = self.struct_pattern_type_args(ty, &identity);
                for (fname, _fmut, fpat) in fields {
                    let Some(pos) = decl_fields.iter().position(|f| &f.name == fname) else {
                        return Err(unsupported(fname));
                    };
                    let template_ty = MonoType::from(decl_fields[pos].ty.clone());
                    let field_ty = if type_param_names.is_empty() || type_args.is_empty() {
                        template_ty
                    } else {
                        crate::frontend::core::sema::TypeEnvironment::replace_type_params(
                            &template_ty,
                            &type_param_names,
                            &type_args,
                        )
                    };
                    let elem_reg = self.next_temp_reg();
                    instructions.push(Instruction::LoadField {
                        dst: elem_reg.clone(),
                        src: reg.clone(),
                        field: pos,
                        span: self.cur_span,
                    });
                    self.compile_pattern(
                        elem_reg,
                        fpat,
                        Some(&field_ty),
                        pre,
                        fail,
                        binds,
                        instructions,
                        constants,
                    )?;
                }
                Ok(())
            }
            ast::Pattern::Union {
                variant,
                pattern: payload,
                ..
            } => {
                // 和类型上下文从被匹配类型解析（载荷位可能是另一和类型）。
                // 变体表按**类型身份**取：同名和类型（a.Color / b.Color）
                // 各用自己声明的变体序；组名仍取裸名（IR/显示口径不变）。
                let mut stripped = ty.cloned();
                while let Some(MonoType::Ref { inner, .. }) = stripped {
                    stripped = Some(*inner);
                }
                let Some(identity) = stripped.as_ref().and_then(Self::mono_nominal).cloned() else {
                    return Err(unsupported(variant));
                };
                // 平坦名义是**写名**（整模块导入的 scrutinee 以 `flat(裸名)` 到达）：
                // 在边界**一次**换成登记身份；下面变体表与 `sum_type_param_names` 都用
                // 这**同一个**身份查（否则参数名表落空 ⇒ 载荷类型静默不替换）。
                let identity = if identity.module().is_empty() {
                    match self.nominal_for_written(identity.bare()) {
                        Some(resolved) => resolved,
                        None => return Err(unsupported(variant)),
                    }
                } else {
                    identity
                };
                let Some(variants) = self.sum_variants_for(&identity).cloned() else {
                    return Err(unsupported(variant));
                };
                let sum_name = identity.bare().to_string();
                let args: Vec<MonoType> = match &stripped {
                    Some(MonoType::Generic { args, .. }) => args.clone(),
                    _ => Vec::new(),
                };
                let Some((variant_index, params)) = variants
                    .iter()
                    .enumerate()
                    .find(|(_, (n, _))| n == variant)
                    .map(|(i, (_, params))| (i, params.clone()))
                else {
                    return Err(unsupported(variant));
                };
                // tag 比较（VariantTag 取声明序 tag）
                let tag_reg = self.next_temp_reg();
                instructions.push(Instruction::VariantTag {
                    dst: tag_reg.clone(),
                    obj: reg.clone(),
                    group: sum_name.clone(),
                    span: self.cur_span,
                });
                let idx_reg = self.next_temp_reg();
                instructions.push(Instruction::Load {
                    dst: idx_reg.clone(),
                    src: Operand::Const(ConstValue::Int(variant_index as i128)),
                    span: self.cur_span,
                });
                let eq_reg = self.next_temp_reg();
                instructions.push(Instruction::Eq {
                    dst: eq_reg.clone(),
                    lhs: tag_reg.clone(),
                    rhs: idx_reg.clone(),
                    span: self.cur_span,
                });
                let j = instructions.len();
                instructions.push(Instruction::JmpIfNot {
                    cond: eq_reg.clone(),
                    target: 0,
                    span: self.cur_span,
                });
                fail.push(j);
                // 载荷
                match payload.as_deref() {
                    None => {
                        if !params.is_empty() {
                            return Err(unsupported("variant payload arity"));
                        }
                        Ok(())
                    }
                    Some(p) => {
                        if params.is_empty() {
                            return Err(unsupported("variant payload arity"));
                        }
                        let payload_reg = self.next_temp_reg();
                        instructions.push(Instruction::VariantPayload {
                            dst: payload_reg.clone(),
                            obj: reg.clone(),
                            group: sum_name.clone(),
                            span: self.cur_span,
                        });
                        // 载荷类型：变体参数按 scrutinee 实参（声明序）替换
                        let param_names = self
                            .sum_type_param_names
                            .get(&identity)
                            .cloned()
                            .unwrap_or_default();
                        let mut subst: HashMap<String, MonoType> = HashMap::new();
                        for (i, pn) in param_names.iter().enumerate() {
                            if let Some(a) = args.get(i) {
                                subst.insert(pn.clone(), a.clone());
                            }
                        }
                        let substituted: Vec<MonoType> =
                            params.iter().map(|pty| pty.substitute(&subst)).collect();
                        let payload_ty = match substituted.len() {
                            1 => substituted.into_iter().next().unwrap(),
                            _ => MonoType::make_tuple(substituted),
                        };
                        self.compile_pattern(
                            payload_reg,
                            p,
                            Some(&payload_ty),
                            pre,
                            fail,
                            binds,
                            instructions,
                            constants,
                        )
                    }
                }
            }
            ast::Pattern::Or(alts) => {
                // 各备选顺序发射：备选 i 的测试链失败 → 备选 i+1 起点
                //（继续尝试）；命中则提取载荷后直接跳臂体（跳过后续备选）。
                // 末位备选失败 → 下一臂（fail 交给调用方），成功自然落穿。
                let last = alts.len().saturating_sub(1);
                let mut success_jumps: Vec<usize> = Vec::new();
                for (i, alt) in alts.iter().enumerate() {
                    let mut alt_fail: Vec<usize> = Vec::new();
                    self.compile_pattern(
                        reg.clone(),
                        alt,
                        ty,
                        pre,
                        &mut alt_fail,
                        binds,
                        instructions,
                        constants,
                    )?;
                    if i < last {
                        let sj = instructions.len();
                        instructions.push(Instruction::Jmp {
                            target: 0,
                            span: self.cur_span,
                        });
                        success_jumps.push(sj);
                        let next_alt_pos = instructions.len();
                        for j in alt_fail {
                            if let Instruction::JmpIfNot {
                                cond: _,
                                ref mut target,
                                span: _,
                            } = instructions[j]
                            {
                                *target = next_alt_pos;
                            }
                        }
                    } else {
                        fail.append(&mut alt_fail);
                    }
                }
                // 命中跳转回填到臂体起点（Or 全部发射完成处）
                let body_pos = instructions.len();
                for sj in success_jumps {
                    if let Instruction::Jmp {
                        ref mut target,
                        span: _,
                    } = instructions[sj]
                    {
                        *target = body_pos;
                    }
                }
                Ok(())
            }
            ast::Pattern::Guard { .. } => Err(unsupported("guard")),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn generate_for_expr_ir(
        &mut self,
        var: &str,
        var_mut: &bool,
        iterable: &Expr,
        body: &ast::Block,
        for_span: &Span,
        result_reg: Operand,
        instructions: &mut Vec<Instruction>,
        constants: &mut Vec<ConstValue>,
    ) -> Result<(), Diagnostic> {
        self.generate_for_loop_ir(
            var,
            *var_mut,
            iterable,
            body,
            Some(result_reg),
            *for_span,
            instructions,
            constants,
        )?;
        Ok(())
    }
}
