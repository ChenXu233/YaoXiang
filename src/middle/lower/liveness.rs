//! 块级布局与后向活跃性——值槽分配与值释放事实共用的事实源。
//!
//! 设计依据：03-ir-and-criteria.md §寄存器分配器（7b.4 的块级后向数据流）。本模块只产出
//! **事实**（展平布局、定义点、使用点、块级 `live_in`/`live_out`），不做分配、
//! 不发指令；`regalloc` 按这些事实算活跃区间。
//!
//! `Phi` 语义（与 translator 的块入口 Move 组同源）：`Phi` 的 `dst` 定义在汇合块
//! 入口；`incoming` 的每个 `(P, v)` 是**前驱 P 出口的使用**，不是汇合块内的使用。
//! 因此块内使用集**刻意排除 `Phi`**，`incoming` 由 `phi_edge_values[P]` 进入 P 的
//! `live_out`。`Instruction::use_operands` 把 `incoming` 当使用点，直接扫它会
//! 把汇合块当成使用点——需要「值在哪个块里被读」的消费者一律走本模块的事实。
//!
//! 回边保守：`live_in` 落在定义之前（布局序上使用早于定义）的形态无法用线性
//! 区间表达，归入 `wrapped`——分配器把区间保守扩到函数末，释放事实整值不发。

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::middle::ir::ir::{BasicBlock, Instruction, Operand};

/// 展平布局：块区间（闭区间，单位 = 函数内展平指令下标）与总指令数。
pub(in crate::middle) struct Layout {
    pub block_start: Vec<usize>,
    pub block_end: Vec<Option<usize>>,
    pub total: usize,
}

/// 块级活跃性事实（与 `values` 同索引的定义/使用点，与块同索引的活跃集合）。
pub(in crate::middle) struct Liveness {
    pub layout: Layout,
    /// 值 → 定义点（`Phi` 取块首下标；无定义保持 `None`）
    pub def_site: Vec<Option<usize>>,
    /// 值 → 全部使用点（展平下标；不含 `Phi` 的 `incoming`）
    pub use_sites: Vec<Vec<usize>>,
    pub live_in: Vec<HashSet<u32>>,
    pub live_out: Vec<HashSet<u32>>,
    /// 块内最后使用：块下标 → 值 → 块内指令下标（不含 `Phi` 的 `incoming`）
    pub last_use_in_block: Vec<BTreeMap<u32, usize>>,
    /// 回边/use-before-def 保守集：`live_in` 落在定义之前的块里出现过的值
    pub wrapped: HashSet<u32>,
}

