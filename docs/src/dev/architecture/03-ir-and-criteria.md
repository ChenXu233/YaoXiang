# IR 与等价性判据

> 本文描述 L3 的 IR/SSA 结构、校验与快照，以及一次改动如何证明没有改坏。
> 类型表示见 [02-frontend.md](02-frontend.md)；分层与阶段见
> [01-architecture.md](01-architecture.md)。

## 结构

`src/middle/ir/ir.rs` 定义：

- `ModuleIR`：函数表、模块初始化序列、类型表等。
- `FunctionIR`：`name`、绑定身份
  `def: Option<DefId>`、`params`、`return_type`、`generic_params`、`body`。
- `FunctionBody`：
  - `Code { blocks, entry, locals, values, value_slots }`——普通函数体；
  - `TypeDecl { body: TypeDeclBody }`——类型声明体，只保留 IR 消费的字段表、字段类型与类型表项。
- `BasicBlock`：线性指令序列 + 终止指令。
- `Instruction`：IR 指令；操作数是 `Operand`。
- `Operand`：`Const(ConstValue)` / `Value(ValueId)` / `Local(usize)` / `Arg(usize)` /
  `Global(usize)`；值表 `values` 与 `value_slots` 按 `ValueId` 同索引。

IR 的类型标注只能是 `MonoType` 的已解析子集（`TypeVar`、`MetaType`、`Literal`、`ConstExpr`
不得出现，见 [02-frontend](02-frontend.md)）。

## SSA 纪律

`verify`（`src/middle/ir/verify.rs`）按模式检查：

| 不变量   | 内容                                                         |
| -------- | ------------------------------------------------------------ |
| 单一定义 | 每个 `ValueId` 只定义一次；`Phi` 不计入普通定义的重复        |
| 支配性   | 使用点的定义必须支配使用点；`Phi` 的每个前驱都必须有对应入边 |
| 前驱一致 | `Phi` 的入边数 = 前驱数，且来自正确的基本块                  |
| 跳转目标 | 分支/跳转目标必须是存在的块或标签                            |
| 槽位边界 | 槽号在函数帧范围内；超过上限报错而非截断                     |
| 类型一致 | 指令操作数与结果类型和 `MonoType` 标注一致                   |
| 内层隔离 | `TypeDecl` 与代码体、闭包环境槽与函数参数槽不互相污染        |

两个入口：

- `verify_loose`：在既有 IR 上必须跑绿；不绿说明 IR 依赖同槽多次写，先修缺陷。
- `verify_ssa`：严格 SSA 模式，要求单一定义与支配性。

校验器接 CI，覆盖全语料；新增指令或 IR 形状必须同时补校验。

## 快照

`src/middle/ir/tests/snapshots/` 存放规范化 IR 快照。规范化规则（`normalize.rs`）：

- 剥离 `Span`；
- 临时值按出现序重命名；
- 全局槽位相对化；
- 前驱排序稳定。

快照入库；更新必须人工 review diff。快照只用于等价性判据 C1/C4，不作为运行时输入。

## Lowering 边界

- AST → IR 的唯一构造路径是 `src/middle/lower/`（`module_ir.rs` / `expr/` / `stmt.rs` / `scope.rs`
  等）。`middle/` 的其他模块不得从 AST 直接造 IR。
- `src/middle/lower/synth.rs` 是 L3 生产代码中唯一允许构造 `ast::Expr` / `ast::Stmt` / `ast::Type`
  的地方；合成 AST 与真实 AST 的边界显式，隐式回调不得绕过。
- 调用表达式生成已按职责拆分；新增分支应落在 `expr/call.rs` 的对应阶段，不再把逻辑堆回单函数。
- 局部 lambda 绑定与返回闭包的类型信息在 lower 内一次性补齐；不要在下游再猜闭包体类型。

## 寄存器分配

`src/middle/lower/regalloc.rs` 实现线性扫描分配：

- 输入是 SSA 值与活跃区间，输出是 `value_slots` 与帧槽；
- `codegen` 只读 `value_slots`，不自行分配；
- 分配后必须满足槽位上限；装不下报 `E3014`（带函数体 span），不得静默截断；
- 语句级回收已删除，回收由分配器与 RAII 统一处理。

