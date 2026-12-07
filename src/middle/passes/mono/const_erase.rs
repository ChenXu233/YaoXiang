//! 闭项擦除（6.9.2-C2c）：删 q=0 形参与实参、物化读取、一次密位重排。
//!
//! 入口 [`Monomorphizer::erase_const_params`]，由父模块在**调用点改写之后**调用：
//! 改写要用被调实例的 `LocalSlot::quantity`，而擦除会把那些槽删掉。
//! 计划 [`ConstErasePlan`] 是同一份事实的唯一投影面——调用点删实参位、闭包调用点
//! 删 env 位、擦除本体删槽，三处不各算一遍（禁令三 A）。

use super::*;

/// 一个函数的闭项擦除计划（6.9.2-C2c）。
///
/// 判据**唯一来源** = `LocalSlot::quantity == Some(Zero)`（+ `MakeClosure` 的 env
/// 槽数——IR 没有 env_len 字段，与 `verify` 的 FnView 同源）。计划把同一份事实
/// **投影一次**给三个消费者：调用点删实参位、闭包调用点删 env 位、擦除本体删槽。
/// 为什么不在三处各现算：被调在「调用点改写之后」才被擦除，改写时到不了已删的槽；
/// 而三处各算一遍就是同一判据的第二、第三份（禁令三 A）。
struct ConstErasePlan {
    /// 该函数作为闭包体时的前置 env 槽数（非闭包体为 0）
    env_len: usize,
    /// 要删的 q=0 槽（升序）× 该槽的编译期值（同序）
    slots: Vec<(usize, ConstValue)>,
}

impl ConstErasePlan {
    /// 调用点实参位（= `FunctionIR.params` 的下标）
    fn param_positions(&self) -> Vec<usize> {
        self.slots
            .iter()
            .filter(|(slot, _)| *slot >= self.env_len)
            .map(|(slot, _)| slot - self.env_len)
            .collect()
    }

    /// `MakeClosure.env` 里要删的位（= 闭包 env 的下标）
    fn env_positions(&self) -> Vec<usize> {
        self.slots
            .iter()
            .filter(|(slot, _)| *slot < self.env_len)
            .map(|(slot, _)| *slot)
            .collect()
    }
}

/// 编译期值（`frontend::core::types::const_data::ConstValue`）→ IR 常量
///（`middle::ir::ir::ConstValue`）。
///
/// 两个同名类型是**不同层的事实**（前者的求值结果 / 后者的池化常量），这里是
/// 唯一桥。只有 Int/Bool/Float 需要跨：`MonoType::literal_of_value` 只对这三种
/// 产出 `Literal`，其余编译期值到不了擦除面（返回 `None` ⇒ 计划阶段放弃擦除）。
fn ir_const_value(
    value: &crate::frontend::core::types::const_data::ConstValue
) -> Option<ConstValue> {
    match value {
        crate::frontend::core::types::const_data::ConstValue::Int(n) => Some(ConstValue::Int(*n)),
        crate::frontend::core::types::const_data::ConstValue::Bool(b) => Some(ConstValue::Bool(*b)),
        crate::frontend::core::types::const_data::ConstValue::Float(f) => {
            Some(ConstValue::Float(f64::from(*f)))
        }
        _ => None,
    }
}

/// 按位置删表项（逆序删，位置语义不变）。任一位置越界 ⇒ **整体不动**
///（声明的位数与表的长度不符时不猜，宁可留运行期位，不做出半截擦除）。
fn remove_positions<T>(
    items: &mut Vec<T>,
    positions: &[usize],
) {
    if positions.iter().any(|i| *i >= items.len()) {
        return;
    }
    for i in positions.iter().rev() {
        items.remove(*i);
    }
}

impl Monomorphizer {
    // ===== 闭项擦除（6.9.2-C2c）=====

    /// 闭项擦除总开关（⑧ 回退单点）：`false` = 完全回到 C2b 形态（实例保留
    /// q=0 形参与实参、槽位不重排）。全仓只有 [`Self::erase_const_params`] 读它。
    const ERASE_CONST_PARAMS: bool = true;

