//! #591 判据：**值**（SSA 临时值）的释放事实。
//!
//! 性质 =「每个需要释放的值在它死去的块里有一个释放点，且该点不早于它的任何
//! 使用、不把它活出本块」。直线函数与多块函数（分支/循环）适用；`Phi` 的
//! incoming 算**前驱出口**的使用，跨回边与只作 incoming 的值保守不发（负控）。
//!
//! # 门依据（coding-rules 第七部分）
//!
//! **条款**：`docs/src/dev/architecture/03-ir-and-criteria.md` 的槽位复用与 PlanId 键控的
//! 跨阶段事实口径——释放事实由生产侧（lower）给出，消费侧（AOT 所有权）不自行
//! 重算。**病史**：#591 记录「Drop 全为 local、无 Drop(Value)」，AOT 只能把 Drop
//! 当 NOP。**证明门**：换一个正确的替代实现（例如在 regalloc 的活跃区间上算释放
//! 点）不会让本条变红——断言的是「释放点存在且在使用之后」，不是实现位置。
//!
//! 边界（不在本条判据内）：只作为 `Phi` incoming 的值、无使用者的 dead def、
//! 跨回边的值（保守不发）；`Ret` 处的值（随返回逸出，不释放）；原语值
//! （Int/Float/Bool/Char，编译器复制，无资源可释放）。

use std::collections::{HashMap, HashSet};

use crate::frontend::core::types::trait_data::TraitTable;
use crate::middle::ir::ir::{
    BasicBlock, FunctionBody, Instruction, ModuleIR, Operand, ValueId, ValueInfo,
};
use crate::middle::lower::liveness::Liveness;
use crate::middle::lower::release::needs_release;

use super::corpus::{corpus_files, reaches_ir_generation};
use super::support::compile_ir;

/// `main` 的单块指令序列与值表（多块返回 None）。
fn single_block(ir: &ModuleIR) -> Option<(&Vec<Instruction>, &Vec<ValueInfo>)> {
    for function in &ir.functions {
        if function.name != "main" {
            continue;
        }
        let FunctionBody::Code { blocks, values, .. } = &function.body else {
            continue;
        };
        if blocks.len() != 1 {
            return None;
        }
        return Some((&blocks[0].instructions, values));
    }
    None
}

/// 该值在指令序列里的全部**读取**下标（`use_operands` 是使用点的唯一判据）。
///
/// `Drop` 自身也读它释放的那个值——但释放点正是本判据的被断言对象，故排除，
/// 否则「最后一次使用」会退化成「释放点自己」而判据空转。
fn read_positions(
    instructions: &[Instruction],
    vid: ValueId,
) -> Vec<usize> {
    let mut out = Vec::new();
    for (idx, instr) in instructions.iter().enumerate() {
        if matches!(instr, Instruction::Drop { .. }) {
            continue;
        }
        for op in instr.use_operands() {
            if matches!(op, Operand::Value(id) if *id == vid) {
                out.push(idx);
            }
        }
    }
    out
}

/// 直线函数：每个值释放点都紧跟在它最后一次读取之后，且此后不再读取。
#[test]
fn test_value_drops_follow_last_use_in_straight_line_function() {
    // Arrange：单块函数，`s` 的拼接结果是一次纯临时值（String，拥有堆资源）
    let ir = compile_ir(
        "use std.string\n\
         main: () -> Int = {\n\
             s = \"hello\" + \"world\"\n\
             string.len(s)\n\
         }\n",
    );
    let (instructions, values) = single_block(&ir).expect("夹具必须是单块函数");

    // Act：收集所有值释放点
    let drops: Vec<(usize, ValueId)> = instructions
        .iter()
        .enumerate()
        .filter_map(|(idx, instr)| match instr {
            Instruction::Drop {
                src: Operand::Value(id),
                ..
            } => Some((idx, *id)),
            _ => None,
        })
        .collect();

    // Assert：至少一条（判据不空转）
    assert!(
        !drops.is_empty(),
        "直线函数必须产出值释放事实，实际 0 条：{instructions:#?}"
    );
    for (drop_idx, vid) in drops {
        let reads = read_positions(instructions, vid);
        let last_read = reads.iter().copied().max().expect("被释放的值必须被读过");
        // 释放点在使用之后，且此后不再有该值的读取（同一使用点可有多条释放，
        // 组内顺序按 id 升序——故此处判「在使用之后」而不是「紧邻」）。
        assert!(
            drop_idx > last_read,
            "释放点不得早于任何使用（值 {vid:?}）：reads={reads:?}，drop={drop_idx}"
        );
        let later: Vec<usize> = reads.into_iter().filter(|r| *r > drop_idx).collect();
        assert!(
            later.is_empty(),
            "释放点之后不得再读取该值（值 {vid:?}）：later={later:?}，drop={drop_idx}"
        );
        // 原语值（Int/Float/Bool/Char）由编译器复制、无资源可释放——不得出现在释放点里。
        let info = values.get(vid.0 as usize).expect("被释放的值必须在值表里");
        assert!(
            !TraitTable::is_primitive_value_type(&info.ty),
            "原语值不得发释放点：值 {vid:?} 类型 {:?}",
            info.ty
        );
    }
}

