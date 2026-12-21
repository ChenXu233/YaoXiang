# 编译器架构与路由

> 本文描述编译器当前的分层、目录职责、功能路由与 L1 阶段契约。前端细节见
> [02-frontend.md](02-frontend.md)，IR 与验收判据见 [03-ir-and-criteria.md](03-ir-and-criteria.md)。
> 四层模型本身见 [RFC-039](../../rfc/accepted/039-compiler-architecture.md)。

## 依赖方向

| 规则                                                                         | 检查                           |
| ---------------------------------------------------------------------------- | ------------------------------ |
| 依赖只向下：L1 → L2/L3/L4，L2 → 数据域，L3 → 数据域，L4 独立                 | `scripts/ci/check-boundary.py` |
| L2（lexer/parser）不得 `use` L3/L4                                           | `check-boundary.py` B2         |
| L3/L4 不得 `use` L2 的 lexer/parser                                          | `check-boundary.py` B3         |
| 禁止 `include!`                                                              | `check-boundary.py` B1         |
| opcode 常量只在 `src/middle/bytecode/opcode.rs` 定义                         | `check-boundary.py` B5         |
| 外围工具（formatter / lsp / repl / package / util）只消费 L1–L4 的 `pub` API | `check-boundary.py`            |
| 跨层 `pub(crate)` 泄漏只减不增                                               | `check-boundary.py` 基线       |

L2 对 L3 的合法接口是**注入**：parser 只依赖 `parser/probe.rs` 的 `TypeEnvProbe`
trait，实现由 L3 在入口处提供。

## 目录职责

| 目录                                                      | 职责                                                                                                                                                | 不放什么                             |
| --------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------ |
| `src/ast/`                                                | 唯一 AST 与语法类型载体；L2 构造、L3 消费                                                                                                           | 类型检查、求值、IR                   |
| `src/driver/`                                             | L1：`Stage` / `Program` / `Driver` / 义务结算 / 诊断聚合                                                                                            | 具体语言语义                         |
| `src/frontend/core/lexer/`                                | 词法：token、字面量、span                                                                                                                           | 语法结构、类型                       |
| `src/frontend/core/parser/`                               | 语法：Pratt 表达式、语句/声明、错误恢复、`Type` 语法                                                                                                | 类型检查、名字解析                   |
| `src/frontend/core/types/`                                | `MonoType` 工作表示、替换/求解、常量求值、类型表                                                                                                    | parser/AST 构造                      |
| `src/frontend/core/sema/`                                 | 类型检查、推断、检查器、精化/终止/所有权层、证明                                                                                                    | IR 构造                              |
| `src/frontend/module/`                                    | 模块发现、注册表、角色分类、导入导出解析                                                                                                            | 类型语义                             |
| `src/middle/ir/`                                          | SSA IR 定义、校验器、快照                                                                                                                           | AST 语义                             |
| `src/middle/lower/`                                       | AST → ModuleIR 的唯一构造路径                                                                                                                       | 类型检查                             |
| `src/middle/passes/`                                      | 单态化、DCE、codegen                                                                                                                                | IR 定义                              |
| `src/middle/bytecode/`                                    | 字节码格式、opcode 表、`.42` 序列化                                                                                                                 | 执行策略                             |
| `src/middle/dep_core/`                                    | Π/Σ 核心原型：核心项/类型/上下文、defeq、elaboration、归纳族、证明项检查（RFC-011c；验证核心设计纲要 A-01 至 A-10）。`pub mod` 导出，尚无生产调用点 | 生产类型检查路径、`MonoType`/HM 判定 |
| `src/middle/dep_bridge/`                                  | 前端类型到依赖核心的迁移接口（验证核心设计纲要 A-05）；尚无生产调用点                                                                               | 类型检查规则                         |
| `src/middle/verification/`                                | 验证层原型：义务、`LogicSignature`、证书、producer 候选、内核骨架（RFC-027b；验证核心设计纲要 C-01 至 C-04）。`pub mod` 导出，尚无生产调用点        | 生产判定路径、诊断发射               |
| `src/backends/`                                           | 解释器、运行时、FFI                                                                                                                                 | 编译期语义                           |
| `src/std/`                                                | 标准库源码与接口表                                                                                                                                  | 编译器内部表示                       |
| `src/util/`                                               | 诊断码表、诊断发射、日志等公共设施                                                                                                                  | 编译阶段逻辑                         |
| `src/lsp/`, `src/formatter/`, `src/repl/`, `src/package/` | 外围工具                                                                                                                                            | 编译阶段实现                         |
| `tools/`                                                  | 独立门禁/生成工具（type-tables、code-tables 等）                                                                                                    | 编译器运行时                         |

