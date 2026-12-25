//! #591 / PlanId 键控判据：**值**（SSA 临时值）的释放事实在 CFG 上的规划与插入。
//!
//! 判据源：#591 验收（释放点不早于任何使用、`Phi`/回边保守）与
//! `docs/src/dev/architecture/03-ir-and-criteria.md` 的值释放事实一节；语义修正分流 C 类（静默不动作）。
//!
//! 覆盖：分支正控、汇合 `live_out` 负控、`Phi` incoming 负控、回边负控、
//! 定义支配使用的 `wrapped` 值正控、use-before-def 负控、`Ret` 逸出负控、
//! 同落点排序与跳转目标重编。

use crate::frontend::core::sema::MonoType;
use crate::frontend::core::types::identity::Nominal;
use crate::middle::ir::ir::{BasicBlock, ConstValue, Instruction, Operand, ValueId, ValueInfo};
use crate::middle::lower::liveness::Liveness;
use crate::middle::lower::release::{apply_value_releases, plan_value_releases, ValueRelease};
use crate::util::span::Span;

// ── 辅助函数（规则 5.3：集中在文件顶部）──────────────

fn value(id: u32) -> Operand {
    Operand::Value(ValueId(id))
}

fn load_value(
    id: u32,
    n: i128,
) -> Instruction {
    Instruction::Load {
        dst: value(id),
        src: Operand::Const(ConstValue::Int(n)),
        span: Span::dummy(),
    }
}

fn move_value(
    dst: u32,
    src: u32,
) -> Instruction {
    Instruction::Move {
        dst: value(dst),
        src: value(src),
        span: Span::dummy(),
    }
}

fn add_values(
    dst: u32,
    lhs: u32,
    rhs: u32,
) -> Instruction {
    Instruction::Add {
        dst: value(dst),
        lhs: value(lhs),
        rhs: value(rhs),
        span: Span::dummy(),
    }
}

fn ret_value(id: u32) -> Instruction {
    Instruction::Ret {
        value: Some(value(id)),
        span: Span::dummy(),
    }
}

fn ret_void() -> Instruction {
    Instruction::Ret {
        value: None,
        span: Span::dummy(),
    }
}

fn jmp(target: usize) -> Instruction {
    Instruction::Jmp {
        target,
        span: Span::dummy(),
    }
}

fn jmp_if(
    cond: u32,
    target: usize,
) -> Instruction {
    Instruction::JmpIf {
        cond: value(cond),
        target,
        span: Span::dummy(),
    }
}

fn block(
    label: usize,
    instructions: Vec<Instruction>,
    successors: Vec<usize>,
) -> BasicBlock {
    BasicBlock {
        label,
        instructions,
        successors,
    }
}

fn string_values(n: usize) -> Vec<ValueInfo> {
    let ty = MonoType::Generic {
        name: Nominal::flat(AsRef::<str>::as_ref(&("String")))
            .expect("type name must be bare and non-empty"),
        args: Vec::new(),
    };
    (0..n)
        .map(|_| ValueInfo {
            ty: ty.clone(),
            debug_name: None,
            defining_block: 0,
        })
        .collect()
}

fn plan(
    blocks: &[BasicBlock],
    values: &[ValueInfo],
) -> Vec<ValueRelease> {
    let live = Liveness::analyze(blocks, values.len());
    plan_value_releases(blocks, values, &live)
}

/// 两支各自杀死同一个值：每支块内最后使用之后各一条释放点，汇合/入口不发。
#[test]
fn test_release_plans_one_drop_per_branch_that_kills_value() {
    // Arrange：块 0 定义 v0 并在两支使用；v0 在两支块内死去（不活出）
    let blocks = vec![
        block(0, vec![load_value(0, 1), jmp_if(0, 4)], vec![1, 2]),
        block(1, vec![move_value(1, 0), jmp(6)], vec![3]),
        block(2, vec![move_value(2, 0), jmp(6)], vec![3]),
        block(3, vec![ret_void()], vec![]),
    ];
    let values = string_values(3);

    // Act
    let releases = plan(&blocks, &values);

    // Assert：两条，分别落在块 1/2 的最后使用（offset 0）之后
    assert_eq!(
        releases.len(),
        2,
        "两个分支各应有一条释放事实，实际 {releases:?}"
    );
    for release in &releases {
        assert_eq!(release.value, ValueId(0), "两支释放的必须是同一个值 v0");
        assert_eq!(release.after, 0, "释放点必须紧跟块内最后使用：{release:?}");
        assert!(
            release.block == 1 || release.block == 2,
            "释放点只能落在分支块内：{release:?}"
        );
    }
}

