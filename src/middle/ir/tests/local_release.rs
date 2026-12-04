//! 局部槽的**单一释放事实**（issue #614；规范依据 RFC-009 §RAII「作用域结束自动释放」、
//! SPEC syntax §3.9.1「每次迭代结束后，当次迭代创建的绑定会被销毁」）
//!
//! 判据（性质，与实现选择无关）：
//!
//! 1. 一个具名局部槽在 IR 里**至多一条** `Drop(Local)`——语义上「一次释放事实」；
//! 2. 该 Drop 之后，同槽在**任何执行路径**上都不再被读（重定义 = 新绑定，可截断）；
//! 3. 释放边界 = 变量声明作用域的出口；for 迭代变量归**当次迭代**的末尾
//!    （SPEC syntax §3.9.1），不是循环出口、也不是它的最后使用点；
//! 4. 形参由调用方释放（不入释放计划），故函数参数槽不得被 Drop。
//!
//! # 病史（为什么这条判据必须有牙齿）
//!
//! 修前在语料 IR（233 个到达 IR 的文件，含模块 init 段）上实测：1156 条
//! `Drop(Local)`（函数体 1147 + init 9）覆盖 785 个槽（776 + 9），其中 **199 个槽
//! 被发 ≥2 条**（最多 15 条），函数体内 **215 处释放后同槽读**、160 处释放后再释放。
//! 根因是 `ReleasePlan` 同时把「借用令牌的消费者节点」当成
//! 释放边界：自动借用（`&T` 实参）会为实参变量建一个**瞬态**读令牌、并在该调用
//! 节点登记一个消费者，于是「每传一次 `&T` 实参」都变成一个释放点——同一局部
//! 槽因此在每次借用后被释放一次，之后又照常读取，作用域退出还会再释放一次。把借用
//! 令牌的消费点重新当成释放边界的实现会让本文件变红。
//!
//! # 覆盖形态
//!
//! 消费者（自动借用实参）/ 作用域退出 / 循环体变量 / 循环迭代变量 / Phi 汇合
//! （if 表达式）/ 同名绑定的两个兄弟作用域 / 形参不释放；另有一条语料面不变量。

use std::collections::{BTreeMap, HashSet};

use crate::middle::ir::ir::{BasicBlock, FunctionBody, Instruction, ModuleIR, Operand};

use super::corpus::{corpus_files, reaches_ir_generation};
use super::support::{compile_corpus, compile_ir};

/// 一个函数体的块图 + 槽位名表（只取 Code 体）。
struct FnIr<'a> {
    name: &'a str,
    blocks: &'a [BasicBlock],
    names: Vec<Option<String>>,
}

fn fn_irs(ir: &ModuleIR) -> Vec<FnIr<'_>> {
    ir.functions
        .iter()
        .filter_map(|func| match &func.body {
            FunctionBody::Code { blocks, locals, .. } => Some(FnIr {
                name: func.name.as_str(),
                blocks,
                names: locals.iter().map(|slot| slot.name.clone()).collect(),
            }),
            FunctionBody::TypeDecl { .. } => None,
        })
        .collect()
}

fn local_operand(op: &Operand) -> Option<usize> {
    match op {
        Operand::Local(idx) => Some(*idx),
        _ => None,
    }
}

/// 槽号 → 展示名（无名槽标 `<temp N>`）。
fn slot_label(
    names: &[Option<String>],
    slot: usize,
) -> String {
    names
        .get(slot)
        .and_then(|name| name.clone())
        .unwrap_or_else(|| format!("<temp {slot}>"))
}

/// 函数内每条 `Drop(Local)` 的落点：(块下标, 块内下标, 槽号)。
fn drop_sites(blocks: &[BasicBlock]) -> Vec<(usize, usize, usize)> {
    let mut sites = Vec::new();
    for (block_idx, block) in blocks.iter().enumerate() {
        for (inst_idx, inst) in block.instructions.iter().enumerate() {
            if let Instruction::Drop { src, .. } = inst {
                if let Some(slot) = local_operand(src) {
                    sites.push((block_idx, inst_idx, slot));
                }
            }
        }
    }
    sites
}