## 功能路由表

| 要加/改的东西          | 主改点                                                       | 连带改点                                                               | 判据                     |
| ---------------------- | ------------------------------------------------------------ | ---------------------------------------------------------------------- | ------------------------ |
| 一个运算符或优先级     | `parser/pratt/precedence.rs` 单表                            | lexer token、`ast::BinOp`、SPEC、`parser/tests/associativity.rs`       | C5（快照 + 诊断 + 行为） |
| 一种字面量             | `lexer/literals.rs` 与 token                                 | parser 消费点、诊断码、语料                                            | C5                       |
| 一个语法结构           | `parser/statements/` 或 `pratt/`                             | `ast` 节点、`sema` 消费、formatter、LSP 语法树                         | C5                       |
| 一个类型形式           | `ast::Type` + `parser` 类型语法                              | `types/mono.rs`（→ `MonoType`）、`sema`、[02-frontend](02-frontend.md) | C3 或 C5                 |
| 类型检查规则           | `sema/inference/` 或 `sema/checker/`                         | `MonoType`、诊断码、直驱测试                                           | C3/C4                    |
| 一个诊断码             | `src/util/diagnostic/codes/`                                 | `locales/*.json`、RFC-013、生成页、测试断言                            | 按 RFC-013               |
| 一个编译阶段或阶段次序 | `driver/stage.rs` + `driver/arms.rs`                         | `Driver` 穷尽 match、义务账本、本文 §义务账本                          | C2                       |
| 一条跨阶段义务         | `TypeCheckResult` + `driver/obligations.rs` + 本文 §义务字段 | 交付点 `driver/arms.rs`、消费点、`check-obligations.py`                | C2                       |
| IR 指令/结构           | `middle/ir/ir.rs`                                            | `lower`、`codegen`、`verify`、快照                                     | C4                       |
| 字节码格式字段         | `middle/bytecode/file.rs`                                    | `codegen`、解释器、`.42` 版本                                          | C4                       |
| 标准库函数             | `src/std/` 源码 + `std/yx_sources.rs`                        | 接口表、文档、语料                                                     | 行为测试                 |
| LSP 能力               | `src/lsp/`                                                   | `DriverOutcome.semantic_db`、本文 §阶段模型                            | 直驱测试                 |
| 一个门禁/生成器        | `scripts/ci/` 或 `tools/`                                    | CI、本文与 [03-ir-and-criteria](03-ir-and-criteria.md) 的判据文字      | 门禁自检                 |

## 阶段模型

编译阶段是**可穷举枚举**：新增阶段必须新增 `Stage` 变体，`Driver::dispatch` 的穷尽 `match`
会在编译期强制处理。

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

| `ProgramKind`    | 用途                               |
| ---------------- | ---------------------------------- |
| `SingleFile`     | 单文件 `run`                       |
| `MultiFile`      | 多文件项目 `run`                   |
| `Check`          | `yaoxiang check`（只诊断，不执行） |
| `Lsp`            | LSP 请求的编译                     |
| `Embedded`       | 内嵌 std 等内部编译                |
| `WasmPlayground` | wasm playground                    |

`ProgramKind::stages()` 是阶段表的唯一来源；调用方不能自由传数组。`Aggregation`
决定诊断聚合方式：`FailFast` 用于编译路径，`CollectAll` 用于 `check` 与 LSP。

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

`scripts/ci/check-obligations.py`
做双向对账：加字段忘登记、删字段忘同步、表与代码漂移都当场红。判据锚定字段集合与真实读取，不锚定行号。

### 交付与结算

义务在生产者处交付（`deliver`），在消费者处读取。`Driver::run` 在阶段表尾部调用一次 `assert_drained`
结算。以下情形通过：

