//! #591：**值**（SSA 临时值）的释放事实（`Drop(Value)`）。
//!
//! 释放事实此前只覆盖具名变量（`ReleasePlan` 的值是变量名，`emit_release_drops`
//! 只产 `Operand::Local`）。本模块给 SSA 值发行 `Drop(Value)`，判据是 **CFG 活跃性**：
//!
//! - 释放点 = 值在本块内的**最后一次使用**之后；
//! - 前提 = 该值**不活出本块**（`v ∉ live_out[b]`）——后继块还要读它就不能发；
//! - `Phi` 的 `incoming` 是**前驱出口**的使用（`liveness` 已把它记进前驱的
//!   `live_out`），因此只在汇合块里扫「块内使用」不会把前驱的值提前释放；
//! - 回边/use-before-def（`Liveness::wrapped`）中，只有定义已支配全部使用的值
//!   才可按块级活跃性在最后使用后释放（定义先于首次使用，回边进入下一轮前消费的是
//!   上一轮动态实例）；任何一条入口路径可能绕过定义先用的形态仍整值不发，避免把
//!   未定义或仍被后续轮次读取的值提前释放；
//! - 终结指令之后无法插入：`Ret` 的值随返回逸出，`JmpIf` 的条件不可能是待释放的
//!   堆值（Bool 原语），anchor 是终结指令时直接跳过。
//!
//! 保守边界（本批明确不发，宁漏不错）：
//!
//! - 无使用者的值（dead def），除非调用方已经证明它是带用户 Drop 的丢弃调用
//!   结果（`Call`/`CallDyn`）；这种结果在定义点后立即释放；
//! - 只作为某 `Phi` incoming 的值（前驱出口使用、后继块没有 use 点，安全落点需要
//!   边分裂，另立）；
//! - `wrapped` 中定义未支配全部使用的 use-before-def 形态（可能未定义先用或
//!   入口旁路定义，仍保守不发）。
//!
//! 语义面：`DROP` 在解释器里是 NOP（`backends/interpreter/.../ops/control.rs`），
//! 故本事实对 VM 语料零影响；它服务的是 AOT 侧的所有权/RC 与槽位复用。
//!
//! 事实口径：**「此后 IR 不再读取该值」**——不是「该对象此刻被销毁」。后端按自己的
//! 所有权模型消费它（RC 把 `Drop(v)` 读作「v 少一个持有者」；标量路径是 NOP）。
//! 因此前置条件是后端拷贝语义（`Load`/`Move`/`Store`）让每个持有者各持一份引用，
//! 否则释放点必须由后端自己再收紧——这条前提写在这里，不埋在实现里。

use std::collections::BTreeMap;

use crate::frontend::core::types::trait_data::TraitTable;
use crate::frontend::core::types::MonoType;
use crate::middle::ir::ir::{
    partition_blocks, BasicBlock, Instruction, Operand, ValueId, ValueInfo,
};
use crate::middle::lower::liveness::Liveness;
use crate::util::span::Span;

/// 一条释放事实：`block`（`blocks` 下标）的旧块内下标 `after` 之后插一条
/// `Drop(value)`。`after` 指向释放点锚定的那条指令（同一落点的多个值共享 span）。
#[derive(Debug, Clone, Copy)]
pub(in crate::middle) struct ValueRelease {
    pub block: usize,
    pub after: usize,
    pub value: ValueId,
    pub span: Span,
}

/// 规划整个函数的值释放点（纯事实，不改 IR）。
///
/// 返回顺序 = 块下标升序、块内 `ValueId` 升序（`BTreeMap` 迭代序），确定性由本
/// 顺序与 `apply` 的同一落点排序共同保证。
pub(in crate::middle) fn plan_value_releases(
    blocks: &[BasicBlock],
    values: &[ValueInfo],
    live: &Liveness,
) -> Vec<ValueRelease> {
    let mut releases: Vec<ValueRelease> = Vec::new();
    for (index, block) in blocks.iter().enumerate() {
        for (&value, &after) in &live.last_use_in_block[index] {
            let Some(info) = values.get(value as usize) else {
                continue;
            };
            if !needs_release(&info.ty) {
                continue;
            }
            if live.def_site[value as usize].is_none() {
                continue;
            }
            if live.live_out[index].contains(&value) {
                continue;
            }
            if live.wrapped.contains(&value)
                && !wrapped_value_is_defined_before_all_uses(value, blocks, live)
            {
                continue;
            }
            // 字段/下标读取的结果是基值的别名：基值必须活到该别名的后续使用完成，
            // 否则释放插入会落在读取之后、别名消费之前（如临时结果字段的 Dup）。
            let mut after = after;
            if let Instruction::LoadField {
                dst: Operand::Value(loaded),
                ..
            }
            | Instruction::LoadIndex {
                dst: Operand::Value(loaded),
                ..
            } = &block.instructions[after]
            {
                if let Some(&loaded_last) = live.last_use_in_block[index].get(&loaded.0) {
                    if matches!(
                        block.instructions[loaded_last],
                        Instruction::Call { .. }
                            | Instruction::CallVirt { .. }
                            | Instruction::CallDyn { .. }
                    ) {
                        after = after.max(loaded_last);
                    }
                }
            }
            let anchor = &block.instructions[after];
            // 显式结算已经消费了这个值，不能在其后再补一个同值的释放。
            if matches!(anchor, Instruction::Drop { src: Operand::Value(id), .. } if id.0 == value)
            {
                continue;
            }
            if matches!(
                anchor,
                Instruction::Ret { .. }
                    | Instruction::Jmp { .. }
                    | Instruction::JmpIf { .. }
                    | Instruction::JmpIfNot { .. }
            ) {
                continue;
            }
            releases.push(ValueRelease {
                block: index,
                after,
                value: ValueId(value),
                span: anchor.span(),
            });
        }
    }
    releases
}