    /// 本实例的编译期实参值（声明序）= 请求的类型位投影里的 `Literal` 载荷。
    ///
    /// 归一化只此一处（`GenericArg::as_type` 内部就是 `normalize`），与实例名/缓存
    /// 键同源；这里只做「取出来」不重算。开项 / 非标量项没有 `Literal` ⇒ 条数不足，
    /// 计划阶段据此放弃擦除（不猜值）。
    pub(super) fn const_arg_values(req: &InstantiationRequest) -> Vec<ConstValue> {
        req.generic_args()
            .iter()
            .filter_map(|arg| match arg.as_type() {
                Some(MonoType::Literal { value, .. }) => ir_const_value(&value),
                _ => None,
            })
            .collect()
    }

    /// 可擦除形状：柯里包装层实例，或逐实例柯里层克隆（P1 建的）。
    ///
    /// 为什么限制形状：这两类体的 q=0 槽**从不作 dst**（包装体只有一条 MakeClosure，
    /// 克隆体的 q=0 位是 env / 形参），删槽因此不需要删指令。实现头形参（非柯里，
    /// 体里有 `Load Local <- Arg`）的 q=0 位删起来要先删/改那条绑定指令——不在本轮
    /// 范围（见 `tests/curry_erasure.rs` 的 tripwire）。
    fn is_curry_shaped(
        &self,
        func: &FunctionIR,
    ) -> bool {
        self.instance_owner.contains_key(&func.name) || Self::curry_wrapper_target(func).is_some()
    }

    /// 每个函数作为闭包体时的 env 槽数（`MakeClosure` 的 env 长度）。
    ///
    /// IR 没有 env_len 字段，`verify` 的 FnView 也是从 `MakeClosure` 侧反推——同一来源，
    /// 不是第二套判据。同名多站点取首个（同一函数的 env 长度恒相同）。
    fn collect_env_lens(module: &ModuleIR) -> HashMap<String, usize> {
        let mut env_lens: HashMap<String, usize> = HashMap::new();
        for func in &module.functions {
            let FunctionBody::Code { blocks, .. } = &func.body else {
                continue;
            };
            for block in blocks {
                for instr in &block.instructions {
                    if let Instruction::MakeClosure { func, env, .. } = instr {
                        env_lens.entry(func.clone()).or_insert(env.len());
                    }
                }
            }
        }
        env_lens
    }

    /// 生成擦除计划（只读 IR；判据见 [`ConstErasePlan`]）。
    fn plan_const_erasure(
        &self,
        module: &ModuleIR,
    ) -> HashMap<String, ConstErasePlan> {
        let env_lens = Self::collect_env_lens(module);
        let mut plans: HashMap<String, ConstErasePlan> = HashMap::new();
        for func in &module.functions {
            // 只擦 mono 建的实例/克隆：原件与共享层是**未擦除的兜底**（开项调用点仍
            // 按原名调它们），擦掉就会让那条路走空。
            if !self.specialized_functions.contains_key(&func.name) {
                continue;
            }
            if !self.is_curry_shaped(func) {
                continue;
            }
            let FunctionBody::Code {
                blocks,
                entry,
                locals,
                ..
            } = &func.body
            else {
                continue;
            };
            // 物化前置落在平铺序首块；入口不是首块时不做（不发明第二种落点）
            if *entry != 0 || blocks.is_empty() {
                continue;
            }
            let slots: Vec<usize> = locals
                .iter()
                .enumerate()
                .filter(|(_, slot)| slot.quantity == Some(Quantity::Zero))
                .map(|(index, _)| index)
                .collect();
            if slots.is_empty() {
                continue;
            }
            let Some(values) = self.instance_const_values.get(&func.name) else {
                continue;
            };
            // 前提（当前请求门槛 = 纯 const 首层）：q=0 槽数 == 编译期实参值数，
            // 且升序槽位 ↔ 声明序实参。不成立 ⇒ 不擦（开项、混合层等都落这里）。
            if slots.len() != values.len() {
                continue;
            }
            let env_len = env_lens.get(&func.name).copied().unwrap_or(0);
            // q=0 槽必须全在「env ∪ 形参」区：落进 temp 区说明判据前提不成立
            if slots
                .iter()
                .any(|slot| *slot >= env_len + func.params.len())
            {
                continue;
            }
            plans.insert(
                func.name.clone(),
                ConstErasePlan {
                    env_len,
                    slots: slots.into_iter().zip(values.iter().cloned()).collect(),
                },
            );
        }
        plans
    }

