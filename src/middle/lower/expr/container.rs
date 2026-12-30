//! 容器与聚合表达式（tuple / index / dict / list / 内建容器 / 列表推导）
//!
//! 方法体逐字搬自原 `middle/ir/ir_gen.rs`，语义未改。

use super::call::CallArgs;
use crate::ast;
use crate::ast::Expr;
use crate::frontend::core::sema::MonoType;
use crate::middle::ir::ir::{ConstValue, Instruction, Operand};
use crate::middle::lower::AstToIrGenerator;
use crate::util::diagnostic::{Diagnostic, ErrorCodeDefinition};
use crate::util::span::Span;

impl AstToIrGenerator {
    pub(super) fn generate_tuple_expr_ir(
        &mut self,
        items: &Vec<Expr>,
        result_reg: Operand,
        instructions: &mut Vec<Instruction>,
        constants: &mut Vec<ConstValue>,
    ) -> Result<(), Diagnostic> {
        // SPEC §3.6 元组字面量：逐个求值元素，用 NewTuple 一次性构造
        let mut item_regs = Vec::with_capacity(items.len());
        for item_expr in items {
            let item_reg = self.next_temp_reg();
            self.generate_expr_ir(item_expr, item_reg.clone(), instructions, constants)?;
            item_regs.push(item_reg.clone());
        }
        // 元组类型：逐位取元素的已定类型；任一位拿不到就保持显式未知。
        let item_tys: Option<Vec<MonoType>> = item_regs
            .iter()
            .map(|reg| self.operand_known_type(reg))
            .collect();
        instructions.push(Instruction::NewTuple {
            dst: result_reg.clone(),
            items: item_regs,
            span: self.cur_span,
        });
        if let Some(tys) = item_tys {
            self.note_value_type(&result_reg, MonoType::make_tuple(tys));
        }
        Ok(())
    }

    pub(super) fn generate_index_expr_ir(
        &mut self,
        expr: &Expr,
        index: &Expr,
        span: &Span,
        result_reg: Operand,
        instructions: &mut Vec<Instruction>,
        constants: &mut Vec<ConstValue>,
    ) -> Result<(), Diagnostic> {
        let src_reg = self.next_temp_reg();
        self.generate_expr_ir(expr, src_reg.clone(), instructions, constants)?;

        let index_reg = self.next_temp_reg();
        self.generate_expr_ir(index, index_reg.clone(), instructions, constants)?;

        // RFC-011b：实现 Index 接口的用户容器——原生 LoadIndex 替换为
        // `Call "Type.index"`（接收者居首，与 method_bindings 形态一致）
        if let Some(dispatch) = self.operator_dispatches.get(span).cloned() {
            // 调用名与结果类型同一结算点（sema 记录，D-8）
            let result_ty = dispatch.result_type.clone();
            // 调用名即上游给出的名字（D-8）：限定已在方法身份里，这里不再查表
            let dispatch_name = dispatch.dispatch_name;
            instructions.push(Instruction::Call {
                dst: Some(result_reg.clone()),
                func: Operand::Const(ConstValue::String(dispatch_name)),
                args: vec![src_reg.clone(), index_reg.clone()],
                span: *span,
                def: None,
            });
            if let Some(ty) = result_ty {
                self.note_value_type(&result_reg, ty);
            }
            return Ok(());
        }

        // #385 定案 D3：String 基底下标脱糖为 StringGetChar——标量值下标、
        // 产出单字符 String（与 chars()/substring 同表示），越界运行时报
        // E6003。其余容器走 LoadIndex。
        let base_is_string = self.get_expr_mono_type(expr).is_some_and(|t| {
            let mut r = t;
            while let MonoType::Ref { inner, .. } = r {
                r = *inner;
            }
            r.is_string()
        });
        if base_is_string {
            instructions.push(Instruction::StringGetChar {
                dst: result_reg.clone(),
                src: src_reg.clone(),
                index: index_reg.clone(),
                span: *span,
            });
            return Ok(());
        }

        if self.release_plan.dup_type(*span).is_some() {
            let loaded = self.next_temp_reg();
            instructions.push(Instruction::LoadIndex {
                dst: loaded.clone(),
                src: src_reg.clone(),
                index: index_reg.clone(),
                span: *span,
            });
            if !self.emit_planned_dup(loaded, result_reg, *span, instructions)? {
                return Err(
                    ErrorCodeDefinition::ir_internal_error("下标 Dup 计划在发射前消失")
                        .at(*span)
                        .build(),
                );
            }
        } else {
            instructions.push(Instruction::LoadIndex {
                dst: result_reg.clone(),
                src: src_reg.clone(),
                index: index_reg.clone(),
                span: *span,
            });
        }
        Ok(())
    }

