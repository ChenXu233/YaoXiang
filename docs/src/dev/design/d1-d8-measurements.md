---
title: 'P0-07 D1–D8 数据记录'
description: 'D1–D8 决策所需的静态证据、可复现命令与待裁决项'
---

# P0-07 D1–D8 数据记录

> **快照**：`9676bd31b`（P0-04/05/06 提交之后）。
>
> **边界**：本轮做静态复现与现有测试锚点核对；没有新增运行时探针，也没有改生产代码。D2/D7 的“先测量”仍需要在 P0 后续批次补真实红态数据。

## 1. 数据表

| #   | 决策                      | 现有证据                                                                                                                                                     | 数据/状态                                                      | 需要裁决                                                  |
| --- | ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------- | --------------------------------------------------------- |
| D1  | `Kernel::check` 是否收 Γ  | `src/frontend/core/sema` 内 `Kernel::check` / `LogicSignature` / `Certificate` 均为 0 命中；`ProofContext` 字段为 `env/assumptions/dep_graph/budget/dep_env` | 当前接口没有 Γ；RFC-027 修订已把目标接口写成四参数             | 已按 RFC 修订收 Γ；实现待 P4                              |
| D2  | 数值宽度政策（P1/数值库） | `MonoType::Int(usize)` / `Float(usize)` 存在；P0-04 T1 记录“宽度兼容判据把未知放行”                                                                          | 核心只给 `Int(w)`/`Float(w)` 构造子；宽化/算术在库；红态用例缺 | P1：数值库默认规则；不挡 A-01                             |
| D3  | 路径合流                  | `FlowSensitiveGamma` 有 `enter_scope/exit_scope/kill`；无 join 方法                                                                                          | 分支退出直接移除事实，未做析取 join                            | **是**：析取 join 默认 + path split 兜底                  |
| D4  | 证明函数阶段 1 信任       | `src/frontend/proof_execution.rs` 把闭合 Bool 约束直接求值；`RuntimeValue::Bool` 返回                                                                        | 当前证明函数走 Bool 执行，不是 core proof term                 | 已按 RFC 修订为迁移期 Bool + 新代码 proof term；实现待 P4 |
| D5  | L2 载体                   | RFC-027c 草案与 RFC-027 子 RFC 关系                                                                                                                          | 已裁决 B（027c）                                               | 已裁决                                                    |
| D6  | 顶层规格形态              | RFC-027c 的 `TotalOptEquiv`/精化示例；实现无端到端                                                                                                           | 先两端等式 + 后置精化的设计已写；实现缺                        | **是**：先两端等式，还是两者并行                          |
| D7  | SMT 降级                  | `predicate.rs` 有 `try_implication` / `try_smt_solve` 两处 `Unsat => Ok(())`；sema 层共 20 处 `SMTResult::Unsat` 相关命中                                    | 裸信 SMT 仍在；适配器未实现                                    | **是**：立即降级，还是等适配器；推荐先测量再降级          |
| D8  | 证书跨阶段/缓存           | sema 无 `Certificate` 类型；缓存只在 SMT/约束层                                                                                                              | 当前没有证书缓存；阶段 1 先树内，阶段 4 再跨阶段               | 否（工程）：按阶段 1 树内                                 |

## 2. 复现证据

### D1 / D4 / D8：内核与结果表示

```text
rg -n "Kernel::check|LogicSignature|Certificate" src/frontend/core/sema
# 0
rg -n "ProofContext" src/frontend/core/sema/proof/context.rs
# env / assumptions / dep_graph / budget / dep_env
rg -n "execute_proof_calls|RuntimeValue::Bool" src/frontend/proof_execution.rs
```

`proof_execution.rs` 的注释明确“证明函数执行返回 Bool”；这是 D4 的直接证据。

### D3：Γ 合并

```text
rg -n "fn (enter_scope|exit_scope|kill|inject|enter_barrier)" src/frontend/core/sema/proof/assumptions.rs
# 有 scope/kill/barrier API；无 join
```

分支退出只移除当前 scope 的事实，没有“两分支共同事实”的 join 结构。D3 的析取 join 尚未实现。

### D2 / D7：宽度与裸信 SMT

```text
rg -n "Int\\(usize\\)|Float\\(usize\\)" src/frontend/core/types/mono.rs
rg -n "SMTResult::Unsat" src/frontend/core/sema/layers/predicate.rs
rg -n "SMTResult::Unsat" src/frontend/core/sema
```

`predicate.rs` 的两处 `Unsat => Ok(())` 是 D7 的裸信点；宽度判据的“未知放行”见 P0-04 T1。

## 3. 结论

- D1/D4/D5/D8 的设计取向已有依据；D1/D4 的代码落地待 P4，D8 按阶段 1 树内执行。
- D3、D6、D7 需要用户裁决；D2 归 P1 类型精度/数值库策略，核心只给类型构造子。D2/D7 的“先测量”数据还没补齐，不能把静态证据当成验收。
- 本记录不改变任何决策；只把“哪些已定、哪些缺数据、哪些要裁决”分开。