impl Liveness {
    /// 对一块函数体做块级后向数据流（`live_in = gen ∪ (live_out − kill)`）。
    pub(in crate::middle) fn analyze(
        blocks: &[BasicBlock],
        value_count: usize,
    ) -> Self {
        // ── 1. 布局：块区间（展平下标）与 label → 块下标 ──────────────
        let mut block_start: Vec<usize> = Vec::with_capacity(blocks.len());
        let mut block_end: Vec<Option<usize>> = Vec::with_capacity(blocks.len());
        let mut label_to_block: HashMap<usize, usize> = HashMap::new();
        let mut cursor = 0usize;
        for (index, block) in blocks.iter().enumerate() {
            label_to_block.insert(block.label, index);
            block_start.push(cursor);
            cursor += block.instructions.len();
            block_end.push(
                cursor
                    .checked_sub(1)
                    .filter(|_| !block.instructions.is_empty()),
            );
        }
        let total = cursor;

        // ── 2. 定义点 / 使用点 / Phi 入边 ──────────────
        let mut def_sites: Vec<Option<usize>> = vec![None; value_count];
        let mut use_sites: Vec<Vec<usize>> = vec![Vec::new(); value_count];
        // (前驱块下标, 值)：该值必须在前驱出口活着
        let mut phi_edge_values: Vec<HashSet<u32>> = vec![HashSet::new(); blocks.len()];
        let mut in_block_uses: Vec<HashSet<u32>> = vec![HashSet::new(); blocks.len()];
        let mut in_block_defs: Vec<HashSet<u32>> = vec![HashSet::new(); blocks.len()];
        let mut first_def_in_block: Vec<BTreeMap<u32, usize>> = vec![BTreeMap::new(); blocks.len()];
        let mut last_use_in_block: Vec<BTreeMap<u32, usize>> = vec![BTreeMap::new(); blocks.len()];

        for (index, block) in blocks.iter().enumerate() {
            for (offset, instruction) in block.instructions.iter().enumerate() {
                let at = block_start[index] + offset;
                match instruction {
                    Instruction::Phi { dst, incoming, .. } => {
                        // Phi dst 定义在块入口：定义点取块首指令下标
                        if let Operand::Value(id) = dst {
                            let id = id.0;
                            let head = block_start[index];
                            def_sites[id as usize] = Some(
                                def_sites[id as usize].map_or(head, |existing| existing.min(head)),
                            );
                            in_block_defs[index].insert(id);
                            first_def_in_block[index].entry(id).or_insert(head);
                        }
                        for (predecessor_label, source) in incoming {
                            let Operand::Value(id) = source else {
                                continue;
                            };
                            if let Some(&predecessor) = label_to_block.get(predecessor_label) {
                                phi_edge_values[predecessor].insert(id.0);
                            }
                        }
                    }
                    _ => {
                        for operand in instruction.def_operands() {
                            if let Operand::Value(id) = operand {
                                def_sites[id.0 as usize] = Some(
                                    def_sites[id.0 as usize]
                                        .map_or(at, |existing| existing.min(at)),
                                );
                                in_block_defs[index].insert(id.0);
                                first_def_in_block[index].entry(id.0).or_insert(at);
                            }
                        }
                        for operand in instruction.use_operands() {
                            if let Operand::Value(id) = operand {
                                use_sites[id.0 as usize].push(at);
                                in_block_uses[index].insert(id.0);
                                // 顺序扫描：后写的下标即块内最后一次使用
                                last_use_in_block[index].insert(id.0, offset);
                            }
                        }
                    }
                }
            }
        }

        // ── 3. 块级活跃性：live_in = gen ∪ (live_out − kill) ──────────────
        // gen 只收**向上暴露**的使用（同块内先于定义的使用）——否则单块函数体里
        // 每个值都会被拉到块首，复用会完全失效。
        let mut gen: Vec<HashSet<u32>> = vec![HashSet::new(); blocks.len()];
        for index in 0..blocks.len() {
            for &value in &in_block_uses[index] {
                let first_def = first_def_in_block[index].get(&value).copied();
                let exposed = block_start[index]..=block_end[index].unwrap_or(block_start[index]);
                let visible = use_sites[value as usize]
                    .iter()
                    .copied()
                    .filter(|at| exposed.contains(at))
                    .min();
                if let Some(at) = visible {
                    if first_def.is_none_or(|def| at < def) {
                        gen[index].insert(value);
                    }
                }
            }
        }
        let mut live_in: Vec<HashSet<u32>> = gen.clone();
        let mut live_out: Vec<HashSet<u32>> = vec![HashSet::new(); blocks.len()];
        loop {
            let mut changed = false;
            for index in (0..blocks.len()).rev() {
                let mut out: HashSet<u32> = phi_edge_values[index].clone();
                for successor in &blocks[index].successors {
                    if let Some(&next) = label_to_block.get(successor) {
                        out.extend(live_in[next].iter().copied());
                    }
                }
                let mut input: HashSet<u32> = gen[index].clone();
                for &value in out.iter() {
                    if !in_block_defs[index].contains(&value) {
                        input.insert(value);
                    }
                }
                if out != live_out[index] || input != live_in[index] {
                    live_out[index] = out;
                    live_in[index] = input;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }

        // ── 4. 回边/use-before-def 保守集：`live_in` 落在定义之前的块里 ────
        // 线性区间表达不了「使用早于定义」的形态；分配器据此把区间扩到函数末，
        // 释放事实整值不发（提前释放属 D 类静默错值）。
        let mut wrapped: HashSet<u32> = HashSet::new();
        for index in 0..blocks.len() {
            for &value in &live_in[index] {
                if def_sites[value as usize].is_some_and(|def| block_start[index] < def) {
                    wrapped.insert(value);
                }
            }
        }

        Self {
            layout: Layout {
                block_start,
                block_end,
                total,
            },
            def_site: def_sites,
            use_sites,
            live_in,
            live_out,
            last_use_in_block,
            wrapped,
        }
    }
}
