//! 字节码解码与模块装配：`BytecodeFile` → `BytecodeModule`。
//!
//! 与 `file.rs` 的分界：`file.rs` 是「字节 ↔ `BytecodeFile`」（`.42` 容器的读写）；
//! 本文件是「文件模型 → 运行模型」——指令操作数解码、调试段回填、全局槽装配。
//! `mod.rs` 只留数据模型（指令 / 模块 / 寄存器定义与 opcode、size）。

use super::*;

/// 从操作数流读取 u16（小端），不足返回 None
fn op_u16(
    operands: &[u8],
    off: usize,
) -> Option<u16> {
    let b = operands.get(off..off + 2)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

/// 从操作数流读取 u32（小端），不足返回 None
fn op_u32(
    operands: &[u8],
    off: usize,
) -> Option<u32> {
    let b = operands.get(off..off + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

impl From<crate::middle::bytecode::file::BytecodeFile> for BytecodeModule {
    fn from(file: crate::middle::bytecode::file::BytecodeFile) -> Self {
        let name = "main".to_string(); // Default module name

        // #327：.42 加载后 FunctionCode.debug_map 恒为空（序列化不落代码段），
        // 真实映射在 debug_section.function_debug_maps 平行数组——按函数索引回填，
        // 同时把 sources 贯通到 debug_sources 供运行时错误渲染
        let debug_section = file.debug_section;
        let debug_sources = debug_section.as_ref().map(|d| d.sources.clone());
        let global_names = debug_section
            .as_ref()
            .map(|d| d.global_names.clone())
            .unwrap_or_default();

        // Convert functions
        let mut functions = Vec::new();
        for (func_idx, func) in file.code_section.functions.into_iter().enumerate() {
            // Decode instructions from BytecodeInstruction to BytecodeInstr
            let mut decoded_instructions = Vec::new();
            let mut labels = std::collections::HashMap::new();
            let debug_map = debug_section
                .as_ref()
                .and_then(|d| d.function_debug_maps.get(func_idx))
                .cloned()
                .unwrap_or(func.debug_map);
            // v2 调试段：局部变量名与 debug_map 同一函数序号平行回填
            let local_names = debug_section
                .as_ref()
                .and_then(|d| d.function_local_names.get(func_idx))
                .cloned()
                .unwrap_or_default();
            let mut ip = 0;
            while ip < func.instructions.len() {
                let instr = &func.instructions[ip];
                // Decode the instruction based on opcode
                match instr.opcode {
                    opcode::LABEL => {
                        if !instr.operands.is_empty() {
                            let label = op_u32(&instr.operands, 0).unwrap_or(0);
                            labels.insert(Label(label), decoded_instructions.len());
                        }
                    }
                    opcode::JMP => {
                        if !instr.operands.is_empty() {
                            let target = op_u32(&instr.operands, 0).unwrap_or(0);
                            decoded_instructions.push(BytecodeInstr::Jmp {
                                target: Label(target),
                            });
                        }
                    }
                    opcode::JMP_IF => {
                        if instr.operands.len() >= 5 {
                            let cond = instr.operands[0] as u16;
                            let target = op_u32(&instr.operands, 1).unwrap_or(0);
                            decoded_instructions.push(BytecodeInstr::JmpIf {
                                cond: Reg(cond),
                                target: Label(target),
                            });
                        }
                    }
                    opcode::JMP_IF_NOT => {
                        if instr.operands.len() >= 5 {
                            let cond = instr.operands[0] as u16;
                            let target = op_u32(&instr.operands, 1).unwrap_or(0);
                            decoded_instructions.push(BytecodeInstr::JmpIfNot {
                                cond: Reg(cond),
                                target: Label(target),
                            });
                        }
                    }
                    opcode::I64_ADD => {
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let lhs = instr.operands[1] as u16;
                            let rhs = instr.operands[2] as u16;
                            decoded_instructions.push(BytecodeInstr::BinaryOp {
                                op: BinaryOp::Add,
                                dst: Reg(dst),
                                lhs: Reg(lhs),
                                rhs: Reg(rhs),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::I64_SUB => {
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let lhs = instr.operands[1] as u16;
                            let rhs = instr.operands[2] as u16;
                            decoded_instructions.push(BytecodeInstr::BinaryOp {
                                op: BinaryOp::Sub,
                                dst: Reg(dst),
                                lhs: Reg(lhs),
                                rhs: Reg(rhs),
                            });
                        }
                    }
                    opcode::I64_MUL => {
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let lhs = instr.operands[1] as u16;
                            let rhs = instr.operands[2] as u16;
                            decoded_instructions.push(BytecodeInstr::BinaryOp {
                                op: BinaryOp::Mul,
                                dst: Reg(dst),
                                lhs: Reg(lhs),
                                rhs: Reg(rhs),
                            });
                        }
                    }
                    opcode::I64_DIV => {
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let lhs = instr.operands[1] as u16;
                            let rhs = instr.operands[2] as u16;
                            decoded_instructions.push(BytecodeInstr::BinaryOp {
                                op: BinaryOp::Div,
                                dst: Reg(dst),
                                lhs: Reg(lhs),
                                rhs: Reg(rhs),
                            });
                        }
                    }
                    opcode::I64_REM => {
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let lhs = instr.operands[1] as u16;
                            let rhs = instr.operands[2] as u16;
                            decoded_instructions.push(BytecodeInstr::BinaryOp {
                                op: BinaryOp::Rem,
                                dst: Reg(dst),
                                lhs: Reg(lhs),
                                rhs: Reg(rhs),
                            });
                        }
                    }
                    opcode::I64_AND => {
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let lhs = instr.operands[1] as u16;
                            let rhs = instr.operands[2] as u16;
                            decoded_instructions.push(BytecodeInstr::BinaryOp {
                                op: BinaryOp::And,
                                dst: Reg(dst),
                                lhs: Reg(lhs),
                                rhs: Reg(rhs),
                            });
                        }
                    }
                    opcode::I64_OR => {
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let lhs = instr.operands[1] as u16;
                            let rhs = instr.operands[2] as u16;
                            decoded_instructions.push(BytecodeInstr::BinaryOp {
                                op: BinaryOp::Or,
                                dst: Reg(dst),
                                lhs: Reg(lhs),
                                rhs: Reg(rhs),
                            });
                        }
                    }
                    opcode::I64_XOR => {
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let lhs = instr.operands[1] as u16;
                            let rhs = instr.operands[2] as u16;
                            decoded_instructions.push(BytecodeInstr::BinaryOp {
                                op: BinaryOp::Xor,
                                dst: Reg(dst),
                                lhs: Reg(lhs),
                                rhs: Reg(rhs),
                            });
                        }
                    }
                    opcode::I64_SHL => {
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let lhs = instr.operands[1] as u16;
                            let rhs = instr.operands[2] as u16;
                            decoded_instructions.push(BytecodeInstr::BinaryOp {
                                op: BinaryOp::Shl,
                                dst: Reg(dst),
                                lhs: Reg(lhs),
                                rhs: Reg(rhs),
                            });
                        }
                    }
                    opcode::I64_SAR => {
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let lhs = instr.operands[1] as u16;
                            let rhs = instr.operands[2] as u16;
                            decoded_instructions.push(BytecodeInstr::BinaryOp {
                                op: BinaryOp::Sar,
                                dst: Reg(dst),
                                lhs: Reg(lhs),
                                rhs: Reg(rhs),
                            });
                        }
                    }
                    opcode::I64_SHR => {
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let lhs = instr.operands[1] as u16;
                            let rhs = instr.operands[2] as u16;
                            decoded_instructions.push(BytecodeInstr::BinaryOp {
                                op: BinaryOp::Shr,
                                dst: Reg(dst),
                                lhs: Reg(lhs),
                                rhs: Reg(rhs),
                            });
                        }
                    }
                    opcode::I64_LT => {
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let lhs = instr.operands[1] as u16;
                            let rhs = instr.operands[2] as u16;
                            decoded_instructions.push(BytecodeInstr::Compare {
                                cmp: CompareOp::Lt,
                                dst: Reg(dst),
                                lhs: Reg(lhs),
                                rhs: Reg(rhs),
                            });
                        }
                    }
                    opcode::I64_LE => {
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let lhs = instr.operands[1] as u16;
                            let rhs = instr.operands[2] as u16;
                            decoded_instructions.push(BytecodeInstr::Compare {
                                cmp: CompareOp::Le,
                                dst: Reg(dst),
                                lhs: Reg(lhs),
                                rhs: Reg(rhs),
                            });
                        }
                    }
                    opcode::I64_GT => {
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let lhs = instr.operands[1] as u16;
                            let rhs = instr.operands[2] as u16;
                            decoded_instructions.push(BytecodeInstr::Compare {
                                cmp: CompareOp::Gt,
                                dst: Reg(dst),
                                lhs: Reg(lhs),
                                rhs: Reg(rhs),
                            });
                        }
                    }
                    opcode::I64_GE => {
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let lhs = instr.operands[1] as u16;
                            let rhs = instr.operands[2] as u16;
                            decoded_instructions.push(BytecodeInstr::Compare {
                                cmp: CompareOp::Ge,
                                dst: Reg(dst),
                                lhs: Reg(lhs),
                                rhs: Reg(rhs),
                            });
                        }
                    }
                    opcode::I64_NE => {
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let lhs = instr.operands[1] as u16;
                            let rhs = instr.operands[2] as u16;
                            decoded_instructions.push(BytecodeInstr::Compare {
                                cmp: CompareOp::Ne,
                                dst: Reg(dst),
                                lhs: Reg(lhs),
                                rhs: Reg(rhs),
                            });
                        }
                    }
                    opcode::I64_EQ => {
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let lhs = instr.operands[1] as u16;
                            let rhs = instr.operands[2] as u16;
                            decoded_instructions.push(BytecodeInstr::Compare {
                                cmp: CompareOp::Eq,
                                dst: Reg(dst),
                                lhs: Reg(lhs),
                                rhs: Reg(rhs),
                            });
                        }
                    }
                    opcode::I64_NEG => {
                        // Unary negation: -x
                        // Operands: dst(1) + src(1)
                        if instr.operands.len() >= 2 {
                            let dst = instr.operands[0] as u16;
                            let src = instr.operands[1] as u16;
                            decoded_instructions.push(BytecodeInstr::UnaryOp {
                                dst: Reg(dst),
                                src: Reg(src),
                                op: UnaryOp::Neg,
                            });
                        }
                    }
                    opcode::I64_NOT => {
                        // Unary logical not: !x（Not 编码 / issue #562：与取负分码，
                        // 往返保真还原 Not）
                        // Operands: dst(1) + src(1)
                        if instr.operands.len() >= 2 {
                            let dst = instr.operands[0] as u16;
                            let src = instr.operands[1] as u16;
                            decoded_instructions.push(BytecodeInstr::UnaryOp {
                                dst: Reg(dst),
                                src: Reg(src),
                                op: UnaryOp::Not,
                            });
                        }
                    }
                    opcode::CALL_STATIC => {
                        // CallStatic: dst(1) + func_id(4) + base_arg_reg(1) + arg_count(1) + args(2*count)
                        if instr.operands.len() >= 7 {
                            let dst = instr.operands[0] as u16;
                            let func_id = op_u32(&instr.operands, 1).unwrap_or(0);
                            let _base_arg_reg = instr.operands[5];
                            let arg_count = instr.operands[6] as usize;

                            // Parse arguments
                            let mut args = Vec::new();
                            for i in 0..arg_count {
                                if 7 + i * 2 + 1 < instr.operands.len() {
                                    let arg_reg = op_u16(&instr.operands, 7 + i * 2).unwrap_or(0);
                                    args.push(Reg(arg_reg));
                                }
                            }

                            // Create CallStatic instruction
                            // Note: dst=0 is a valid register (reg 0), not None
                            // The distinction between "has return value" and "no return value"
                            // should be determined by the function signature, not the dst register
                            let dst_reg = Some(Reg(dst));
                            let call_instr = BytecodeInstr::CallStatic {
                                dst: dst_reg,
                                func: func_id,
                                args,
                            };
                            decoded_instructions.push(call_instr);
                        } else {
                            // Fallback: push Nop
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::CALL_NATIVE => {
                        // CallNative decode: supports old and FFI format
                        // Old:  dst(1) + func_name_idx(4) + base(1) + count(1) + args(2*count)
                        // FFI:  dst(1) + func_name_idx(4) + mech(4) + lib(4) + sym(4) + base(1) + count(1) + args(2*count)
                        if instr.operands.len() >= 7 {
                            let dst = instr.operands[0] as u16;
                            let func_name_idx = op_u32(&instr.operands, 1).unwrap_or(0);

                            // Resolve function name from constant pool
                            let func_name = if let Some(ConstValue::String(s)) =
                                file.const_pool.get(func_name_idx as usize)
                            {
                                s.clone()
                            } else {
                                format!("native_{}", func_name_idx)
                            };

                            // 检查是否有 FFI 元数据（mechanism/lib/symbol 索引）
                            // 如果 operands[6] 作为 arg_count 算出的总量不匹配，说明有额外字段
                            let arg_count_try = instr.operands[6] as usize;
                            let has_ffi_meta = 7 + 2 * arg_count_try != instr.operands.len();

                            let (mechanism, lib, symbol, _base_arg_reg, arg_count, args_start) =
                                if has_ffi_meta {
                                    let mech_idx = op_u32(&instr.operands, 5).unwrap_or(0);
                                    let lib_idx = op_u32(&instr.operands, 9).unwrap_or(0);
                                    let sym_idx = op_u32(&instr.operands, 13).unwrap_or(0);
                                    let mechanism =
                                        resolve_const_string(&file.const_pool, mech_idx as usize);
                                    let lib =
                                        resolve_const_string(&file.const_pool, lib_idx as usize);
                                    let symbol =
                                        resolve_const_string(&file.const_pool, sym_idx as usize);
                                    let _base_arg_reg = instr.operands[17];
                                    let arg_count = instr.operands[18] as usize;
                                    (mechanism, lib, symbol, _base_arg_reg, arg_count, 19)
                                } else {
                                    let _base_arg_reg = instr.operands[5];
                                    let arg_count = arg_count_try;
                                    (
                                        String::new(),
                                        String::new(),
                                        func_name.clone(),
                                        _base_arg_reg,
                                        arg_count,
                                        7,
                                    )
                                };

                            // Parse arguments
                            let mut args = Vec::new();
                            for i in 0..arg_count {
                                if args_start + i * 2 + 1 < instr.operands.len() {
                                    let arg_reg =
                                        op_u16(&instr.operands, args_start + i * 2).unwrap_or(0);
                                    args.push(Reg(arg_reg));
                                }
                            }

                            let dst_reg = Some(Reg(dst));
                            decoded_instructions.push(BytecodeInstr::CallNative {
                                dst: dst_reg,
                                func_name,
                                mechanism,
                                lib,
                                symbol,
                                args,
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::CALL_VIRT => {
                        // CallVirt: dst(1) + obj(1) + method_name_idx(2) + args(1*count) + arg_count(1)
                        if instr.operands.len() >= 5 {
                            let dst = instr.operands[0] as u16;
                            let obj = instr.operands[1] as u16;
                            let method_idx = op_u16(&instr.operands, 2).unwrap_or(0);
                            let arg_count = instr.operands[instr.operands.len() - 1] as usize;
                            let mut args = Vec::with_capacity(arg_count);
                            for i in 0..arg_count {
                                let idx = 4 + i;
                                if idx < instr.operands.len() - 1 {
                                    args.push(Reg(instr.operands[idx] as u16));
                                }
                            }
                            decoded_instructions.push(BytecodeInstr::CallVirt {
                                dst: Some(Reg(dst)),
                                obj: Reg(obj),
                                method_idx,
                                args,
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::CALL_DYN => {
                        // CallDyn: dst(1) + obj(1) + name_idx(2) + args(N) + arg_count(1)
                        if instr.operands.len() >= 5 {
                            let dst = instr.operands[0] as u16;
                            let obj = instr.operands[1] as u16;
                            let _name_idx = op_u16(&instr.operands, 2).unwrap_or(0);
                            let arg_count = instr.operands[instr.operands.len() - 1] as usize;
                            let mut args = Vec::with_capacity(arg_count);
                            for i in 0..arg_count {
                                let idx = 4 + i;
                                if idx < instr.operands.len() - 1 {
                                    args.push(Reg(instr.operands[idx] as u16));
                                }
                            }
                            let dst_reg = Some(Reg(dst));
                            let call_instr = BytecodeInstr::CallDyn {
                                dst: dst_reg,
                                obj: Reg(obj),
                                name_idx: _name_idx,
                                args,
                            };
                            decoded_instructions.push(call_instr);
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::RETURN => {
                        decoded_instructions.push(BytecodeInstr::Return);
                    }
                    opcode::YIELD => {
                        decoded_instructions.push(BytecodeInstr::Yield);
                    }
                    opcode::SPAWN => {
                        // Spawn: dst(2) + closures.len(4) + closures(2*len)
                        // + task_deps.len(4) + for each task: deps.len(4) + deps(4*each)
                        // + task_resources.len(4) + for each task: res.len(4) + for each res: str.len(4) + str_bytes
                        if instr.operands.len() >= 8 {
                            let dst = op_u16(&instr.operands, 0).unwrap_or(0);
                            let closures_count = op_u32(&instr.operands, 2).unwrap_or(0) as usize;
                            let mut closures = Vec::with_capacity(closures_count);
                            for i in 0..closures_count {
                                let offset = 6 + i * 2;
                                if offset + 1 < instr.operands.len() {
                                    let reg = op_u16(&instr.operands, offset).unwrap_or(0);
                                    closures.push(Reg(reg));
                                }
                            }
                            let mut pos = 6 + closures_count * 2;
                            // Read task_deps
                            let mut task_deps: Vec<Vec<u32>> = Vec::new();
                            if pos + 3 < instr.operands.len() {
                                let deps_len = op_u32(&instr.operands, pos).unwrap_or(0) as usize;
                                pos += 4;
                                task_deps.reserve(deps_len);
                                for _ in 0..deps_len {
                                    if pos + 3 < instr.operands.len() {
                                        let dep_count =
                                            op_u32(&instr.operands, pos).unwrap_or(0) as usize;
                                        pos += 4;
                                        let mut deps = Vec::with_capacity(dep_count);
                                        for _ in 0..dep_count {
                                            if pos + 3 < instr.operands.len() {
                                                let dep = op_u32(&instr.operands, pos).unwrap_or(0);
                                                deps.push(dep);
                                                pos += 4;
                                            }
                                        }
                                        task_deps.push(deps);
                                    }
                                }
                            }
                            // Read task_resources
                            let mut task_resources: Vec<Vec<String>> = Vec::new();
                            if pos + 3 < instr.operands.len() {
                                let res_len = op_u32(&instr.operands, pos).unwrap_or(0) as usize;
                                pos += 4;
                                task_resources.reserve(res_len);
                                for _ in 0..res_len {
                                    if pos + 3 < instr.operands.len() {
                                        let str_count =
                                            op_u32(&instr.operands, pos).unwrap_or(0) as usize;
                                        pos += 4;
                                        let mut resources = Vec::with_capacity(str_count);
                                        for _ in 0..str_count {
                                            if pos + 3 < instr.operands.len() {
                                                let str_len = op_u32(&instr.operands, pos)
                                                    .unwrap_or(0)
                                                    as usize;
                                                pos += 4;
                                                if pos + str_len <= instr.operands.len() {
                                                    let s = String::from_utf8_lossy(
                                                        &instr.operands[pos..pos + str_len],
                                                    )
                                                    .to_string();
                                                    resources.push(s);
                                                    pos += str_len;
                                                }
                                            }
                                        }
                                        task_resources.push(resources);
                                    }
                                }
                            }
                            decoded_instructions.push(BytecodeInstr::Spawn {
                                dst: Reg(dst),
                                closures,
                                task_deps,
                                task_resources,
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::SPAWN_FROM_LIST => {
                        // SpawnFromList: dst(2) + closures_list(2)
                        // + task_deps.len(4) + for each task: deps.len(4) + deps(4*each)
                        // + task_resources.len(4) + for each task: res.len(4) + for each res: str.len(4) + str_bytes
                        if instr.operands.len() >= 4 {
                            let dst = op_u16(&instr.operands, 0).unwrap_or(0);
                            let closures_list = op_u16(&instr.operands, 2).unwrap_or(0);
                            let mut pos = 4;
                            // Read task_deps
                            let mut task_deps: Vec<Vec<u32>> = Vec::new();
                            if pos + 3 < instr.operands.len() {
                                let deps_len = op_u32(&instr.operands, pos).unwrap_or(0) as usize;
                                pos += 4;
                                task_deps.reserve(deps_len);
                                for _ in 0..deps_len {
                                    if pos + 3 < instr.operands.len() {
                                        let dep_count =
                                            op_u32(&instr.operands, pos).unwrap_or(0) as usize;
                                        pos += 4;
                                        let mut deps = Vec::with_capacity(dep_count);
                                        for _ in 0..dep_count {
                                            if pos + 3 < instr.operands.len() {
                                                let dep = op_u32(&instr.operands, pos).unwrap_or(0);
                                                deps.push(dep);
                                                pos += 4;
                                            }
                                        }
                                        task_deps.push(deps);
                                    }
                                }
                            }
                            // Read task_resources
                            let mut task_resources: Vec<Vec<String>> = Vec::new();
                            if pos + 3 < instr.operands.len() {
                                let res_len = op_u32(&instr.operands, pos).unwrap_or(0) as usize;
                                pos += 4;
                                task_resources.reserve(res_len);
                                for _ in 0..res_len {
                                    if pos + 3 < instr.operands.len() {
                                        let str_count =
                                            op_u32(&instr.operands, pos).unwrap_or(0) as usize;
                                        pos += 4;
                                        let mut resources = Vec::with_capacity(str_count);
                                        for _ in 0..str_count {
                                            if pos + 3 < instr.operands.len() {
                                                let str_len = op_u32(&instr.operands, pos)
                                                    .unwrap_or(0)
                                                    as usize;
                                                pos += 4;
                                                if pos + str_len <= instr.operands.len() {
                                                    let s = String::from_utf8_lossy(
                                                        &instr.operands[pos..pos + str_len],
                                                    )
                                                    .to_string();
                                                    resources.push(s);
                                                    pos += str_len;
                                                }
                                            }
                                        }
                                        task_resources.push(resources);
                                    }
                                }
                            }
                            decoded_instructions.push(BytecodeInstr::SpawnFromList {
                                dst: Reg(dst),
                                closures_list: Reg(closures_list),
                                task_deps,
                                task_resources,
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::LOAD_CONST => {
                        // LoadConst: dst(1) + const_idx(2)
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let const_idx = op_u16(&instr.operands, 1).unwrap_or(0);
                            decoded_instructions.push(BytecodeInstr::LoadConst {
                                dst: Reg(dst),
                                const_idx,
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::MOV => {
                        // Mov: dst(1) + src(1)
                        if instr.operands.len() >= 2 {
                            let dst = instr.operands[0] as u16;
                            let src = instr.operands[1] as u16;
                            decoded_instructions.push(BytecodeInstr::Mov {
                                dst: Reg(dst),
                                src: Reg(src),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::STRING_LENGTH => {
                        // StringLength: dst(1) + src(1)。
                        // 长度读取（String / List / Array / Tuple / Dict 共用）。
                        if instr.operands.len() >= 2 {
                            let dst = instr.operands[0] as u16;
                            let src = instr.operands[1] as u16;
                            decoded_instructions.push(BytecodeInstr::StringLength {
                                dst: Reg(dst),
                                src: Reg(src),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::STRING_CONCAT => {
                        // StringConcat: dst(1) + str1(1) + str2(1)
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let str1 = instr.operands[1] as u16;
                            let str2 = instr.operands[2] as u16;
                            decoded_instructions.push(BytecodeInstr::StringConcat {
                                dst: Reg(dst),
                                str1: Reg(str1),
                                str2: Reg(str2),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::STRING_EQUAL => {
                        // StringEqual: dst(1) + str1(1) + str2(1)
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let str1 = instr.operands[1] as u16;
                            let str2 = instr.operands[2] as u16;
                            decoded_instructions.push(BytecodeInstr::StringEqual {
                                dst: Reg(dst),
                                str1: Reg(str1),
                                str2: Reg(str2),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::STRING_GET_CHAR => {
                        // StringGetChar: dst(1) + src(1) + index(1)
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let src = instr.operands[1] as u16;
                            let index = instr.operands[2] as u16;
                            decoded_instructions.push(BytecodeInstr::StringGetChar {
                                dst: Reg(dst),
                                src: Reg(src),
                                index: Reg(index),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::STRING_FROM_INT => {
                        // StringFromInt: dst(1) + src(1)
                        if instr.operands.len() >= 2 {
                            let dst = instr.operands[0] as u16;
                            let src = instr.operands[1] as u16;
                            decoded_instructions.push(BytecodeInstr::StringFromInt {
                                dst: Reg(dst),
                                src: Reg(src),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::STRING_FROM_FLOAT => {
                        // StringFromFloat: dst(1) + src(1)
                        if instr.operands.len() >= 2 {
                            let dst = instr.operands[0] as u16;
                            let src = instr.operands[1] as u16;
                            decoded_instructions.push(BytecodeInstr::StringFromFloat {
                                dst: Reg(dst),
                                src: Reg(src),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::LOAD_LOCAL => {
                        // LoadLocal: dst(1) + local_idx(1)
                        if instr.operands.len() >= 2 {
                            let dst = instr.operands[0] as u16;
                            let local_idx = instr.operands[1];
                            decoded_instructions.push(BytecodeInstr::LoadLocal {
                                dst: Reg(dst),
                                local_idx,
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::STORE_LOCAL => {
                        // StoreLocal: local_idx(1) + src(1)
                        if instr.operands.len() >= 2 {
                            let local_idx = instr.operands[0];
                            let src = instr.operands[1] as u16;
                            decoded_instructions.push(BytecodeInstr::StoreLocal {
                                local_idx,
                                src: Reg(src),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::LOAD_ARG => {
                        // LoadArg: dst(1) + arg_idx(1)
                        if instr.operands.len() >= 2 {
                            let dst = instr.operands[0] as u16;
                            let arg_idx = instr.operands[1];
                            decoded_instructions.push(BytecodeInstr::LoadArg {
                                dst: Reg(dst),
                                arg_idx,
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::LOAD_GLOBAL => {
                        // LoadGlobal: dst(1) + global_idx(2, 小端)
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let global_idx = op_u16(&instr.operands, 1).unwrap_or(0);
                            decoded_instructions.push(BytecodeInstr::LoadGlobal {
                                dst: Reg(dst),
                                global_idx,
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::STORE_GLOBAL => {
                        // StoreGlobal: global_idx(2, 小端) + src(1)
                        if instr.operands.len() >= 3 {
                            let global_idx = op_u16(&instr.operands, 0).unwrap_or(0);
                            let src = instr.operands[2] as u16;
                            decoded_instructions.push(BytecodeInstr::StoreGlobal {
                                global_idx,
                                src: Reg(src),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::RETURN_VALUE => {
                        // ReturnValue: value(1) [legacy], or value(2)
                        if instr.operands.len() >= 2 {
                            let value = op_u16(&instr.operands, 0).unwrap_or(0);
                            decoded_instructions
                                .push(BytecodeInstr::ReturnValue { value: Reg(value) });
                        } else if instr.operands.len() == 1 {
                            let value = instr.operands[0] as u16;
                            decoded_instructions
                                .push(BytecodeInstr::ReturnValue { value: Reg(value) });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Return);
                        }
                    }
                    opcode::NEW_LIST_WITH_CAP => {
                        // NewListWithCap: dst(1) + capacity(2)
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let capacity = op_u16(&instr.operands, 1).unwrap_or(0);
                            decoded_instructions.push(BytecodeInstr::NewListWithCap {
                                dst: Reg(dst),
                                capacity,
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::LOAD_ELEMENT => {
                        // LoadElement: dst(1) + array(1) + index(1)
                        if instr.operands.len() >= 3 {
                            let dst = instr.operands[0] as u16;
                            let array = instr.operands[1] as u16;
                            let index = instr.operands[2] as u16;
                            decoded_instructions.push(BytecodeInstr::LoadElement {
                                dst: Reg(dst),
                                array: Reg(array),
                                index: Reg(index),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::CREATE_STRUCT => {
                        // CreateStruct: dst(1) + type_name_idx(4) + field_count(1) + fields(2*count)
                        if instr.operands.len() >= 6 {
                            let dst = instr.operands[0] as u16;
                            let type_name_idx = op_u32(&instr.operands, 1).unwrap_or(0);
                            let field_count = instr.operands[5] as usize;

                            // Resolve type name from constant pool
                            let type_name = if let Some(ConstValue::String(s)) =
                                file.const_pool.get(type_name_idx as usize)
                            {
                                s.clone()
                            } else {
                                format!("struct_{}", type_name_idx)
                            };

                            // Parse field registers
                            let mut fields = Vec::new();
                            for i in 0..field_count {
                                if 6 + i * 2 + 1 < instr.operands.len() {
                                    let field_reg = op_u16(&instr.operands, 6 + i * 2).unwrap_or(0);
                                    fields.push(Reg(field_reg));
                                }
                            }

                            decoded_instructions.push(BytecodeInstr::CreateStruct {
                                dst: Reg(dst),
                                type_name,
                                fields,
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::NEW_DICT => {
                        // NewDict: dst(2) + pair_count(4) + keys(2*count) + values(2*count)
                        if instr.operands.len() >= 6 {
                            let dst = op_u16(&instr.operands, 0).unwrap_or(0);
                            let pair_count = op_u32(&instr.operands, 2).unwrap_or(0) as usize;

                            let mut keys = Vec::with_capacity(pair_count);
                            let mut values = Vec::with_capacity(pair_count);
                            for i in 0..pair_count {
                                let key_offset = 6 + i * 2;
                                let val_offset = 6 + pair_count * 2 + i * 2;
                                if key_offset + 1 < instr.operands.len() {
                                    let key_reg = op_u16(&instr.operands, key_offset).unwrap_or(0);
                                    keys.push(Reg(key_reg));
                                }
                                if val_offset + 1 < instr.operands.len() {
                                    let val_reg = op_u16(&instr.operands, val_offset).unwrap_or(0);
                                    values.push(Reg(val_reg));
                                }
                            }

                            decoded_instructions.push(BytecodeInstr::NewDict {
                                dst: Reg(dst),
                                keys,
                                values,
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::NEW_TUPLE => {
                        // NewTuple: dst(2) + item_count(4) + items(2*count)
                        if instr.operands.len() >= 6 {
                            let dst = op_u16(&instr.operands, 0).unwrap_or(0);
                            let item_count = op_u32(&instr.operands, 2).unwrap_or(0) as usize;

                            let mut items = Vec::with_capacity(item_count);
                            for i in 0..item_count {
                                let item_offset = 6 + i * 2;
                                if item_offset + 1 < instr.operands.len() {
                                    let item_reg =
                                        op_u16(&instr.operands, item_offset).unwrap_or(0);
                                    items.push(Reg(item_reg));
                                }
                            }

                            decoded_instructions.push(BytecodeInstr::NewTuple {
                                dst: Reg(dst),
                                items,
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::NEW_RANGE => {
                        // NewRange: dst(2) + start(2) + end(2) + step(2)
                        if instr.operands.len() >= 8 {
                            let dst = op_u16(&instr.operands, 0).unwrap_or(0);
                            let start = op_u16(&instr.operands, 2).unwrap_or(0);
                            let end = op_u16(&instr.operands, 4).unwrap_or(0);
                            let step = op_u16(&instr.operands, 6).unwrap_or(0);
                            decoded_instructions.push(BytecodeInstr::NewRange {
                                dst: Reg(dst),
                                start: Reg(start),
                                end: Reg(end),
                                step: Reg(step),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::CREATE_VARIANT => {
                        // CreateVariant: dst(2) + group_idx(2) + variant(4) + payload(2)
                        if instr.operands.len() >= 10 {
                            let dst = op_u16(&instr.operands, 0).unwrap_or(0);
                            let group_idx = op_u16(&instr.operands, 2).unwrap_or(0);
                            let variant = op_u32(&instr.operands, 4).unwrap_or(0);
                            let payload = op_u16(&instr.operands, 8).unwrap_or(0);
                            decoded_instructions.push(BytecodeInstr::CreateVariant {
                                dst: Reg(dst),
                                group_idx,
                                variant,
                                payload: Reg(payload),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::VARIANT_TAG => {
                        // VariantTag: dst(2) + obj(2) + group_idx(2)
                        if instr.operands.len() >= 6 {
                            decoded_instructions.push(BytecodeInstr::VariantTag {
                                dst: Reg(op_u16(&instr.operands, 0).unwrap_or(0)),
                                obj: Reg(op_u16(&instr.operands, 2).unwrap_or(0)),
                                group_idx: op_u16(&instr.operands, 4).unwrap_or(0),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::VARIANT_PAYLOAD => {
                        // VariantPayload: dst(2) + obj(2) + group_idx(2)
                        if instr.operands.len() >= 6 {
                            decoded_instructions.push(BytecodeInstr::VariantPayload {
                                dst: Reg(op_u16(&instr.operands, 0).unwrap_or(0)),
                                obj: Reg(op_u16(&instr.operands, 2).unwrap_or(0)),
                                group_idx: op_u16(&instr.operands, 4).unwrap_or(0),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::NEW_ARRAY => {
                        // NewArray: dst(1) + count(4)
                        if instr.operands.len() >= 5 {
                            let dst = instr.operands[0] as u16;
                            let count = op_u32(&instr.operands, 1).unwrap_or(0);
                            decoded_instructions.push(BytecodeInstr::NewArray {
                                dst: Reg(dst),
                                count,
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::CONTAINS => {
                        // Contains: dst(1) + elem(1) + container(1)
                        if instr.operands.len() >= 3 {
                            decoded_instructions.push(BytecodeInstr::Contains {
                                dst: Reg(instr.operands[0] as u16),
                                elem: Reg(instr.operands[1] as u16),
                                container: Reg(instr.operands[2] as u16),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::STORE_ELEMENT => {
                        // StoreElement: array(1) + index(1) + value(1)
                        if instr.operands.len() >= 3 {
                            let array = instr.operands[0] as u16;
                            let index = instr.operands[1] as u16;
                            let value = instr.operands[2] as u16;
                            decoded_instructions.push(BytecodeInstr::StoreElement {
                                array: Reg(array),
                                index: Reg(index),
                                value: Reg(value),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::MAKE_CLOSURE => {
                        // MakeClosure: dst(1) + func_id(4) + env_count(1) + env_regs(2*count)
                        if instr.operands.len() >= 6 {
                            let dst = instr.operands[0] as u16;
                            let func_id = op_u32(&instr.operands, 1).unwrap_or(0);
                            let env_count = instr.operands[5] as usize;

                            let mut env = Vec::new();
                            for i in 0..env_count {
                                if 6 + i * 2 + 1 < instr.operands.len() {
                                    let env_reg = op_u16(&instr.operands, 6 + i * 2).unwrap_or(0);
                                    env.push(Reg(env_reg));
                                }
                            }

                            decoded_instructions.push(BytecodeInstr::MakeClosure {
                                dst: Reg(dst),
                                func: func_id,
                                env,
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    // #254：LoadUpvalue/StoreUpvalue 解码（此前缺失 → 落 Nop 占位，
                    // 闭包捕获在字节码层静默失效；curry 走 LoadArg 不经此路故未暴露）
                    opcode::LOAD_UPVALUE => {
                        // LoadUpvalue: dst(1) + upvalue_idx(1)
                        if instr.operands.len() >= 2 {
                            let dst = instr.operands[0] as u16;
                            let upvalue_idx = instr.operands[1];
                            decoded_instructions.push(BytecodeInstr::LoadUpvalue {
                                dst: Reg(dst),
                                upvalue_idx,
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::STORE_UPVALUE => {
                        // StoreUpvalue: src(1) + upvalue_idx(1)
                        if instr.operands.len() >= 2 {
                            let src = instr.operands[0] as u16;
                            let upvalue_idx = instr.operands[1];
                            decoded_instructions.push(BytecodeInstr::StoreUpvalue {
                                src: Reg(src),
                                upvalue_idx,
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::BORROW => {
                        // Borrow: dst(2) + src(2) + mutable(1)
                        if instr.operands.len() >= 5 {
                            let dst = op_u16(&instr.operands, 0).unwrap_or(0);
                            let src = op_u16(&instr.operands, 2).unwrap_or(0);
                            let mutable = instr.operands[4] != 0;
                            decoded_instructions.push(BytecodeInstr::Borrow {
                                dst: Reg(dst),
                                src: Reg(src),
                                mutable,
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    // ── 其余曾缺解码分支的指令 ─────────────────────────
                    // 格式依据本文档 `BytecodeInstr::operand_len` 的长度表与各变体
                    // 的字段定义。此前这些 opcode 落到静默兜底变 Nop——会让
                    // 「编码器产出、解码器不认」的功能静默失效（如 ref 创建 Arc）。
                    opcode::DROP => {
                        // Drop: value(1)（依据编码器）
                        if !instr.operands.is_empty() {
                            decoded_instructions.push(BytecodeInstr::Drop {
                                value: Reg(instr.operands[0] as u16),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::CLOSE_UPVALUE => {
                        // CloseUpvalue: src(1)（依据编码器）
                        if !instr.operands.is_empty() {
                            decoded_instructions.push(BytecodeInstr::CloseUpvalue {
                                src: Reg(instr.operands[0] as u16),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::STACK_ALLOC => {
                        // StackAlloc: dst(1)（依据编码器）
                        if !instr.operands.is_empty() {
                            decoded_instructions.push(BytecodeInstr::StackAlloc {
                                dst: Reg(instr.operands[0] as u16),
                                // **编码器未编码 size**（`translate_alloc` 只产出
                                // `vec![dst_reg]`）——size 在编解码往返中丢失。
                                // 此处补 0 以保证可解码；若 StackAlloc 将来需要 size，
                                // 应同时修编码器（否则往返不对称）。
                                size: 0,
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::HEAP_ALLOC => {
                        // HeapAlloc: dst(1) + type_id(2)（依据编码器）
                        if instr.operands.len() >= 3 {
                            decoded_instructions.push(BytecodeInstr::HeapAlloc {
                                dst: Reg(instr.operands[0] as u16),
                                type_id: op_u16(&instr.operands, 1).unwrap_or(0),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::CAST => {
                        // Cast: dst(1) + src(1) + target_type_id(2)（依据编码器）
                        if instr.operands.len() >= 4 {
                            decoded_instructions.push(BytecodeInstr::Cast {
                                dst: Reg(instr.operands[0] as u16),
                                src: Reg(instr.operands[1] as u16),
                                target_type_id: op_u16(&instr.operands, 2).unwrap_or(0),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::TYPE_CHECK => {
                        // TypeCheck: value(1) + type_id(2)（依据编码器）
                        if instr.operands.len() >= 3 {
                            decoded_instructions.push(BytecodeInstr::TypeCheck {
                                value: Reg(instr.operands[0] as u16),
                                type_id: op_u16(&instr.operands, 1).unwrap_or(0),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::TYPE_OF => {
                        // TypeOf: dst(1) + src(1)（依据编码器）
                        if instr.operands.len() >= 2 {
                            decoded_instructions.push(BytecodeInstr::TypeOf {
                                dst: Reg(instr.operands[0] as u16),
                                src: Reg(instr.operands[1] as u16),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::BOUNDS_CHECK => {
                        // BoundsCheck: array(1) + index(1)（依据编码器）
                        if instr.operands.len() >= 2 {
                            decoded_instructions.push(BytecodeInstr::BoundsCheck {
                                array: Reg(instr.operands[0] as u16),
                                index: Reg(instr.operands[1] as u16),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    // Nop 是合法的填充指令（编译器用于对齐/占位），显式识别。
                    // 此前无分支 → 落到静默兜底「未知 opcode 用 Nop」而侥幸正确；
                    // 该兜底改为 panic 后必须显式处理，否则合法字节码也会失败。
                    opcode::NOP => {
                        decoded_instructions.push(BytecodeInstr::Nop);
                    }
                    // ── 引用计数族 ─────────────────────────────────────
                    // **字节布局依据编码器**（`translator.rs` 的 `translate_*`）：
                    // 编码器经 `to_reg` 产出寄存器号，上限 255（`operand.rs`
                    // 的 register_overflow 检查），故寄存器**恒为 1 字节**。
                    // 注：`opcode.rs` 的 `OPCODE_INFO.size`（即 `BytecodeInstr::size()`
                    // 的固定部分）**不是**编解码字节布局的依据——它与落盘字节数不是
                    // 同一事实（见 `BytecodeInstr::size` 的文档）。判据只能是本文件
                    // 各 `translate_*` 实际写入的操作数字节；曾据旧 size 表实现导致字段错位。
                    // 此前这 6 个 opcode 无解码分支，落到 `_ =>` 静默变 Nop——
                    // `ref 42`（弱引用创建）即触发，功能静默失效。
                    opcode::ARC_NEW => {
                        // ArcNew: dst(1) + src(1)。编码器: vec![dst_reg, src_reg]
                        if instr.operands.len() >= 2 {
                            decoded_instructions.push(BytecodeInstr::ArcNew {
                                dst: Reg(instr.operands[0] as u16),
                                src: Reg(instr.operands[1] as u16),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::RC_NEW => {
                        // RcNew: dst(1) + src(1)。编码器: vec![dst_reg, src_reg]
                        if instr.operands.len() >= 2 {
                            decoded_instructions.push(BytecodeInstr::RcNew {
                                dst: Reg(instr.operands[0] as u16),
                                src: Reg(instr.operands[1] as u16),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::ARC_CLONE => {
                        // ArcClone: dst(1) + src(1)。编码器: vec![dst_reg, src_reg]
                        if instr.operands.len() >= 2 {
                            decoded_instructions.push(BytecodeInstr::ArcClone {
                                dst: Reg(instr.operands[0] as u16),
                                src: Reg(instr.operands[1] as u16),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::ARC_DROP => {
                        // ArcDrop: src(1)。编码器: vec![reg]
                        if !instr.operands.is_empty() {
                            decoded_instructions.push(BytecodeInstr::ArcDrop {
                                src: Reg(instr.operands[0] as u16),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::WEAK_NEW => {
                        // WeakNew: dst(1) + src(1)。无编码器（死路径），按变体定义
                        if instr.operands.len() >= 2 {
                            decoded_instructions.push(BytecodeInstr::WeakNew {
                                dst: Reg(instr.operands[0] as u16),
                                src: Reg(instr.operands[1] as u16),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::WEAK_UPGRADE => {
                        // WeakUpgrade: dst(1) + src(1)。无编码器（死路径）
                        if instr.operands.len() >= 2 {
                            decoded_instructions.push(BytecodeInstr::WeakUpgrade {
                                dst: Reg(instr.operands[0] as u16),
                                src: Reg(instr.operands[1] as u16),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::RELEASE => {
                        // Release: src(2)
                        if instr.operands.len() >= 2 {
                            let src = op_u16(&instr.operands, 0).unwrap_or(0);
                            decoded_instructions.push(BytecodeInstr::Release { src: Reg(src) });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::GET_FIELD => {
                        // GetField: dst(1) + src(1) + field_idx(2)
                        if instr.operands.len() >= 4 {
                            let dst = instr.operands[0] as u16;
                            let src = instr.operands[1] as u16;
                            let field_idx = op_u16(&instr.operands, 2).unwrap_or(0);
                            decoded_instructions.push(BytecodeInstr::GetField {
                                dst: Reg(dst),
                                src: Reg(src),
                                field_idx,
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    opcode::SET_FIELD => {
                        // SetField: src(1) + field_idx(2) + value(1)
                        if instr.operands.len() >= 4 {
                            let src = instr.operands[0] as u16;
                            let field_idx = op_u16(&instr.operands, 1).unwrap_or(0);
                            let value = instr.operands[3] as u16;
                            decoded_instructions.push(BytecodeInstr::SetField {
                                src: Reg(src),
                                field_idx,
                                value: Reg(value),
                            });
                        } else {
                            decoded_instructions.push(BytecodeInstr::Nop);
                        }
                    }
                    unknown => {
                        // 未知 opcode 不再静默变 Nop（#271 静默兜底族）：
                        // 静默吞掉会让「编码器与解码器漂移」表现为功能莫名失效，
                        // 且丢失全部定位信息。此处显式 panic 并给出 opcode 值。
                        //
                        // 注：`From` trait 无法返回 `Result`，故用 panic 而非错误返回。
                        // 后续应把该转换改为 `TryFrom`（调用点 13 处），使未知 opcode
                        // 可被上层诊断渲染而非终止进程。
                        panic!(
                            "字节码解码遇到未知 opcode 0x{unknown:02X}（函数 '{}'，指令 #{ip}）——                             编码器与解码器可能已漂移，请核对 opcode.rs 与 bytecode.rs 的分支表",
                            func.name
                        );
                    }
                }
                ip += 1;
            }

            // 6.2 载体统一：签名与类型表在 BytecodeFile / BytecodeModule 两侧同为 MonoType，
            // 解码原样搬运。此前解码期把 MonoType 有损降级为 ast::Type（Struct/Enum/Ref/
            // TypeVar/TypeRef/Union/Intersection/AssocType 与非 String|Bytes|Tuple 的 Generic
            // 全塌成 Void，见 docs/src/dev/architecture/02-frontend.md §2.1），该降级桥
            // 已于 6.2.2 删除——类型表与签名因此不再丢结构。
            let byte_func = BytecodeFunction {
                name: func.name,
                params: func.params,
                return_type: func.return_type,
                local_count: func.local_count,
                local_names,
                // v5 起随函数记录落盘；此前载入侧硬编 0 是数据丢失缺陷
                upvalue_count: func.upvalue_count,
                instructions: decoded_instructions,
                labels, // Populated from opcode::LABEL
                debug_map,
            };
            functions.push(byte_func);
        }

        // T4：入口点用 `idx + 1` 编码，0 = 无入口（Script 模式或纯库模块）。
        // 此前这里写「entry_point == 0 且有函数就用 0 号」——那是第二个静默
        // 兜底：无 main 的文件会随机执行第一个函数（#271 同类）。
        let entry_point = if file.header.entry_point > 0 {
            Some(file.header.entry_point as usize - 1)
        } else {
            None
        };

        // T2：按保留名定位模块初始化函数（codegen 追加到函数表末尾）。
        let init_function = functions.iter().position(|f| {
            f.name == crate::middle::passes::codegen::translator::MODULE_INIT_FUNCTION
        });

        BytecodeModule {
            name,
            constants: file.const_pool,
            functions,
            type_table: file.type_table,
            vtables: file.vtables,
            // v5：全局表随 .42 落盘（名字 + 类型号）；此前恒为空（.42 数据保真的 2341 项）
            globals: file.globals,
            entry_point,
            init_function,
            // #327：贯通 DebugSection.sources——.42 直跑也能渲染栈帧源码上下文
            debug_sources,
            // #368：全局槽位名表随调试段进模块
            global_names,
        }
    }
}

/// 从常量池解析字符串
fn resolve_const_string(
    pool: &[ConstValue],
    idx: usize,
) -> String {
    if let Some(ConstValue::String(s)) = pool.get(idx) {
        s.clone()
    } else {
        String::new()
    }
}
