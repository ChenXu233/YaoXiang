---
title: 'RFC-039: 编译器架构'
status: '已接受'
author: 'ChenXu233'
created: '2026-10-03'
updated: '2026-12-04'
accepted: '2026-10-05'
issue: '#430'
---

# RFC-039: 编译器架构

## 摘要

YaoXiang 编译器按四层组织：编排（L1）、前端（L2）、语义与中间表示（L3）、执行（L4）。层间依赖单向；一次编译跑哪些阶段由唯一的
`Driver` 决定，阶段集合是可穷举枚举；跨阶段产出的义务字段必须被下游消费，否则以
`W1090`（error 级）拒绝本次编译；改动的等价性证据按 C1–C6 分级，语义修正按 07 的判据分流。本 RFC 定义这些契约，各层的展开见
`docs/src/dev/architecture/` 的 `01`–`08`。

## 四层模型

| 层           | 目录                                                                                   | 职责                                                         |
| ------------ | -------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| L1 编排      | `src/driver/`                                                                          | 决定跑哪些阶段、跑几遍、失败如何传播；跨阶段诊断聚合与退出码 |
| L2 前端      | `src/frontend/core/lexer/`、`src/frontend/core/parser/`、`src/frontend/module/`        | 词法、语法、模块发现与注册；产出 AST                         |
| L3 语义与 IR | `src/frontend/core/sema/`、`src/middle/ir/`、`src/middle/lower/`、`src/middle/passes/` | 类型检查、静态分析、单态化、AST → ModuleIR、IR 级校验        |
| L4 执行      | `src/middle/bytecode/`、`src/middle/passes/codegen/`、`src/backends/`、`src/std/`      | 字节码格式与生成、解释器、运行时、标准库                     |
| 共享数据域   | `src/ast/`                                                                             | 唯一的 AST 与类型表示；L2 构造、L3 消费                      |
| 外围工具     | `src/formatter/`、`src/lsp/`、`src/repl/`、`src/package/`、`src/util/`                 | 只消费 L1–L4 的 `pub` API，不参与编译阶段                    |

层间规则：

- 依赖只向下。L2 不 `use` `sema`、`middle`、`backends`；L3 不 `use`
  `lexer`、`parser`；L4 不反向引用 L1、L2。
- `include!` 数量为 0。
- opcode 常量只在 `src/middle/bytecode/opcode.rs` 定义；`backends/` 只消费词表，不定义。
- 外围工具不触碰 `pub(crate)`；跨层 `pub(crate)` 泄漏计数只减不增。
- 上述规则由 `scripts/ci/check-boundary.py`、`check-concepts.py`、`check-fanout.py` 检查。

## 阶段契约

编译阶段是可穷举枚举，不是运行期注册的列表。新增阶段必须新增 `Stage` 变体，`Driver::dispatch` 的穷尽
`match` 会在编译期强制处理。

`src/driver/stage.rs` 定义 12 个阶段，`Stage::ALL` 按数据依赖的拓扑序排列：

`VendorConsistency`、`Discovery`、`Parsing`、`Registry`、`RoleClassification`、`Typecheck`、`DeadCodeAnalysis`、`ProofExecution`、`GlobalSlotAlloc`、`IrGeneration`、`Linking`、`Monomorphization`。

每个阶段的作用域由 `StageScope` 声明：`PerModule`（逐编译单元执行一次）或
`Project`（项目级执行一次）。项目级阶段由 `dispatch` 结构性保证只跑一次。

`src/driver/program.rs` 把一次编译描述为 `Program`：

- `ProgramKind`
  有六个变体：`SingleFile`、`MultiFile`、`Check`、`Lsp`、`Embedded`、`WasmPlayground`。
- 阶段表只能取 `ProgramKind::stages()` 的预定义组合，调用方不能自由传数组。
- `Aggregation` 决定诊断聚合：`FailFast` 用于编译路径，`CollectAll` 用于 `check` 与 LSP。

`Driver` 是唯一解释 `Program` 的地方；跨阶段诊断的聚合与退出码判定在 `src/driver/diagnostics.rs`。

## 义务账本

`TypeCheckResult`
的字段分两类：跨阶段义务字段，以及不构成跨阶段契约的非义务字段。两类的并集必须等于该结构体的全部字段；`scripts/ci/check-obligations.py`
做双向对账，新增或删除字段都必须同步登记。

义务在生产者处交付（`deliver`），在消费者处读取；`Driver::run` 在阶段表尾部调用一次 `assert_drained`
结算。以下情形通过：

- 义务为空。
- 消费者阶段不在本 `ProgramKind` 的阶段表中。
- 消费者阶段被跳过（`UpstreamFailed` / `ConfigDisabled`）。
- 义务已交付，且消费台账没有未消费键。

