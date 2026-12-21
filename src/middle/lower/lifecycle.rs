//! Dup/Drop 契约到普通 direct Call 的唯一降级实现。

use crate::frontend::core::sema::layers::ownership::{find_trait_implementation, TypedDrop};
use crate::frontend::core::types::trait_data::TraitMethodImplementation;
use crate::frontend::core::types::MonoType;
use crate::middle::ir::ir::{
    BasicBlock, ConstValue, FunctionBody, FunctionIR, Instruction, LocalSlot, Operand, ValueInfo,
};
use crate::middle::lower::AstToIrGenerator;
use crate::util::diagnostic::{Diagnostic, ErrorCodeDefinition};
use crate::util::span::Span;

pub(in crate::middle) fn drop_guard_name(ty: &MonoType) -> String {
    let mut identity = String::new();
    encode_lifecycle_type(ty, &mut identity);
    let key: String = identity
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("__yx_drop_if_owned_{key}")
}

fn encode_lifecycle_type(
    ty: &MonoType,
    out: &mut String,
) {
    match ty {
        MonoType::Never
        | MonoType::Void
        | MonoType::Bool
        | MonoType::Int(_)
        | MonoType::Float(_)
        | MonoType::Char
        | MonoType::TypeVar(_)
        | MonoType::LibraryRef { .. }
        | MonoType::ExternRef { .. } => out.push_str(&format!("{ty:?}")),
        MonoType::TypeRef(name) => {
            out.push_str("TypeRef(");
            out.push_str(&name.project());
            out.push(')');
        }
        MonoType::Struct(ty) => {
            out.push_str("Struct(");
            out.push_str(&ty.identity.project());
            encode_lifecycle_args(&ty.args, out);
            out.push(')');
        }
        MonoType::Enum(ty) => {
            out.push_str("Enum(");
            out.push_str(&ty.name.project());
            out.push(')');
        }
        MonoType::Generic { name, args } => {
            out.push_str("Generic(");
            out.push_str(&name.project());
            encode_lifecycle_args(args, out);
            out.push(')');
        }
        MonoType::Fn {
            params,
            return_type,
        } => {
            out.push_str("Fn");
            encode_lifecycle_args(params, out);
            out.push('(');
            encode_lifecycle_type(return_type, out);
            out.push(')');
        }
        MonoType::Union(types) => {
            out.push_str("Union");
            encode_lifecycle_args(types, out);
        }
        MonoType::Intersection(types) => {
            out.push_str("Intersection");
            encode_lifecycle_args(types, out);
        }
        MonoType::Ref { mutable, inner } => {
            out.push_str(if *mutable { "RefMut(" } else { "Ref(" });
            encode_lifecycle_type(inner, out);
            out.push(')');
        }
        MonoType::AssocType {
            host_type,
            assoc_name,
            assoc_args,
        } => {
            out.push_str("Assoc(");
            encode_lifecycle_type(host_type, out);
            out.push_str(assoc_name);
            encode_lifecycle_args(assoc_args, out);
            out.push(')');
        }
        MonoType::MetaType {
            universe_level,
            type_params,
        } => {
            out.push_str(&format!("MetaType({universe_level:?}"));
            encode_lifecycle_args(type_params, out);
            out.push(')');
        }
        MonoType::Literal {
            name,
            base_type,
            value,
        } => {
            out.push_str("Literal(");
            out.push_str(name);
            out.push_str(&format!("{value:?}"));
            encode_lifecycle_type(base_type, out);
            out.push(')');
        }
        MonoType::Refined { base, constraint } => {
            out.push_str("Refined(");
            encode_lifecycle_type(base, out);
            out.push_str(&format!("{constraint:?})"));
        }
        MonoType::DepFn {
            params,
            return_type,
        } => {
            out.push_str("DepFn(");
            for param in params {
                out.push_str(&param.name);
                encode_lifecycle_type(&param.ty, out);
            }
            encode_lifecycle_type(return_type, out);
            out.push(')');
        }
    }
}

fn encode_lifecycle_args(
    args: &[MonoType],
    out: &mut String,
) {
    out.push('[');
    for arg in args {
        encode_lifecycle_type(arg, out);
        out.push(',');
    }
    out.push(']');
}

