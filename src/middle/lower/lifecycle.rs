//! Dup/Drop 契约到普通 direct Call 的唯一降级实现。

use std::collections::{HashMap, HashSet};

use crate::frontend::core::sema::layers::ownership::{
    find_trait_implementation, lifecycle_fields, requires_lifecycle_call, LifecycleTypeView,
    TypedDrop,
};
use crate::frontend::core::types::trait_data::TraitMethodImplementation;
use crate::frontend::core::types::MonoType;
use crate::middle::ir::ir::{
    BasicBlock, ConstValue, FunctionBody, FunctionIR, Instruction, LocalSlot, Operand, ValueId,
    ValueInfo,
};
use crate::middle::lower::AstToIrGenerator;
use crate::util::diagnostic::{Diagnostic, ErrorCodeDefinition};
use crate::util::span::Span;

/// 标志槽由当前帧分配；可空结果的退出即便静态可达也必须检查实际持有状态。
#[derive(Debug, Clone, Copy)]
pub(super) struct OwnershipFlag {
    slot: usize,
    may_be_empty: bool,
}

pub(super) type OwnershipFlags = HashMap<usize, OwnershipFlag>;

pub(in crate::middle) fn drop_guard_name(ty: &MonoType) -> String {
    lifecycle_symbol("drop_if_owned", ty)
}

