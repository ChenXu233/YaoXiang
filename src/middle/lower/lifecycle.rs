//! Dup/Drop 契约到普通 direct Call 的唯一降级实现。

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::frontend::core::sema::layers::ownership::{find_trait_implementation, TypedDrop};
use crate::frontend::core::types::trait_data::TraitMethodImplementation;
use crate::frontend::core::types::MonoType;
use crate::middle::ir::ir::{
    partition_blocks, BasicBlock, ConstValue, FunctionBody, FunctionIR, Instruction, LocalSlot,
    Operand, ValueId, ValueInfo,
};
use crate::middle::lower::AstToIrGenerator;
use crate::util::diagnostic::{Diagnostic, ErrorCodeDefinition};
use crate::util::span::Span;

fn lifecycle_device_name(
    prefix: &str,
    ty: &MonoType,
) -> String {
    let mut identity = String::new();
    encode_lifecycle_type(ty, &mut identity);
    let key: String = identity
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{prefix}_{key}")
}

pub(in crate::middle) fn drop_guard_name(ty: &MonoType) -> String {
    lifecycle_device_name("__yx_drop_if_owned", ty)
}

fn aggregate_drop_name(ty: &MonoType) -> String {
    lifecycle_device_name("__yx_aggregate_drop", ty)
}

fn aggregate_dup_name(ty: &MonoType) -> String {
    lifecycle_device_name("__yx_aggregate_dup", ty)
}

/// 变体载荷模板里的类型别名展开深度上限（与 sema 的别名链深度一致）。
const DROP_ALIAS_DEPTH: usize = 32;

/// `typed_drop` 降级得到的目标身份：显式用户 Drop 只跑自定义钩子，owned 复合
/// 存储的通用 R4 释放仍需调用方补；聚合 helper 已完整递归结算，不能再补。
#[derive(Clone, Copy)]
enum TypedDropKind {
    ExplicitUser,
    AggregateHelper,
    Generic,
}

/// 基本块内指令增删后按旧→新展平下标重编绝对跳转目标；块级 label/CFG 不变。
fn remap_block_jump_targets(
    blocks: &mut [BasicBlock],
    old_to_new: &[usize],
) {
    for instruction in blocks
        .iter_mut()
        .flat_map(|block| block.instructions.iter_mut())
    {
        match instruction {
            Instruction::Jmp { target, .. }
            | Instruction::JmpIf { target, .. }
            | Instruction::JmpIfNot { target, .. } => {
                if let Some(mapped) = old_to_new.get(*target) {
                    *target = *mapped;
                }
            }
            _ => {}
        }
    }
}

/// 删除指定块内非终结指令并重编绝对跳转目标（保持块布局与块级 CFG）。
fn remove_block_instructions(
    blocks: &mut [BasicBlock],
    removals: &[(usize, usize)],
) {
    if removals.is_empty() {
        return;
    }
    let removals: HashSet<(usize, usize)> = removals.iter().copied().collect();
    let mut old_to_new: Vec<usize> = Vec::new();
    let mut new_len = 0usize;
    for (block_index, block) in blocks.iter_mut().enumerate() {
        let mut kept = Vec::with_capacity(block.instructions.len());
        for (instruction_index, instruction) in std::mem::take(&mut block.instructions)
            .into_iter()
            .enumerate()
        {
            old_to_new.push(new_len);
            if removals.contains(&(block_index, instruction_index)) {
                continue;
            }
            kept.push(instruction);
            new_len += 1;
        }
        block.instructions = kept;
    }
    remap_block_jump_targets(blocks, &old_to_new);
}

/// 和类型声明序的载荷类型与类型形参名，供 Drop 计划按真实变体标签结算。
type SumPayloadShape = (Vec<(String, Vec<MonoType>)>, Vec<String>);