/// 从 `start` 起沿 CFG 走：同槽在下一次重定义之前是否被读 / 又被 Drop。
///
/// 返回违反点距离 `start` 的步数；0 = 安全（不读、不再释放）。
fn violation_after_drop(
    blocks: &[BasicBlock],
    start: (usize, usize),
    slot: usize,
) -> usize {
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    let mut pending = vec![start];
    let mut steps = 0usize;
    while let Some((block_idx, inst_idx)) = pending.pop() {
        if !seen.insert((block_idx, inst_idx)) {
            continue;
        }
        let Some(block) = blocks.get(block_idx) else {
            continue;
        };
        let Some(inst) = block.instructions.get(inst_idx) else {
            for &next in &block.successors {
                pending.push((next, 0));
            }
            continue;
        };
        // Drop 的 src 是「被释放」而不是「被读」；同槽第二条 Drop = 重复释放
        if matches!(inst, Instruction::Drop { .. }) {
            if inst
                .use_operands()
                .iter()
                .any(|op| local_operand(op) == Some(slot))
            {
                return steps + 1;
            }
        } else if inst
            .use_operands()
            .iter()
            .any(|op| local_operand(op) == Some(slot))
        {
            return steps + 1;
        }
        if inst
            .def_operands()
            .iter()
            .any(|op| local_operand(op) == Some(slot))
        {
            // 新绑定：本路径安全
            continue;
        }
        steps += 1;
        pending.push((block_idx, inst_idx + 1));
    }
    0
}

/// 性质 1 + 2：每个槽至多一条 Drop，且 Drop 之后同槽无读、不再释放。
fn assert_single_release_fact(
    ir: &ModuleIR,
    label: &str,
) {
    for func in fn_irs(ir) {
        let sites = drop_sites(func.blocks);
        let mut per_slot: BTreeMap<usize, usize> = BTreeMap::new();
        for (_, _, slot) in &sites {
            *per_slot.entry(*slot).or_default() += 1;
        }
        let duplicated: Vec<String> = per_slot
            .iter()
            .filter(|(_, count)| **count > 1)
            .map(|(slot, count)| format!("{}×{count}", slot_label(&func.names, *slot)))
            .collect();
        assert!(
            duplicated.is_empty(),
            "{label}/{}: 同一局部槽被发多条 Drop（一次释放事实被破坏）: {}",
            func.name,
            duplicated.join(", ")
        );
        for (block_idx, inst_idx, slot) in sites {
            let bad = violation_after_drop(func.blocks, (block_idx, inst_idx + 1), slot);
            assert_eq!(
                bad,
                0,
                "{label}/{}: 槽 {} 在 Drop 之后仍被读 / 又被释放（距 {} 条指令）",
                func.name,
                slot_label(&func.names, slot),
                bad
            );
        }
    }
}

/// 函数里某个名字占用的槽号（同名多槽 = 多个独立绑定）。
fn slots_of_name(
    ir: &ModuleIR,
    func_name: &str,
    wanted: &str,
) -> Vec<usize> {
    let mut out = Vec::new();
    for func in fn_irs(ir) {
        if func.name != func_name {
            continue;
        }
        out.extend(
            (0..func.names.len()).filter(|slot| func.names[*slot].as_deref() == Some(wanted)),
        );
    }
    out
}

/// 某个名字的全部槽上的 Drop 落点。
fn drops_of(
    ir: &ModuleIR,
    func_name: &str,
    wanted: &str,
) -> Vec<(usize, usize)> {
    let slots = slots_of_name(ir, func_name, wanted);
    let mut out = Vec::new();
    for func in fn_irs(ir) {
        if func.name != func_name {
            continue;
        }
        for (block_idx, inst_idx, slot) in drop_sites(func.blocks) {
            if slots.contains(&slot) {
                out.push((block_idx, inst_idx));
            }
        }
    }
    out
}

/// 块下标 → 能否沿 CFG 到达 `target`。
fn block_reaches(
    blocks: &[BasicBlock],
    from: usize,
    target: usize,
) -> bool {
    let mut seen = HashSet::new();
    let mut pending = vec![from];
    while let Some(current) = pending.pop() {
        if current == target {
            return true;
        }
        if !seen.insert(current) {
            continue;
        }
        if let Some(block) = blocks.get(current) {
            pending.extend(block.successors.iter().copied());
        }
    }
    false
}

/// 造一个 `&Point` 实参的函数：自动借用会为实参变量建瞬态读令牌并登记消费者，
/// 修前这条消费者被当成释放边界（#614 的病史形态）。
const SUM_POINT: &str = concat!(
    "Point: Type = { x: Int, y: Int }\n",
    "\n",
    "sum: (p: &Point) -> Int = {\n",
    "    p.x + p.y\n",
    "}\n",
    "\n",
);