impl AstToIrGenerator {
    fn local_slot_for_drop(
        &self,
        drop: &TypedDrop,
    ) -> Option<usize> {
        self.cur_locals
            .iter()
            .enumerate()
            .find_map(|(slot, local)| {
                (local.name.as_deref() == Some(drop.var.as_str())
                    && local.scope_depth == drop.scope_depth + 1
                    && local.origin == Some(self.cur_frame))
                .then_some(slot)
            })
    }

    pub(in crate::middle) fn initialize_ownership_flag(
        &mut self,
        name: &str,
        slot: usize,
        instructions: &mut Vec<Instruction>,
    ) -> Result<(), Diagnostic> {
        let planned = self
            .release_plan
            .typed_drops
            .values()
            .flatten()
            .find(|drop| {
                drop.var == name
                    && self
                        .cur_locals
                        .get(slot)
                        .is_some_and(|local| local.scope_depth == drop.scope_depth + 1)
            })
            .map(|drop| drop.ty.clone());
        let Some(ty) = planned.or_else(|| self.local_value_type(slot)) else {
            return Ok(());
        };
        self.initialize_ownership_flag_typed(name, slot, &ty, instructions)
    }

    pub(in crate::middle) fn initialize_ownership_flag_typed(
        &mut self,
        name: &str,
        slot: usize,
        ty: &MonoType,
        instructions: &mut Vec<Instruction>,
    ) -> Result<(), Diagnostic> {
        if self
            .lifecycle_method("Drop", ty, "drop", self.cur_span)?
            .is_none()
        {
            return Ok(());
        }
        self.set_ownership_flag(name, slot, true, instructions)
    }

    fn set_ownership_flag(
        &mut self,
        name: &str,
        slot: usize,
        value: bool,
        instructions: &mut Vec<Instruction>,
    ) -> Result<(), Diagnostic> {
        let depth = self.cur_locals[slot].scope_depth;
        let key = (depth, name.to_string());
        let flag = match self.ownership_flags.get(&key).copied() {
            Some(flag) => flag,
            None => {
                let flag = self.next_local_slot();
                while self.cur_locals.len() <= flag {
                    self.cur_locals
                        .push(crate::middle::ir::ir::LocalSlot::temp_in(
                            MonoType::Bool,
                            self.cur_frame,
                        ));
                }
                self.cur_locals[flag].ty = MonoType::Bool;
                self.cur_locals[flag].scope_depth = depth;
                self.ownership_flags.insert(key, flag);
                self.ownership_flag_inits.push(Instruction::Load {
                    dst: Operand::Local(flag),
                    src: Operand::Const(ConstValue::Bool(false)),
                    span: self.cur_span,
                });
                flag
            }
        };
        instructions.push(Instruction::Load {
            dst: Operand::Local(flag),
            src: Operand::Const(ConstValue::Bool(value)),
            span: self.cur_span,
        });
        Ok(())
    }