    /// 闭项擦除：删 q=0 形参与实参、物化读取、一次密位重排（6.9.2-C2c）。
    ///
    /// 五步对应 t27 设计 §3.5：① 归一化（值已在请求里）② 代入（`as_type` 投影）
    /// ③ 物化读取 ④ 删形参与实参 ⑤ 一次 renumber。⑥ 克隆层同样走这条：克隆在
    /// `specialized_functions` 里，且它的 q=0 位是 env 槽（由 `env_len` 区分）。
    ///
    /// 顺序有硬约束：**先删实参、再擦本体**。否则「把自己的 q=0 位传给被擦除的被调」
    /// 会先被物化成一个 temp，再被按位置删掉——多一条死指令，且末位语义靠巧合。
    pub(super) fn erase_const_params(
        &self,
        module: &mut ModuleIR,
    ) {
        if !Self::ERASE_CONST_PARAMS {
            return;
        }
        let plans = self.plan_const_erasure(module);
        if plans.is_empty() {
            return;
        }
        // ① 调用点：被调删了形参位 ⇒ 实参同位删除（判据来自被调的计划）
        Self::drop_erased_call_args(module, &plans);
        // ② 闭包调用点删 env 位 + 本位体的擦除（同一遍：先删 env 位，再删槽，
        //    否则 env 里对 q=0 槽的读会被当成「体内读」物化出一个多余 temp）
        for func in &mut module.functions {
            Self::drop_erased_env_positions(func, &plans);
            let Some(plan) = plans.get(&func.name) else {
                continue;
            };
            Self::erase_in_function(func, plan);
        }
    }

    /// 调用点实参：被调实例删掉的形参位，实参同位置删除（函数体与模块 init 同一条路）。
    fn drop_erased_call_args(
        module: &mut ModuleIR,
        plans: &HashMap<String, ConstErasePlan>,
    ) {
        fn drop_in(
            instr: &mut Instruction,
            plans: &HashMap<String, ConstErasePlan>,
        ) {
            // 形态判据与改写面同一单点（[`Monomorphizer::rewritten_call_target`]）：
            // 少覆盖一种形态 = 被调删了形参位而站点仍传那个实参（帧前段错位）；
            // 多覆盖 = 对不改名的站点降实参（位置语义错乱）。三处同进同退。
            let Some((target, _)) = Monomorphizer::rewritten_call_target(instr) else {
                return;
            };
            let Some(plan) = plans.get(target.as_str()) else {
                return;
            };
            let args = match instr {
                Instruction::Call { args, .. } => args,
                _ => return,
            };
            remove_positions(args, &plan.param_positions());
        }
        for func in &mut module.functions {
            let FunctionBody::Code { blocks, .. } = &mut func.body else {
                continue;
            };
            for block in blocks.iter_mut() {
                for instr in &mut block.instructions {
                    drop_in(instr, plans);
                }
            }
        }
        for instr in &mut module.init {
            drop_in(instr, plans);
        }
    }

    /// 闭包调用点：被调克隆删掉的 env 位，`MakeClosure.env` 同位置删除。
    ///
    /// 两侧必须同进同退：被调删了 env 槽仍传值 ⇒ 帧前段错位；调用侧删了位而
    /// 被调没删 ⇒ 少传一个捕获。计划是同一份事实，故两侧由同一处推出。
    fn drop_erased_env_positions(
        func: &mut FunctionIR,
        plans: &HashMap<String, ConstErasePlan>,
    ) {
        let FunctionBody::Code { blocks, .. } = &mut func.body else {
            return;
        };
        for block in blocks.iter_mut() {
            for instr in &mut block.instructions {
                let Instruction::MakeClosure {
                    func: target,
                    env,
                    def,
                    ..
                } = instr
                else {
                    continue;
                };
                let Some(plan) = plans.get(target.as_str()) else {
                    continue;
                };
                let positions = plan.env_positions();
                if positions.is_empty() {
                    continue;
                }
                let before = env.len();
                remove_positions(env, &positions);
                if env.len() != before {
                    // 位次变了：名字维度是唯一权威（与 set_static_target_name 同纪律）
                    *def = None;
                }
            }
        }
    }

