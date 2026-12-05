# 编译阶段契约与义务账本

> 本文描述 L1 编排层当前生效的结构：阶段集合、`Program` 形态、唯一 `Driver`、跨阶段义务的交付与结算。
> 四层模型见 [RFC-039](../../rfc/accepted/039-compiler-architecture.md)；阶段实现见 `src/driver/`。

## 阶段模型

编译阶段是**可穷举枚举**：新增阶段必须新增 `Stage` 变体，`Driver::dispatch` 的穷尽 `match` 会在编译期强制处理。

`src/driver/stage.rs` 定义 12 个阶段，`Stage::ALL` 按数据依赖的拓扑序排列：

```text
VendorConsistency → Discovery → Parsing → Registry → RoleClassification
→ Typecheck → DeadCodeAnalysis → ProofExecution → GlobalSlotAlloc
→ IrGeneration → Linking → Monomorphization
```

`StageScope` 声明每个阶段的执行粒度：

- `PerModule`：逐编译单元执行一次。
- `Project`：项目级执行一次；由 `dispatch` 结构性保证只跑一次。

阶段自身的实现按阶段名分派在 `src/driver/arms.rs`；`Driver` 只负责顺序、跳过与失败传播。

## Program 与入口

`src/driver/program.rs` 把一次编译描述为 `Program`：

| `ProgramKind` | 用途 |
| --- | --- |
| `SingleFile` | 单文件 `run` |
| `MultiFile` | 多文件项目 `run` |
| `Check` | `yaoxiang check`（只诊断，不执行） |
| `Lsp` | LSP 请求的编译 |
| `Embedded` | 内嵌 std 等内部编译 |
| `WasmPlayground` | wasm playground |

`ProgramKind::stages()` 是阶段表的唯一来源；调用方不能自由传数组。`Aggregation` 决定诊断聚合方式：`FailFast` 用于编译路径，`CollectAll` 用于 `check` 与 LSP。

`Driver` 是唯一解释 `Program` 的地方；跨阶段诊断聚合与退出码判定在 `src/driver/diagnostics.rs`。

## 跳过与失败

阶段可以因上游失败或配置关闭而跳过，原因记在 `SkipReason`：

- `UpstreamFailed`：上游阶段失败，本阶段未运行。
- `ConfigDisabled`：配置关闭（如 mono 深度/开关）。
- `NoObligations`：没有需要处理的数据（跳过不等于丢弃）。

跳过必须是**显式记录**的；禁止用一个空结果伪装「跑过了」。

## 义务账本

`TypeCheckResult` 的字段分两类：

1. **跨阶段义务字段**：产出方必须交付、消费方必须读取。
2. **非义务字段**：不构成跨阶段契约，逐条登记理由（诊断通道、树内事实、未声明契约的既有读取等）。

两类并集必须等于结构体的全部字段。三处必须逐字一致：

- `src/driver/obligations.rs` 的 `INVENTORY`；
- `src/frontend/core/sema/types.rs` 的 `TypeCheckResult` 字段定义；
- 本文 §义务字段表（表头声明条数）。

`scripts/ci/check-obligations.py` 做双向对账：加字段忘登记、删字段忘同步、表与代码漂移都当场红。判据锚定字段集合与真实读取，不锚定行号。

### 交付与结算

义务在生产者处交付（`deliver`），在消费者处读取。`Driver::run` 在阶段表尾部调用一次 `assert_drained` 结算。以下情形通过：

- 义务为空。
- 消费者阶段不在本 `ProgramKind` 的阶段表中。
- 消费者阶段被跳过（`UpstreamFailed` / `ConfigDisabled`）。
- 义务已交付，且消费台账没有未消费键。

其余情形产 `W1090`，发射级别为 `Severity::Error`。码号保留 W 族：同一事实不设两个码，级别由结算点显式指定。

`ReleasePlan` 与 `overload_resolutions` 另带消费台账（`ConsumptionLedger`）：以 `PlanId`（语句 / 调用点的结构身份）为键，取条目即记账；一轮编译跑完后仍有未消费键，即 `W1090`。审计面 `DriverOutcome.obligations` 在每次运行时给出结算明细。

### 义务字段：16 个「产出即契约」的字段

| 字段 | 产出方 → 消费方 |
| --- | --- |
| `proof_calls` | typecheck → ProofExecution |
| `release_plan` | ownership → IrGeneration（`PlanId` 键控） |
| `escaped_refs` | ownership → IrGeneration |
| `instantiation_requests` | typecheck → Monomorphization |
| `existential_coercions` | typecheck → IrGeneration |
| `implementation_proofs` | typecheck → IrGeneration |
| `sum_types` | typecheck → IrGeneration |
| `sum_type_param_names` | typecheck → IrGeneration |
| `operator_dispatches` | typecheck → IrGeneration（span 键控） |
| `overload_resolutions` | typecheck → IrGeneration（`PlanId` 键控） |
| `try_expr_impls` | typecheck → IrGeneration（span 键控） |
| `match_scrutinee_types` | typecheck → IrGeneration（span 键控） |
| `module_namespaces` | typecheck → IrGeneration |
| `record_models` | typecheck → IrGeneration（量词传播） |
| `type_identity_by_local_key` | typecheck → lower（写名 → 类型身份） |
| `expr_result_types` | typecheck → IrGeneration（`PlanId` 键控） |

### 非义务字段

| 字段 | 为什么不是跨阶段义务 |
| --- | --- |
| `module_name` | 单元身份元信息，`src/middle` 零命中 |
| `diagnostics` | 错误诊断通道，非「产出即契约」 |
| `bindings` | 有跨阶段读取，但未声明契约 |
| `local_var_types` | 诊断渲染用局部类型表 |
| `semantic_db` | 消费者在 LSP，经 `DriverOutcome.semantic_db` 外发 |
| `trait_table` | 跨阶段读取存在，文档未声明契约 |
| `warnings` | 警告诊断通道 |
| `method_def_ir_names` | 逐声明的映射；未命中即 `E3005`，无静默面 |
| `interface_impl_registry` | 树内事实，在相位消费 |
| `type_identity_index` | 身份索引快照，生产跨阶段消费者为零 |

## 诊断与退出码

- 错误诊断来自各阶段的 `Diagnostic` 集合，由 `driver/diagnostics.rs` 汇总。
- `Aggregation::FailFast`：首个错误即中止后续阶段；`CollectAll`：收集全部错误再决定。
- 退出码由诊断级别决定：存在 `Severity::Error` 即非零；`W1090` 是 error 级，触发即计入错误数。
- 警告不改变退出码，但进入 LSP / `check` 的诊断面。