/// 插入释放点不得改变块边界/出边，且跳转目标必须随展平下标位移重编。
#[test]
fn test_release_insertion_remaps_jump_targets_and_keeps_blocks() {
    // Arrange：同分支夹具，先记下块级出边
    let blocks = vec![
        block(0, vec![load_value(0, 1), jmp_if(0, 4)], vec![1, 2]),
        block(1, vec![move_value(1, 0), jmp(6)], vec![3]),
        block(2, vec![move_value(2, 0), jmp(6)], vec![3]),
        block(3, vec![ret_void()], vec![]),
    ];
    let old_successors: Vec<Vec<usize>> = blocks
        .iter()
        .map(|block| block.successors.clone())
        .collect();
    let values = string_values(3);
    let releases = plan(&blocks, &values);

    // Act
    let applied = apply_value_releases(blocks, &releases);

    // Assert：块数与出边不变；分支块各多一条 Drop；Jmp 目标指到新块 3 起点 8
    assert_eq!(applied.len(), 4, "插入 Drop 不得改变块数");
    for (index, successors) in old_successors.iter().enumerate() {
        assert_eq!(
            &applied[index].successors, successors,
            "插入 Drop 不得改变块 {index} 的出边"
        );
    }
    assert!(
        matches!(
            applied[1].instructions[1],
            Instruction::Drop {
                src: Operand::Value(ValueId(0)),
                ..
            }
        ),
        "块 1 的释放点必须紧跟 Move：{:?}",
        applied[1].instructions
    );
    let target = match applied[1].instructions.last() {
        Some(Instruction::Jmp { target, .. }) => *target,
        other => panic!("块 1 必须以 Jmp 结束，实际 {other:?}"),
    };
    assert_eq!(target, 8, "跳转目标必须重编到新布局的块 3 起点");
}

/// 值在汇合块仍被使用（`live_out`）：分支块内不得发，汇合块最后使用后才发。
#[test]
fn test_release_skipped_when_value_live_out_to_merge() {
    // Arrange：块 3 汇合后仍读 v0，故 v0 活出块 1/2
    let blocks = vec![
        block(0, vec![load_value(0, 1), jmp_if(0, 4)], vec![1, 2]),
        block(1, vec![move_value(1, 0), jmp(6)], vec![3]),
        block(2, vec![move_value(2, 0), jmp(6)], vec![3]),
        block(3, vec![move_value(3, 0), ret_void()], vec![]),
    ];
    let values = string_values(4);

    // Act
    let releases = plan(&blocks, &values);

    // Assert：只有汇合块一条
    assert_eq!(
        releases.len(),
        1,
        "活出本块的值不得在分支块内释放，实际 {releases:?}"
    );
    assert_eq!(releases[0].block, 3, "释放点必须落在汇合块");
    assert_eq!(releases[0].after, 0, "释放点必须紧跟汇合块内最后使用");
}

/// `Phi` 的 incoming 是前驱出口的使用：前驱不得释放，汇合块也不得把它算块内使用。
#[test]
fn test_release_skipped_for_phi_incoming_value() {
    // Arrange：v0 只经块 1 的 Phi incoming 被读
    let blocks = vec![
        block(0, vec![load_value(0, 1), jmp(2)], vec![1]),
        block(
            1,
            vec![
                Instruction::Phi {
                    dst: value(1),
                    incoming: vec![(0, value(0))],
                    span: Span::dummy(),
                },
                ret_void(),
            ],
            vec![],
        ),
    ];
    let values = string_values(2);
    let live = Liveness::analyze(&blocks, values.len());

    // Act
    let releases = plan_value_releases(&blocks, &values, &live);

    // Assert：incoming 进前驱 live_out；汇合块没有块内使用；两侧都不发
    assert!(
        live.live_out[0].contains(&0),
        "Phi incoming 必须记进前驱块的 live_out：{:?}",
        live.live_out[0]
    );
    assert!(
        live.last_use_in_block[1].is_empty(),
        "Phi incoming 不得计入汇合块的块内使用：{:?}",
        live.last_use_in_block[1]
    );
    assert!(
        releases.is_empty(),
        "只作 Phi incoming 的值没有安全落点，必须保守不发：{releases:?}"
    );
}

/// 回边上的值（每轮迭代都读）：`live_out` 覆盖回边，块内不得发释放点。
#[test]
fn test_release_skipped_for_value_live_across_back_edge() {
    // Arrange：块 1 自环，v0 每轮都在块 1 被读
    let blocks = vec![
        block(0, vec![load_value(0, 1), jmp(2)], vec![1]),
        block(1, vec![add_values(1, 0, 0), jmp(2)], vec![1]),
    ];
    let values = string_values(2);

    // Act
    let releases = plan(&blocks, &values);

    // Assert
    assert!(releases.is_empty(), "跨回边的值不得发释放点：{releases:?}");
}

/// use-before-def（`wrapped`）：线性「最后使用」不是全路径最后使用，整值不发。
#[test]
fn test_release_skipped_for_wrapped_use_before_def() {
    // Arrange：块 0 先用 v0、块 1 才定义 v0（布局序上使用早于定义）
    let blocks = vec![
        block(0, vec![add_values(1, 0, 0), jmp(2)], vec![1]),
        block(1, vec![load_value(0, 1), jmp(0)], vec![0]),
    ];
    let values = string_values(2);
    let live = Liveness::analyze(&blocks, values.len());

    // Act
    let releases = plan_value_releases(&blocks, &values, &live);

    // Assert
    assert!(
        live.wrapped.contains(&0),
        "使用早于定义的形态必须进 wrapped：{:?}",
        live.wrapped
    );
    assert!(
        releases.is_empty(),
        "wrapped 值必须整值保守不发：{releases:?}"
    );
}