    /// 擦除一个函数本体：③ 物化读取 ④ 删形参与槽 ⑤ 一次密位重排。
    fn erase_in_function(
        func: &mut FunctionIR,
        plan: &ConstErasePlan,
    ) {
        let FunctionBody::Code {
            blocks,
            locals,
            value_slots,
            ..
        } = &mut func.body
        else {
            return;
        };
        if blocks.is_empty() {
            return;
        }
        let old_len = locals.len();
        let old_param_len = func.params.len();
        let dropped: HashSet<usize> = plan.slots.iter().map(|(slot, _)| *slot).collect();

        // ③ 物化判据：删掉 env 位之后，体里还有哪些被删槽的引用
        let mut used: HashSet<usize> = HashSet::new();
        for block in blocks.iter_mut() {
            for instr in &mut block.instructions {
                instr.for_each_operand_mut(&mut |op| {
                    if let Operand::Local(slot) = op {
                        used.insert(*slot);
                    }
                });
            }
        }

        // ④ 删形参位与槽位（都按位置删，逆序）
        let param_positions = plan.param_positions();
        remove_positions(&mut func.params, &param_positions);
        let slot_positions: Vec<usize> = plan.slots.iter().map(|(slot, _)| *slot).collect();
        remove_positions(locals, &slot_positions);

        // ⑤ 一次成型的映射：保留槽按原顺序密排（不逐点减一），被删且仍被读的槽
        //    追加 temp（绝不是「留一个 q=0 槽继续跑」）。
        let mut replace: HashMap<usize, Operand> = HashMap::new();
        let mut next = 0usize;
        for old in 0..old_len {
            if dropped.contains(&old) {
                continue;
            }
            replace.insert(old, Operand::Local(next));
            next += 1;
        }
        let mut prelude: Vec<Instruction> = Vec::new();
        for (slot, value) in &plan.slots {
            if !used.contains(slot) {
                continue;
            }
            let temp = next;
            next += 1;
            // 常量物化只能落进槽：除 `Load.src` 外代码生成只接受寄存器
            //（`OperandResolver::to_reg` 拒绝 `Const`）。
            locals.push(LocalSlot::temp(MonoType::Int(64)));
            prelude.push(Instruction::Load {
                dst: Operand::Local(temp),
                src: Operand::Const(value.clone()),
                span: Span::default(),
            });
            replace.insert(*slot, Operand::Local(temp));
        }
        // 7b.2：值 → 槽映射随槽位密排一起重映射（值槽是临时槽，必在保留集；
        // 槽位删改后不同步会让 codegen 写错槽）。
        let slot_remap: HashMap<usize, usize> = replace
            .iter()
            .filter_map(|(old, op)| match op {
                Operand::Local(new) => Some((*old, *new)),
                _ => None,
            })
            .collect();
        for slot in value_slots.iter_mut() {
            if let Some(new) = slot_remap.get(slot) {
                *slot = *new;
            }
        }
        // 形参位重排（Arg 是**实参下标**，不是帧槽位，故单独一张表；本轮擦除面
        // 的柯里体不用 Arg，留着是为了同一处不出现第二份位置语义）
        let mut arg_map: HashMap<usize, usize> = HashMap::new();
        let mut next_arg = 0usize;
        for old in 0..old_param_len {
            if param_positions.contains(&old) {
                continue;
            }
            arg_map.insert(old, next_arg);
            next_arg += 1;
        }
        for block in blocks.iter_mut() {
            for instr in &mut block.instructions {
                instr.for_each_operand_mut(&mut |op| match op {
                    Operand::Local(slot) => {
                        if let Some(new) = replace.get(slot) {
                            *op = new.clone();
                        }
                    }
                    Operand::Arg(arg) => {
                        if let Some(new) = arg_map.get(arg) {
                            *arg = *new;
                        }
                    }
                    _ => {}
                });
            }
        }

        // 物化前置插在平铺序最前，并**整体**平移跳转目标（每条跳转都加上位移，
        // 这仍是「一次」重排：指令数量与位置只此一处变化）。
        if !prelude.is_empty() {
            let shift = prelude.len();
            for block in blocks.iter_mut() {
                for instr in &mut block.instructions {
                    match instr {
                        Instruction::Jmp { target, .. } => *target += shift,
                        Instruction::JmpIf { target, .. }
                        | Instruction::JmpIfNot { target, .. } => {
                            *target += shift;
                        }
                        _ => {}
                    }
                }
            }
            let mut head = prelude;
            head.append(&mut blocks[0].instructions);
            blocks[0].instructions = head;
        }
    }
}