/// 多块函数：值在分支块内最后一次使用之后发释放点（CFG 活跃性判据）。
///
/// 替换阶段一的「多块函数零释放」负控（#591 阶段二的行为变化）：负控意图改由
/// 「释放点之后不得再读」「不得活出本块」两条断言承接，CFG 形态的负控见
/// `middle/lower/tests/release.rs`。
#[test]
fn test_value_drops_emitted_in_multi_block_function() {
    // Arrange：if 两支各自构造 String 临时值并就地消费——值死在分支块内
    let ir = compile_ir(
        "use std.string\n\
         main: () -> Int = {\n\
             mut i = 0\n\
             if i == 0 {\n\
                 s = \"a\" + \"b\"\n\
                 string.len(s)\n\
             } else {\n\
                 t = \"c\" + \"d\"\n\
                 string.len(t)\n\
             }\n\
             0\n\
         }\n",
    );

    // Act：在 main 的多块体里收集值释放点并逐条核对
    let mut blocks_found = 0usize;
    let mut checked = false;
    for function in &ir.functions {
        if function.name != "main" {
            continue;
        }
        let FunctionBody::Code {
            blocks: body,
            values,
            ..
        } = &function.body
        else {
            continue;
        };
        blocks_found = body.len();
        let mut value_drops = 0usize;
        for block in body {
            for (index, instr) in block.instructions.iter().enumerate() {
                let Instruction::Drop {
                    src: Operand::Value(vid),
                    ..
                } = instr
                else {
                    continue;
                };
                value_drops += 1;
                let mut later_reads = 0usize;
                for later in &block.instructions[index + 1..] {
                    for op in later.use_operands() {
                        if let Operand::Value(value) = op {
                            if value == vid {
                                later_reads += 1;
                            }
                        }
                    }
                }
                assert_eq!(
                    later_reads, 0,
                    "释放点之后不得再读该值（值 {vid:?}，块内下标 {index}）"
                );
                let info = values.get(vid.0 as usize).expect("被释放的值必须在值表里");
                assert!(
                    !TraitTable::is_primitive_value_type(&info.ty),
                    "原语值不得发释放点：值 {vid:?} 类型 {:?}",
                    info.ty
                );
            }
        }
        assert!(
            value_drops > 0,
            "多块函数必须发值释放事实（CFG 活跃性）：实际 0 条"
        );
        checked = true;
    }

    // Assert：夹具确实是多块函数，且证据面非空
    assert!(checked, "夹具必须产出 main 函数");
    assert!(
        blocks_found > 1,
        "夹具必须是多块函数，实际 {blocks_found} 块"
    );
}

/// 从块 `from` 出发可达的块下标集合（`label → 块下标` 映射后走 `successors`）。
fn reachable_blocks(
    blocks: &[BasicBlock],
    from: usize,
) -> HashSet<usize> {
    let mut index_of_label: HashMap<usize, usize> = HashMap::new();
    for (index, block) in blocks.iter().enumerate() {
        index_of_label.insert(block.label, index);
    }
    let mut seen: HashSet<usize> = HashSet::new();
    let mut stack = vec![from];
    while let Some(current) = stack.pop() {
        if !seen.insert(current) {
            continue;
        }
        for successor in &blocks[current].successors {
            if let Some(&next) = index_of_label.get(successor) {
                stack.push(next);
            }
        }
    }
    seen
}