- 义务为空。
- 消费者阶段不在本 `ProgramKind` 的阶段表中。
- 消费者阶段被跳过（`UpstreamFailed` / `ConfigDisabled`）。
- 义务已交付，且消费台账没有未消费键。

其余情形产 `W1090`，发射级别为
`Severity::Error`。码号保留 W 族：同一事实不设两个码，级别由结算点显式指定。

`ReleasePlan` 与 `overload_resolutions` 另带消费台账（`ConsumptionLedger`）：以
`PlanId`（语句 / 调用点的结构身份）为键，取条目即记账；一轮编译跑完后仍有未消费键，即
`W1090`。审计面 `DriverOutcome.obligations` 在每次运行时给出结算明细。

### 义务字段：17 个「产出即契约」的字段

| 字段                         | 产出方 → 消费方                           |
| ---------------------------- | ----------------------------------------- |
| `proof_calls`                | typecheck → ProofExecution                |
| `release_plan`               | ownership → IrGeneration（`PlanId` 键控） |
| `escaped_refs`               | ownership → IrGeneration                  |
| `instantiation_requests`     | typecheck → Monomorphization              |
| `existential_coercions`      | typecheck → IrGeneration                  |
| `implementation_proofs`      | typecheck → IrGeneration                  |
| `sum_types`                  | typecheck → IrGeneration                  |
| `sum_type_param_names`       | typecheck → IrGeneration                  |
| `operator_dispatches`        | typecheck → IrGeneration（span 键控）     |
| `overload_resolutions`       | typecheck → IrGeneration（`PlanId` 键控） |
| `try_expr_impls`             | typecheck → IrGeneration（span 键控）     |
| `match_scrutinee_types`      | typecheck → IrGeneration（span 键控）     |
| `module_namespaces`          | typecheck → IrGeneration                  |
| `record_models`              | typecheck → IrGeneration（量词传播）      |
| `type_identity_by_local_key` | typecheck → lower（写名 → 类型身份）      |
| `expr_result_types`          | typecheck → IrGeneration（`PlanId` 键控） |
| `builtin_len_calls`          | typecheck → IrGeneration（`PlanId` 键控） |

### 非义务字段

| 字段                      | 为什么不是跨阶段义务                              |
| ------------------------- | ------------------------------------------------- |
| `module_name`             | 单元身份元信息，`src/middle` 零命中               |
| `diagnostics`             | 错误诊断通道，非「产出即契约」                    |
| `bindings`                | 有跨阶段读取，但未声明契约                        |
| `local_var_types`         | 诊断渲染用局部类型表                              |
| `semantic_db`             | 消费者在 LSP，经 `DriverOutcome.semantic_db` 外发 |
| `trait_table`             | 跨阶段读取存在，文档未声明契约                    |
| `warnings`                | 警告诊断通道                                      |
| `method_def_ir_names`     | 逐声明的映射；未命中即 `E3005`，无静默面          |
| `interface_impl_registry` | 树内事实，在相位消费                              |
| `type_identity_index`     | 身份索引快照，生产跨阶段消费者为零                |

## 诊断与退出码

- 错误诊断来自各阶段的 `Diagnostic` 集合，由 `driver/diagnostics.rs` 汇总。
- `Aggregation::FailFast`：首个错误即中止后续阶段；`CollectAll`：收集全部错误再决定。
- 退出码由诊断级别决定：存在 `Severity::Error` 即非零；`W1090` 是 error 级，触发即计入错误数。
- 警告不改变退出码，但进入 LSP / `check` 的诊断面。

## 扩展检查清单

- 新概念先证明不能由既有概念 + 参数表达（coding-rules 禁令一）。
- 同一行为不得出现第二份实现或第二套同义表；已有平行表示时先收敛再加功能。
- 跨层新增数据流时，问「谁产出、谁消费、消费在哪一层」；产出而无消费者就是义务或死字段。
- 改表（错误码/opcode/类型/阶段）前先写权威源模块名；写不出就是没查。
- 新增测试按 [test-specification](../test-specification.md)；改 IR/语料行为同提交更新基线。
- 文档只写当前事实；设计理由与被否方案留在提交信息或讨论中。