    pub(super) fn generate_dict_expr_ir(
        &mut self,
        pairs: &Vec<(Expr, Expr)>,
        result_reg: Operand,
        instructions: &mut Vec<Instruction>,
        constants: &mut Vec<ConstValue>,
    ) -> Result<(), Diagnostic> {
        // 字典字面量：使用 NewDict 指令一次性创建
        let mut keys = Vec::new();
        let mut values = Vec::new();
        for (key_expr, val_expr) in pairs {
            let key_reg = self.next_temp_reg();
            self.generate_expr_ir(key_expr, key_reg.clone(), instructions, constants)?;
            keys.push(key_reg.clone());
            let val_reg = self.next_temp_reg();
            self.generate_expr_ir(val_expr, val_reg.clone(), instructions, constants)?;
            values.push(val_reg.clone());
        }
        instructions.push(Instruction::NewDict {
            dst: result_reg.clone(),
            keys,
            values,
            span: self.cur_span,
        });
        Ok(())
    }

    pub(super) fn generate_list_expr_ir(
        &mut self,
        elements: &[Expr],
        span: &Span,
        result_reg: Operand,
        instructions: &mut Vec<Instruction>,
        constants: &mut Vec<ConstValue>,
    ) -> Result<(), Diagnostic> {
        // 列表字面量：先创建空列表，再按索引写入元素
        instructions.push(Instruction::AllocArray {
            dst: result_reg.clone(),
            size: Operand::Const(ConstValue::Int(elements.len() as i128)),
            elem_size: Operand::Const(ConstValue::Int(1)),
            span: self.cur_span,
        });

        // 元素类型：全部元素一致时列表类型 = Vec(元素类型)；不一致或拿不到则不猜
        // （显式未知）。这是「列表字面量的类型」唯一来源——`arr = [1,2,3]` 之后
        // `for x in arr` 的元素类型靠它落进具名槽（note_value_type）。
        let mut element_ty: Option<MonoType> = None;
        let mut homogeneous = true;
        for (idx, element) in elements.iter().enumerate() {
            let element_reg = self.next_temp_reg();
            self.generate_expr_ir(element, element_reg.clone(), instructions, constants)?;
            match (self.operand_known_type(&element_reg), &element_ty) {
                (Some(ty), None) => element_ty = Some(ty),
                (Some(ty), Some(prev)) if *prev == ty => {}
                _ => homogeneous = false,
            }

            let index_reg = self.next_temp_reg();
            instructions.push(Instruction::Load {
                dst: index_reg.clone(),
                src: Operand::Const(ConstValue::Int(idx as i128)),
                span: self.cur_span,
            });

            instructions.push(Instruction::StoreIndex {
                dst: result_reg.clone(),
                index: index_reg.clone(),
                src: element_reg.clone(),
                span: *span,
            });
        }
        if homogeneous {
            if let Some(ty) = element_ty {
                self.note_value_type(&result_reg, MonoType::make_list(ty));
            }
        }
        Ok(())
    }

