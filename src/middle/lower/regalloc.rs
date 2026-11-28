//! 线性扫描寄存器分配器（7b.4）：把 SSA 值（`ValueId`）映射到 u8 帧槽。
//!
//! 设计依据：04-ssa.md §寄存器分配器（自研线性扫描、无寄存器文件 ⇒ 退化为
//! 「按活跃区间首次可用槽位分配」）。槽空间分两段：
//!
//! - `[0, named_base)`：**具名槽**（形参 / env / 具名绑定），由 lowering 单调发放；
//! - `[pool_base, frame_slots)`：**SSA 值槽**，由本模块按活跃区间复用。
//!
//! 活跃区间、定义/使用点与块级活跃性由 `super::liveness` 统一产出（本模块不重算
//! CFG 数据流）；`Phi` 的 `dst` 定义在汇合块入口、`incoming` 的每个 `(P, v)` 是
//! **前驱 P 出口的使用**——与 translator 的块入口 Move 组同源（提交信息）。
//!
//! 本模块**不持有 span / Diagnostic**：预算超限返回 [`Budget`]，由调用方
//! （`lower/scope.rs` 的 `finalize_code_body`）用既有 E3014 发射（码号、文案、
//! span 面全部不变）。

use std::collections::{BTreeSet, HashMap};

use crate::middle::ir::ir::{BasicBlock, ValueId, ValueInfo};

use super::liveness::Liveness;

/// 分配结果。
#[derive(Debug)]
pub(in crate::middle) struct Allocation {
    /// 与 `values` 同索引：`ValueId` → 帧槽（值槽 ≥ 具名基址，且 < `frame_slots`）
    pub value_slots: Vec<usize>,
    /// `locals` 表长度 = 具名基址 + 同时活跃值峰值（含 pinned 占用的具名槽）
    pub frame_slots: usize,
}

/// 预算超限（`required` 是分配后的帧槽数，`limit` 是 u8/255 上限）。
#[derive(Debug)]
pub(in crate::middle) struct Budget {
    pub required: usize,
    pub limit: usize,
}

/// 一个值的活跃区间（闭区间，单位 = 函数内展平的指令下标）。
#[derive(Debug, Clone, Copy)]
struct Interval {
    start: usize,
    end: usize,
}

/// 把每个 SSA 值分配到帧槽：`frame_slots = named_base + max_live`。
///
/// `pinned` 是「这个值必须落在该具名槽」（`slot_for_operand` 耦合改成的钉子，
/// 见提交信息）：pinned 值固定落其具名槽，其余值只用
/// `pool_base` 以上的自由槽，两段不交叉。
///
/// 返回 `Err(Budget)` 当 `frame_slots > limit`；调用方转 E3014。
pub(in crate::middle) fn allocate_value_slots(
    blocks: &[BasicBlock],
    values: &[ValueInfo],
    named_base: usize,
    pinned: &[(ValueId, usize)],
    limit: usize,
) -> Result<Allocation, Budget> {
    let value_count = values.len();
    let live = Liveness::analyze(blocks, value_count);

    // ── 1. 区间：start = 定义点（含 Phi 块首），end = 最后使用 / 出口块末 ──────
    let mut intervals: Vec<Interval> = vec![Interval { start: 0, end: 0 }; value_count];
    for (value, interval) in intervals.iter_mut().enumerate() {
        let def_site = live.def_site[value].unwrap_or(0);
        let mut start = def_site;
        let mut end = def_site;
        for &at in &live.use_sites[value] {
            start = start.min(at);
            end = end.max(at);
        }
        *interval = Interval { start, end };
    }
    // 回边兜底：使用早于定义、或活进「定义之前的块」⇒ 区间保守扩到函数末。
    // 形态本身由收口按实测登记（lowering 现状不产）——这里只做保守扩张。
    for index in 0..blocks.len() {
        for &value in &live.live_in[index] {
            let value_index = value as usize;
            if live.def_site[value_index].is_some_and(|def| live.layout.block_start[index] < def) {
                if live.layout.total > 0 {
                    intervals[value_index].end =
                        intervals[value_index].end.max(live.layout.total - 1);
                }
            } else {
                intervals[value_index].start = intervals[value_index]
                    .start
                    .min(live.layout.block_start[index]);
            }
        }
        for &value in &live.live_out[index] {
            if let Some(end) = live.layout.block_end[index] {
                intervals[value as usize].end = intervals[value as usize].end.max(end);
            }
        }
    }

    // ── 2. pinned 值固定落具名槽；其余值只用 pool_base 以上的自由槽 ──────
    let mut pinned_slot_of: HashMap<usize, usize> = HashMap::new();
    let mut pool_base = named_base;
    for (value, slot) in pinned {
        pinned_slot_of.insert(value.0 as usize, *slot);
        pool_base = pool_base.max(slot + 1);
    }

    let mut order: Vec<usize> = (0..value_count)
        .filter(|value| !pinned_slot_of.contains_key(value))
        .collect();
    order.sort_by_key(|value| (intervals[*value].start, *value));

    let mut value_slots = vec![pool_base; value_count];
    let mut active: Vec<(usize, usize)> = Vec::new();
    let mut free: BTreeSet<usize> = BTreeSet::new();
    let mut next_slot = pool_base;
    for value in order {
        let interval = intervals[value];
        let released: Vec<usize> = active
            .iter()
            .filter(|(end, _)| *end < interval.start)
            .map(|(_, slot)| *slot)
            .collect();
        if !released.is_empty() {
            active.retain(|(end, _)| *end >= interval.start);
            free.extend(released);
        }
        let slot = match free.iter().next().copied() {
            Some(slot) => {
                free.remove(&slot);
                slot
            }
            None => {
                let slot = next_slot;
                next_slot += 1;
                slot
            }
        };
        value_slots[value] = slot;
        active.push((interval.end, slot));
    }
    for (value, slot) in pinned_slot_of {
        value_slots[value] = slot;
    }

    let frame_slots = next_slot.max(pool_base).max(named_base);
    if frame_slots > limit {
        return Err(Budget {
            required: frame_slots,
            limit,
        });
    }
    Ok(Allocation {
        value_slots,
        frame_slots,
    })
}