#[test]
fn test_local_release_borrowed_argument_does_not_split_release() {
    // Arrange：同一个局部两次作为 &Point 实参（每次自动借用都登记一个消费者）
    let source = format!(
        "{SUM_POINT}f: () -> Int = {{\n\
         \x20   q = Point(1, 2)\n\
         \x20   a = sum(q)\n\
         \x20   b = sum(q)\n\
         \x20   a + b\n\
         }}\n\
         main: () -> Void = {{\n\
         \x20   n = f()\n\
         \x20   n\n\
         }}\n\
         main()\n"
    );

    // Act
    let ir = compile_ir(&source);

    // Assert：q 的释放点唯一（不能每次借用都释放一次）
    assert_eq!(
        drops_of(&ir, "f", "q").len(),
        1,
        "q 的释放点必须唯一，实际: {:?}",
        drops_of(&ir, "f", "q")
    );
    assert_single_release_fact(&ir, "borrowed-arg");
}

#[test]
fn test_local_release_borrowed_argument_in_loop_has_no_read_after_drop() {
    // Arrange：借用实参在循环体内——修前 Drop 落在循环体内，下一轮迭代又读它
    let source = format!(
        "{SUM_POINT}main: () -> Void = {{\n\
         \x20   q = Point(1, 2)\n\
         \x20   mut t = 0\n\
         \x20   while t < 2 {{\n\
         \x20       t = t + sum(q)\n\
         \x20   }}\n\
         }}\n\
         main()\n"
    );

    // Act
    let ir = compile_ir(&source);

    // Assert：q 唯一一条 Drop，且全函数无「释放后同槽读」
    assert_eq!(
        drops_of(&ir, "main", "q").len(),
        1,
        "循环体内的借用不得把 q 的释放点拉进循环"
    );
    assert_single_release_fact(&ir, "borrowed-arg-loop");
}

#[test]
fn test_local_release_for_iteration_binding_dropped_inside_loop() {
    // Arrange：循环体局部 + 迭代变量——SPEC syntax §3.9.1「每次迭代的绑定会被销毁」
    let source = concat!(
        "main: () -> Void = {\n",
        "    mut total = 0\n",
        "    for i in 1..3 {\n",
        "        xs = [i, i]\n",
        "        total = total + 1\n",
        "    }\n",
        "}\n",
        "main()\n",
    );

    // Act
    let ir = compile_ir(source);
    let body_drops = drops_of(&ir, "main", "xs");
    let var_drops = drops_of(&ir, "main", "i");

    // Assert：各一条，且迭代变量的 Drop 落在循环体内（能沿回边回到绑定块）
    assert_eq!(
        body_drops.len(),
        1,
        "循环体局部的释放点必须唯一: {body_drops:?}"
    );
    assert_eq!(
        var_drops.len(),
        1,
        "迭代变量的释放点必须唯一: {var_drops:?}"
    );
    let func = fn_irs(&ir)
        .into_iter()
        .find(|func| func.name == "main")
        .expect("main 必须是 Code 体");
    let ivar_slots = slots_of_name(&ir, "main", "i");
    let binding_block = func
        .blocks
        .iter()
        .position(|block| {
            block.instructions.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::Store { dst: Operand::Local(slot), .. }
                        if ivar_slots.contains(slot)
                )
            })
        })
        .expect("迭代变量必须有一次逐迭代的 Store 绑定");
    assert!(
        block_reaches(func.blocks, var_drops[0].0, binding_block),
        "迭代变量的 Drop 必须在循环体内（§3.9.1 要求逐迭代销毁），实际落点块 {:?}",
        var_drops[0].0
    );
    assert_single_release_fact(&ir, "loop");
}

#[test]
fn test_local_release_if_join_drop_after_merge() {
    // Arrange：if 表达式汇合（Phi）——两支都产 Point，汇合后仍被读
    let source = concat!(
        "Point: Type = { x: Int, y: Int }\n",
        "\n",
        "f: (c: Bool) -> Int = {\n",
        "    p = Point(1, 2)\n",
        "    q = if c { Point(3, 4) } else { Point(5, 6) }\n",
        "    q.x + p.x\n",
        "}\n",
        "\n",
        "main: () -> Void = {\n",
        "    n = f(true)\n",
        "    n\n",
        "}\n",
        "main()\n",
    );

    // Act
    let ir = compile_ir(source);

    // Assert：汇合值 q 与 p 各一条 Drop，且 Drop 之后无读
    assert_eq!(
        drops_of(&ir, "f", "q").len(),
        1,
        "汇合值 q 的释放点必须唯一"
    );
    assert_eq!(drops_of(&ir, "f", "p").len(), 1, "p 的释放点必须唯一");
    assert_single_release_fact(&ir, "phi");
}