    /// 形态②：内置容器构造（RFC-011 §「Vec(T) 的构造形式」）——内置容器的两层
    /// 构造 `Vec(Int)()` / `Vec(Int)(1, 2, 3)` / `Vec(Int)(len = 64)`。
    ///
    /// 内层 `Vec(Int)` 是**类型实参**，运行期擦除（与 struct 的
    /// `Container(Int)(42, 43)` 同一规则）；真正要生成的是外层构造：
    ///   - 无构造实参 → 空容器
    ///   - 位置实参   → 元素构造（长度 = 元素个数）
    ///   - `len = n`  → 槽位分配（n 个零值）
    ///
    /// 前两者与容器字面量同形，直接复用 `generate_list_expr_ir`（容器构造生成器因此
    /// 与容器字面量同处本模块）；第三者用 `AllocFixedArray` 分配 n 个 Void 占位
    /// （与 Array 字面量落点同款）。
    ///
    /// 此前这条路径根本不存在：`Vec(Int)()` 在类型检查阶段就报 E1001 unknown
    /// variable 'Vec'（类型名不在值位置的白名单里）。
    pub(super) fn emit_builtin_container_ctor(
        &mut self,
        call: &CallArgs<'_>,
        result_reg: Operand,
        instructions: &mut Vec<Instruction>,
        constants: &mut Vec<ConstValue>,
    ) -> Result<(), Diagnostic> {
        // `len = n`：分配 n 个零值槽位。
        // 长度是**运行期**值（RFC-011：Vec 是运行时长度的地基），
        // 故用 AllocArray 而非编译期定长的 AllocFixedArray。
        if let Some((_, len_expr)) = call.named().iter().find(|(n, _)| n == "len") {
            // 空缓冲 + 长度写入。
            //
            // 不走 `AllocArray.size`：字节码 `NewListWithCap` 的容量是**字面量**
            // （`capacity: u16`），而 RFC-011 说 `Vec(T)` 的长度是运行期值
            // （`len=self.data.length * 2`）——无法用现有字段表达动态长度。
            // 改用已测试的「长度写入」路径（`v.length = n` 同一条
            // SetField → resize(n, Void)），语义一致且无需扯动字节码格式。
            let len_reg = self.next_temp_reg();
            self.generate_expr_ir(len_expr, len_reg.clone(), instructions, constants)?;
            instructions.push(Instruction::AllocArray {
                dst: result_reg.clone(),
                size: Operand::Const(ConstValue::Int(0)),
                elem_size: Operand::Const(ConstValue::Int(1)),
                span: call.span(),
            });
            instructions.push(Instruction::StoreField {
                dst: result_reg.clone(),
                field: 0,
                src: len_reg.clone(),
                type_name: None,
                field_name: Some("length".to_string()),
                span: call.span(),
            });
            return Ok(());
        }

        // 元素构造 / 空构造：与 `[a, b, c]` / `[]` 同形
        self.generate_list_expr_ir(
            call.args(),
            &call.span(),
            result_reg,
            instructions,
            constants,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn generate_list_comp_expr_ir(
        &mut self,
        element: &Expr,
        generators: &[ast::ListCompGenerator],
        span: &Span,
        result_reg: Operand,
        instructions: &mut Vec<Instruction>,
        constants: &mut Vec<ConstValue>,
    ) -> Result<(), Diagnostic> {
        // 列表推导式 IR 生成（#401：多生成器嵌套循环，每层可带 if 过滤）
        // [e for x in a (if c)? for y in b (if d)?] 等价于:
        //   1. 创建空结果列表
        //   2. 逐层嵌套 for 循环：绑定期迭代变量 → has_next/next 取元素 →
        //      过滤条件(可选)不满足则 continue → 最内层计算 element 并 push
        //   3. 返回结果列表

        // 1. 创建空结果列表
        instructions.push(Instruction::AllocArray {
            dst: result_reg.clone(),
            size: Operand::Const(ConstValue::Int(0)),
            elem_size: Operand::Const(ConstValue::Int(1)),
            span: self.cur_span,
        });
        // 推导式的结果类型 = Vec(元素类型)：元素表达式已是定型来源（字面量/调用/
        // `?` 等），这里落一次；拿不到就保持显式未知（不猜）。
        if let Some(element_ty) = self.expr_value_type(element) {
            self.note_value_type(&result_reg, MonoType::make_list(element_ty));
        }

        self.generate_comp_generators_ir(
            element,
            generators,
            0,
            span,
            result_reg,
            instructions,
            constants,
        )
    }

    /// 递归展开第 `idx` 层生成器子句：非最内层时循环体是下一层子句，
    /// 最内层循环体是元素计算 + push。过滤条件失败直接跳回本层循环头
    /// （has_next 检查），即 continue 语义。
    #[allow(clippy::too_many_arguments)]
    fn generate_comp_generators_ir(
        &mut self,
        element: &Expr,
        generators: &[ast::ListCompGenerator],
        idx: usize,
        span: &Span,
        result_reg: Operand,
        instructions: &mut Vec<Instruction>,
        constants: &mut Vec<ConstValue>,
    ) -> Result<(), Diagnostic> {
        let gen = &generators[idx];

        // 计算可迭代对象
        let iterable_reg = self.next_temp_reg();
        self.generate_expr_ir(&gen.iterable, iterable_reg.clone(), instructions, constants)?;

        // 创建迭代器（协议三调用的唯一实现：推导器同时给出结果类型）
        let (iterator_reg, element_ty, has_next_fn, next_fn) = self.emit_iteration_protocol(
            &gen.iterable,
            iterable_reg.clone(),
            false,
            *span,
            instructions,
        );

        // 注册循环变量（具名变量：Local 槽，不产生 SSA 值）
        let var_reg = self.next_local_slot();
        self.register_local(&gen.var, var_reg);

        // 循环开始
        let loop_start_idx = instructions.len();

        // has_next?
        let has_next_reg = self.emit_has_next(&has_next_fn, &iterator_reg, *span, instructions);

        let jump_end_idx = instructions.len();
        instructions.push(Instruction::JmpIfNot {
            cond: has_next_reg.clone(),
            target: 0, // 占位符
            span: self.cur_span,
        });

        // next element
        let element_reg = self.emit_next(&next_fn, &iterator_reg, &element_ty, *span, instructions);

        // 存储到循环变量
        instructions.push(Instruction::Store {
            dst: Operand::Local(var_reg),
            src: element_reg.clone(),
            span: *span,
        });

        // 过滤条件（可选）：不满足则跳回循环头
        let mut cond_jump_idx = None;
        if let Some(cond_expr) = &gen.condition {
            let cond_reg = self.next_temp_reg();
            self.generate_expr_ir(cond_expr, cond_reg.clone(), instructions, constants)?;

            let j = instructions.len();
            instructions.push(Instruction::JmpIfNot {
                cond: cond_reg.clone(),
                target: 0, // 占位符
                span: self.cur_span,
            });
            cond_jump_idx = Some(j);
        }

        // 循环体：内层生成器循环，或最内层的元素计算 + push
        if idx + 1 < generators.len() {
            self.generate_comp_generators_ir(
                element,
                generators,
                idx + 1,
                span,
                result_reg,
                instructions,
                constants,
            )?;
        } else {
            let comp_reg = self.next_temp_reg();
            self.generate_expr_ir(element, comp_reg.clone(), instructions, constants)?;

            instructions.push(Instruction::Call {
                dst: Some(result_reg.clone()),
                func: Operand::Const(ConstValue::String("std.list.push".to_string())),
                args: vec![result_reg.clone(), comp_reg.clone()],
                span: *span,
                def: None,
            });
        }

        // 修复条件跳转：失败 → 跳回本层循环头
        if let Some(j) = cond_jump_idx {
            if let Instruction::JmpIfNot {
                cond: _,
                ref mut target,
                span: _,
            } = instructions[j]
            {
                *target = loop_start_idx;
            }
        }

        // 跳回循环开始
        instructions.push(Instruction::Jmp {
            target: loop_start_idx,
            span: self.cur_span,
        });

        // 修复跳出循环的跳转目标
        let end_pos = instructions.len();
        if let Instruction::JmpIfNot {
            cond: _,
            ref mut target,
            span: _,
        } = instructions[jump_end_idx]
        {
            *target = end_pos;
        }
        Ok(())
    }
}