/// 判断 `wrapped` 值是否在每条入口路径上都已经过定义，且定义先于该值自身块内的使用。
///
/// `wrapped` 同时服务寄存器分配，那里需要保持整值保守；释放规划只关心动态持有者
/// 是否可能尚未产生。块级活跃性已把回边纳入 `live_out`，所以定义支配全部使用时，
/// 最后使用后且不再活出的落点就是本轮实例的安全终点；入口可达且能绕过定义块的
/// 使用才是必须继续跳过的不安全形态。
fn wrapped_value_is_defined_before_all_uses(
    value: u32,
    blocks: &[BasicBlock],
    live: &Liveness,
) -> bool {
    let Some(def_site) = live.def_site.get(value as usize).copied().flatten() else {
        return false;
    };
    let site_block = |site: usize| {
        (0..blocks.len()).find(|&index| {
            let start = live.layout.block_start[index];
            let end = live.layout.block_end[index];
            start <= site && end.is_some_and(|end| site <= end)
        })
    };
    let Some(def_block) = site_block(def_site) else {
        return false;
    };
    // 同块内先于定义的使用不是回边携带：动态首次进入该块时持有者尚未产生。
    if live.use_sites[value as usize]
        .iter()
        .any(|&site| site_block(site) == Some(def_block) && site < def_site)
    {
        return false;
    }
    // 入口块自身定义（含块首 Phi）先于后续所有块；同块内先用已在上面拒绝。
    if def_block == 0 {
        return true;
    }
    // 从入口出发、不经过定义块的任何可达使用都可能拿到尚未产生的动态实例。
    let mut bypass = vec![false; blocks.len()];
    let mut stack = vec![0usize];
    while let Some(index) = stack.pop() {
        if index == def_block || bypass[index] {
            continue;
        }
        bypass[index] = true;
        for successor in &blocks[index].successors {
            if let Some(next) = blocks.iter().position(|block| block.label == *successor) {
                if next != def_block && !bypass[next] {
                    stack.push(next);
                }
            }
        }
    }
    !live.use_sites[value as usize]
        .iter()
        .filter_map(|&site| site_block(site))
        .any(|index| index != def_block && bypass[index])
}

/// 候选判定和释放放置共享所有产生新持有者的 SSA 定义。
pub(in crate::middle) fn owned_value_result(instruction: &Instruction) -> Option<(u32, Span)> {
    match instruction {
        Instruction::Call {
            dst: Some(Operand::Value(id)),
            span,
            ..
        }
        | Instruction::CallDyn {
            dst: Some(Operand::Value(id)),
            span,
            ..
        }
        | Instruction::NewTuple {
            dst: Operand::Value(id),
            span,
            ..
        }
        | Instruction::CreateStruct {
            dst: Operand::Value(id),
            span,
            ..
        }
        | Instruction::NewDict {
            dst: Operand::Value(id),
            span,
            ..
        }
        | Instruction::CreateVariant {
            dst: Operand::Value(id),
            span,
            ..
        }
        | Instruction::MakeClosure {
            dst: Operand::Value(id),
            span,
            ..
        }
        | Instruction::AllocArray {
            dst: Operand::Value(id),
            span,
            ..
        }
        | Instruction::AllocFixedArray {
            dst: Operand::Value(id),
            span,
            ..
        }
        | Instruction::StringConcat {
            dst: Operand::Value(id),
            span,
            ..
        } => Some((id.0, *span)),
        _ => None,
    }
}

/// 丢弃结果是否需要在定义点补一条释放事实。
///
/// 用户自定义 Drop 由类型契约证明；内建资源生产者（字典、和类型变体、闭包、
/// 数组与字符串拼接）没有用户 Drop 契约，但其值由后端持有堆资源，零使用时
/// 仍须释放。
pub(in crate::middle) fn needs_discarded_release(
    instruction: &Instruction,
    ty: &MonoType,
    has_user_drop: bool,
) -> bool {
    if has_user_drop {
        return true;
    }
    matches!(
        instruction,
        Instruction::NewDict { .. }
            | Instruction::CreateVariant { .. }
            | Instruction::MakeClosure { .. }
            | Instruction::AllocArray { .. }
            | Instruction::AllocFixedArray { .. }
            | Instruction::StringConcat { .. }
    ) && needs_release(ty)
}