/// 语料级性质：每个 `Drop(Value)` 都落在值死去的块里，且同一路径上至多释放一次。
///
/// 证明门：断言的是「释放点与 CFG 死亡点」的关系，不是当前实现的位置——换一个
/// 正确的规划器（例如按割点/liveness 精确投放）同样成立。
#[test]
fn test_value_release_respects_cfg_liveness_across_corpus() {
    // Arrange：语料发现（compile-error / skip 不到达 IR，剔出合同面）
    let mut examined = 0usize;
    let mut value_drops = 0usize;
    let mut multi_block_functions_with_drops = 0usize;
    let mut violations: Vec<String> = Vec::new();

    // Act：逐文件走真实生成序列，逐函数核对释放事实
    for file in corpus_files() {
        if !reaches_ir_generation(&file) {
            continue;
        }
        let source = std::fs::read_to_string(&file).expect("语料文件必须可读");
        let ir = compile_ir(&source);
        let relative = file
            .strip_prefix(env!("CARGO_MANIFEST_DIR"))
            .unwrap_or(&file)
            .display()
            .to_string();
        examined += 1;
        for function in &ir.functions {
            let FunctionBody::Code { blocks, values, .. } = &function.body else {
                continue;
            };
            let live = Liveness::analyze(blocks, values.len());
            let mut drops_in_function = 0usize;
            let mut drop_blocks: HashMap<u32, Vec<usize>> = HashMap::new();
            for (block_index, block) in blocks.iter().enumerate() {
                for (index, instr) in block.instructions.iter().enumerate() {
                    let Instruction::Drop {
                        src: Operand::Value(vid),
                        ..
                    } = instr
                    else {
                        continue;
                    };
                    value_drops += 1;
                    drops_in_function += 1;
                    drop_blocks.entry(vid.0).or_default().push(block_index);
                    let value = vid.0 as usize;
                    let Some(info) = values.get(value) else {
                        violations.push(format!(
                            "{relative} / {}: 释放值 {vid:?} 不在值表",
                            function.name
                        ));
                        continue;
                    };
                    if !needs_release(&info.ty) {
                        violations.push(format!(
                            "{relative} / {}: 释放了无需释放的类型 {:?}（值 {vid:?}）",
                            function.name, info.ty
                        ));
                    }
                    if live.def_site[value].is_none() {
                        violations.push(format!(
                            "{relative} / {}: 释放了无定义的值 {vid:?}",
                            function.name
                        ));
                    }
                    if live.live_out[block_index].contains(&vid.0) {
                        violations.push(format!(
                            "{relative} / {}: 值 {vid:?} 活出块 {block_index} 仍被释放",
                            function.name
                        ));
                    }
                    if live.wrapped.contains(&vid.0) {
                        violations.push(format!(
                            "{relative} / {}: 回边/use-before-def 值 {vid:?} 不得释放",
                            function.name
                        ));
                    }
                    for later in &block.instructions[index + 1..] {
                        for op in later.use_operands() {
                            if let Operand::Value(later_vid) = op {
                                if later_vid == vid {
                                    violations.push(format!(
                                        "{relative} / {}: 值 {vid:?} 在释放点之后仍被读（块 {block_index}）",
                                        function.name
                                    ));
                                }
                            }
                        }
                    }
                }
            }
            if blocks.len() > 1 && drops_in_function > 0 {
                multi_block_functions_with_drops += 1;
            }
            // 同一值的两个释放块互不可达：一条执行路径上不得重复释放
            for (value, blocks_of_value) in &drop_blocks {
                for &from in blocks_of_value {
                    let reachable = reachable_blocks(blocks, from);
                    for &to in blocks_of_value {
                        if from != to && reachable.contains(&to) {
                            violations.push(format!(
                                "{relative} / {}: 值 {value} 在块 {from}→{to} 的路径上重复释放",
                                function.name
                            ));
                        }
                    }
                }
            }
        }
    }

    // Assert
    assert!(
        examined > 200,
        "判据证据面异常收窄：只检查了 {examined} 个语料"
    );
    assert!(value_drops > 0, "判据不得空转：语料中没有任何值释放事实");
    assert!(
        multi_block_functions_with_drops > 0,
        "多块函数必须出现值释放事实（CFG 活跃性已接入）：实际 0 个函数"
    );
    assert!(
        violations.is_empty(),
        "值释放事实违反 CFG 活跃性（{} 条）：\n{}",
        violations.len(),
        violations.join("\n")
    );
}