    pub(in crate::middle) fn emit_owned_drop(
        &mut self,
        drop: &TypedDrop,
        span: Span,
        instructions: &mut Vec<Instruction>,
    ) -> Result<(), Diagnostic> {
        let slot = self.local_slot_for_drop(drop).ok_or_else(|| {
            ErrorCodeDefinition::ir_internal_error(&format!(
                "Drop 计划找不到 {}@{} 的局部槽",
                drop.var, drop.scope_depth
            ))
            .at(span)
            .build()
        })?;
        let flag = self
            .ownership_flags
            .get(&(self.cur_locals[slot].scope_depth, drop.var.clone()))
            .copied()
            .ok_or_else(|| {
                ErrorCodeDefinition::ir_internal_error(&format!(
                    "Drop 计划缺少 {}@{} 的 owning 标志",
                    drop.var, drop.scope_depth
                ))
                .at(span)
                .build()
            })?;
        let call = self.typed_drop(Operand::Local(slot), drop.ty.clone(), span)?;
        if !drop.conditional {
            instructions.push(call);
            instructions.push(Instruction::Load {
                dst: Operand::Local(flag),
                src: Operand::Const(ConstValue::Bool(false)),
                span,
            });
            return Ok(());
        }
        if !matches!(call, Instruction::Call { .. }) {
            instructions.push(call);
            return Ok(());
        }
        let guard_name = self.drop_guard_function(&drop.ty, call, span)?;
        instructions.push(Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String(guard_name)),
            args: vec![Operand::Local(flag), Operand::Local(slot)],
            span,
            def: None,
        });
        instructions.push(Instruction::Load {
            dst: Operand::Local(flag),
            src: Operand::Const(ConstValue::Bool(false)),
            span,
        });
        Ok(())
    }

    fn drop_guard_function(
        &mut self,
        ty: &MonoType,
        mut drop_call: Instruction,
        span: Span,
    ) -> Result<String, Diagnostic> {
        if let Instruction::Call { args, dst, .. } = &mut drop_call {
            *args = vec![Operand::Local(1)];
            *dst = Some(Operand::Local(1));
        }
        if !matches!(drop_call, Instruction::Call { .. }) {
            return Err(ErrorCodeDefinition::ir_internal_error(
                "conditional Drop requires a direct Call",
            )
            .at(span)
            .build());
        }
        let name = drop_guard_name(ty);
        if self
            .nested_functions
            .iter()
            .any(|function| function.name == name)
        {
            return Ok(name);
        }
        let blocks = crate::middle::ir::ir::partition_blocks(vec![
            Instruction::Load {
                dst: Operand::Local(0),
                src: Operand::Arg(0),
                span,
            },
            Instruction::Load {
                dst: Operand::Local(1),
                src: Operand::Arg(1),
                span,
            },
            Instruction::JmpIfNot {
                cond: Operand::Local(0),
                target: 4,
                span,
            },
            drop_call,
            Instruction::Ret { value: None, span },
        ]);
        self.nested_functions.push(FunctionIR {
            name: name.clone(),
            def: None,
            params: vec![MonoType::Bool, ty.clone()],
            return_type: MonoType::Void,
            body: FunctionBody::Code {
                blocks,
                entry: 0,
                locals: vec![
                    LocalSlot::temp_in(MonoType::Bool, self.cur_frame),
                    LocalSlot::temp_in(ty.clone(), self.cur_frame),
                ],
                values: Vec::new(),
                value_slots: Vec::new(),
            },
            generic_params: None,
        });
        Ok(name)
    }

    pub(in crate::middle) fn mark_planned_move(
        &mut self,
        source_span: Span,
        instructions: &mut Vec<Instruction>,
    ) -> Result<(), Diagnostic> {
        let Some(drop) = self.release_plan.move_type(source_span).cloned() else {
            return Ok(());
        };
        if let Some(slot) = self.local_slot_for_drop(&drop) {
            let depth = self.cur_locals[slot].scope_depth;
            if let Some(flag) = self.ownership_flags.get(&(depth, drop.var)).copied() {
                instructions.push(Instruction::Load {
                    dst: Operand::Local(flag),
                    src: Operand::Const(ConstValue::Bool(false)),
                    span: source_span,
                });
            }
        }
        if !self.release_plan.mark_move_consumed(source_span) {
            return Err(
                ErrorCodeDefinition::ir_internal_error("Move 计划被二次消费")
                    .at(source_span)
                    .build(),
            );
        }
        Ok(())
    }

    pub(in crate::middle) fn emit_overwrite_drops(
        &mut self,
        point: crate::util::plan_id::PlanId,
        instructions: &mut Vec<Instruction>,
    ) -> Result<(), Diagnostic> {
        let Some(drops) = self
            .release_plan
            .consume_overwrite_drops(point)
            .map_err(|_| {
                ErrorCodeDefinition::ir_internal_error("overwrite Drop 计划被二次消费")
                    .at(self.cur_span)
                    .build()
            })?
        else {
            return Ok(());
        };
        let drops = drops.to_vec();
        for drop in drops {
            self.emit_owned_drop(&drop, self.cur_span, instructions)?;
        }
        Ok(())
    }

    /// `?` 的失败路径使用自己 CFG 节点的 Alive 计划，不能借用后续语句边界。
    pub(in crate::middle) fn emit_early_exit_drops(
        &mut self,
        span: Span,
        instructions: &mut Vec<Instruction>,
    ) -> Result<(), Diagnostic> {
        let Some(drops) = self.release_plan.consume_early_drops(span).map_err(|_| {
            ErrorCodeDefinition::ir_internal_error("提前退出 Drop 计划被二次消费")
                .at(span)
                .build()
        })?
        else {
            return Ok(());
        };
        let drops = drops.to_vec();
        for drop in drops {
            self.emit_owned_drop(&drop, span, instructions)?;
        }
        Ok(())
    }

    /// 只有新 Drop 契约需要改变旧 IR 的 Ret 相对位置；旧通用 Drop 保持原路径。
    pub(in crate::middle) fn emit_early_release_drops(
        &mut self,
        statement: crate::util::plan_id::PlanId,
        instructions: &mut Vec<Instruction>,
    ) -> Result<(), Diagnostic> {
        let Some(drops) = self
            .release_plan
            .consume_return_drops(statement)
            .map_err(|_| {
                ErrorCodeDefinition::ir_internal_error("return Drop 计划被二次消费")
                    .at(self.cur_span)
                    .build()
            })?
        else {
            return Ok(());
        };
        let drops = drops.to_vec();
        for drop in drops {
            self.emit_owned_drop(&drop, self.cur_span, instructions)?;
        }
        self.emit_generic_release_drops(statement, instructions)?;
        Ok(())
    }

    fn lifecycle_method(
        &self,
        trait_name: &str,
        ty: &MonoType,
        method_name: &str,
        use_span: Span,
    ) -> Result<Option<TraitMethodImplementation>, Diagnostic> {
        let Some(result) = self.type_result.as_deref() else {
            return Ok(None);
        };
        let Some(implementation) =
            find_trait_implementation(&result.trait_table, &self.registry, trait_name, ty)
        else {
            return Ok(None);
        };
        let method = implementation.methods.get(method_name).ok_or_else(|| {
            ErrorCodeDefinition::ir_internal_error(&format!(
                "{}({}) 缺少已证明的 {} 目标与签名",
                trait_name, ty, method_name
            ))
            .at(implementation
                .methods
                .values()
                .find_map(|method| method.span)
                .unwrap_or(use_span))
            .build()
        })?;
        if method.target.as_deref().is_none_or(str::is_empty)
            || !matches!(method.signature, MonoType::Fn { .. })
        {
            return Err(ErrorCodeDefinition::ir_internal_error(&format!(
                "{}({}) 的 {} 契约缺少有效 target 或函数签名",
                trait_name, ty, method_name
            ))
            .at(method.span.unwrap_or(use_span))
            .build());
        }
        Ok(Some(method.clone()))
    }

    /// 仅消费所有权层登记的精确复制点；普通 Var 读取仍走 Load。
    pub(in crate::middle) fn emit_planned_dup(
        &mut self,
        source: Operand,
        result: Operand,
        source_span: Span,
        instructions: &mut Vec<Instruction>,
    ) -> Result<bool, Diagnostic> {
        let Some(ty) = self.release_plan.dup_type(source_span).cloned() else {
            return Ok(false);
        };
        let method = self
            .lifecycle_method("Dup", &ty, "dup", source_span)?
            .ok_or_else(|| {
                ErrorCodeDefinition::ir_internal_error(
                    "Dup 复制点缺少已证明实现（证明事实不得由 lowering 伪造）",
                )
                .at(source_span)
                .build()
            })?;
        let target = method.target.expect("lifecycle_method checked target");
        self.note_value_type(&source, ty.clone());
        self.note_value_type(&result, ty);
        instructions.push(Instruction::Call {
            dst: Some(result),
            func: Operand::Const(ConstValue::String(target)),
            args: vec![source],
            span: source_span,
            def: None,
        });
        if !self.release_plan.mark_dup_consumed(source_span) {
            return Err(ErrorCodeDefinition::ir_internal_error("Dup 计划被二次消费")
                .at(source_span)
                .build());
        }
        Ok(true)
    }

    /// 普通 Local/Global 读取的单一降级：已证明的 Dup occurrence 发普通调用，
    /// 其余读取保留原有 Load。两个 span 分离以保留调用方现有的源码坐标。
    pub(in crate::middle) fn emit_planned_dup_or_load(
        &mut self,
        source: Operand,
        result: Operand,
        dup_span: Span,
        load_span: Span,
        instructions: &mut Vec<Instruction>,
    ) -> Result<(), Diagnostic> {
        let source = if matches!(&source, Operand::Global(_))
            && self.release_plan.dup_type(dup_span).is_some()
        {
            let loaded = self.next_temp_reg();
            instructions.push(Instruction::Load {
                dst: loaded.clone(),
                src: source,
                span: load_span,
            });
            loaded
        } else {
            source
        };
        if !self.emit_planned_dup(source.clone(), result.clone(), dup_span, instructions)? {
            instructions.push(Instruction::Load {
                dst: result,
                src: source,
                span: load_span,
            });
        }
        Ok(())
    }

    /// 找出既未绑定也未读取、且类型具有已证明用户 Drop 的 direct Call 结果。
    ///
    /// 使用事实必须覆盖整个函数：只看定义块会把 Phi incoming 当成 dead；值钉子
    /// 则代表没有额外 Load 的具名绑定，也必须保留给既有作用域释放计划。返回契约
    /// 已稳定为 Void 时，`Ret.value` 只是尾表达式求值形态，不向调用方转移所有权；
    /// 返回类型仍待推导的 lambda 不享受这条例外。
    pub(in crate::middle) fn discarded_direct_call_results(
        &self,
        blocks: &[BasicBlock],
        values: &[ValueInfo],
        pinned: &[(crate::middle::ir::ir::ValueId, usize)],
        return_type: Option<&MonoType>,
    ) -> Result<std::collections::HashSet<u32>, Diagnostic> {
        let mut used = std::collections::HashSet::new();
        for instruction in blocks.iter().flat_map(|block| block.instructions.iter()) {
            if matches!(return_type, Some(MonoType::Void))
                && matches!(instruction, Instruction::Ret { .. })
            {
                continue;
            }
            for operand in instruction.use_operands() {
                if let Operand::Value(id) = operand {
                    used.insert(id.0);
                }
            }
        }
        let pinned: std::collections::HashSet<u32> = pinned.iter().map(|(id, _)| id.0).collect();
        let mut discarded = std::collections::HashSet::new();
        for instruction in blocks.iter().flat_map(|block| block.instructions.iter()) {
            let Instruction::Call {
                dst: Some(Operand::Value(id)),
                span,
                ..
            } = instruction
            else {
                continue;
            };
            if used.contains(&id.0) || pinned.contains(&id.0) {
                continue;
            }
            let Some(info) = values.get(id.0 as usize) else {
                continue;
            };
            if self
                .lifecycle_method("Drop", &info.ty, "drop", *span)?
                .is_some()
            {
                discarded.insert(id.0);
            }
        }
        Ok(discarded)
    }

    /// 将一个释放事实降级为普通 Drop 调用；未声明 Drop 的旧类型保持通用 Drop。
    pub(in crate::middle) fn typed_drop(
        &self,
        source: Operand,
        ty: MonoType,
        span: Span,
    ) -> Result<Instruction, Diagnostic> {
        let Some(method) = self.lifecycle_method("Drop", &ty, "drop", span)? else {
            return Ok(Instruction::Drop { src: source, span });
        };
        Ok(Instruction::Call {
            dst: Some(source.clone()),
            func: Operand::Const(ConstValue::String(
                method.target.expect("lifecycle_method checked target"),
            )),
            args: vec![source],
            span,
            def: None,
        })
    }

    /// 只有真实 Dup Call 的 SSA 结果是拥有者；其它 liveness Drop 保持 IR 事实。
    pub(in crate::middle) fn lower_value_drops(
        &self,
        blocks: &mut [BasicBlock],
        values: &[ValueInfo],
        discarded_results: &std::collections::HashSet<u32>,
    ) -> Result<(), Diagnostic> {
        let mut owned_values: std::collections::HashMap<u32, MonoType> = blocks
            .iter()
            .flat_map(|block| block.instructions.iter())
            .filter_map(|instruction| match instruction {
                Instruction::Call {
                    dst: Some(Operand::Value(id)),
                    span,
                    ..
                } => self
                    .release_plan
                    .dup_type(*span)
                    .cloned()
                    .map(|ty| (id.0, ty)),
                Instruction::Load {
                    dst: Operand::Value(id),
                    src: Operand::Local(_),
                    span,
                } if self.release_plan.consume_value_moves.contains(span) => values
                    .get(id.0 as usize)
                    .map(|info| (id.0, info.ty.clone())),
                _ => None,
            })
            .collect();
        for (frame, id) in &self.owned_move_values {
            if *frame != self.cur_frame {
                continue;
            }
            if let Some(info) = values.get(*id as usize) {
                owned_values.entry(*id).or_insert_with(|| info.ty.clone());
            }
        }
        for id in discarded_results {
            if let Some(info) = values.get(*id as usize) {
                owned_values.entry(*id).or_insert_with(|| info.ty.clone());
            }
        }
        for block in blocks {
            for instruction in &mut block.instructions {
                let Instruction::Drop { src, span } = instruction else {
                    continue;
                };
                let Operand::Value(id) = src else {
                    continue;
                };
                let ty = owned_values.get(&id.0).cloned();
                if let Some(ty) = ty {
                    *instruction = self.typed_drop(src.clone(), ty, *span)?;
                }
            }
        }
        Ok(())
    }
}