## 字节码格式

`src/middle/bytecode/file.rs`：

- `VERSION = 5`；函数记录携带 `upvalue_count` 与 `globals`。
- 读取侧按版本校验；跨版本兼容不是目标。
- 不写异常表：`TRY_BEGIN` / `TRY_END` / `THROW` 不定义，语言没有 throw/try/catch。
- 调试段有独立版本；debug 段缺失按空处理。

## 等价性判据

| 类别 | 改动内容                             | 判据                                       |
| ---- | ------------------------------------ | ------------------------------------------ |
| C1   | 纯搬移（拆文件、改目录、提取子模块） | 规范化 IR 快照零 diff                      |
| C2   | 编排变更（阶段化、统一 Driver）      | 各入口诊断集相同 + 语料行为相同            |
| C3   | 类型表示收敛                         | 诊断码与消息相同（顺序可规范化）           |
| C4   | IR 形态变更（SSA 化）                | 行为等价 + IR 结构不变量                   |
| C5   | 前端范式变更                         | AST 快照 + 诊断 code/span + 行为，三者全用 |
| C6   | 纯删除                               | 确认无引用，无等价性判据                   |

判据按改动**实际触及的层**选，不按改动大小选；一次改动跨层时取并集。

## 三层判据

1. **IR 静态校验器**（`src/middle/ir/verify.rs`）
   - `verify_loose`：既有 IR 上必须绿，不开豁免。
   - `verify_ssa`：严格 SSA 模式。
   - 检查：单一定义、支配性、`Phi` 前驱一致、跳转目标、槽位边界、类型一致、内层隔离。

2. **规范化 IR 快照**（`src/middle/ir/tests/snapshots/`）
   - 规范化：剥离 `Span`、临时值按出现序重命名、全局槽位相对化、前驱排序。
   - 快照入库；更新必须人工 review diff。

3. **端到端语料差分**（`tests/baselines/corpus-parity.jsonl`）
   - 逐项比对诊断列表、退出码、stdout、stderr。
   - 覆盖单文件与多文件语料；新增语料必须进基线。

## 语义修正分流

等价性判据只证明「行为不变」。需要**改变**行为时走语义修正分流；入口判据是「旧行为与已写条款是否一致」，不是「编译器此前是否接受」。

**A/B/C 三类**可随改动顺修，五条缺一不可：

1. 红判据先存在，且当前确实红。
2. 原先符合规范的程序对外表现不变（诊断码、文案、退出码）；原先违反规范的路径变失败或变响亮是修正本身。
3. 同提交就地更正受影响的正文（正文只写现状），并在 PR 的「错误类型」行标注。
4. 基线同提交再生，并人工 review diff。
5. 提交信息与 PR 写出 RFC/SPEC 的**节号**与该行为的**最小反例**。

**D/E/F 三类**——D 用户可见语义、E 对外契约表、F
RFC 级设计变更——必须先经用户裁决。规范未写明或存在歧义时一律回落 D/E/F；「我觉得更对」不是入口判据。

一笔改动按主错类型归类；同一根因内的附带行为变更在 PR 的「D3 补丁判定」行单列。

## 回归门禁

| 门禁                          | 作用                                         |
| ----------------------------- | -------------------------------------------- |
| `verify_loose` / `verify_ssa` | IR 结构与 SSA 不变量                         |
| 快照比对                      | IR 文本零漂移                                |
| 语料差分                      | 诊断/退出码/stdout/stderr 零漂移             |
| 直驱测试                      | 每个机制的生产端与消费端都在真实入口上被驱动 |
| `check-obligations.py`        | 义务字段交付与真实消费一致                   |

基线再生命令：

```bash
UPDATE_SNAPSHOTS=1 cargo test --lib snapshot -- --ignored
cargo run --quiet --example corpus_probe > tests/baselines/corpus-parity.jsonl
```

基线变化必须同提交入库；review 的是 diff，不是「门禁绿了」。

## 两条纪律

- **判据先于重构**：先有红判据，再动实现；「绿后红」无法区分修复与回归。
- **不放宽判据换绿灯**：判据不绿是实现缺陷，如实报告；不得删测试、加白名单或豁免。做不到就是做不到。