其余情形产 `W1090`，发射级别为
`Severity::Error`。码号保留 W 族：同一事实不设两个码，级别由结算点显式指定。

`ReleasePlan` 与 `overload_resolutions` 另带消费台账（`ConsumptionLedger`）：以 `PlanId`
为键，取条目即记账；一轮编译跑完后仍有未消费键，即 `W1090`。审计面 `DriverOutcome.obligations`
在每次运行时给出结算明细。

## 等价性判据

改动按等价强度分级，不要求所有改动都用同一种判据：

| 类别 | 改动内容                             | 判据                                       |
| ---- | ------------------------------------ | ------------------------------------------ |
| C1   | 纯搬移（拆文件、改目录、提取子模块） | 规范化 IR 快照零 diff                      |
| C2   | 编排变更（阶段化、统一 Driver）      | 各入口诊断集相同 + 语料行为相同            |
| C3   | 类型表示收敛                         | 诊断码与消息相同（顺序可规范化）           |
| C4   | IR 形态变更（SSA 化）                | 行为等价 + IR 结构不变量                   |
| C5   | 前端范式变更                         | AST 快照 + 诊断 code/span + 行为，三者全用 |
| C6   | 纯删除                               | 确认无引用，无等价性判据                   |

判据分三层：

1. IR 静态校验器（`src/middle/ir/verify.rs` 的
   `verify`、`verify_loose`、`verify_ssa`）：支配性、单一定义点、`Phi`
   前驱一致、跳转目标存在、槽位越界、类型一致、内层隔离。
2. 规范化 IR 快照（`src/middle/ir/tests/snapshots/`）：剥离
   `Span`、临时值按出现序重命名、全局槽位相对化、前驱排序；快照入库，更新时人工 review diff。
3. 端到端语料差分：诊断列表、退出码、标准输出与标准错误逐项比对。

语义修正不走等价性判据，走 [07 §语义修正的分流判据](../../dev/architecture/07-equivalence-oracle.md) 的分流：能指到 RFC/SPEC 节号并给出最小反例的 A/B/C 类可随改动顺修；D/E/F 类必须先经用户裁决。

## 术语表

| 术语                             | 定义                                               |
| -------------------------------- | -------------------------------------------------- |
| 阶段（Stage）                    | 一次编译中可穷举的一步；集合是枚举，不可运行期注册 |
| 编排层（L1）                     | 决定跑哪些阶段、跑几遍、失败如何传播的层           |
| 义务（Obligation）               | 某阶段产出、必须被下游消费否则编译失败的契约项     |
| 义务账本（Obligations）          | 全部义务的容器，在阶段表尾部统一结算               |
| 等价性判据（Equivalence Oracle） | 证明行为未变的可执行检查，按 C1–C6 分级            |
| 职责分离                         | 一个模块只承担一类职责；不设行数或体积门禁         |

## 附属文档

| 文档                                                                              | 层次  | 主题                                         |
| --------------------------------------------------------------------------------- | ----- | -------------------------------------------- |
| [01-routing.md](../../dev/architecture/01-routing.md)                             | 跨层  | 功能路由表、依赖方向规范、目录职责与命名约定 |
| [02-stage-contract.md](../../dev/architecture/02-stage-contract.md)               | L1    | 阶段契约、义务账本、Driver 与 ProgramKind    |
| [03-type-unification.md](../../dev/architecture/03-type-unification.md)           | L2/L3 | 类型表示单一化与类型表门禁                   |
| [04-ssa.md](../../dev/architecture/04-ssa.md)                                     | L3    | 中间表示的 SSA 纪律与校验判据                |
| [05-frontend-paradigm.md](../../dev/architecture/05-frontend-paradigm.md)         | L2    | 词法收敛与声明式优先级表                     |
| [06-cleanup-inventory.md](../../dev/architecture/06-cleanup-inventory.md)         | 全域  | 死代码与空头设计清理                         |
| [07-equivalence-oracle.md](../../dev/architecture/07-equivalence-oracle.md)       | 跨层  | 等价性判据与回归门禁                         |
| [08-maintenance-mechanism.md](../../dev/architecture/08-maintenance-mechanism.md) | 跨层  | 仓库维护机制与决策程序                       |

## 参考文献

- [RFC-010 统一类型语法](010-unified-type-syntax.md)
- [RFC-011 泛型类型系统](011-generic-type-system.md)
- [RFC-013 错误码规范](013-error-code-specification.md)
- [RFC-027 编译期求值与类型](027-compile-time-evaluation-types.md)
- [RFC-029 模块语义](029-module-semantics.md)
- [RFC-030 断言机制](030-assert-mechanism.md)
- [RFC-036 测试框架](036-test-framework.md)