/// 为未绑定且无实际使用者的拥有型结果补定义点释放。
///
/// 候选集由 `lifecycle` 通过全函数操作数事实与接口证明产生；本函数只负责把
/// 事实落在定义指令之后，不重新猜测类型或所有权。
pub(in crate::middle) fn plan_discarded_value_releases(
    blocks: &[BasicBlock],
    discarded: &std::collections::HashSet<u32>,
) -> Vec<ValueRelease> {
    let mut releases = Vec::new();
    for (block_index, block) in blocks.iter().enumerate() {
        for (offset, instruction) in block.instructions.iter().enumerate() {
            let Some((value, span)) = owned_value_result(instruction) else {
                continue;
            };
            if discarded.contains(&value) {
                releases.push(ValueRelease {
                    block: block_index,
                    after: offset,
                    value: ValueId(value),
                    span,
                });
            }
        }
    }
    releases
}

/// 把释放事实插进 IR：按块内下标从后往前插，并重编跳转目标。
///
/// 插入只改块内指令序列，不移动块边界；但 `Jmp`/`JmpIf`/`JmpIfNot` 的 `target` 是
/// 函数内展平**绝对下标**（`partition_blocks` 的坐标契约），所以插入后必须按
/// 旧→新映射重写。重建后走 `partition_blocks`（块构造的唯一入口），并断言块边界
/// 与出边不变——target 错位会在这里被测试抓住（`verify` 只查目标在范围内）。
pub(in crate::middle) fn apply_value_releases(
    blocks: Vec<BasicBlock>,
    releases: &[ValueRelease],
) -> Vec<BasicBlock> {
    if releases.is_empty() {
        return blocks;
    }

    // 插入点：(块下标, 旧块内下标) → (同一落点的值, span)
    let mut at: BTreeMap<(usize, usize), (Vec<ValueId>, Span)> = BTreeMap::new();
    for release in releases {
        let entry = at
            .entry((release.block, release.after))
            .or_insert_with(|| (Vec::new(), release.span));
        entry.0.push(release.value);
    }
    for (ids, _) in at.values_mut() {
        ids.sort_unstable_by_key(|id| id.0);
        ids.dedup();
    }

    let old_successors: Vec<Vec<usize>> = blocks
        .iter()
        .map(|block| block.successors.clone())
        .collect();
    let old_count = blocks.len();
    let old_total: usize = blocks.iter().map(|block| block.instructions.len()).sum();

    // 旧展平下标 → 新展平下标（插入只改块内序列，不移动块边界）
    let mut old_to_new: Vec<usize> = vec![0; old_total];
    let mut flat: Vec<Instruction> = Vec::with_capacity(old_total + releases.len());
    let mut old_cursor = 0usize;
    for (block_index, block) in blocks.into_iter().enumerate() {
        for (offset, instruction) in block.instructions.into_iter().enumerate() {
            old_to_new[old_cursor] = flat.len();
            old_cursor += 1;
            flat.push(instruction);
            if let Some((ids, span)) = at.get(&(block_index, offset)) {
                for &id in ids {
                    flat.push(Instruction::Drop {
                        src: Operand::Value(id),
                        span: *span,
                    });
                }
            }
        }
    }

    // 重写跳转目标：插入点之前的指令下标不变，之后的整体后移
    for instruction in &mut flat {
        let target = match instruction {
            Instruction::Jmp { target, .. }
            | Instruction::JmpIf { target, .. }
            | Instruction::JmpIfNot { target, .. } => target,
            _ => continue,
        };
        if *target < old_to_new.len() {
            *target = old_to_new[*target];
        }
    }

    let blocks = partition_blocks(flat);
    debug_assert_eq!(
        blocks.len(),
        old_count,
        "插入 Drop 不得改变块边界（块数 {} → {}）",
        old_count,
        blocks.len()
    );
    for (index, successors) in old_successors.iter().enumerate() {
        if let Some(block) = blocks.get(index) {
            debug_assert_eq!(
                &block.successors, successors,
                "插入 Drop 不得改变块 {index} 的出边"
            );
        }
    }
    blocks
}

/// 该类型的值是否需要释放（拥有堆资源）。
///
/// 判据取**编译器已认定的原语值类型**（`TraitData::is_primitive_value_type`：
/// Int/Float/Bool/Char 由编译器复制），再排除无资源的位：`Void`/`Never`/字面量/
/// 元类型/推断变量、借用形态 `Ref`、以及显式未知 `TypeRef("?")`（不猜）。
pub(in crate::middle) fn needs_release(ty: &MonoType) -> bool {
    match ty {
        MonoType::Void
        | MonoType::Never
        | MonoType::Literal { .. }
        | MonoType::MetaType { .. }
        | MonoType::TypeVar(_) => false,
        // 借用形态：所有权不在值本身（释放由所有者负责）
        MonoType::Ref { .. } => false,
        // 显式未知：不猜
        MonoType::TypeRef(name) if name == "?" => false,
        other => !TraitTable::is_primitive_value_type(other),
    }
}
