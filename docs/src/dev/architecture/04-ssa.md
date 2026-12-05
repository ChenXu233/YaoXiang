# IR 与 SSA

> 本文描述 L3 的中间表示结构、SSA 不变量、校验与快照，以及 lowering 与寄存器分配的边界。
> 类型表示见 [03](03-type-unification.md)；阶段契约见 [02](02-stage-contract.md)。

## 结构

`src/middle/ir/ir.rs` 定义：

- `ModuleIR`：函数表、模块初始化序列、类型表等。
- `FunctionIR`：`name`、绑定身份 `def: Option<DefId>`、`params`、`return_type`、`generic_params`、`body`。
- `FunctionBody`：
  - `Code { blocks, entry, locals, values, value_slots }`——普通函数体；
  - `TypeDecl { body: TypeDeclBody }`——类型声明体，只保留 IR 消费的字段表、字段类型与类型表项。
- `BasicBlock`：线性指令序列 + 终止指令。
- `Instruction`：IR 指令；操作数是 `Operand`。
- `Operand`：`Const(ConstValue)` / `Value(ValueId)` / `Local(usize)` / `Arg(usize)` / `Global(usize)`；值表 `values` 与 `value_slots` 按 `ValueId` 同索引。

IR 的类型标注只能是 `MonoType` 的已解析子集（`TypeVar`、`MetaType`、`Literal`、`ConstExpr` 不得出现，见 03）。

## SSA 纪律

`verify`（`src/middle/ir/verify.rs`）按模式检查：

| 不变量 | 内容 |
| --- | --- |
| 单一定义 | 每个 `ValueId` 只定义一次；`Phi` 不计入普通定义的重复 |
| 支配性 | 使用点的定义必须支配使用点；`Phi` 的每个前驱都必须有对应入边 |
| 前驱一致 | `Phi` 的入边数 = 前驱数，且来自正确的基本块 |
| 跳转目标 | 分支/跳转目标必须是存在的块或标签 |
| 槽位边界 | 槽号在函数帧范围内；超过上限报错而非截断 |
| 类型一致 | 指令操作数与结果类型和 `MonoType` 标注一致 |
| 内层隔离 | `TypeDecl` 与代码体、闭包环境槽与函数参数槽不互相污染 |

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

- AST → IR 的唯一构造路径是 `src/middle/lower/`（`module_ir.rs` / `expr/` / `stmt.rs` / `scope.rs` 等）。`middle/` 的其他模块不得从 AST 直接造 IR。
- `src/middle/lower/synth.rs` 是 L3 生产代码中唯一允许构造 `ast::Expr` / `ast::Stmt` / `ast::Type` 的地方；合成 AST 与真实 AST 的边界显式，隐式回调不得绕过。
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