/// 定义支配使用的 `wrapped`：定义块在布局后位但位于入口到使用的必经之路上，
/// 回边每轮使用上一轮产生的动态实例，最后使用后且不再活出时可安全释放。
#[test]
fn test_release_plans_wrapped_value_when_definition_dominates_uses() {
    // Arrange：入口块 0 先到定义块 2，再经回边进入布局更早的使用块 1；v0 在块 1 使用后下一轮由块 2 重定义。
    let blocks = vec![
        block(0, vec![jmp(4)], vec![2]),
        block(1, vec![move_value(1, 0), jmp(3)], vec![2]),
        block(2, vec![load_value(0, 1), jmp(1)], vec![1]),
    ];
    let values = string_values(2);
    let live = Liveness::analyze(&blocks, values.len());

    // Act
    let releases = plan_value_releases(&blocks, &values, &live);

    // Assert：仍归入 wrapped 做区间保守，但释放规划在块 1 最后使用后发且只发一条。
    assert!(
        live.wrapped.contains(&0),
        "布局上先用后定义的回边值必须保留在 wrapped 区间保守集：{:?}",
        live.wrapped
    );
    assert_eq!(
        releases.len(),
        1,
        "定义支配全部使用的 wrapped 值必须有一个可结算释放点：{releases:?}"
    );
    assert_eq!(
        releases[0].block, 1,
        "释放点必须落在回边目标的使用块：{releases:?}"
    );
    assert_eq!(
        releases[0].value,
        ValueId(0),
        "释放的必须是上一轮定义并被本轮读取的值：{releases:?}"
    );
    assert_eq!(
        releases[0].after, 0,
        "释放点必须紧跟块 1 内对 v0 的最后使用：{releases:?}"
    );
}

/// 同块内使用早于定义没有回边提供的上一轮实例：第一次进入该块时持有者尚未产生。
#[test]
fn test_release_skipped_for_wrapped_value_used_before_same_block_definition() {
    // Arrange：单块先读 v0 后定义 v0，入口第一次进入就命中未定义使用。
    let blocks = vec![block(
        0,
        vec![add_values(1, 0, 0), load_value(0, 1), ret_void()],
        vec![],
    )];
    let values = string_values(2);
    let live = Liveness::analyze(&blocks, values.len());

    // Act
    let releases = plan_value_releases(&blocks, &values, &live);

    // Assert：仍识别为 wrapped，且不得在未定义先用的形态上发释放。
    assert!(
        live.wrapped.contains(&0),
        "同块先用后定义的 v0 必须进 wrapped：{:?}",
        live.wrapped
    );
    assert!(
        releases.is_empty(),
        "定义前的使用仍可能未持有动态实例，不得发释放：{releases:?}"
    );
}

/// `Ret` 的值随返回逸出：终结指令之后无法插入，也不得释放。
#[test]
fn test_release_skipped_for_returned_value() {
    // Arrange：单块函数，v0 由 Ret 读取
    let blocks = vec![block(0, vec![load_value(0, 1), ret_value(0)], vec![])];
    let values = string_values(1);

    // Act
    let releases = plan(&blocks, &values);

    // Assert
    assert!(
        releases.is_empty(),
        "返回值随返回逸出，不得发释放点：{releases:?}"
    );
}

/// 同一落点的多条释放按 `ValueId` 升序插入（确定性），Ret 前后顺序不漂移。
#[test]
fn test_release_orders_same_point_drops_by_value_id() {
    // Arrange：v0/v1 最后一次使用都在 offset 2；v2 由 Ret 读走
    let blocks = vec![block(
        0,
        vec![
            load_value(0, 1),
            load_value(1, 2),
            add_values(2, 0, 1),
            ret_value(2),
        ],
        vec![],
    )];
    let values = string_values(3);

    // Act
    let releases = plan(&blocks, &values);
    let applied = apply_value_releases(blocks, &releases);

    // Assert：两条按 id 升序落在同一落点，Ret 仍在最后
    assert_eq!(releases.len(), 2, "同一使用点的两个值各一条：{releases:?}");
    assert!(
        matches!(
            applied[0].instructions[3],
            Instruction::Drop {
                src: Operand::Value(ValueId(0)),
                ..
            }
        ),
        "同一落点先释放 v0：{:?}",
        applied[0].instructions
    );
    assert!(
        matches!(
            applied[0].instructions[4],
            Instruction::Drop {
                src: Operand::Value(ValueId(1)),
                ..
            }
        ),
        "同一落点再释放 v1：{:?}",
        applied[0].instructions
    );
    assert!(
        matches!(applied[0].instructions[5], Instruction::Ret { .. }),
        "Ret 必须保持在最后：{:?}",
        applied[0].instructions
    );
}
