//! 闭包与 lambda 体（lambda body / lambda 表达式）
//!
//! `LambdaBodyIR` 是闭包体生成的中间结果载体。方法体逐字搬自原 `middle/ir/ir_gen.rs`
//! （WBS 7.0.3），语义未改。

use crate::ast;
use crate::frontend::core::sema::MonoType;
use crate::middle::ir::ir::{
    ConstValue, FunctionBody, FunctionIR, Instruction, LocalSlot, Operand,
};
use crate::middle::lower::scope::NestedBodyGuard;
use crate::middle::lower::synth::SynthEnv;
use crate::middle::lower::{AstToIrGenerator, BindingLocation};
use crate::util::diagnostic::Diagnostic;

/// Lambda 函数体 IR 结果（7b.4 起块由收尾单点切好，不再回传展平指令）
struct LambdaBodyIR {
    blocks: Vec<crate::middle::ir::ir::BasicBlock>,
    locals: Vec<LocalSlot>,
    values: Vec<crate::middle::ir::ir::ValueInfo>,
    value_slots: Vec<usize>,
}

impl AstToIrGenerator {
    /// 生成 Lambda 函数体 IR
    ///
    /// 返回闭包函数体的指令列表和局部变量信息。
    ///
    /// `param_types`：本层形参的 IR 类型（与 [`FunctionIR::params`] 同一份，帧布局
    /// 与形参个数靠它对齐；缺声明时是 `Int(64)` 占位）。`param_slot_types`：逐位的
    /// **声明类型**（`None` = 只有占位、没有类型事实）——体里的 `Var` 读取靠它回查
    /// （#609：sema 的局部类型表按名键控，同名参数跨函数串型）。
    #[allow(clippy::too_many_arguments)]
    fn generate_lambda_body_ir(
        &mut self,
        params: &[ast::Param],
        body: &ast::Block,
        constants: &mut Vec<ConstValue>,
        env: &SynthEnv,
        param_types: &[MonoType],
        param_slot_types: &[Option<MonoType>],
    ) -> Result<LambdaBodyIR, Diagnostic> {
        let env_count = env.slot_count();
        let named_env_base = env.named_slot_base();
        // WBS 7a.2：lambda 体是独立指令流——父帧（槽位表 / 循环栈 / 当前 span /
        // 三项计数）整体摘进 guard，Drop 时原样返回。
        let mut frame = NestedBodyGuard::enter(self);

        let mut instructions = Vec::new();

        // 进入闭包函数体作用域，并把显式环境注册为词法 upvalue。
        frame.enter_scope();
        for (index, name) in env.env_names.iter().enumerate() {
            frame.register_upvalue(name, named_env_base + index);
        }

        // 注册参数槽位。
        // env_count：闭包 env 在帧参数中占前段（运行时 `final_args = env + args`
        // 且 `Frame::with_args` 已把它们铺进 slots[0..]）。因此本层参数直接位于
        // `env_count + i`，**无需** LoadArg——那会与已铺好的槽位错位。
        // 捕获变量经词法 upvalue 绑定走 LoadUpvalue。
        for (i, param) in params.iter().enumerate() {
            // #609：形参的声明类型随绑定登记——体内 `Var` 的类型查询优先取它，
            // 不落到按名键控的 sema 局部类型表（同名参数跨函数串型）。
            // 类型来源与 `FunctionIR.params` 同源（sema 同一 PlanId 的 lambda 结果
            // 类型 / 外层声明 / 作者标注）；没有来源的位登记 `None`（不猜）。
            frame.register_local_with_type(
                &param.name,
                env_count + i,
                param_slot_types.get(i).cloned().flatten(),
            );
        }
        // 匿名绑定 / 闭包的形参就是声明（绑定注解 / 返回位内层 Fn）本身，无需补位。

        // 记录局部变量起始位置（env 段之后）。口径与改动前逐字一致：lambda 只
        // 重置 next_temp，不动高水位与循环态地板（既有行为的 C1 约束）。
        let local_var_start = env_count + params.len();
        frame.next_temp = local_var_start;
        // 7b.4：具名基址（分配器的值槽起点）= 本帧的具名高水位。前 5 个函数体
        // 形态早就成对初始化这两项，闭包体此前只装 next_temp——值槽会落进
        // env / 形参槽区间（实测：list_ops 的 reduce 断言在分配器落地后翻红）。
        frame.temp_high_water = local_var_start;

        // 处理函数体语句（RFC-010a 规则①：尾表达式给出 lambda 的值）。
        // 此前无条件逐语句生成、末尾补 `Ret(None)`，导致块体内的
        // `() => 7` 返回值被丢弃（`mk: () -> (() -> Int) = { () => 7 }` 得 void）。
        let last_idx = body.stmts.len().checked_sub(1);
        let mut tail_handled = false;
        for (i, stmt) in body.stmts.iter().enumerate() {
            // 语句边界设定当前 span，供本条语句的所有指令构造就地捕获
            frame.set_cur_span(stmt.span);
            if Some(i) == last_idx {
                let result_reg = frame.next_temp_reg();
                if frame.generate_tail_stmt_ir(
                    stmt,
                    result_reg.clone(),
                    &mut instructions,
                    constants,
                )? {
                    // 尾语句路径（RFC-039 D20 逐案核实项）：本条语句经
                    // `generate_tail_stmt_ir` 提前返回，**必须**在同款语句边界上
                    // 消费它的释放条目——漏这一处，尾语句的 Drop 就静默丢失
                    //（实测红态里正是这一类：尾位置语句的计划键永不命中）。
                    // 取值已完成（值在 result_reg），故 Drop 排在 Ret 之前。
                    frame.emit_release_drops(stmt.plan_id, &mut instructions);
                    instructions.push(Instruction::Ret {
                        value: Some(result_reg.clone()),
                        span: frame.cur_span,
                    });
                    frame.set_cur_span(stmt.span);
                    tail_handled = true;
                    break;
                }
            }
            frame.generate_local_stmt_ir(stmt, &mut instructions, constants)?;
            // NLL Release: 语句边界消费释放计划（RFC-039 D20）
            frame.emit_release_drops(stmt.plan_id, &mut instructions);
            frame.set_cur_span(stmt.span);
        }

        // 尾位置无值（末位为语句 / 空体）时补 Ret(None)
        if !tail_handled {
            let has_ret = instructions
                .iter()
                .any(|inst| matches!(inst, Instruction::Ret { value: _, span: _ }));
            if !has_ret {
                instructions.push(Instruction::Ret {
                    value: None,
                    span: frame.cur_span,
                });
            }
        }

        // 退出作用域
        frame.exit_scope();

        // 收尾单点：值类型 → 块切分 → 槽分配 → 预算闸（E3014，带 span）→ 取表。
        // 形参签名取**调用点解析的那一份**（与 `FunctionIR.params` 同源），
        // 不在这里按注解二次推导。
        let body = frame.finalize_code_body(instructions, param_types)?;

        Ok(LambdaBodyIR {
            blocks: body.blocks,
            locals: body.locals,
            values: body.values,
            value_slots: body.value_slots,
        })
    }