/// 和类型某变体在给定实参下的载荷类型：无参变体无载荷，多参变体以元组承载。
fn sum_variant_payload_type(
    params: &[MonoType],
    param_names: &[String],
    args: &[MonoType],
) -> Option<MonoType> {
    if params.is_empty() {
        return None;
    }
    let concrete: Vec<MonoType> = params
        .iter()
        .map(|param| {
            crate::frontend::core::sema::environment::TypeEnvironment::replace_type_params(
                param,
                param_names,
                args,
            )
        })
        .collect();
    Some(if concrete.len() == 1 {
        concrete.into_iter().next().expect("one concrete param")
    } else {
        MonoType::make_tuple(concrete)
    })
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
        // 与通用 Drop 分支（`emit_release_drops_filtered` 的 `lookup_local(&var)`）同走
        // 当前词法链活动槽查询：循环体在 lowering 的 `symbols` 里比所有权层 `scope_vars`
        // 多一层循环变量作用域，槽上的 `local.scope_depth` 与 `drop.scope_depth` 计数不同源，
        // 硬比 `local.scope_depth == drop.scope_depth + 1` 会把循环内绑定误判为缺槽（E3005）。
        // 发射点位于块 `exit_scope` 之前且语言禁止局部遮蔽，词法链命中的即本绑定所在槽。
        if let Some(slot) = self.lookup_local(&drop.var) {
            if self.cur_locals.get(slot).is_some_and(|local| {
                local.name.as_deref() == Some(drop.var.as_str())
                    && local.origin == Some(self.cur_frame)
            }) {
                return Some(slot);
            }
        }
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
        let local_ty = self.local_value_type(slot);
        let mut planned = self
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
        // 聚合字面量的槽类型查询仍是占位 Tuple(Void,..)，类型别名（如
        // `Option(Owned)`）的槽类型也不含 lowering 可判定的 Drop 结构；含 typed_drops
        // 计划的绑定一律以所有权登记的（已展开别名的）计划类型为准，否则 owning
        // 标志漏建、出口报 E3005。
        if planned.is_none() {
            planned = self
                .release_plan
                .typed_drops
                .values()
                .flatten()
                .find(|drop| drop.var == name)
                .map(|drop| drop.ty.clone());
        }
        let Some(ty) = planned.or(local_ty) else {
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
        if !self.field_needs_drop(ty, self.cur_span)? {
            return Ok(());
        }
        self.set_ownership_flag(name, slot, true, instructions)
    }

    /// Move 进具名槽后若该槽存在 owning 标志，把它置回 true（条件 Drop 守卫下一轮放行）。
    pub(in crate::middle) fn mark_owning_flag_after_write(
        &mut self,
        target: &Operand,
        instructions: &mut Vec<Instruction>,
    ) {
        let Operand::Local(slot) = target else {
            return;
        };
        let Some(local) = self.cur_locals.get(*slot) else {
            return;
        };
        let Some(name) = local.name.clone() else {
            return;
        };
        let depth = local.scope_depth;
        let Some(flag) = self.ownership_flags.get(&(depth, name)).copied() else {
            return;
        };
        instructions.push(Instruction::Load {
            dst: Operand::Local(flag),
            src: Operand::Const(ConstValue::Bool(true)),
            span: self.cur_span,
        });
    }

    pub(in crate::middle) fn set_ownership_flag(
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
        let maybe_unowned = self
            .possibly_unowned_bindings
            .contains(&(self.cur_locals[slot].scope_depth, drop.var.clone()));
        let call = self.typed_drop(Operand::Local(slot), drop.ty.clone(), span)?;
        if !drop.conditional && !maybe_unowned {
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
        // 无 dst 的字节码调用写回槽 0，会覆盖活跃的那个具名局部；
        // 给守卫的 Void 返回值一个独立的 SSA 定义，避免槽 0 被清零。
        let guard_result = self.next_temp_reg();
        self.note_value_type(&guard_result, MonoType::Void);
        instructions.push(Instruction::Call {
            dst: Some(guard_result),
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
        let return_drops = self
            .release_plan
            .consume_return_drops(statement)
            .map_err(|_| {
                ErrorCodeDefinition::ir_internal_error("return Drop 计划被二次消费")
                    .at(self.cur_span)
                    .build()
            })?;
        if let Some(drops) = return_drops {
            let drops = drops.to_vec();
            for drop in drops {
                self.emit_owned_drop(&drop, self.cur_span, instructions)?;
            }
        }
        // 即使 ownership 未登记 return_drops（例如泛型记录字段的 lower-only 聚合
        // helper），仍须在 Ret 前消费该语句的通用释放列表；否则 scope-exit 的
        // typed Drop 会落在 Ret 之后成为死代码。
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
        let target = if let Some(method) = self.lifecycle_method("Dup", &ty, "dup", source_span)? {
            method.target.expect("lifecycle_method checked target")
        } else if let Some(helper) = self.aggregate_dup_helper(&ty, source_span)? {
            helper
        } else {
            return Err(ErrorCodeDefinition::ir_internal_error(
                "Dup 复制点缺少已证明实现（证明事实不得由 lowering 伪造）",
            )
            .at(source_span)
            .build());
        };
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

    /// 反向追踪无人接管的结果。仅撤销无活跃去向的 SSA 转发：普通读取、具名槽、
    /// 真正的返回与循环携带值都保留使用。混合分支按来源判断，不能按 Phi 结果
    /// 的类型给借用或局部读取补析构。
    pub(in crate::middle) fn discarded_call_results(
        &self,
        blocks: &[BasicBlock],
        values: &[ValueInfo],
        pinned: &[(ValueId, usize)],
        return_type: Option<&MonoType>,
    ) -> Result<HashSet<u32>, Diagnostic> {
        // Phi incoming 也是使用；钉子等价于具名绑定额外读取一次，不随转发抵消。
        let mut uses = vec![0usize; values.len()];
        for instruction in blocks.iter().flat_map(|b| &b.instructions) {
            // 只有已确定的 Void 尾表达式不转移所有权，待推导的 lambda 仍保留返回值。
            if matches!(return_type, Some(MonoType::Void))
                && matches!(instruction, Instruction::Ret { .. })
            {
                continue;
            }
            for operand in instruction.use_operands() {
                if let Operand::Value(id) = operand {
                    uses[id.0 as usize] += 1;
                }
            }
        }
        for (id, _) in pinned {
            uses[id.0 as usize] += 1;
        }

        // 块标签按布局递增。逆序只抵消同块 Move 和严格前向 Phi，因而无需迭代，
        // 也不会跨过循环头，把上一轮仍要传递的值当作废弃结果。
        let mut discarded = HashSet::new();
        for block in blocks.iter().rev() {
            for instruction in block.instructions.iter().rev() {
                match instruction {
                    Instruction::Move {
                        dst: Operand::Value(dst),
                        src: Operand::Value(src),
                        ..
                    } if uses[dst.0 as usize] == 0
                        && values[src.0 as usize].defining_block == block.label =>
                    {
                        uses[src.0 as usize] -= 1;
                    }
                    Instruction::Phi {
                        dst: Operand::Value(dst),
                        incoming,
                        ..
                    } if uses[dst.0 as usize] == 0
                        && incoming.iter().all(|(pred, _)| *pred < block.label) =>
                    {
                        for (pred, source) in incoming {
                            let Operand::Value(src) = source else {
                                continue;
                            };
                            // 只回到定义所在的独占前驱；条件出边需要边级释放。
                            if values[src.0 as usize].defining_block == *pred
                                && blocks
                                    .get(*pred)
                                    .is_some_and(|b| b.successors == [block.label])
                            {
                                uses[src.0 as usize] -= 1;
                            }
                        }
                    }
                    _ => {
                        let Some((id, span)) = super::release::call_value_result(instruction)
                        else {
                            continue;
                        };
                        if uses[id as usize] == 0
                            && self.field_needs_drop(&values[id as usize].ty, span)?
                        {
                            discarded.insert(id);
                        }
                    }
                }
            }
        }
        Ok(discarded)
    }

    /// 已确认丢弃的持有者不能继续被 Move/Phi 读取。用 Void 表达这些纯转发的
    /// 空结果，保持原块边界和跳转坐标，其他调用、局部读取及其副作用不变。
    pub(super) fn clear_discarded_transfers(
        blocks: &mut [BasicBlock],
        values: &mut [ValueInfo],
        discarded: &HashSet<u32>,
    ) {
        if discarded.is_empty() {
            return;
        }
        let mut cleared = discarded.clone();
        for block in blocks {
            let phi_count = block
                .instructions
                .iter()
                .take_while(|i| matches!(i, Instruction::Phi { .. }))
                .count();
            for instruction in &mut block.instructions {
                let dst = match instruction {
                    Instruction::Move {
                        dst: Operand::Value(dst),
                        src: Operand::Value(src),
                        ..
                    } if cleared.contains(&src.0) => *dst,
                    Instruction::Phi {
                        dst: Operand::Value(dst),
                        incoming,
                        ..
                    } if incoming.iter().any(
                        |(_, op)| matches!(op, Operand::Value(id) if cleared.contains(&id.0)),
                    ) =>
                    {
                        *dst
                    }
                    Instruction::Ret {
                        value: Some(Operand::Value(id)),
                        span,
                    } if cleared.contains(&id.0) => {
                        *instruction = Instruction::Ret {
                            value: None,
                            span: *span,
                        };
                        continue;
                    }
                    _ => continue,
                };
                cleared.insert(dst.0);
                values[dst.0 as usize].ty = MonoType::Void;
                *instruction = Instruction::Load {
                    dst: Operand::Value(dst),
                    src: Operand::Const(ConstValue::Void),
                    span: instruction.span(),
                };
            }
            // 仍有活跃 Phi 时，它们必须在所有普通指令之前。
            block.instructions[..phi_count].sort_by_key(|i| !matches!(i, Instruction::Phi { .. }));
        }
    }

    /// 泛型记录 Box(T) 的实例字段：模板来自 struct_definitions，按 type_result 的实参替换。
    fn generic_record_field_types(
        &self,
        name: &crate::frontend::core::types::identity::Nominal,
        args: &[MonoType],
    ) -> Option<Vec<MonoType>> {
        let fields = self.struct_fields(name)?;
        let params = self
            .struct_type_params
            .get(name)
            .cloned()
            .unwrap_or_default();
        if !params.is_empty() && params.len() != args.len() {
            return None;
        }
        Some(
            fields
                .iter()
                .map(|field| {
                    let template = MonoType::from(field.ty.clone());
                    if params.is_empty() {
                        template
                    } else {
                        crate::frontend::core::sema::environment::TypeEnvironment::replace_type_params(
                            &template,
                            &params,
                            args,
                        )
                    }
                })
                .collect(),
        )
    }

    pub(in crate::middle) fn field_needs_drop(
        &self,
        ty: &MonoType,
        span: Span,
    ) -> Result<bool, Diagnostic> {
        let explicit = self.lifecycle_method("Drop", ty, "drop", span)?;
        if explicit.is_some() {
            return Ok(true);
        }
        match ty {
            MonoType::Generic { name, args } if name == "Tuple" && !args.is_empty() => {
                for elem in args {
                    if self.field_needs_drop(elem, span)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            MonoType::Generic { name, args } => {
                if let Some(needed) = self.sum_payload_drop_variants(name, args, span)? {
                    return Ok(!needed.is_empty());
                }
                let Some(fields) = self.generic_record_field_types(name, args) else {
                    return Ok(false);
                };
                for field in fields {
                    if self.field_needs_drop(&field, span)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            MonoType::Struct(st) => {
                for field in st.instantiated_fields() {
                    if self.field_needs_drop(&field.ty, span)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            MonoType::TypeRef(name) => {
                let Some(fields) = self
                    .struct_fields(name)
                    .or_else(|| {
                        self.nominal_for_written(name.bare())
                            .and_then(|identity| self.struct_fields(&identity))
                    })
                    .cloned()
                else {
                    return Ok(false);
                };
                for field in fields {
                    if self.field_needs_drop(&MonoType::from(field.ty), span)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            _ => Ok(false),
        }
    }

    fn aggregate_fields(
        &self,
        ty: &MonoType,
    ) -> Option<(Vec<MonoType>, Option<String>)> {
        match ty {
            MonoType::Generic { name, args } if name == "Tuple" && !args.is_empty() => {
                Some((args.clone(), None))
            }
            MonoType::Generic { name, args } => {
                let fields = self.generic_record_field_types(name, args)?;
                Some((fields, Some(name.project())))
            }
            MonoType::Struct(st) => Some((
                st.instantiated_fields()
                    .iter()
                    .map(|field| field.ty.clone())
                    .collect(),
                Some(st.identity.project()),
            )),
            MonoType::TypeRef(name) => {
                let fields = self
                    .struct_fields(name)
                    .or_else(|| {
                        self.nominal_for_written(name.bare())
                            .and_then(|identity| self.struct_fields(&identity))
                    })?
                    .clone();
                Some((
                    fields
                        .into_iter()
                        .map(|field| MonoType::from(field.ty))
                        .collect(),
                    Some(name.project()),
                ))
            }
            _ => None,
        }
    }

    /// 为按字段递归派生的聚合类型生成普通 Drop 调用目标（RFC-009 §1.3/§3.2）。
    /// 若类型还声明了显式用户 Drop，先执行该钩子（字段此时仍存活），再逐字段
    /// 递归 Drop；钩子结果写入独立 Void 局部槽，保留下方字段读取的接收者值。
    fn aggregate_drop_helper(
        &mut self,
        ty: &MonoType,
        explicit_drop: Option<String>,
        span: Span,
    ) -> Result<Option<String>, Diagnostic> {
        if let MonoType::Generic { name, args } = ty {
            if let Some(needed) = self.sum_payload_drop_variants(name, args, span)? {
                if needed.is_empty() || explicit_drop.is_some() {
                    return Ok(None);
                }
                return self.sum_drop_helper(ty, &needed, span).map(Some);
            }
        }
        let Some((fields, _)) = self.aggregate_fields(ty) else {
            return Ok(None);
        };
        let mut needed = Vec::new();
        for (index, field_ty) in fields.into_iter().enumerate() {
            if self.field_needs_drop(&field_ty, span)? {
                needed.push((index, field_ty));
            }
        }
        if needed.is_empty() {
            return Ok(None);
        }
        let name = aggregate_drop_name(ty);
        if self
            .nested_functions
            .iter()
            .any(|function| function.name == name)
        {
            return Ok(Some(name));
        }
        let mut instructions = vec![Instruction::Load {
            dst: Operand::Local(0),
            src: Operand::Arg(0),
            span,
        }];
        let mut locals = vec![LocalSlot::temp_in(ty.clone(), self.cur_frame)];
        if let Some(target) = explicit_drop {
            let result_slot = locals.len();
            locals.push(LocalSlot::temp_in(MonoType::Void, self.cur_frame));
            instructions.push(Instruction::Call {
                dst: Some(Operand::Local(result_slot)),
                func: Operand::Const(ConstValue::String(target)),
                args: vec![Operand::Local(0)],
                span,
                def: None,
            });
        }
        for (index, field_ty) in needed {
            let slot = locals.len();
            locals.push(LocalSlot::temp_in(field_ty.clone(), self.cur_frame));
            instructions.push(Instruction::LoadField {
                dst: Operand::Local(slot),
                src: Operand::Local(0),
                field: index,
                span,
            });
            instructions.push(self.typed_drop(Operand::Local(slot), field_ty, span)?);
        }
        instructions.push(Instruction::Ret { value: None, span });
        self.nested_functions.push(FunctionIR {
            name: name.clone(),
            def: None,
            params: vec![ty.clone()],
            return_type: MonoType::Void,
            body: FunctionBody::Code {
                blocks: partition_blocks(instructions),
                entry: 0,
                locals,
                values: Vec::new(),
                value_slots: Vec::new(),
            },
            generic_params: None,
        });
        Ok(Some(name))
    }

    /// 按类型身份取和类型变体声明（声明序）与类型形参名。
    ///
    /// 先读 typecheck 运输的已导入/本模块登记；未被 use 引入、但由 std 签名引用到的
    /// 声明类型（如 std.ownership 的 Weak.upgrade 返回 Option）回落到注册表导出载荷。
    fn drop_sum_shape(
        &self,
        name: &crate::frontend::core::types::identity::Nominal,
    ) -> Option<SumPayloadShape> {
        if let Some(variants) = self.sum_variants_by_identity.get(name) {
            let param_names = self
                .sum_type_param_names
                .get(name)
                .cloned()
                .unwrap_or_default();
            return Some((variants.clone(), param_names));
        }
        if name.module().is_empty() {
            return None;
        }
        let payload = self
            .registry
            .get(name.module())?
            .exports
            .get(name.bare())?
            .type_payload
            .as_ref()?;
        if payload.sum_variants.is_empty() {
            return None;
        }
        let param_names = payload
            .type_def
            .as_ref()
            .map(|def| def.type_param_names.clone())
            .unwrap_or_default();
        Some((
            payload
                .sum_variants
                .iter()
                .map(|variant| (variant.name.clone(), variant.params.clone()))
                .collect(),
            param_names,
        ))
    }

    /// 返回该和类型中需要 Drop 的变体 `(声明序 tag, 载荷类型)`；非和类型返回 None。
    fn sum_payload_drop_variants(
        &self,
        name: &crate::frontend::core::types::identity::Nominal,
        args: &[MonoType],
        span: Span,
    ) -> Result<Option<Vec<(usize, MonoType)>>, Diagnostic> {
        let Some((variants, param_names)) = self.drop_sum_shape(name) else {
            return Ok(None);
        };
        let mut needed = Vec::new();
        for (index, (_variant, params)) in variants.iter().enumerate() {
            let Some(payload_ty) = sum_variant_payload_type(params, &param_names, args) else {
                continue;
            };
            let payload_ty = self.expand_drop_type_aliases(&payload_ty);
            if self.field_needs_drop(&payload_ty, span)? {
                needed.push((index, payload_ty));
            }
        }
        Ok(Some(needed))
    }

    /// 用 typecheck 运输的绑定类型事实展开变体载荷模板里的类型别名。
    ///
    /// 变体声明模板（如 `owned: (Owned) -> Ticket`）里的 `Owned` 不会经过实参替换，
    /// 而 lower 没有独立别名表；`bindings` 是 sema 同一份 env.vars 快照，这里只读消费。
    fn expand_drop_type_aliases(
        &self,
        ty: &MonoType,
    ) -> MonoType {
        let mut visited = HashSet::new();
        self.expand_drop_type_aliases_at(ty, DROP_ALIAS_DEPTH, &mut visited)
    }

    fn expand_drop_type_aliases_at(
        &self,
        ty: &MonoType,
        depth: usize,
        visited: &mut HashSet<crate::frontend::core::types::identity::Nominal>,
    ) -> MonoType {
        if depth == 0 {
            return ty.clone();
        }
        match ty {
            MonoType::TypeRef(name) => {
                if !visited.insert(name.clone()) {
                    return ty.clone();
                }
                let expanded = self
                    .type_result
                    .as_ref()
                    .and_then(|result| result.bindings.get(name.bare()))
                    .map(|poly| self.expand_drop_type_aliases_at(&poly.body, depth - 1, visited))
                    .unwrap_or_else(|| ty.clone());
                visited.remove(name);
                expanded
            }
            MonoType::Generic { name, args } => MonoType::Generic {
                name: name.clone(),
                args: args
                    .iter()
                    .map(|arg| self.expand_drop_type_aliases_at(arg, depth - 1, visited))
                    .collect(),
            },
            MonoType::Ref { mutable, inner } => MonoType::Ref {
                mutable: *mutable,
                inner: Box::new(self.expand_drop_type_aliases_at(inner, depth - 1, visited)),
            },
            other => other.clone(),
        }
    }

    /// 和类型的聚合 Drop：按注册的声明变体序只结算需要 Drop 的变体载荷。
    fn sum_drop_helper(
        &mut self,
        ty: &MonoType,
        needed: &[(usize, MonoType)],
        span: Span,
    ) -> Result<String, Diagnostic> {
        let name = aggregate_drop_name(ty);
        if self
            .nested_functions
            .iter()
            .any(|function| function.name == name)
        {
            return Ok(name);
        }
        let group = Self::mono_nominal(ty)
            .map(|nominal| nominal.bare().to_string())
            .unwrap_or_default();
        let mut instructions = vec![Instruction::Load {
            dst: Operand::Local(0),
            src: Operand::Arg(0),
            span,
        }];
        let mut locals = vec![LocalSlot::temp_in(ty.clone(), self.cur_frame)];
        for (variant_index, payload_ty) in needed {
            let tag_slot = locals.len();
            locals.push(LocalSlot::temp_in(MonoType::Int(64), self.cur_frame));
            let index_slot = locals.len();
            locals.push(LocalSlot::temp_in(MonoType::Int(64), self.cur_frame));
            let branch_slot = locals.len();
            locals.push(LocalSlot::temp_in(MonoType::Bool, self.cur_frame));
            let payload_slot = locals.len();
            locals.push(LocalSlot::temp_in(payload_ty.clone(), self.cur_frame));
            instructions.push(Instruction::VariantTag {
                dst: Operand::Local(tag_slot),
                obj: Operand::Local(0),
                group: group.clone(),
                span,
            });
            instructions.push(Instruction::Load {
                dst: Operand::Local(index_slot),
                src: Operand::Const(ConstValue::Int(*variant_index as i128)),
                span,
            });
            instructions.push(Instruction::Eq {
                dst: Operand::Local(branch_slot),
                lhs: Operand::Local(tag_slot),
                rhs: Operand::Local(index_slot),
                span,
            });
            let skip_index = instructions.len();
            instructions.push(Instruction::JmpIfNot {
                cond: Operand::Local(branch_slot),
                target: 0,
                span,
            });
            instructions.push(Instruction::VariantPayload {
                dst: Operand::Local(payload_slot),
                obj: Operand::Local(0),
                group: group.clone(),
                span,
            });
            instructions.push(self.typed_drop(
                Operand::Local(payload_slot),
                payload_ty.clone(),
                span,
            )?);
            let skip_target = instructions.len();
            instructions[skip_index] = Instruction::JmpIfNot {
                cond: Operand::Local(branch_slot),
                target: skip_target,
                span,
            };
        }
        instructions.push(Instruction::Ret { value: None, span });
        self.nested_functions.push(FunctionIR {
            name: name.clone(),
            def: None,
            params: vec![ty.clone()],
            return_type: MonoType::Void,
            body: FunctionBody::Code {
                blocks: partition_blocks(instructions),
                entry: 0,
                locals,
                values: Vec::new(),
                value_slots: Vec::new(),
            },
            generic_params: None,
        });
        Ok(name)
    }

    /// 为按字段派生 Dup 的元组生成普通复制函数：逐字段执行已证明的 Dup 并重建聚合。
    fn aggregate_dup_helper(
        &mut self,
        ty: &MonoType,
        span: Span,
    ) -> Result<Option<String>, Diagnostic> {
        let Some((fields, struct_name)) = self.aggregate_fields(ty) else {
            return Ok(None);
        };
        let name = aggregate_dup_name(ty);
        if self
            .nested_functions
            .iter()
            .any(|function| function.name == name)
        {
            return Ok(Some(name));
        }
        let mut instructions = vec![Instruction::Load {
            dst: Operand::Local(0),
            src: Operand::Arg(0),
            span,
        }];
        let mut locals = vec![LocalSlot::temp_in(ty.clone(), self.cur_frame)];
        let mut field_items = Vec::with_capacity(fields.len());
        for (index, field_ty) in fields.iter().enumerate() {
            let slot = locals.len();
            locals.push(LocalSlot::temp_in(field_ty.clone(), self.cur_frame));
            let field = Operand::Local(slot);
            instructions.push(Instruction::LoadField {
                dst: field.clone(),
                src: Operand::Local(0),
                field: index,
                span,
            });
            let target = if field_ty.is_string() || field_ty.is_bytes() || field_ty.is_arc() {
                None
            } else if let Some(method) = self.lifecycle_method("Dup", field_ty, "dup", span)? {
                Some(method.target.expect("lifecycle_method checked target"))
            } else {
                self.aggregate_dup_helper(field_ty, span)?
            };
            if let Some(target) = target {
                instructions.push(Instruction::Call {
                    dst: Some(field.clone()),
                    func: Operand::Const(ConstValue::String(target)),
                    args: vec![field.clone()],
                    span,
                    def: None,
                });
            }
            field_items.push(field);
        }
        let result_slot = locals.len();
        locals.push(LocalSlot::temp_in(ty.clone(), self.cur_frame));
        if let Some(type_name) = struct_name {
            instructions.push(Instruction::CreateStruct {
                dst: Operand::Local(result_slot),
                type_name,
                fields: field_items,
                span,
            });
        } else {
            instructions.push(Instruction::NewTuple {
                dst: Operand::Local(result_slot),
                items: field_items,
                span,
            });
        }
        instructions.push(Instruction::Ret {
            value: Some(Operand::Local(result_slot)),
            span,
        });
        self.nested_functions.push(FunctionIR {
            name: name.clone(),
            def: None,
            params: vec![ty.clone()],
            return_type: ty.clone(),
            body: FunctionBody::Code {
                blocks: partition_blocks(instructions),
                entry: 0,
                locals,
                values: Vec::new(),
                value_slots: Vec::new(),
            },
            generic_params: None,
        });
        Ok(Some(name))
    }

    /// 将一个释放事实降级为普通 Drop 调用；未声明 Drop 的旧类型保持通用 Drop。
    pub(in crate::middle) fn typed_drop(
        &mut self,
        source: Operand,
        ty: MonoType,
        span: Span,
    ) -> Result<Instruction, Diagnostic> {
        Ok(self.typed_drop_with_kind(source, ty, span)?.0)
    }

    /// 与 `typed_drop` 同一降级，附带降级类别：显式用户 Drop 只执行自定义
    /// 副作用钩子，owned 复合存储的 R4 释放仍要由调用方在 SSA 临时值上补通用
    /// `Drop(Value)`；聚合 helper 已递归结算其字段/持有者，不能再套一层通用
    /// Drop，否则同一所有权会被二次释放。
    fn typed_drop_with_kind(
        &mut self,
        source: Operand,
        ty: MonoType,
        span: Span,
    ) -> Result<(Instruction, TypedDropKind), Diagnostic> {
        if let Some(method) = self.lifecycle_method("Drop", &ty, "drop", span)? {
            let target = method.target.expect("lifecycle_method checked target");
            if let Some(helper) = self.aggregate_drop_helper(&ty, Some(target.clone()), span)? {
                return Ok((
                    Instruction::Call {
                        dst: Some(source.clone()),
                        func: Operand::Const(ConstValue::String(helper)),
                        args: vec![source],
                        span,
                        def: None,
                    },
                    // 仍含显式用户 Drop 钩子：SSA 临时值的复合存储句柄由调用方
                    // 紧随补通用 Drop(Value) 释放；helper 内先钩子后字段递归。
                    TypedDropKind::ExplicitUser,
                ));
            }
            return Ok((
                Instruction::Call {
                    dst: Some(source.clone()),
                    func: Operand::Const(ConstValue::String(target)),
                    args: vec![source],
                    span,
                    def: None,
                },
                TypedDropKind::ExplicitUser,
            ));
        }
        if let Some(helper) = self.aggregate_drop_helper(&ty, None, span)? {
            return Ok((
                Instruction::Call {
                    dst: Some(source.clone()),
                    func: Operand::Const(ConstValue::String(helper)),
                    args: vec![source],
                    span,
                    def: None,
                },
                TypedDropKind::AggregateHelper,
            ));
        }
        Ok((
            Instruction::Drop { src: source, span },
            TypedDropKind::Generic,
        ))
    }

    fn is_struct_constructor_target(
        &self,
        target: &str,
    ) -> bool {
        if self
            .nominal_for_written(target)
            .is_some_and(|identity| self.struct_definitions.contains_key(&identity))
        {
            return true;
        }
        self.struct_definitions
            .keys()
            .any(|identity| identity.project() == target || identity.bare() == target)
    }

    /// 只有已证明的 Dup、Consume 移动和丢弃结果执行用户 Drop，普通读取保留活性标记。
    pub(in crate::middle) fn lower_value_drops(
        &mut self,
        blocks: &mut [BasicBlock],
        values: &mut Vec<ValueInfo>,
        discarded_results: &HashSet<u32>,
    ) -> Result<(), Diagnostic> {
        let mut owned_values: HashMap<u32, MonoType> = blocks
            .iter()
            .flat_map(|block| block.instructions.iter())
            .filter_map(|instruction| match instruction {
                Instruction::Call {
                    dst: Some(Operand::Value(id)),
                    ..
                }
                | Instruction::CallDyn {
                    dst: Some(Operand::Value(id)),
                    ..
                } => values
                    .get(id.0 as usize)
                    .map(|info| (id.0, info.ty.clone())),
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
        // Move 把持有者交给目标：Move 到具名局部槽时由该槽的 typed Drop 计划
        // （作用域出口、返回或重赋值守卫）负责那次用户 Drop；Move 到另一个 SSA
        // 值则把持有权交给那个值，最后使用处的 Drop 才该降级成用户 Drop 调用。
        // 分支汇合 Phi 同样在全部入边持有者都来自这条链时接过持有权。沿 Move/Phi
        // 做不动点传递；源上的 Drop(Value) 只留给后端拷贝记账，不能再用户 Drop。
        loop {
            let mut changed = false;
            for block in blocks.iter() {
                for instruction in &block.instructions {
                    match instruction {
                        Instruction::Move {
                            dst: Operand::Value(dst),
                            src: Operand::Value(src),
                            ..
                        } => {
                            if let Some(ty) = owned_values.remove(&src.0) {
                                owned_values.insert(dst.0, ty);
                                changed = true;
                            }
                        }
                        Instruction::Move {
                            dst: Operand::Local(_),
                            src: Operand::Value(src),
                            ..
                        } => {
                            changed |= owned_values.remove(&src.0).is_some();
                        }
                        Instruction::Phi {
                            dst: Operand::Value(dst),
                            incoming,
                            ..
                        } if !owned_values.contains_key(&dst.0) => {
                            let mut ty: Option<MonoType> = None;
                            let mut all_owned = !incoming.is_empty();
                            for (_, operand) in incoming {
                                let Operand::Value(src) = operand else {
                                    all_owned = false;
                                    break;
                                };
                                match owned_values.get(&src.0) {
                                    Some(source_ty) => {
                                        if ty.is_none() {
                                            ty = Some(source_ty.clone());
                                        }
                                    }
                                    None => {
                                        all_owned = false;
                                        break;
                                    }
                                }
                            }
                            if let (true, Some(ty)) = (all_owned, ty) {
                                owned_values.insert(dst.0, ty);
                                changed = true;
                            }
                        }
                        _ => {}
                    }
                }
            }
            if !changed {
                break;
            }
        }

        // 生成聚合的指令会接过操作数的持有权：把这些源沿 Move/Phi 反追出来，
        // 从 owned_values 剔除——聚合负责后续结算，不能按「最后使用」再用户
        // Drop 一遍（for 迭代元素的 StoreIndex 源曾因此多 Drop 一次）。
        let mut aggregate_escaped: HashSet<u32> = HashSet::new();
        for instruction in blocks.iter().flat_map(|block| &block.instructions) {
            let mut mark = |op: &Operand| {
                if let Operand::Value(id) = op {
                    aggregate_escaped.insert(id.0);
                }
            };
            match instruction {
                Instruction::StoreIndex { src, .. }
                | Instruction::StoreField { src, .. }
                | Instruction::Push { src, .. }
                | Instruction::StoreUpvalue { src, .. }
                | Instruction::ArcNew { src, .. }
                | Instruction::RcNew { src, .. }
                | Instruction::ArcClone { src, .. }
                | Instruction::PtrStore { src, .. } => mark(src),
                Instruction::NewTuple { items, .. } => items.iter().for_each(&mut mark),
                Instruction::CreateStruct { fields, .. } => fields.iter().for_each(&mut mark),
                Instruction::Call {
                    func: Operand::Const(ConstValue::String(target)),
                    args,
                    ..
                } if self.is_struct_constructor_target(target) => args.iter().for_each(&mut mark),
                Instruction::NewDict { keys, values, .. } => {
                    keys.iter().for_each(&mut mark);
                    values.iter().for_each(&mut mark);
                }
                Instruction::CreateVariant { payload, .. } => mark(payload),
                Instruction::MakeClosure { env, .. } => env.iter().for_each(&mut mark),
                Instruction::Spawn { closures, .. } => closures.iter().for_each(&mut mark),
                Instruction::SpawnFromList { closures_list, .. } => mark(closures_list),
                _ => {}
            }
        }
        loop {
            let mut changed = false;
            for instruction in blocks.iter().flat_map(|block| &block.instructions) {
                match instruction {
                    Instruction::Move {
                        dst: Operand::Value(dst),
                        src: Operand::Value(src),
                        ..
                    } if aggregate_escaped.contains(&dst.0) => {
                        changed |= aggregate_escaped.insert(src.0);
                    }
                    Instruction::Phi {
                        dst: Operand::Value(dst),
                        incoming,
                        ..
                    } if aggregate_escaped.contains(&dst.0) => {
                        for (_, op) in incoming {
                            if let Operand::Value(id) = op {
                                changed |= aggregate_escaped.insert(id.0);
                            }
                        }
                    }
                    _ => {}
                }
            }
            if !changed {
                break;
            }
        }
        for id in &aggregate_escaped {
            owned_values.remove(id);
        }

        // Drop 展开会改变块内指令数，而 Jmp/JmpIf/JmpIfNot 的 target 仍是
        // 展平后的绝对指令下标；按旧→新下标映射整体重编，避免控制流跳到错位
        // 指令（错位可表现为漏 Drop 或死循环）。
        let mut old_to_new: Vec<usize> = Vec::new();
        let mut new_flat_len = 0usize;
        for block in blocks.iter_mut() {
            let mut expanded = Vec::with_capacity(block.instructions.len());
            for instruction in std::mem::take(&mut block.instructions) {
                old_to_new.push(new_flat_len);
                let Instruction::Drop { src, span } = instruction else {
                    expanded.push(instruction);
                    new_flat_len += 1;
                    continue;
                };
                let ty = match &src {
                    Operand::Value(id) => owned_values.get(&id.0).cloned(),
                    _ => None,
                };
                let Some(ty) = ty else {
                    expanded.push(Instruction::Drop { src, span });
                    new_flat_len += 1;
                    continue;
                };
                let (mut lowered, kind) = self.typed_drop_with_kind(src.clone(), ty, span)?;
                let releases_handle = matches!(kind, TypedDropKind::ExplicitUser);
                // 无 dst 的字节码调用写回槽 0。给 Void 结果独立的 SSA 定义，
                // 既不覆盖活跃局部，也不重复定义被消费的值。
                if let Instruction::Call { dst, .. } = &mut lowered {
                    *dst = Some(Operand::Value(ValueId(values.len() as u32)));
                    values.push(ValueInfo {
                        ty: MonoType::Void,
                        debug_name: None,
                        defining_block: block.label,
                    });
                }
                expanded.push(lowered);
                new_flat_len += 1;
                if releases_handle {
                    // 仅显式用户 Drop 是自定义钩子，不负责释放 owned 复合存储；
                    // SSA 临时值没有局部槽出口兜底，故紧随补通用 Drop(Value) 结算
                    // R4（调用方借用，callee 不接管句柄）。聚合 helper 已完整递归
                    // 结算字段与持有者，不得再追加，否则同一所有权会被二次释放。
                    expanded.push(Instruction::Drop { src, span });
                    new_flat_len += 1;
                }
            }
            block.instructions = expanded;
        }
        if new_flat_len != old_to_new.len() {
            remap_block_jump_targets(blocks, &old_to_new);
        }
        Ok(())
    }
}

/// 单态化前按类型参数 T 的 Move 决策生成泛型函数体时，返回形参不会发 Dup；
/// 调用方却按「实参临时值最后一次使用」释放其 Dup 临时句柄，返回值与该临时值
/// 同一句柄时会重复 Drop。这里从**尚未特化的原泛型函数 IR** 的结构数据流识别
/// 「原样返回第 i 个形参、无复制/其它所有权变换」的函数，并在调用点仅取消该
/// 实参临时值由值释放产生的 typed-drop（换成无副作用 Void Load，指令数/跳转不变）。
///
/// 调用点：单文件在 module_ir 装配后（qualify 前）调用；多文件在 Linking 合并
/// 全部单元 IR 后调用（此时已 qualify，函数表名与调用目标同表）。同一函数可对
/// 已补偿调用重复运行而幂等（值释放 Drop 已被换成 Void Load，不再有匹配目标）。
/// 这是单态化前 T=Move 决策的受限补偿，不是通用泛型所有权重跑：检测失败或
/// 无法追踪原泛型 IR/函数值时 conservatively 不改。
pub(crate) fn reconcile_generic_return_aliases(functions: &mut [FunctionIR]) {
    reconcile_generic_return_aliases_with_mode(functions, true);
}

pub(crate) fn reconcile_generic_return_aliases_with_mode(
    functions: &mut [FunctionIR],
    cleanup_projection_siblings: bool,
) {
    let returns = generic_param_identity_returns(functions, false);
    if returns.is_empty() {
        return;
    }
    if cleanup_projection_siblings {
        let projection_cleanups = generic_projection_cleanup_plans(functions, &returns);
        for function in functions.iter_mut() {
            if let Some(plan) = projection_cleanups.get(&function.name) {
                if let Some(proof) = returns.get(&function.name) {
                    insert_generic_projection_sibling_drops(function, proof.param, plan);
                }
            }
        }
    }
    apply_generic_return_alias_compensation(functions, &returns);
}

fn apply_generic_return_alias_compensation(
    functions: &mut [FunctionIR],
    returns: &HashMap<String, GenericReturnProof>,
) {
    // 只有非返回字段全是无资源纯标量、String 或纯标量自定义 Drop 的投影，
    // caller 的 shell-only Drop 才不会与 callee 的显式资源清理重复；复杂自定义
    // Drop/资源同侪保留既有 cancellation，避免 shell destroyer 二次释放。
    let shell_release_return_functions: HashSet<String> = functions
        .iter()
        .filter(|function| {
            let Some(proof) = returns.get(&function.name) else {
                return false;
            };
            let Some(projected_field) = proof.projection_field else {
                return false;
            };
            let Some(fields) = generic_projection_concrete_fields(function, functions, proof.param)
            else {
                return false;
            };
            fields.iter().enumerate().all(|(index, ty)| {
                index == projected_field
                    || projection_other_field_is_drop_free(ty)
                    || ty.is_string()
                    || projection_simple_custom_drop_target(ty, functions).is_some()
            })
        })
        .map(|function| function.name.clone())
        .collect();
    for function in functions.iter_mut() {
        let FunctionBody::Code { blocks, .. } = &mut function.body else {
            continue;
        };
        // 调用目标可以是直接 Const 函数名，也可以是经 MakeClosure + 无副作用
        // Load/Move/Phi 活动值别名追踪到的函数表泛型函数（含 linked 合并的跨模块函数）。
        let (value_fn_targets, local_fn_targets) = function_value_targets(blocks);
        // 值 id -> 它作为「原样返回形参」实参的调用 span（仅该调用点产生值释放丢弃）
        let mut returned_args: HashMap<u32, Span> = HashMap::new();
        let mut shell_release_args: HashSet<u32> = HashSet::new();
        for block in blocks.iter() {
            for instr in &block.instructions {
                let Some(target) =
                    resolved_call_target(instr, &value_fn_targets, &local_fn_targets)
                else {
                    continue;
                };
                let args = match instr {
                    Instruction::Call { args, .. } | Instruction::CallDyn { args, .. } => args,
                    _ => continue,
                };
                if let Some(proof) = returns.get(&target) {
                    if let Some(Operand::Value(id)) = args.get(proof.param) {
                        returned_args.entry(id.0).or_insert(instr.span());
                        if shell_release_return_functions.contains(&target) {
                            shell_release_args.insert(id.0);
                        }
                    }
                }
            }
        }
        if returned_args.is_empty() {
            continue;
        }
        // 值 -> 全函数内最后一次使用位置（块序展开）
        let mut last_use: HashMap<u32, (usize, usize)> = HashMap::new();
        for (block_idx, block) in blocks.iter().enumerate() {
            for (instr_idx, instr) in block.instructions.iter().enumerate() {
                for operand in instr.use_operands() {
                    if let Operand::Value(id) = operand {
                        if returned_args.contains_key(&id.0) {
                            last_use.insert(id.0, (block_idx, instr_idx));
                        }
                    }
                }
            }
        }
        let mut removals: Vec<(usize, usize)> = Vec::new();
        for (block_idx, block) in blocks.iter_mut().enumerate() {
            let mut instr_idx = 0usize;
            while instr_idx < block.instructions.len() {
                let typed_drop = match &block.instructions[instr_idx] {
                    Instruction::Call {
                        dst: Some(dst @ Operand::Value(_)),
                        func: Operand::Const(ConstValue::String(target)),
                        args,
                        span,
                        ..
                    } if args.len() == 1 && !returns.contains_key(target) => match &args[0] {
                        Operand::Value(id) if returned_args.get(&id.0) == Some(span) => {
                            Some((dst.clone(), id.0, *span))
                        }
                        _ => None,
                    },
                    _ => None,
                };
                let Some((dst, id, span)) = typed_drop else {
                    instr_idx += 1;
                    continue;
                };
                let call_is_last_use = last_use.get(&id) == Some(&(block_idx, instr_idx));
                // 显式用户 Drop 的 SSA 展开为「typed Call + 紧随通用 Drop(Value)」
                // 两步；两者共同占用该值的最后使用，必须成对中和，不能只替换
                // Call 留下通用 Drop，也不能漏判 last_use 而让重复用户 Drop 逃逸。
                let paired_release_is_last_use = last_use.get(&id)
                    == Some(&(block_idx, instr_idx + 1))
                    && matches!(
                        block.instructions.get(instr_idx + 1),
                        Some(Instruction::Drop {
                            src: Operand::Value(drop_id),
                            ..
                        }) if drop_id.0 == id
                    );
                if call_is_last_use || paired_release_is_last_use {
                    block.instructions[instr_idx] = if shell_release_args.contains(&id) {
                        // 字段投影只返回聚合实参中的一个字段：整值 aggregate helper
                        // 会重复消费该字段，必须改为仅释放聚合外壳（AOT 的 Struct
                        // 析构负责其 owned String 字段，不调用嵌套 Move 字段的用户
                        // Drop）；非返回字段的显式 Drop/聚合 helper 已在 callee
                        // 投影清理中结算。VM 的 Drop 占位无副作用。
                        Instruction::Drop {
                            src: Operand::Value(ValueId(id)),
                            span,
                        }
                    } else {
                        Instruction::Load {
                            dst,
                            src: Operand::Const(ConstValue::Void),
                            span,
                        }
                    };
                    if paired_release_is_last_use {
                        removals.push((block_idx, instr_idx + 1));
                        instr_idx += 1;
                    }
                }
                instr_idx += 1;
            }
        }
        // 已分配 value_slots，不再新增 SSA 定义；成对的通用释放直接删除，
        // 同时按旧→新绝对下标重编所有跳转（删点非终结符，块布局不变）。
        remove_block_instructions(blocks, &removals);
    }
}

/// 调用指令的规范目标：直接 Const 函数名，或从函数值操作数追踪到的同单元
/// MakeClosure 目标；无法追踪的间接值返回 None（调用点保守不改）。
fn resolved_call_target(
    instruction: &Instruction,
    value_targets: &HashMap<u32, String>,
    local_targets: &HashMap<usize, String>,
) -> Option<String> {
    let func = match instruction {
        Instruction::Call { func, .. } | Instruction::CallDyn { func, .. } => func,
        _ => return None,
    };
    match func {
        Operand::Const(ConstValue::String(name)) => Some(name.clone()),
        other => function_target_of_operand(other, value_targets, local_targets),
    }
}

/// 函数值操作数 -> 规范函数名；只沿无捕获 MakeClosure、Value/Local 单定义别名
/// 和同目标的 Phi 传播。
fn function_target_of_operand(
    operand: &Operand,
    value_targets: &HashMap<u32, String>,
    local_targets: &HashMap<usize, String>,
) -> Option<String> {
    match operand {
        Operand::Value(id) => value_targets.get(&id.0).cloned(),
        Operand::Local(slot) => local_targets.get(slot).cloned(),
        _ => None,
    }
}

/// 调用者函数内的函数值目标数据流：无捕获 MakeClosure(dst, f) 给出目标 f，
/// Load/Move 从已知目标传播；具名局部只在恰好一次写入时信任。多写入/条件
/// 不同目标/未知来源一律无目标。
fn function_value_targets(blocks: &[BasicBlock]) -> (HashMap<u32, String>, HashMap<usize, String>) {
    let mut local_def_counts: HashMap<usize, usize> = HashMap::new();
    for instr in blocks.iter().flat_map(|block| &block.instructions) {
        for operand in instr.def_operands() {
            if let Operand::Local(slot) = operand {
                *local_def_counts.entry(*slot).or_insert(0) += 1;
            }
        }
    }
    let mut value_targets: HashMap<u32, String> = HashMap::new();
    let mut local_targets: HashMap<usize, String> = HashMap::new();
    loop {
        let mut changed = false;
        for instr in blocks.iter().flat_map(|block| &block.instructions) {
            match instr {
                Instruction::MakeClosure { dst, func, env, .. } if env.is_empty() => {
                    changed |= record_function_target(
                        dst,
                        func.clone(),
                        &local_def_counts,
                        &mut value_targets,
                        &mut local_targets,
                    );
                }
                Instruction::Load { dst, src, .. } | Instruction::Move { dst, src, .. } => {
                    if let Some(target) =
                        function_target_of_operand(src, &value_targets, &local_targets)
                    {
                        changed |= record_function_target(
                            dst,
                            target,
                            &local_def_counts,
                            &mut value_targets,
                            &mut local_targets,
                        );
                    }
                }
                Instruction::Phi { dst, incoming, .. } if matches!(dst, Operand::Value(_)) => {
                    let mut target: Option<String> = None;
                    let mut consistent = !incoming.is_empty();
                    for (_, operand) in incoming {
                        match function_target_of_operand(operand, &value_targets, &local_targets) {
                            Some(candidate) if target.is_none() => target = Some(candidate),
                            Some(candidate) if target.as_deref() == Some(candidate.as_str()) => {}
                            _ => {
                                consistent = false;
                                break;
                            }
                        }
                    }
                    if consistent {
                        if let Some(target) = target {
                            changed |= record_function_target(
                                dst,
                                target,
                                &local_def_counts,
                                &mut value_targets,
                                &mut local_targets,
                            );
                        }
                    }
                }
                _ => {}
            }
        }
        if !changed {
            break;
        }
    }
    (value_targets, local_targets)
}

fn record_function_target(
    dst: &Operand,
    target: String,
    local_def_counts: &HashMap<usize, usize>,
    value_targets: &mut HashMap<u32, String>,
    local_targets: &mut HashMap<usize, String>,
) -> bool {
    match dst {
        Operand::Value(id) => value_targets.insert(id.0, target).is_none(),
        Operand::Local(slot) if local_def_counts.get(slot) == Some(&1) => {
            local_targets.insert(*slot, target).is_none()
        }
        _ => false,
    }
}

/// 泛型函数可达块内，从形参槽出发沿 Load/Move/Phi 与单次定义具名局部别名传播
/// 「这个 SSA 值/局部来自第几个形参」。参数槽被重写或函数体非 Code 返回 None。
struct GenericParamOrigins {
    reachable: Vec<bool>,
    value_origins: HashMap<u32, usize>,
    local_origins: HashMap<usize, usize>,
    param_count: usize,
}

fn generic_param_origins(function: &FunctionIR) -> Option<GenericParamOrigins> {
    function.generic_params.as_ref()?;
    let FunctionBody::Code { blocks, entry, .. } = &function.body else {
        return None;
    };
    let param_count = function.params.len();
    if param_count == 0 {
        return None;
    }
    // 只统计从入口可达的块：多形参泛型体带一个不可达的空 Ret 块，不得据此否定恒等返回。
    let label_to_index: HashMap<usize, usize> = blocks
        .iter()
        .enumerate()
        .map(|(index, block)| (block.label, index))
        .collect();
    let mut reachable = vec![false; blocks.len()];
    let mut stack = vec![*entry];
    while let Some(label) = stack.pop() {
        let Some(&index) = label_to_index.get(&label) else {
            continue;
        };
        if reachable[index] {
            continue;
        }
        reachable[index] = true;
        stack.extend(blocks[index].successors.iter().copied());
    }
    let reachable_blocks: Vec<&BasicBlock> = blocks
        .iter()
        .enumerate()
        .filter_map(|(index, block)| reachable[index].then_some(block))
        .collect();
    // 形参槽初始来源=自身；具名局部只在「全函数恰好一次写入且来源可追踪」时
    // 才继承来源（多分支/循环/重赋值/未知来源一律不计，保持保守）。
    let mut local_origins: HashMap<usize, usize> =
        (0..param_count).map(|index| (index, index)).collect();
    let mut local_def_counts: HashMap<usize, usize> = HashMap::new();
    let mut overwrites_param = false;
    for instr in reachable_blocks.iter().flat_map(|b| &b.instructions) {
        for operand in instr.def_operands() {
            if let Operand::Local(slot) = operand {
                *local_def_counts.entry(*slot).or_insert(0) += 1;
                if *slot < param_count {
                    overwrites_param = true;
                }
            }
        }
    }
    if overwrites_param {
        return None;
    }
    let mut origins: HashMap<u32, usize> = HashMap::new();
    loop {
        let mut changed = false;
        for instr in reachable_blocks.iter().flat_map(|b| &b.instructions) {
            match instr {
                Instruction::Load {
                    dst: Operand::Value(id),
                    src: Operand::Local(slot),
                    ..
                }
                | Instruction::Move {
                    dst: Operand::Value(id),
                    src: Operand::Local(slot),
                    ..
                } => {
                    if let Some(origin) = local_origins.get(slot).copied() {
                        if origins.insert(id.0, origin).is_none() {
                            changed = true;
                        }
                    }
                }
                Instruction::Load {
                    dst: Operand::Local(slot),
                    src,
                    ..
                }
                | Instruction::Move {
                    dst: Operand::Local(slot),
                    src,
                    ..
                } => {
                    if local_def_counts.get(slot) == Some(&1) {
                        let origin = match src {
                            Operand::Local(src_slot) => local_origins.get(src_slot).copied(),
                            Operand::Value(src_value) => origins.get(&src_value.0).copied(),
                            _ => None,
                        };
                        if let Some(origin) = origin {
                            if local_origins.insert(*slot, origin).is_none() {
                                changed = true;
                            }
                        }
                    }
                }
                Instruction::Move {
                    dst: Operand::Value(id),
                    src: Operand::Value(src),
                    ..
                } => {
                    if let Some(origin) = origins.get(&src.0).copied() {
                        if origins.insert(id.0, origin).is_none() {
                            changed = true;
                        }
                    }
                }
                Instruction::Phi {
                    dst: Operand::Value(id),
                    incoming,
                    ..
                } => {
                    let mut origin = None;
                    let mut consistent = !incoming.is_empty();
                    for (_, operand) in incoming {
                        let candidate = match operand {
                            Operand::Value(v) => origins.get(&v.0).copied(),
                            Operand::Local(slot) => local_origins.get(slot).copied(),
                            _ => None,
                        };
                        match candidate {
                            Some(index) if origin.is_none() => origin = Some(index),
                            Some(index) if origin == Some(index) => {}
                            _ => {
                                consistent = false;
                                break;
                            }
                        }
                    }
                    if consistent {
                        if let Some(index) = origin {
                            if origins.insert(id.0, index).is_none() {
                                changed = true;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if !changed {
            break;
        }
    }
    Some(GenericParamOrigins {
        reachable,
        value_origins: origins,
        local_origins,
        param_count,
    })
}

/// 从原泛型函数 IR 逐值追踪「直接/经无副作用 Move/Phi 或单次定义具名局部别名传递
/// 等于第 i 个形参」的返回值；任一返回不是同一形参、参数槽被重写、派生值流经
/// 多赋值/未知来源，或参数派生值参与其它指令（复制/调用/写入）即放弃。
#[derive(Clone, Copy)]
struct GenericReturnProof {
    param: usize,
    projection_field: Option<usize>,
}

fn generic_param_identity_returns(
    functions: &[FunctionIR],
    allow_aggregate_custom_siblings: bool,
) -> HashMap<String, GenericReturnProof> {
    let mut result = HashMap::new();
    for function in functions {
        let Some(flow) = generic_param_origins(function) else {
            continue;
        };
        let FunctionBody::Code { blocks, .. } = &function.body else {
            continue;
        };
        let param_count = flow.param_count;
        let origins = &flow.value_origins;
        let local_origins = &flow.local_origins;
        let reachable_blocks: Vec<&BasicBlock> = blocks
            .iter()
            .enumerate()
            .filter_map(|(index, block)| flow.reachable[index].then_some(block))
            .collect();
        // match 的多臂分派会为「未命中」生成一个结构性可达的兜底块：返回入口处
        // Load Const(Void) 的占位值（类型检查已证 match 穷尽）。非 Void 返回类型的
        // 泛型恒等判定不能把该不可达兜底当成真实返回来源。
        let void_sentinels: HashSet<u32> = if matches!(function.return_type, MonoType::Void) {
            HashSet::new()
        } else {
            reachable_blocks
                .iter()
                .flat_map(|b| &b.instructions)
                .filter_map(|instr| match instr {
                    Instruction::Load {
                        dst: Operand::Value(id),
                        src: Operand::Const(ConstValue::Void),
                        ..
                    } => Some(id.0),
                    _ => None,
                })
                .collect()
        };
        let mut returned: Option<usize> = None;
        let mut valid = true;
        let mut saw_return = false;
        for instr in reachable_blocks.iter().flat_map(|b| &b.instructions) {
            match instr {
                Instruction::Load { .. } | Instruction::Move { .. } | Instruction::Phi { .. } => {}
                Instruction::Ret {
                    value: Some(operand),
                    ..
                } => {
                    if match operand {
                        Operand::Value(v) => void_sentinels.contains(&v.0),
                        Operand::Const(ConstValue::Void) => {
                            !matches!(function.return_type, MonoType::Void)
                        }
                        _ => false,
                    } {
                        continue;
                    }
                    saw_return = true;
                    let origin = match operand {
                        Operand::Value(v) => origins.get(&v.0).copied(),
                        Operand::Local(slot) => local_origins.get(slot).copied(),
                        _ => None,
                    };
                    match (returned, origin) {
                        (None, Some(index)) => returned = Some(index),
                        (Some(a), Some(b)) if a == b => {}
                        _ => valid = false,
                    }
                }
                Instruction::Ret { value: None, .. } => valid = false,
                _ => {
                    if instr.use_operands().iter().any(|op| match op {
                        Operand::Value(v) => origins.contains_key(&v.0),
                        Operand::Local(slot) => local_origins.contains_key(slot),
                        _ => false,
                    }) {
                        valid = false;
                    }
                }
            }
        }
        let scalar_returned = if valid && saw_return {
            returned.filter(|index| *index < param_count)
        } else {
            None
        };
        if let Some(index) = scalar_returned {
            result.insert(
                function.name.clone(),
                GenericReturnProof {
                    param: index,
                    projection_field: None,
                },
            );
        } else if let Some((index, projection_field)) = generic_aggregate_return_param(
            function,
            &flow,
            functions,
            allow_aggregate_custom_siblings,
        ) {
            result.insert(
                function.name.clone(),
                GenericReturnProof {
                    param: index,
                    projection_field,
                },
            );
        }
    }
    result
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum AggregateReturnKind {
    Tuple,
    Struct(String),
    Variant { group: String, variant: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ParamReturnTree {
    Param(usize),
    /// 单字段记录的按值形参经 LoadField 投影出的可移动字段；仅 field 0 受支持。
    Projection {
        param: usize,
        field: usize,
    },
    Aggregate {
        kind: AggregateReturnKind,
        slots: BTreeMap<usize, ParamReturnTree>,
    },
}

fn return_tree_for_operand(
    operand: &Operand,
    flow: &GenericParamOrigins,
    value_trees: &HashMap<u32, ParamReturnTree>,
) -> Option<ParamReturnTree> {
    match operand {
        Operand::Value(id) => value_trees.get(&id.0).cloned(),
        Operand::Local(slot) => flow
            .local_origins
            .get(slot)
            .copied()
            .map(ParamReturnTree::Param),
        _ => None,
    }
}

fn record_return_tree(
    id: u32,
    tree: ParamReturnTree,
    mut children: Vec<u32>,
    value_trees: &mut HashMap<u32, ParamReturnTree>,
    tree_children: &mut HashMap<u32, Vec<u32>>,
) -> bool {
    let mut changed = false;
    if value_trees.get(&id) != Some(&tree) {
        value_trees.insert(id, tree);
        changed = true;
    }
    children.sort_unstable();
    children.dedup();
    if !children.is_empty() && tree_children.get(&id) != Some(&children) {
        tree_children.insert(id, children);
        changed = true;
    }
    changed
}

fn collect_return_tree_params(
    tree: &ParamReturnTree,
    params: &mut Vec<usize>,
) {
    match tree {
        ParamReturnTree::Param(index) => params.push(*index),
        ParamReturnTree::Projection { param, .. } => params.push(*param),
        ParamReturnTree::Aggregate { slots, .. } => {
            for child in slots.values() {
                collect_return_tree_params(child, params);
            }
        }
    }
}

/// 字段投影返回时，其余未返回字段必须是不承载 Drop 的纯标量（或纯标量元组）；
/// 这是 lower 的 field_needs_drop 对这些无资源形态的直接判定，保守排除了
/// 泛型字段、String、自定义/嵌套 Drop 与未知名义类型。
fn projection_other_field_is_drop_free(ty: &MonoType) -> bool {
    match ty {
        MonoType::Int(_)
        | MonoType::Bool
        | MonoType::Float(_)
        | MonoType::Void
        | MonoType::Never => true,
        MonoType::Literal { base_type, .. } => projection_other_field_is_drop_free(base_type),
        MonoType::Refined { base, .. } => projection_other_field_is_drop_free(base),
        MonoType::Generic { name, args } if name == "Tuple" && !args.is_empty() => {
            args.iter().all(projection_other_field_is_drop_free)
        }
        _ => false,
    }
}

/// 自定义 Drop 同侪的 ...drop 实现目标（类型声明必须唯一）。
fn projection_custom_drop_target(
    ty: &MonoType,
    functions: &[FunctionIR],
) -> Option<String> {
    let MonoType::TypeRef(name) = ty else {
        return None;
    };
    let bare = name.bare();
    let drop_suffix = format!(".{bare}.drop");
    let targets: Vec<&FunctionIR> = functions
        .iter()
        .filter(|function| {
            function.name == format!("{bare}.drop") || function.name.ends_with(&drop_suffix)
        })
        .collect();
    if targets.len() != 1 {
        return None;
    }
    let type_suffix = format!(".{bare}");
    let declarations: Vec<&FunctionIR> = functions
        .iter()
        .filter(|function| {
            matches!(function.body, FunctionBody::TypeDecl { .. })
                && (function.name == bare || function.name.ends_with(&type_suffix))
        })
        .collect();
    if declarations.len() != 1 {
        return None;
    }
    Some(targets[0].name.clone())
}

/// 窄形自定义 Drop 同侪：类型只含无资源纯标量字段，直接调用钩子即可。
fn projection_simple_custom_drop_target(
    ty: &MonoType,
    functions: &[FunctionIR],
) -> Option<String> {
    let target = projection_custom_drop_target(ty, functions)?;
    let MonoType::TypeRef(name) = ty else {
        return None;
    };
    let bare = name.bare();
    let type_suffix = format!(".{bare}");
    let declaration = functions.iter().find(|function| {
        matches!(function.body, FunctionBody::TypeDecl { .. })
            && (function.name == bare || function.name.ends_with(&type_suffix))
    })?;
    let FunctionBody::TypeDecl { body } = &declaration.body else {
        return None;
    };
    body.fields
        .iter()
        .filter(|field| !field.is_method)
        .all(|field| projection_other_field_is_drop_free(&field.ty))
        .then_some(target)
}

fn projection_sibling_is_supported(
    ty: &MonoType,
    functions: &[FunctionIR],
) -> bool {
    projection_other_field_is_drop_free(ty)
        || ty.is_string()
        || projection_simple_custom_drop_target(ty, functions).is_some()
}

fn projection_aggregate_sibling_is_supported(
    ty: &MonoType,
    functions: &[FunctionIR],
) -> bool {
    projection_sibling_is_supported(ty, functions)
        || projection_custom_drop_target(ty, functions).is_some()
}

/// 返回形参经单层或无嵌套聚合构造原样转移的受限证明：仅接受新聚合值中
/// 恰好出现一次同一形参来源，并按槽位记录来源树；若同一形参出现多次、不同
/// 参数/分支来源不同或聚合值/形参被其它指令消费则返回 None（保守）。
fn generic_aggregate_return_param(
    function: &FunctionIR,
    flow: &GenericParamOrigins,
    functions: &[FunctionIR],
    allow_aggregate_custom_siblings: bool,
) -> Option<(usize, Option<usize>)> {
    let FunctionBody::Code { blocks, .. } = &function.body else {
        return None;
    };
    let reachable_blocks: Vec<&BasicBlock> = blocks
        .iter()
        .enumerate()
        .filter_map(|(index, block)| flow.reachable[index].then_some(block))
        .collect();
    // 单数据字段类型声明被 lower 的构造器调用 foo(x) 直接返回承载字段的记录。
    let record_constructors: HashSet<String> = functions
        .iter()
        .filter_map(|candidate| {
            let FunctionBody::TypeDecl { body } = &candidate.body else {
                return None;
            };
            (body.fields.len() == 1 && !body.fields[0].is_method).then(|| candidate.name.clone())
        })
        .collect();
    let record_field_types: Vec<(String, Vec<MonoType>)> = functions
        .iter()
        .filter_map(|candidate| {
            let FunctionBody::TypeDecl { body } = &candidate.body else {
                return None;
            };
            let fields: Vec<MonoType> = body
                .fields
                .iter()
                .filter(|field| !field.is_method)
                .map(|field| field.ty.clone())
                .collect();
            (!fields.is_empty()).then(|| (candidate.name.clone(), fields))
        })
        .collect();
    let sibling_is_supported = |ty: &MonoType| {
        projection_sibling_is_supported(ty, functions)
            || (allow_aggregate_custom_siblings
                && projection_aggregate_sibling_is_supported(ty, functions))
    };
    let param_projection_is_supported = |origin: usize, field: usize| -> bool {
        let Some(param) = function.params.get(origin) else {
            return false;
        };
        let bare = match param {
            MonoType::Generic { name, .. } | MonoType::TypeRef(name) => name.bare(),
            _ => return false,
        };
        record_field_types.iter().any(|(name, fields)| {
            name.rsplit('.').next() == Some(bare)
                && field < fields.len()
                && fields
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| *index != field)
                    .all(|(_, ty)| sibling_is_supported(ty))
        })
    };
    let mut value_trees: HashMap<u32, ParamReturnTree> = flow
        .value_origins
        .iter()
        .map(|(id, origin)| (*id, ParamReturnTree::Param(*origin)))
        .collect();
    let mut tree_children: HashMap<u32, Vec<u32>> = HashMap::new();
    loop {
        let mut changed = false;
        for instr in reachable_blocks
            .iter()
            .flat_map(|block| &block.instructions)
        {
            match instr {
                Instruction::Move {
                    dst: Operand::Value(id),
                    src,
                    ..
                } => {
                    if let Some(tree) = return_tree_for_operand(src, flow, &value_trees) {
                        let children = match src {
                            Operand::Value(value) => {
                                tree_children.get(&value.0).cloned().unwrap_or_default()
                            }
                            _ => Vec::new(),
                        };
                        changed |= record_return_tree(
                            id.0,
                            tree,
                            children,
                            &mut value_trees,
                            &mut tree_children,
                        );
                    }
                }
                Instruction::Phi {
                    dst: Operand::Value(id),
                    incoming,
                    ..
                } => {
                    let mut tree: Option<ParamReturnTree> = None;
                    let mut consistent = !incoming.is_empty();
                    let mut children = Vec::new();
                    for (_, operand) in incoming {
                        match return_tree_for_operand(operand, flow, &value_trees) {
                            Some(candidate) if tree.is_none() => tree = Some(candidate),
                            Some(candidate) if tree.as_ref() == Some(&candidate) => {}
                            _ => {
                                consistent = false;
                                break;
                            }
                        }
                        if let Operand::Value(value) = operand {
                            if let Some(child) = tree_children.get(&value.0) {
                                children.extend(child.iter().copied());
                            }
                        }
                    }
                    if consistent {
                        if let Some(tree) = tree {
                            changed |= record_return_tree(
                                id.0,
                                tree,
                                children,
                                &mut value_trees,
                                &mut tree_children,
                            );
                        }
                    }
                }
                Instruction::LoadField {
                    dst: Operand::Value(id),
                    src,
                    field,
                    ..
                } => {
                    if let Some(ParamReturnTree::Param(origin)) =
                        return_tree_for_operand(src, flow, &value_trees)
                    {
                        if param_projection_is_supported(origin, *field) {
                            let children = match src {
                                Operand::Value(value) => vec![value.0],
                                _ => Vec::new(),
                            };
                            changed |= record_return_tree(
                                id.0,
                                ParamReturnTree::Projection {
                                    param: origin,
                                    field: *field,
                                },
                                children,
                                &mut value_trees,
                                &mut tree_children,
                            );
                        }
                    }
                }
                Instruction::NewTuple {
                    dst: Operand::Value(id),
                    items,
                    ..
                } => {
                    let mut slots = BTreeMap::new();
                    let mut children = Vec::new();
                    for (slot, operand) in items.iter().enumerate() {
                        if let Some(tree) = return_tree_for_operand(operand, flow, &value_trees) {
                            slots.insert(slot, tree);
                            if let Operand::Value(value) = operand {
                                children.push(value.0);
                            }
                        }
                    }
                    if !slots.is_empty() {
                        changed |= record_return_tree(
                            id.0,
                            ParamReturnTree::Aggregate {
                                kind: AggregateReturnKind::Tuple,
                                slots,
                            },
                            children,
                            &mut value_trees,
                            &mut tree_children,
                        );
                    }
                }
                Instruction::CreateStruct {
                    dst: Operand::Value(id),
                    type_name,
                    fields,
                    ..
                } => {
                    let mut slots = BTreeMap::new();
                    let mut children = Vec::new();
                    for (slot, operand) in fields.iter().enumerate() {
                        if let Some(tree) = return_tree_for_operand(operand, flow, &value_trees) {
                            slots.insert(slot, tree);
                            if let Operand::Value(value) = operand {
                                children.push(value.0);
                            }
                        }
                    }
                    if !slots.is_empty() {
                        changed |= record_return_tree(
                            id.0,
                            ParamReturnTree::Aggregate {
                                kind: AggregateReturnKind::Struct(type_name.clone()),
                                slots,
                            },
                            children,
                            &mut value_trees,
                            &mut tree_children,
                        );
                    }
                }
                Instruction::CreateVariant {
                    dst: Operand::Value(id),
                    group,
                    variant,
                    payload,
                    ..
                } => {
                    if let Some(child_tree) = return_tree_for_operand(payload, flow, &value_trees) {
                        let mut slots = BTreeMap::new();
                        slots.insert(0, child_tree);
                        let children = match payload {
                            Operand::Value(value) => vec![value.0],
                            _ => Vec::new(),
                        };
                        changed |= record_return_tree(
                            id.0,
                            ParamReturnTree::Aggregate {
                                kind: AggregateReturnKind::Variant {
                                    group: group.clone(),
                                    variant: *variant,
                                },
                                slots,
                            },
                            children,
                            &mut value_trees,
                            &mut tree_children,
                        );
                    }
                }
                Instruction::Call {
                    dst: Some(Operand::Value(id)),
                    func: Operand::Const(ConstValue::String(target)),
                    args,
                    ..
                } if record_constructors.contains(target)
                    || record_field_types
                        .iter()
                        .any(|(name, fields)| name == target && fields.len() == args.len()) =>
                {
                    let fields = record_field_types
                        .iter()
                        .find(|(name, _)| name == target)
                        .map(|(_, fields)| fields);
                    if fields.is_none_or(|fields| fields.len() == args.len()) {
                        let mut slots = BTreeMap::new();
                        let mut children = Vec::new();
                        let mut supported = true;
                        for (slot, operand) in args.iter().enumerate() {
                            if let Some(tree) = return_tree_for_operand(operand, flow, &value_trees)
                            {
                                slots.insert(slot, tree);
                                if let Operand::Value(value) = operand {
                                    children.push(value.0);
                                }
                            } else if fields
                                .is_some_and(|fields| !sibling_is_supported(&fields[slot]))
                            {
                                supported = false;
                                break;
                            }
                        }
                        if supported && !slots.is_empty() {
                            changed |= record_return_tree(
                                id.0,
                                ParamReturnTree::Aggregate {
                                    kind: AggregateReturnKind::Struct(target.clone()),
                                    slots,
                                },
                                children,
                                &mut value_trees,
                                &mut tree_children,
                            );
                        }
                    }
                }
                _ => {}
            }
        }
        if !changed {
            break;
        }
    }
    let void_sentinels: HashSet<u32> = if matches!(function.return_type, MonoType::Void) {
        HashSet::new()
    } else {
        reachable_blocks
            .iter()
            .flat_map(|block| &block.instructions)
            .filter_map(|instr| match instr {
                Instruction::Load {
                    dst: Operand::Value(id),
                    src: Operand::Const(ConstValue::Void),
                    ..
                } => Some(id.0),
                _ => None,
            })
            .collect()
    };
    let mut returned_root: Option<ParamReturnTree> = None;
    let mut returned_values: HashSet<u32> = HashSet::new();
    let mut saw_return = false;
    for instr in reachable_blocks
        .iter()
        .flat_map(|block| &block.instructions)
    {
        match instr {
            Instruction::Ret {
                value: Some(operand),
                ..
            } => {
                if match operand {
                    Operand::Value(value) => void_sentinels.contains(&value.0),
                    Operand::Const(ConstValue::Void) => {
                        !matches!(function.return_type, MonoType::Void)
                    }
                    _ => false,
                } {
                    continue;
                }
                saw_return = true;
                let tree = return_tree_for_operand(operand, flow, &value_trees)?;
                match &returned_root {
                    None => returned_root = Some(tree),
                    Some(existing) if existing == &tree => {}
                    Some(_) => return None,
                }
                if let Operand::Value(value) = operand {
                    returned_values.insert(value.0);
                }
            }
            Instruction::Ret { value: None, .. } => return None,
            _ => {}
        }
    }
    if !saw_return {
        return None;
    }
    let root = returned_root?;
    if !matches!(
        root,
        ParamReturnTree::Aggregate { .. } | ParamReturnTree::Projection { .. }
    ) {
        return None;
    }
    let mut params = Vec::new();
    collect_return_tree_params(&root, &mut params);
    if params.len() != 1 {
        return None;
    }
    // 只有从最终返回值沿聚合构造子值可到达的节点才允许消费形参来源值。
    let mut allowed_nodes = returned_values;
    let mut stack: Vec<u32> = allowed_nodes.iter().copied().collect();
    while let Some(id) = stack.pop() {
        if let Some(children) = tree_children.get(&id) {
            for child in children {
                if allowed_nodes.insert(*child) {
                    stack.push(*child);
                }
            }
        }
    }
    for instr in reachable_blocks
        .iter()
        .flat_map(|block| &block.instructions)
    {
        if !instr
            .use_operands()
            .iter()
            .any(|operand| return_tree_for_operand(operand, flow, &value_trees).is_some())
        {
            continue;
        }
        match instr {
            Instruction::Load { .. }
            | Instruction::Drop { .. }
            | Instruction::Move { .. }
            | Instruction::Phi { .. }
            | Instruction::Ret { .. } => {}
            Instruction::LoadField {
                dst: Operand::Value(id),
                ..
            } => {
                if !allowed_nodes.contains(&id.0) {
                    return None;
                }
            }
            Instruction::NewTuple {
                dst: Operand::Value(id),
                ..
            }
            | Instruction::CreateVariant {
                dst: Operand::Value(id),
                ..
            }
            | Instruction::CreateStruct {
                dst: Operand::Value(id),
                ..
            } => {
                if !allowed_nodes.contains(&id.0) {
                    return None;
                }
            }
            Instruction::Call {
                dst: Some(Operand::Value(id)),
                func: Operand::Const(ConstValue::String(target)),
                args,
                ..
            } if (record_constructors.contains(target) && args.len() == 1)
                || record_field_types
                    .iter()
                    .any(|(name, fields)| name == target && fields.len() == args.len()) =>
            {
                if !allowed_nodes.contains(&id.0) {
                    return None;
                }
            }
            _ => return None,
        }
    }
    let projection_field = match &root {
        ParamReturnTree::Projection { field, .. } => Some(*field),
        _ => None,
    };
    Some((params[0], projection_field))
}

type ProjectionSiblingCleanup = (usize, MonoType, Option<String>);

fn generic_projection_cleanup_plans(
    functions: &[FunctionIR],
    returns: &HashMap<String, GenericReturnProof>,
) -> HashMap<String, Vec<ProjectionSiblingCleanup>> {
    let mut plans = HashMap::new();
    for function in functions {
        let Some(proof) = returns.get(&function.name) else {
            continue;
        };
        let Some(projected_field) = proof.projection_field else {
            continue;
        };
        if let Some(plan) = generic_projection_sibling_cleanup_plan(
            function,
            functions,
            proof.param,
            projected_field,
        ) {
            if !plan.is_empty() {
                plans.insert(function.name.clone(), plan);
            }
        }
    }
    plans
}

fn generic_projection_concrete_fields(
    function: &FunctionIR,
    functions: &[FunctionIR],
    param_index: usize,
) -> Option<Vec<MonoType>> {
    let MonoType::Generic { name, args } = function.params.get(param_index)? else {
        return None;
    };
    let bare = name.bare();
    let declaration = functions.iter().find(|candidate| {
        matches!(candidate.body, FunctionBody::TypeDecl { .. })
            && candidate.name.rsplit('.').next() == Some(bare)
    })?;
    let FunctionBody::TypeDecl { body } = &declaration.body else {
        return None;
    };
    let param_names = declaration.generic_params.clone().unwrap_or_default();
    let fields: Vec<MonoType> = body
        .fields
        .iter()
        .filter(|field| !field.is_method)
        .map(|field| {
            if param_names.len() == args.len() {
                crate::frontend::core::sema::environment::TypeEnvironment::replace_type_params(
                    &field.ty,
                    &param_names,
                    args,
                )
            } else {
                field.ty.clone()
            }
        })
        .collect();
    Some(fields)
}

fn generic_projection_sibling_cleanup_plan(
    function: &FunctionIR,
    functions: &[FunctionIR],
    param_index: usize,
    projected_field: usize,
) -> Option<Vec<ProjectionSiblingCleanup>> {
    let fields = generic_projection_concrete_fields(function, functions, param_index)?;
    if projected_field >= fields.len() {
        return None;
    }
    let mut plan = Vec::new();
    for (index, ty) in fields.iter().enumerate() {
        if index == projected_field || projection_other_field_is_drop_free(ty) {
            continue;
        }
        if ty.is_string() {
            plan.push((index, ty.clone(), None));
            continue;
        }
        let target = projection_simple_custom_drop_target(ty, functions)?;
        plan.push((index, ty.clone(), Some(target)));
    }
    Some(plan)
}

fn insert_generic_projection_sibling_drops(
    function: &mut FunctionIR,
    param_index: usize,
    plan: &[ProjectionSiblingCleanup],
) {
    if plan.is_empty() {
        return;
    }
    let FunctionBody::Code { locals, .. } = &mut function.body else {
        return;
    };
    let mut steps = Vec::with_capacity(plan.len());
    for (field, ty, target) in plan {
        let slot = locals.len();
        locals.push(LocalSlot::temp(ty.clone()));
        let temp = Operand::Local(slot);
        let drop = if let Some(target) = target {
            Instruction::Call {
                dst: Some(temp.clone()),
                func: Operand::Const(ConstValue::String(target.clone())),
                args: vec![temp],
                span: Span::dummy(),
                def: None,
            }
        } else {
            Instruction::Drop {
                src: temp,
                span: Span::dummy(),
            }
        };
        steps.push((*field, slot, drop));
    }
    insert_projection_cleanup_steps(function, param_index, &steps);
}

fn insert_projection_cleanup_steps(
    function: &mut FunctionIR,
    param_index: usize,
    steps: &[(usize, usize, Instruction)],
) {
    if steps.is_empty() {
        return;
    }
    let FunctionBody::Code { blocks, .. } = &mut function.body else {
        return;
    };
    let mut old_to_new = Vec::new();
    let mut new_len = 0usize;
    for block in blocks.iter_mut() {
        let mut out = Vec::new();
        for instruction in std::mem::take(&mut block.instructions) {
            old_to_new.push(new_len);
            if matches!(instruction, Instruction::Ret { .. }) {
                let span = instruction.span();
                for (field, slot, drop) in steps {
                    out.push(Instruction::LoadField {
                        dst: Operand::Local(*slot),
                        src: Operand::Local(param_index),
                        field: *field,
                        span,
                    });
                    new_len += 1;
                    out.push(drop.clone());
                    new_len += 1;
                }
            }
            out.push(instruction);
            new_len += 1;
        }
        block.instructions = out;
    }
    remap_block_jump_targets(blocks, &old_to_new);
}

fn generic_typed_projection_cleanup_plans(
    functions: &[FunctionIR],
    returns: &HashMap<String, GenericReturnProof>,
) -> HashMap<String, Vec<(usize, MonoType)>> {
    let mut plans = HashMap::new();
    for function in functions {
        let Some(proof) = returns.get(&function.name) else {
            continue;
        };
        let Some(projected_field) = proof.projection_field else {
            continue;
        };
        let Some(fields) = generic_projection_concrete_fields(function, functions, proof.param)
        else {
            continue;
        };
        let mut plan = Vec::new();
        for (index, ty) in fields.iter().enumerate() {
            if index == projected_field || projection_other_field_is_drop_free(ty) {
                continue;
            }
            if !projection_aggregate_sibling_is_supported(ty, functions) {
                plan.clear();
                break;
            }
            plan.push((index, ty.clone()));
        }
        if !plan.is_empty() {
            plans.insert(function.name.clone(), plan);
        }
    }
    plans
}

fn operand_has_param_origin(
    operand: &Operand,
    flow: &GenericParamOrigins,
    origin: usize,
) -> bool {
    match operand {
        Operand::Value(id) => flow.value_origins.get(&id.0) == Some(&origin),
        Operand::Local(slot) => flow.local_origins.get(slot) == Some(&origin),
        _ => false,
    }
}

/// 泛型函数第 origin 个形参是否可被调用者在调用后丢弃：它既不能返回/逃逸，
/// 也不能在体内被其它会保留它的操作消费；唯一允许的调用是把该形参按位传给
/// 另一个同样「安全可消费」的泛型形参（嵌套 consume）。所有其它指令一律保守拒绝。
fn generic_param_is_safely_consumed(
    function: &FunctionIR,
    flow: &GenericParamOrigins,
    origin: usize,
    value_fn_targets: &HashMap<u32, String>,
    local_fn_targets: &HashMap<usize, String>,
    safe: &HashMap<String, HashSet<usize>>,
) -> bool {
    // 只分析声明类型为裸类型参数 T 的形参：&T/聚合(T) 等不是按 T=Move 直接转交的拥有值。
    let is_generic_type_param = match &function.params[origin] {
        MonoType::TypeRef(name) => function
            .generic_params
            .as_ref()
            .is_some_and(|params| params.iter().any(|param| param == name.bare())),
        MonoType::TypeVar(_) => true,
        _ => false,
    };
    if !is_generic_type_param {
        return false;
    }
    let FunctionBody::Code { blocks, .. } = &function.body else {
        return false;
    };
    for (block_index, block) in blocks.iter().enumerate() {
        if !flow.reachable[block_index] {
            continue;
        }
        for instr in &block.instructions {
            if !instr
                .use_operands()
                .iter()
                .any(|op| operand_has_param_origin(op, flow, origin))
            {
                continue;
            }
            match instr {
                Instruction::Load { .. } | Instruction::Move { .. } | Instruction::Phi { .. } => {}
                // 值释放 pass 插在最后一次使用后的通用 Drop 是后端记账占位，不是用户 Drop。
                Instruction::Drop { .. } => {}
                Instruction::Call { func, args, .. } | Instruction::CallDyn { func, args, .. } => {
                    if operand_has_param_origin(func, flow, origin) {
                        return false;
                    }
                    let Some(target) =
                        resolved_call_target(instr, value_fn_targets, local_fn_targets)
                    else {
                        return false;
                    };
                    let Some(safe_params) = safe.get(&target) else {
                        return false;
                    };
                    for (index, arg) in args.iter().enumerate() {
                        if operand_has_param_origin(arg, flow, origin)
                            && !safe_params.contains(&index)
                        {
                            return false;
                        }
                    }
                }
                _ => return false,
            }
        }
    }
    true
}

/// 计算泛型函数各形参的「安全消费」集合：形参未返回/未逃逸，且只能传给其它
/// 已经证明安全消费的泛型形参。从空集开始迭代到不动点（递归/未知目标保持不安全）。
fn generic_consumed_params_safely(functions: &[FunctionIR]) -> HashMap<String, HashSet<usize>> {
    let generic_functions: Vec<&FunctionIR> = functions
        .iter()
        .filter(|function| function.generic_params.is_some())
        .collect();
    let mut safe: HashMap<String, HashSet<usize>> = HashMap::new();
    loop {
        let mut newly_safe: Vec<(String, usize)> = Vec::new();
        for function in &generic_functions {
            let Some(flow) = generic_param_origins(function) else {
                continue;
            };
            let FunctionBody::Code { blocks, .. } = &function.body else {
                continue;
            };
            let (value_fn_targets, local_fn_targets) = function_value_targets(blocks);
            for origin in 0..flow.param_count {
                if safe
                    .get(&function.name)
                    .is_some_and(|indices| indices.contains(&origin))
                {
                    continue;
                }
                if generic_param_is_safely_consumed(
                    function,
                    &flow,
                    origin,
                    &value_fn_targets,
                    &local_fn_targets,
                    &safe,
                ) {
                    newly_safe.push((function.name.clone(), origin));
                }
            }
        }
        if newly_safe.is_empty() {
            break;
        }
        for (name, origin) in newly_safe {
            safe.entry(name).or_default().insert(origin);
        }
    }
    safe
}

struct GenericConsumedDropReplacement {
    func_index: usize,
    block_index: usize,
    instr_index: usize,
    src: Operand,
    ty: MonoType,
    span: Span,
}

/// 共享的 consume 补偿调用点定位：安全消费泛型分析 + 只匹配既有 Instruction::Drop
/// 占位（与安全调用实参同 SSA Value、同 span）且具体拥有类型。per-unit generator
/// 与 linked merged-IR 两个入口都只消费这一份结果，不复制规则。
fn generic_consumed_move_drop_replacements(
    functions: &[FunctionIR]
) -> Vec<GenericConsumedDropReplacement> {
    let safe = generic_consumed_params_safely(functions);
    if safe.is_empty() {
        return Vec::new();
    }
    let mut replacements = Vec::new();
    for (func_index, function) in functions.iter().enumerate() {
        let FunctionBody::Code { blocks, values, .. } = &function.body else {
            continue;
        };
        let (value_fn_targets, local_fn_targets) = function_value_targets(blocks);
        let mut consumed_argument_spans: HashMap<u32, Span> = HashMap::new();
        for block in blocks {
            for instr in &block.instructions {
                let Some(target) =
                    resolved_call_target(instr, &value_fn_targets, &local_fn_targets)
                else {
                    continue;
                };
                let Some(safe_indices) = safe.get(&target) else {
                    continue;
                };
                let args = match instr {
                    Instruction::Call { args, .. } | Instruction::CallDyn { args, .. } => args,
                    _ => continue,
                };
                for (index, arg) in args.iter().enumerate() {
                    if !safe_indices.contains(&index) {
                        continue;
                    }
                    if let Operand::Value(id) = arg {
                        consumed_argument_spans.insert(id.0, instr.span());
                    }
                }
            }
        }
        if consumed_argument_spans.is_empty() {
            continue;
        }
        for (block_index, block) in blocks.iter().enumerate() {
            for (instr_index, instr) in block.instructions.iter().enumerate() {
                if let Instruction::Drop {
                    src: Operand::Value(id),
                    span,
                } = instr
                {
                    if consumed_argument_spans.get(&id.0) != Some(span) {
                        continue;
                    }
                    // 显式用户 Drop 的 SSA 展开已在同一实参/span 上发出 typed Call +
                    // 通用 Drop(Value)；后者是 R4 释放占位，不得再被本补偿重复降级。
                    // 上一条若仍是原泛型消费调用（目标在 safe 集），则保留原占位补偿。
                    let already_typed_user_drop = instr_index > 0
                        && match &block.instructions[instr_index - 1] {
                            Instruction::Call {
                                args,
                                span: call_span,
                                ..
                            } if args.len() == 1
                                && matches!(
                                    &args[0],
                                    Operand::Value(prev_id) if prev_id.0 == id.0
                                )
                                && call_span == span =>
                            {
                                resolved_call_target(
                                    &block.instructions[instr_index - 1],
                                    &value_fn_targets,
                                    &local_fn_targets,
                                )
                                .is_some_and(|target| !safe.contains_key(&target))
                            }
                            _ => false,
                        };
                    if already_typed_user_drop {
                        continue;
                    }
                    if let Some(info) = values.get(id.0 as usize) {
                        // 泛型体内未解析的 T/借用引用不拥有用户 Drop；仅处理具体拥有类型。
                        let unresolved_param = match &info.ty {
                            MonoType::TypeVar(_) => true,
                            MonoType::TypeRef(name) => {
                                function.generic_params.as_ref().is_some_and(|params| {
                                    params.iter().any(|param| param == name.bare())
                                })
                            }
                            MonoType::Ref { .. } => true,
                            _ => false,
                        };
                        if unresolved_param {
                            continue;
                        }
                        replacements.push(GenericConsumedDropReplacement {
                            func_index,
                            block_index,
                            instr_index,
                            src: Operand::Value(*id),
                            ty: info.ty.clone(),
                            span: *span,
                        });
                    }
                }
            }
        }
    }
    replacements
}

impl AstToIrGenerator {
    /// 单文件/整程序最终 IR 的投影 sibling 清理：复用 typed_drop 生成 String、
    /// 简单自定义 Drop 与带资源字段的显式 Drop 类型所需的精确释放/聚合 helper。
    pub(in crate::middle) fn reconcile_generic_return_aliases_with_typed_siblings(
        &mut self,
        functions: &mut [FunctionIR],
    ) -> Result<(), Diagnostic> {
        let returns = generic_param_identity_returns(functions, true);
        if returns.is_empty() {
            return Ok(());
        }
        let plans = generic_typed_projection_cleanup_plans(functions, &returns);
        apply_generic_return_alias_compensation(functions, &returns);
        for function in functions.iter_mut() {
            let Some(proof) = returns.get(&function.name).copied() else {
                continue;
            };
            let Some(plan) = plans.get(&function.name) else {
                continue;
            };
            self.insert_generic_projection_typed_sibling_drops(function, proof.param, plan)?;
        }
        Ok(())
    }

    fn insert_generic_projection_typed_sibling_drops(
        &mut self,
        function: &mut FunctionIR,
        param_index: usize,
        plan: &[(usize, MonoType)],
    ) -> Result<(), Diagnostic> {
        if plan.is_empty() {
            return Ok(());
        }
        let span = match &function.body {
            FunctionBody::Code { blocks, .. } => blocks
                .iter()
                .flat_map(|block| &block.instructions)
                .find_map(|instruction| {
                    matches!(instruction, Instruction::Ret { .. }).then(|| instruction.span())
                })
                .unwrap_or(Span::dummy()),
            FunctionBody::TypeDecl { .. } => Span::dummy(),
        };
        let mut steps = Vec::with_capacity(plan.len());
        {
            let FunctionBody::Code { locals, .. } = &mut function.body else {
                return Ok(());
            };
            for (field, ty) in plan {
                let slot = locals.len();
                locals.push(LocalSlot::temp(ty.clone()));
                let drop = self.typed_drop(Operand::Local(slot), ty.clone(), span)?;
                steps.push((*field, slot, drop));
            }
        }
        insert_projection_cleanup_steps(function, param_index, &steps);
        Ok(())
    }

    /// 泛型函数体在单态化前把 T 当 Move/无 Drop，形参 T 在体内不会发用户 Drop；
    /// 调用方若把拥有的 Move+Drop 值（如只实现 Drop 的 LinearHandle）传给安全消费
    /// 泛型形参，调用点的值释放 Drop 仍是通用 Instruction::Drop（无用户 Drop）。
    /// 这里只对「被安全消费且非返回形参」的实参、且该值最后使用后已有值释放 Drop
    /// 的情形，把该占位 Drop 用既有 typed_drop 降成用户 Drop；不会改仍由 caller
    /// 拥有的值（Call 结果已有 typed Drop、返回别名由 reconcile_generic_return_aliases 管）。
    pub(in crate::middle) fn reconcile_generic_consumed_move_drops(
        &mut self,
        functions: &mut [FunctionIR],
    ) -> Result<(), Diagnostic> {
        let replacements = generic_consumed_move_drop_replacements(functions);
        for replacement in replacements {
            let dropped = self.typed_drop(replacement.src, replacement.ty, replacement.span)?;
            let FunctionBody::Code { blocks, .. } = &mut functions[replacement.func_index].body
            else {
                continue;
            };
            blocks[replacement.block_index].instructions[replacement.instr_index] = dropped;
        }
        Ok(())
    }
}

/// linked merged IR 的 typed Drop 降级：复用现有 generator 的 typed_drop 生成
/// 显式 Drop Call 或 aggregate_drop_helper，避免复写聚合释放规则。返回的
/// nested_functions 是本次降级递归需要的 helper 集合（可能含嵌套字段 helper）。
struct LinkedTypedDropCandidate {
    instruction: Instruction,
    nested_functions: Vec<FunctionIR>,
}

fn linked_typed_drop_candidate(
    replacement: &GenericConsumedDropReplacement,
    type_results: &[&crate::frontend::core::sema::TypeCheckResult],
    registry: &crate::frontend::module::registry::ModuleRegistry,
    cross_file_types: super::CrossFileModuleTypes<'_>,
    type_level: &crate::frontend::core::sema::probe::TypeLevelNamespace,
) -> Option<LinkedTypedDropCandidate> {
    let mut best: Option<(u8, LinkedTypedDropCandidate)> = None;
    for type_result in type_results {
        let mut generator = AstToIrGenerator::new_with_type_result(
            type_result,
            registry.clone(),
            None,
            type_level.clone(),
        );
        generator.seed_cross_file_types(cross_file_types);
        let Ok(instruction) = generator.typed_drop(
            replacement.src.clone(),
            replacement.ty.clone(),
            replacement.span,
        ) else {
            continue;
        };
        let score = match &instruction {
            Instruction::Drop { .. } => 0,
            Instruction::Call {
                func: Operand::Const(ConstValue::String(target)),
                ..
            } if target.starts_with("__yx_aggregate_drop_") => 2,
            Instruction::Call { .. } => 1,
            _ => 1,
        };
        if score == 0 {
            continue;
        }
        if best
            .as_ref()
            .is_none_or(|(best_score, _)| score > *best_score)
        {
            best = Some((
                score,
                LinkedTypedDropCandidate {
                    instruction,
                    nested_functions: generator.nested_functions.clone(),
                },
            ));
        }
    }
    best.map(|(_, candidate)| candidate)
}

/// 跨模块泛型 consume T=Move 补偿：driver Linking 合并各单元原泛型 IR 后调用。
/// 与 per-unit 入口共享 generic_consumed_params_safely 与 drop 定位；每条替换用
/// 临时 AstToIrGenerator 的 typed_drop 取得与单文件相同的显式 Drop Call 或
/// aggregate_drop_helper，并把该降级需要的新 helper 去重并入合并函数表。
/// 对已由 per-unit 补偿/返回别名补偿改写的指令不匹配，重复调用幂等。
pub(crate) fn reconcile_linked_generic_consumed_move_drops(
    functions: &mut Vec<FunctionIR>,
    type_results: &[&crate::frontend::core::sema::TypeCheckResult],
    registry: &crate::frontend::module::registry::ModuleRegistry,
    cross_file_types: super::CrossFileModuleTypes<'_>,
    type_level: &crate::frontend::core::sema::probe::TypeLevelNamespace,
) {
    let replacements = generic_consumed_move_drop_replacements(functions);
    if replacements.is_empty() {
        return;
    }
    let mut known_names: HashSet<String> = functions
        .iter()
        .map(|function| function.name.clone())
        .collect();
    let mut generated_helpers: Vec<FunctionIR> = Vec::new();
    for replacement in replacements {
        let Some(candidate) = linked_typed_drop_candidate(
            &replacement,
            type_results,
            registry,
            cross_file_types,
            type_level,
        ) else {
            continue;
        };
        for helper in candidate.nested_functions {
            if known_names.insert(helper.name.clone()) {
                generated_helpers.push(helper);
            }
        }
        let FunctionBody::Code { blocks, .. } = &mut functions[replacement.func_index].body else {
            continue;
        };
        blocks[replacement.block_index].instructions[replacement.instr_index] =
            candidate.instruction;
    }
    functions.extend(generated_helpers);
}