#[test]
fn test_local_release_sibling_scopes_get_own_slots() {
    // Arrange：两个兄弟 for 各绑一个同名迭代变量（每次绑定一个新槽）
    let source = concat!(
        "Point: Type = { x: Int, y: Int }\n",
        "\n",
        "main: () -> Void = {\n",
        "    for i in 1..2 {\n",
        "        p = Point(1, 2)\n",
        "        n = p.x\n",
        "    }\n",
        "    for i in 1..2 {\n",
        "        q = Point(3, 4)\n",
        "        m = q.y\n",
        "    }\n",
        "}\n",
        "main()\n",
    );

    // Act
    let ir = compile_ir(source);
    let ivars = slots_of_name(&ir, "main", "i");

    // Assert：两个绑定 = 两个槽，各自恰好一条 Drop（按名字合并会吞掉一条）
    assert_eq!(
        ivars.len(),
        2,
        "两个兄弟 for 的迭代变量必须是两个槽: {ivars:?}"
    );
    let func = fn_irs(&ir)
        .into_iter()
        .find(|func| func.name == "main")
        .expect("main 必须是 Code 体");
    let sites = drop_sites(func.blocks);
    for slot in ivars {
        let count = sites.iter().filter(|(_, _, s)| *s == slot).count();
        assert_eq!(count, 1, "迭代变量槽 {slot} 必须恰好一条 Drop");
    }
    assert_single_release_fact(&ir, "sibling-scopes");
}

#[test]
fn test_local_release_parameter_is_not_dropped() {
    // Arrange：形参由调用方释放——函数体只转发借用，不得自己释放
    let source = concat!(
        "Point: Type = { x: Int, y: Int }\n",
        "\n",
        "sum: (p: &Point) -> Int = {\n",
        "    p.x + p.y\n",
        "}\n",
        "\n",
        "f: (p: &Point) -> Int = {\n",
        "    sum(p)\n",
        "}\n",
        "\n",
        "main: () -> Void = {\n",
        "    q = Point(1, 2)\n",
        "    n = f(&q)\n",
        "    n\n",
        "}\n",
        "main()\n",
    );

    // Act
    let ir = compile_ir(source);

    // Assert
    assert!(
        !slots_of_name(&ir, "f", "p").is_empty(),
        "形参必须占一个具名槽（否则本用例没有证据面）"
    );
    assert!(
        drops_of(&ir, "f", "p").is_empty(),
        "形参 p 不得被 Drop（释放归调用方）: {:?}",
        drops_of(&ir, "f", "p")
    );
    assert_single_release_fact(&ir, "param");
}

/// 语料面全量不变量：任何一个到达 IR 的语料文件都不得让同一局部槽被释放两次，
/// 也不得留下「释放后同槽读」。
///
/// 证据面守卫：修前实测的 Drop 总数 / 释放槽数作为下限——语料面收缩或释放事实
/// 消失都必须显式改这里并说明原因，不允许静默绿。
#[test]
fn test_local_release_corpus_no_slot_released_twice() {
    // Arrange：修前语料实测 1147 条 Drop(Local) / 776 个槽（见模块头）
    const MIN_FILES: usize = 200;
    const MIN_DROPS: usize = 700;
    const MIN_SLOTS: usize = 650;
    let mut files = 0usize;
    let mut drops = 0usize;
    let mut slots: HashSet<(String, String, usize)> = HashSet::new();

    // Act：逐文件走真实生成序列并结算「一次释放事实」
    for file in corpus_files() {
        if !reaches_ir_generation(&file) {
            continue;
        }
        let Some((_type_result, ir)) = compile_corpus(&file) else {
            continue;
        };
        files += 1;
        let relative = file
            .strip_prefix(env!("CARGO_MANIFEST_DIR"))
            .unwrap_or(&file)
            .display()
            .to_string();
        assert_single_release_fact(&ir, &relative);
        for func in fn_irs(&ir) {
            for (_, _, slot) in drop_sites(func.blocks) {
                drops += 1;
                slots.insert((relative.clone(), func.name.to_string(), slot));
            }
        }
    }

    // Assert
    assert!(
        files >= MIN_FILES,
        "语料证据面异常收窄：只结算了 {files} 个到达 IR 的文件（下限 {MIN_FILES}）"
    );
    assert!(
        drops >= MIN_DROPS,
        "释放事实不得消失：本次 {drops} 条 Drop(Local)，修前实测 1146 条（下限 {MIN_DROPS}）"
    );
    assert!(
        slots.len() >= MIN_SLOTS,
        "释放覆盖不得收窄：本次 {} 个槽，修前实测 775 个（下限 {MIN_SLOTS}）",
        slots.len()
    );
}