fn lifecycle_symbol(
    role: &str,
    ty: &MonoType,
) -> String {
    let mut identity = String::new();
    encode_lifecycle_type(ty, &mut identity);
    let key: String = identity
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("__yx_{role}_{key}")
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
        // lowering 的循环包含合成作用域，深度与证明层并不同源。
        // 用当前帧的词法绑定，不允许穿透被遮蔽的 upvalue。
        let slot = self.lookup_local(&drop.var)?;
        let local = self.cur_locals.get(slot)?;
        (local.origin == Some(self.cur_frame) && local.name.as_deref() == Some(&drop.var))
            .then_some(slot)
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
            .find(|drop| drop.var == name && self.local_slot_for_drop(drop) == Some(slot))
            .map(|drop| drop.ty.clone());
        let Some(ty) = planned.or_else(|| self.local_value_type(slot)) else {
            return Ok(());
        };
        self.initialize_ownership_flag_typed(name, slot, &ty, instructions)
    }

    pub(in crate::middle) fn initialize_ownership_flag_typed(
        &mut self,
        _name: &str,
        slot: usize,
        ty: &MonoType,
        instructions: &mut Vec<Instruction>,
    ) -> Result<(), Diagnostic> {
        if !self.needs_resource_call("Drop", ty) {
            return Ok(());
        }
        self.set_ownership_flag(slot, true, instructions);
        Ok(())
    }

    pub(super) fn set_ownership_flag(
        &mut self,
        slot: usize,
        value: bool,
        instructions: &mut Vec<Instruction>,
    ) {
        let depth = self.cur_locals[slot].scope_depth;
        let flag = match self.ownership_flags.get(&slot) {
            Some(flag) => flag.slot,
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
                self.ownership_flags.insert(
                    slot,
                    OwnershipFlag {
                        slot: flag,
                        may_be_empty: !value,
                    },
                );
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
        let flag = self.ownership_flags.get(&slot).copied().ok_or_else(|| {
            ErrorCodeDefinition::ir_internal_error(&format!(
                "Drop 计划缺少 {}@{} 的 owning 标志",
                drop.var, drop.scope_depth
            ))
            .at(span)
            .build()
        })?;
        let mut call = self.typed_drop(Operand::Local(slot), drop.ty.clone(), span)?;
        if !drop.conditional && !flag.may_be_empty {
            if let Instruction::Call { dst, .. } = &mut call {
                *dst = Some(self.void_call_result());
            }
            instructions.push(call);
            instructions.push(Instruction::Load {
                dst: Operand::Local(flag.slot),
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
            dst: Some(self.void_call_result()),
            func: Operand::Const(ConstValue::String(guard_name)),
            args: vec![Operand::Local(flag.slot), Operand::Local(slot)],
            span,
            def: None,
        });
        instructions.push(Instruction::Load {
            dst: Operand::Local(flag.slot),
            src: Operand::Const(ConstValue::Bool(false)),
            span,
        });
        Ok(())
    }

    /// 普通调用仍需接收 Void 结果：空目的地会让字节码写回槽 0，
    /// 复用输入则会改变已定型的局部槽或重复定义 SSA 值。
    fn void_call_result(&mut self) -> Operand {
        let result = self.next_temp_reg();
        self.note_value_type(&result, MonoType::Void);
        result
    }

    fn drop_guard_function(
        &mut self,
        ty: &MonoType,
        mut drop_call: Instruction,
        span: Span,
    ) -> Result<String, Diagnostic> {
        if let Instruction::Call { args, dst, .. } = &mut drop_call {
            *args = vec![Operand::Local(1)];
            *dst = Some(Operand::Value(ValueId(0)));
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
        let drop_block = blocks
            .iter()
            .find(|block| {
                block
                    .instructions
                    .iter()
                    .any(|inst| matches!(inst, Instruction::Call { .. }))
            })
            .expect("guard has a drop call")
            .label;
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
                    LocalSlot::temp_in(MonoType::Void, self.cur_frame),
                ],
                values: vec![ValueInfo {
                    ty: MonoType::Void,
                    debug_name: None,
                    defining_block: drop_block,
                }],
                value_slots: vec![2],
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
            if let Some(flag) = self.ownership_flags.get(&slot) {
                instructions.push(Instruction::Load {
                    dst: Operand::Local(flag.slot),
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

    /// 在 Ret 前消费该退出点的类型化计划和同一语句上已有的通用作用域结算。
    pub(in crate::middle) fn emit_early_release_drops(
        &mut self,
        statement: crate::util::plan_id::PlanId,
        instructions: &mut Vec<Instruction>,
    ) -> Result<(), Diagnostic> {
        let drops = self
            .release_plan
            .consume_return_drops(statement)
            .map_err(|_| {
                ErrorCodeDefinition::ir_internal_error("return Drop 计划被二次消费")
                    .at(self.cur_span)
                    .build()
            })?
            .unwrap_or_default()
            .to_vec();
        for drop in drops {
            self.emit_owned_drop(&drop, self.cur_span, instructions)?;
        }
        self.emit_generic_release_drops(statement, instructions)?;
        Ok(())
    }

    pub(super) fn lifecycle_method(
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
        if !method.proves_lifecycle(trait_name) || !matches!(method.signature, MonoType::Fn { .. })
        {
            return Err(ErrorCodeDefinition::unproven_general(
                &format!("{trait_name}({ty}) {method_name}"),
                "missing execution contract for the selected target",
            )
            .at(use_span)
            .build());
        }
        Ok(Some(method.clone()))
    }

    pub(super) fn needs_resource_call(
        &self,
        operation: &str,
        ty: &MonoType,
    ) -> bool {
        self.type_result.as_deref().is_some_and(|result| {
            requires_lifecycle_call(&result.trait_table, &self.registry, operation, ty, &|ty| {
                self.lifecycle_type_view(ty)
            })
        })
    }

    /// 具名 Struct 的声明字段按身份解析；泛型实参实例化暂不在 lowering 侧展开。
    fn lifecycle_type_view(
        &self,
        ty: &MonoType,
    ) -> Option<LifecycleTypeView> {
        let (identity, args) = match ty {
            MonoType::TypeRef(name) => {
                let identity = if name.module().is_empty() {
                    self.nominal_for_written(name.bare())?
                } else {
                    name.clone()
                };
                (identity, Vec::new())
            }
            MonoType::Generic { name, args } if !ty.is_tuple() => {
                let identity = if name.module().is_empty() {
                    self.nominal_for_written(name.bare())?
                } else {
                    name.clone()
                };
                (identity, args.clone())
            }
            _ => return None,
        };
        let params = if args.is_empty() {
            Vec::new()
        } else {
            self.struct_type_params.get(&identity)?.clone()
        };
        let bindings: HashMap<String, MonoType> =
            params.iter().cloned().zip(args.iter().cloned()).collect();
        if bindings.len() != params.len() {
            return None;
        }
        let fields = self
            .struct_definitions
            .get(&identity)?
            .iter()
            .filter(|field| field.quantity != Some(crate::ast::Quantity::Zero))
            .map(|field| {
                let lowered = self.lower_ast_type(&field.ty);
                if bindings.is_empty() {
                    lowered
                } else {
                    crate::frontend::core::types::mono::substitute_struct_field_type(
                        &lowered, &bindings, &params, &args,
                    )
                }
            })
            .collect();
        let ty = if args.is_empty() {
            MonoType::TypeRef(identity)
        } else {
            MonoType::Generic {
                name: identity,
                args,
            }
        };
        Some(LifecycleTypeView { ty, fields })
    }

    fn resource_fields(
        &self,
        ty: &MonoType,
    ) -> Vec<MonoType> {
        self.lifecycle_type_view(ty)
            .map(|view| view.fields)
            .unwrap_or_else(|| lifecycle_fields(ty))
    }

    /// 字段是原聚合的载荷，不为这个临时槽另外生成语言级析构。
    fn emit_resource_field(
        instructions: &mut Vec<Instruction>,
        field: usize,
        input: Operand,
        call: Option<(String, Operand)>,
        span: Span,
    ) -> Operand {
        instructions.push(Instruction::LoadField {
            dst: input.clone(),
            src: Operand::Local(0),
            field,
            span,
        });
        match call {
            Some((target, result)) => {
                instructions.push(Instruction::Call {
                    dst: Some(result.clone()),
                    func: Operand::Const(ConstValue::String(target)),
                    args: vec![input],
                    span,
                    def: None,
                });
                result
            }
            None => input,
        }
    }

    /// 按类型检查选出的定义目标读取析构接收槽，不看作者写的形参名。
    pub(super) fn declared_drop_receiver(
        &self,
        target: &str,
    ) -> Option<MonoType> {
        self.type_result
            .as_deref()?
            .trait_table
            .all_implementations()
            .find_map(|(_, implementation)| {
                if implementation.trait_name != "Drop" {
                    return None;
                }
                let method = implementation.methods.get("drop")?;
                if !method.declared_drop_body
                    || method.target.as_deref() != Some(target)
                    || !method.proves_lifecycle("Drop")
                {
                    return None;
                }
                let MonoType::Fn { params, .. } = &method.signature else {
                    return None;
                };
                let [receiver] = params.as_slice() else {
                    return None;
                };
                Some(self.qualify_type(receiver))
            })
    }

    /// 已验证的源码体不能移走接收槽或其拥有字段。所有正常返回共用字段结算，
    /// 执行前已完成体内的语句与局部作用域清理。
    pub(super) fn append_declared_drop_fields(
        &mut self,
        receiver: &MonoType,
        instructions: &mut Vec<Instruction>,
    ) -> Result<(), Diagnostic> {
        let span = self.cur_span;
        let mut fields = Vec::new();
        for (field, ty) in self.resource_fields(receiver).into_iter().enumerate() {
            let Some(target) = self.resource_target("Drop", &ty, span)? else {
                continue;
            };
            let slot = self.next_local_slot();
            self.note_slot_type(slot, ty);
            let result = self.void_call_result();
            Self::emit_resource_field(
                &mut fields,
                field,
                Operand::Local(slot),
                Some((target, result)),
                span,
            );
        }
        if fields.is_empty() {
            return Ok(());
        }
        if matches!(instructions.last(), Some(Instruction::Ret { .. })) {
            instructions.pop();
        }
        let entry = instructions.len();
        for instruction in instructions.iter_mut() {
            if let Instruction::Ret { span, .. } = instruction {
                *instruction = Instruction::Jmp {
                    target: entry,
                    span: *span,
                };
            }
        }
        instructions.extend(fields);
        instructions.push(Instruction::Ret { value: None, span });
        Ok(())
    }

    /// 结构派生与外部绑定共用字段降级。直接声明的析构体已有字段出口。
    fn resource_target(
        &mut self,
        operation: &str,
        ty: &MonoType,
        span: Span,
    ) -> Result<Option<String>, Diagnostic> {
        if !self.needs_resource_call(operation, ty) {
            return Ok(None);
        }
        let duplicate = operation == "Dup";
        let method = if duplicate { "dup" } else { "drop" };
        let explicit = self.lifecycle_method(operation, ty, method, span)?;
        if let Some(implementation) = &explicit {
            if duplicate || implementation.declared_drop_body {
                return Ok(implementation.target.clone());
            }
        }
        let name = lifecycle_symbol(&format!("fields_{method}"), ty);
        if self.nested_functions.iter().any(|f| f.name == name) {
            return Ok(Some(name));
        }
        let mut instructions = vec![Instruction::Load {
            dst: Operand::Local(0),
            src: Operand::Arg(0),
            span,
        }];
        let mut locals = vec![LocalSlot::temp_in(ty.clone(), self.cur_frame)];
        let mut items = Vec::new();
        let mut values = Vec::new();
        let mut value_slots = Vec::new();
        let mut fields = Vec::new();
        for (field, field_ty) in self.resource_fields(ty).into_iter().enumerate() {
            let target = self.resource_target(operation, &field_ty, span)?;
            if duplicate || target.is_some() {
                fields.push((field, field_ty, target));
            }
        }
        if let Some(target) = explicit.and_then(|method| method.target) {
            if fields.is_empty() {
                return Ok(Some(target));
            }
            value_slots.push(locals.len());
            locals.push(LocalSlot::temp_in(MonoType::Void, self.cur_frame));
            values.push(ValueInfo {
                ty: MonoType::Void,
                defining_block: 0,
                debug_name: None,
            });
            instructions.push(Instruction::Call {
                dst: Some(Operand::Value(ValueId(0))),
                func: Operand::Const(ConstValue::String(target)),
                args: vec![Operand::Local(0)],
                span,
                def: None,
            });
        }
        for (field, field_ty, target) in fields {
            let input = Operand::Local(locals.len());
            locals.push(LocalSlot::temp_in(field_ty.clone(), self.cur_frame));
            let call = target.map(|target| {
                let result_ty = if duplicate { field_ty } else { MonoType::Void };
                let dst = Operand::Value(ValueId(values.len() as u32));
                value_slots.push(locals.len());
                locals.push(LocalSlot::temp_in(result_ty.clone(), self.cur_frame));
                values.push(ValueInfo {
                    ty: result_ty,
                    defining_block: 0,
                    debug_name: None,
                });
                (target, dst)
            });
            let output = Self::emit_resource_field(&mut instructions, field, input, call, span);
            if duplicate {
                items.push(output);
            }
        }
        let value = if duplicate {
            let dst = Operand::Local(locals.len());
            locals.push(LocalSlot::temp_in(ty.clone(), self.cur_frame));
            instructions.push(match ty {
                MonoType::Struct(st) => Instruction::CreateStruct {
                    dst: dst.clone(),
                    type_name: st.identity.project(),
                    fields: items,
                    span,
                },
                _ => Instruction::NewTuple {
                    dst: dst.clone(),
                    items,
                    span,
                },
            });
            Some(dst)
        } else {
            None
        };
        instructions.push(Instruction::Ret { value, span });
        self.nested_functions.push(FunctionIR {
            name: name.clone(),
            def: None,
            params: vec![ty.clone()],
            return_type: if duplicate {
                ty.clone()
            } else {
                MonoType::Void
            },
            body: FunctionBody::Code {
                blocks: crate::middle::ir::ir::partition_blocks(instructions),
                entry: 0,
                locals,
                values,
                value_slots,
            },
            generic_params: None,
        });
        Ok(Some(name))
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
        let target = self
            .resource_target("Dup", &ty, source_span)?
            .ok_or_else(|| {
                ErrorCodeDefinition::ir_internal_error(
                    "Dup 复制点缺少已证明实现（证明事实不得由 lowering 伪造）",
                )
                .at(source_span)
                .build()
            })?;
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
                        let Some((id, _)) = super::release::owned_value_result(instruction) else {
                            continue;
                        };
                        let user_drop = self.needs_resource_call("Drop", &values[id as usize].ty);
                        if uses[id as usize] == 0
                            && super::release::needs_discarded_release(
                                instruction,
                                &values[id as usize].ty,
                                user_drop,
                            )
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

    /// 将一个释放事实降级为普通 Drop 调用；未声明 Drop 的旧类型保持通用 Drop。
    pub(in crate::middle) fn typed_drop(
        &mut self,
        source: Operand,
        ty: MonoType,
        span: Span,
    ) -> Result<Instruction, Diagnostic> {
        let Some(target) = self.resource_target("Drop", &ty, span)? else {
            return Ok(Instruction::Drop { src: source, span });
        };
        Ok(Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String(target)),
            args: vec![source],
            span,
            def: None,
        })
    }

    /// 只有已证明的 Dup、Consume 移动和丢弃结果执行用户 Drop，普通读取保留活性标记。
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

    pub(in crate::middle) fn lower_value_drops(
        &mut self,
        mut blocks: Vec<BasicBlock>,
        values: &mut Vec<ValueInfo>,
        discarded_results: &HashSet<u32>,
    ) -> Result<Vec<BasicBlock>, Diagnostic> {
        let mut owned_values: HashMap<u32, MonoType> = blocks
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
        // 新建资源在最后使用处结算；若它被写入聚合或存储槽，后者接管。
        for instruction in blocks.iter().flat_map(|block| &block.instructions) {
            if let Some((id, _)) = super::release::owned_value_result(instruction) {
                let ty = &values[id as usize].ty;
                if self.needs_resource_call("Drop", ty) {
                    owned_values.entry(id).or_insert_with(|| ty.clone());
                }
            }
        }
        // 所有权沿 SSA 转交，不沿普通读取转交。集合只增长，每个值最多新增一次；
        // 即使有循环 Phi 也不会在源和目标之间反复搬动同一条事实。
        let mut transferred = HashSet::new();
        loop {
            let before = owned_values.len();
            for instruction in blocks.iter().flat_map(|block| &block.instructions) {
                match instruction {
                    Instruction::Call {
                        func: Operand::Const(ConstValue::String(target)),
                        args,
                        ..
                    } if self.is_struct_constructor_target(target) => {
                        // 结构体构造器的字段实参取得持有权，调用方不再把同一
                        // 新建/复制的字段持有者按临时值再用户 Drop 一次。
                        transferred.extend(args.iter().filter_map(|arg| match arg {
                            Operand::Value(id) => Some(id.0),
                            _ => None,
                        }));
                    }
                    Instruction::Call { args, span, .. } => {
                        if let Some(indices) = self.release_plan.returned_param_args.get(span) {
                            for (index, arg) in args.iter().enumerate() {
                                if indices.contains(&index) {
                                    if let Operand::Value(id) = arg {
                                        transferred.insert(id.0);
                                    }
                                }
                            }
                        }
                    }
                    Instruction::NewTuple { items, .. }
                    | Instruction::CreateStruct { fields: items, .. } => {
                        transferred.extend(items.iter().filter_map(|item| match item {
                            Operand::Value(id) => Some(id.0),
                            _ => None,
                        }));
                    }
                    Instruction::StoreField {
                        src: Operand::Value(src),
                        ..
                    }
                    | Instruction::StoreIndex {
                        src: Operand::Value(src),
                        ..
                    }
                    | Instruction::Store {
                        dst: Operand::Global(_),
                        src: Operand::Value(src),
                        ..
                    } => {
                        // 普通 Store(Local) 仅写表达式临时槽；只有移动才交接其析构责任。
                        transferred.insert(src.0);
                    }
                    Instruction::Move {
                        src: Operand::Value(src),
                        dst,
                        ..
                    } => {
                        let Some(ty) = owned_values.get(&src.0).cloned() else {
                            continue;
                        };
                        match dst {
                            Operand::Value(id) => {
                                owned_values.entry(id.0).or_insert(ty);
                            }
                            Operand::Local(_) | Operand::Global(_) => {}
                            _ => continue,
                        }
                        transferred.insert(src.0);
                    }
                    Instruction::Phi {
                        dst: Operand::Value(dst),
                        incoming,
                        ..
                    } => {
                        let Some((_, Operand::Value(first))) = incoming.first() else {
                            continue;
                        };
                        let Some(ty) = owned_values.get(&first.0) else {
                            continue;
                        };
                        if incoming.iter().all(|(_, src)| matches!(src, Operand::Value(id) if owned_values.get(&id.0) == Some(ty))) {
                            let ty = ty.clone();
                            owned_values.entry(dst.0).or_insert(ty);
                            for (_, src) in incoming {
                                if let Operand::Value(id) = src { transferred.insert(id.0); }
                            }
                        }
                    }
                    _ => {}
                }
            }
            if before == owned_values.len() {
                break;
            }
        }
        owned_values.retain(|id, _| !transferred.contains(id));
        let mut payload_releases = Vec::new();
        for (index, block) in blocks.iter_mut().enumerate() {
            for (offset, instruction) in block.instructions.iter_mut().enumerate() {
                let Instruction::Drop { src, span } = instruction else {
                    continue;
                };
                let Operand::Value(id) = src else {
                    continue;
                };
                let ty = owned_values.get(&id.0).cloned();
                if let Some(ty) = ty {
                    let value = *id;
                    let span = *span;
                    let record_payload = matches!(ty, MonoType::Struct(_))
                        || self
                            .lifecycle_type_view(&ty)
                            .is_some_and(|view| !view.fields.is_empty());
                    *instruction = self.typed_drop(src.clone(), ty, span)?;
                    // 无 dst 的字节码调用写回槽 0。给 Void 结果独立的 SSA 定义，
                    // 既不覆盖活跃局部，也不重复定义被消费的值。
                    if let Instruction::Call { dst, .. } = instruction {
                        // 用户 Drop 结算语言所有权；记录的 SSA 仍有独立载荷持有。
                        if record_payload {
                            payload_releases.push(super::release::ValueRelease {
                                block: index,
                                after: offset,
                                value,
                                span,
                            });
                        }
                        *dst = Some(Operand::Value(ValueId(values.len() as u32)));
                        values.push(ValueInfo {
                            ty: MonoType::Void,
                            debug_name: None,
                            defining_block: block.label,
                        });
                    }
                }
            }
        }
        Ok(super::release::apply_value_releases(
            blocks,
            &payload_releases,
        ))
    }
}