    /// 把词法绑定物化为下一次闭包创建的 env 操作数。
    pub(super) fn capture_operand(
        &mut self,
        name: &str,
        instructions: &mut Vec<Instruction>,
    ) -> Option<Operand> {
        match self.lookup_binding(name)? {
            BindingLocation::Local(local_idx) => Some(Operand::Local(local_idx)),
            BindingLocation::Upvalue(upvalue_idx) => {
                let dst = self.next_temp_reg();
                instructions.push(Instruction::LoadUpvalue {
                    dst: dst.clone(),
                    upvalue_idx,
                    span: self.cur_span,
                });
                Some(dst)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn generate_lambda_expr_ir(
        &mut self,
        params: &[ast::Param],
        body: &ast::Block,
        mut env: SynthEnv,
        plan_id: crate::util::plan_id::PlanId,
        result_reg: Operand,
        instructions: &mut Vec<Instruction>,
        constants: &mut Vec<ConstValue>,
    ) -> Result<(), Diagnostic> {
        // Lambda 表达式 IR 生成
        // 例如: (x, y) => x + y

        // 1. 生成唯一的闭包函数名
        let closure_name = format!("closure_{}", self.closure_counter);
        self.closure_counter += 1;

        // 2. 闭包签名：优先 typecheck 落的 lambda 结果类型（**同一 `PlanId`** 回查，
        //    RFC-039 D20）。命中即整条签名（形参类型 + 返回位）都由 sema 的推断给出；
        //    未命中（合成 lambda / 未收敛）退回既有口径：外层声明 → 作者注解 →
        //    `Int(64)` 占位（帧布局与形参个数必须一致，WBS 2.1.2）。
        let signature: Option<(Vec<MonoType>, MonoType)> = self
            .type_result
            .as_ref()
            .and_then(|tr| tr.expr_result_types.get(&plan_id).cloned())
            .and_then(|ty| match ty {
                MonoType::Fn {
                    params: ps,
                    return_type,
                } if ps.len() == params.len() => Some((ps, *return_type)),
                _ => None,
            });
        let return_type = signature
            .as_ref()
            .map(|(_, ret)| ret.clone())
            .unwrap_or(MonoType::Void);

        // 3. 为闭包参数分配寄存器索引
        let _param_regs: Vec<usize> = (0..params.len()).collect();

        // 合成调用显式给环境；普通 lambda 从既有自由变量收集器补全环境。
        // 外层 upvalue 经 capture_operand 先物化，嵌套闭包不再误读同名局部槽。
        if env.env_names.is_empty() {
            let bound: std::collections::HashSet<&str> =
                params.iter().map(|p| p.name.as_str()).collect();
            let mut free = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for stmt in &body.stmts {
                super::collect_free_vars_stmt(stmt, &bound, &mut seen, &mut free);
            }
            for name in free {
                if let Some(operand) = self.capture_operand(&name, instructions) {
                    env.env_vars.push(operand);
                    env.env_names.push(name);
                }
            }
        }

        // 4. 形参类型与**声明来源**（#609）：sema 的 lambda 结果类型（同一 PlanId 的
        //    已收敛事实）→ 外层声明的返回位 Fn → 作者标注 → `Int(64)` 占位。占位只
        //    服务帧布局（WBS 2.1.2），不作为类型事实登记给形参绑定——
        //    `param_slot_types` 里的 `None` 就是「没有来源」，不猜。
        let declared = self.closure_decl_params.clone();
        let mut param_types: Vec<MonoType> = Vec::with_capacity(params.len());
        let mut param_slot_types: Vec<Option<MonoType>> = Vec::with_capacity(params.len());
        for (i, p) in params.iter().enumerate() {
            let declared_ty = signature
                .as_ref()
                .and_then(|(ps, _)| ps.get(i).cloned())
                .or_else(|| (declared.len() == params.len()).then(|| declared[i].1.clone()))
                .or_else(|| p.ty.clone().map(MonoType::from));
            param_types.push(declared_ty.clone().unwrap_or(MonoType::Int(64)));
            param_slot_types.push(declared_ty);
        }

        // 5. 生成闭包函数体 IR（形参签名与 `FunctionIR.params` 同源传下去）
        let closure_body = self.generate_lambda_body_ir(
            params,
            body,
            constants,
            &env,
            &param_types,
            &param_slot_types,
        )?;

        // 6. 创建闭包函数 IR
        let closure_func = FunctionIR {
            def: None, // 由 generate_module_ir 尾部 assign_defs 填充
            name: closure_name.clone(),
            params: param_types,
            return_type,
            generic_params: None,
            body: FunctionBody::Code {
                blocks: closure_body.blocks,
                entry: 0,
                locals: closure_body.locals.clone(),
                values: closure_body.values,
                value_slots: closure_body.value_slots,
            },
        };

        // 7. 将闭包函数添加到嵌套函数列表
        self.nested_functions.push(closure_func);

        // 9. 创建 MakeClosure 指令
        // env 包含被捕获的外部变量的 Operand
        instructions.push(Instruction::MakeClosure {
            dst: result_reg.clone(),
            func: closure_name,
            env: env.env_vars,
            def: None,
            span: self.cur_span,
        });
        Ok(())
    }
}
