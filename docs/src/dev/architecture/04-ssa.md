# 中间表示 SSA 化

> **附属设计文档**。本文是 [RFC-039 编译器架构重构](../../rfc/accepted/039-compiler-architecture.md) 的附属文档。四层模型、验收判据分级与执行阶段顺序见 RFC-039 正文;各附属文档的定位见 [本目录索引](index.md)。

## 定位与范围

本文处理 L3 层的 IR 构造纪律，针对 `src/middle/core/ir_gen.rs`（8448 行）提出「每个值唯一定义」的构造方式。**目标不是引入新指令集，而是消除三类失败时不产生任何错误的纪律缺陷**：

1. 6 处分离在数十行之外的手工寄存器 save/restore；
2. `generate_call_expr_ir`（`ir_gen.rs:7269-8014`，746 行）内 6 个分支共享的 `arg_regs` 语义重排；
3. 以 `Span` 为键的跨层契约静默失效。

本文负责：IR 形态（`Operand` / `Instruction`）变更、临时值分配纪律、跨层契约显式化、调用表达式分发拆分、IR 静态校验器的接线方式。

本文不负责：类型表示收敛（[03](03-type-unification.md)）、阶段契约与义务账本（[02](02-stage-contract.md)）、等价性判据的定义与门禁（[07](07-equivalence-oracle.md)）、前端范式（[05](05-frontend-paradigm.md)）、死代码与空头设计清理（[06](06-cleanup-inventory.md)）。本文多处引用这些文档的结论，不重复论证。

**判据类别**按 [07 等价性判据](07-equivalence-oracle.md) 的 **C4（IR 形态变更）** 执行：**行为等价 + IR 结构不变量**，不用 IR 快照全等。SSA 化必然改变 IR 形态，强行用快照会诱导团队放宽判据（07 记录的正是这个陷阱）。

**在 RFC-039 阶段序列中的位置是 P7**（`ir.rs` / `ir_gen.rs` / `bytecode.rs` / `translator.rs`，验收为行为等价 + `verify_ssa` 绿）。本文内部的实施批次编号（批 a ~ d）与 P7 内部的先后顺序是两回事：前者是本文的分批策略，后者是 RFC-039 的全局阶段。

## 可行性前提

**已核实事实。** IR 已经具备 SSA 构造所需的**全部结构性前提**：

| SSA 前提 | 本仓现状 | 位置 |
| --- | --- | --- |
| 显式 CFG | `BasicBlock { label, instructions, successors }` | `src/middle/ir/ir.rs` 的 `BasicBlock` |
| 显式入口块 | `FunctionBody::Code { blocks, entry, locals }` | `src/middle/ir/ir.rs` 的 `FunctionBody` |
| 作用域嵌套信息 | `LocalSlot::scope_depth`（"0 = 函数参数层，供嵌套作用域重名消歧"） | `src/middle/ir/ir.rs` 的 `LocalSlot` |
| 三地址形态 | 76 个变体，54 个带 `dst: Operand`、3 个带 `dst: Option<Operand>` | `src/middle/ir/ir.rs` 的 `Instruction` |
| 每指令 span | 每个变体带 `span: Span` 字段 | 同上 |
| 值类型可标注 | `LocalSlot::ty: MonoType` | `src/middle/ir/ir.rs` 的 `LocalSlot` |
| 槽位计数上界检查 | 取表与 E3014 预算闸单点（`MAX_REGISTERS = 255`） | `src/middle/lower/scope.rs` 的 `finalize_code_body`（7b.4 起） |

**若不具备这些前提，本文的成本估计会完全不同。**

**决定性的两点：**

**其一，SSA 化不是新增能力，是删除一个能力依赖。** 现状下临时槽位**被主动设计为多次定义**——`src/middle/lower/stmt.rs` 的 `generate_function_ir` 与 `generate_block_ir`、`src/middle/lower/expr/closure.rs` 的 `generate_lambda_body_ir` 三处显式回滚 `next_temp`。SSA 化的第一件事是**删掉这三处回滚**，让 `next_temp` 单调递增。删掉之后，**每个临时槽位天然只有一个定义点**——唯一定义从"需要检查的规则"变成"构造方式的数学后果"。批 a 只收敛了保存/恢复面（见「缺陷类 1」）；三处回滚已随批 b 的 7b.4（分配器接管槽位复用）删除（2026-11-22）。

**其二，槽位计数上界是硬检查，删回滚一度让槽位数失控（7b.4 已解决）。** `src/middle/lower/scope.rs` 的预算闸在超过 255 时报 E3014。实测删掉三处回收后跑全语料：2 条语料越过上限触发 E3014——`src/std/tests/string_ops.yx` 354 槽、`tests/yaoxiang/01-syntax/control-flow/list_comp.yx` 323 槽；其余语料的槽位峰值由 51 升到 211。**7b.4 落地后**：线性扫描分配器按活跃区间复用槽位，两条语料实测帧槽 **15 / 24**（值 344 / 304），其余语料 403/403 行为等价；E3014 自此只表示「分配后帧槽 >255」。

**这两点合起来的含义**：lower 已经在维护 SSA 所需的全部记账信息，只是把这些信息**回收掉**了；7b.4 让分配器承担槽位复用并删掉回收。SSA 化的工作量主要在 `generate_call_expr_ir` 的拆分与跨层契约的显式化，不在 IR 表达能力的建设。

### 前置依赖：类型表示单一化

**已核实事实。** `src/middle/core/ir.rs:3`：

```rust
pub use crate::frontend::core::parser::ast::Type;
```

`ir.rs:6` 另有 `use crate::frontend::core::typecheck::MonoType;`，`LocalSlot::ty`（`ir.rs:656`）用的是 `MonoType`。序列化侧第三套是 `ir::Type`，靠 `bytecode.rs:2353` 的 `impl From<MonoType> for IrType` 搭桥。

即：**IR 里同时存在两套类型表示，且其中一套直接 `pub use` 了 AST 的类型。**

SSA 化要新增 `Phi` 变体，要给每个 SSA 值记录类型（供 07 校验器的"类型一致"不变量），要判断 CFG 汇合处两个前驱的类型是否相容。**如果类型表示尚未收敛，SSA 会为每一套表示各写一份类型兼容判断**——第三套表示就此长成。

这不是"先做哪个更好"的问题，是**先做会产出三套类型兼容逻辑**的问题。[03 类型表示单一化](03-type-unification.md) 必须先完成 `ir.rs:3` 的 `pub use ast::Type` 收敛与 `bytecode.rs:2353` 的桥接拆除。本文改动清单第 6 项明确记录 `ir.rs:3` **本文不动**。

## 现状：四类缺陷

`ir_gen.rs` 不是一个「写得丑但能跑」的文件。它是一个**把正确性押在人的逐行审读上的文件**：

- 文件内 **0 个 `#[cfg(test)]`、0 个 `mod tests`**（实测）。
- `src/middle/core/tests/mod.rs` 声明 `bytecode` / `def_assign` / `local_slots` 三个模块，共 29 个测试——其中 `def_assign.rs` 与 `local_slots.rs` **正向**覆盖 ir_gen 的 DefId 分配与局部槽位命名（哨兵级），`bytecode.rs` 4 处提到 ir_gen（`421` / `423` / `1028` / `1173`）**全部是反向断言**——"ir_gen 不产出"、"ir_gen 也不构造"、"ir_gen 前端不构造对应 IR"。

即：ir_gen 有 29 个哨兵级测试钉住局部行为，但**没有任何 IR 结构不变量校验**（支配性、唯一定义、jump 目标、类型一致）——`middle/core/tests/mod.rs` 声明的三个模块没有一个对 IR 整体形态做正向断言。

而这个文件里恰好有几类**编译成功、检查全绿、程序照跑，只是值错了**的缺陷。它们共同的性质是：**失败不产生错误**。

这就是最高风险所在。不是「函数太长」，不是「命名混乱」，而是**这个文件的核心不变量没有任何机器可执行的强制手段**。

「嵌套函数体生成前保存、之后恢复，否则内层函数的名字会串到外层」这条契约由类型强制：`src/middle/lower/scope.rs` 的 `NestedBodyGuard` 独占 `&mut` 生成器，摘帧与放回各自只有一处实现（见「缺陷类 1」）。

**为什么不只是"加个 verifier 就够了"**：verifier 能**抓住**这些缺陷，但抓不住它们**产生的原因**。原因不是"审读时看漏了"，而是：

> **当前 IR 形态本身允许一个槽位被多次定义，而 `ir_gen` 的临时寄存器分配器主动依赖这一点。**

具体证据是三处语句级寄存器回收（`src/middle/lower/stmt.rs` 的 `generate_function_ir` / `generate_block_ir`、`src/middle/lower/expr/closure.rs` 的 `generate_lambda_body_ir`）——它们在每条语句末尾把 `next_temp` **回滚**到「最后一个具名槽 ⋈ `temp_floor`」的较大者（`self.next_temp = named_watermark.max(self.temp_floor);`）。这意味着同一个 `Operand::Local(n)` 槽位**在同一函数体内被反复写入**，且写入次数、写入顺序、存活区间完全由「回滚时机」这一个手工决策决定。

在这个形态下，「唯一定义」不是一条可以增量施加的规则，而是**与寄存器分配策略直接冲突的**。所以 SSA 化不是给现有代码加个检查，是**换掉那个依赖多次定义的分配策略**。好消息是这个策略的替换成本很低——见上节「可行性前提」。

### 缺陷类 1：多次定义与手工 save/restore（7b.4 已删除三处回收）

**已核实事实。** 进入嵌套函数体需要保存/恢复的入口一共 7 个。批 a（7a.2）把它们收敛成一个 RAII guard：`src/middle/lower/scope.rs` 的 `NestedBodyGuard<'a>`（`Deref`/`DerefMut` 到生成器，`Drop` 无条件恢复，`#[must_use]`）。

| 入口函数 | 文件 | guard 形态 | 回滚范围 |
| --- | --- | --- | --- |
| `generate_method_ir` | `src/middle/lower/stmt.rs` | `NestedBodyGuard::enter_decl` | 槽位表 + span（三项计数不回滚） |
| `generate_function_ir` | `src/middle/lower/stmt.rs` | `NestedBodyGuard::enter_decl` | 同上 |
| 嵌套函数定义调用点 | `src/middle/lower/stmt.rs` | `NestedBodyGuard::enter` | 槽位表 + span + 三项计数 |
| `generate_lambda_body_ir` | `src/middle/lower/expr/closure.rs` | `NestedBodyGuard::enter` | 同上 |
| `generate_anon_binding_ir` | `src/middle/lower/globals.rs` | `NestedBodyGuard::enter` | 同上 |
| `generate_curry_innermost_func` | `src/middle/lower/curry.rs` | `NestedBodyGuard::enter` | 同上 |
| `generate_curry_function_ir` | `src/middle/lower/curry.rs` | `NestedBodyGuard::enter` | 同上 |

- 摘帧只发生在两个构造函数（`enter` / `enter_decl`），放回只发生在 `Drop`；guard 在生命周期内独占 `&mut` 生成器，作用域里没有第二份 `&mut` 可用，`?`/早退一律经 `Drop` 恢复。
- 涉及的字段：`next_temp` / `temp_high_water` / `cur_locals` / `cur_span` / `loop_stack`，由 `src/middle/lower/scope.rs` 的 `SavedFrame` 承载；7b.4 起 `next_temp_reg` 只维护具名高水位（临时值的槽归线性扫描分配器；`temp_floor` 已随三处回收删除）。
- `enter_decl` 不回滚三项计数：函数体/方法体回到模块初始化流后，后续定义接着子体的终值编号。这是 C1 快照零漂移的约束，也是「声明面只回滚表」的口径。

**口径统一与预算单点（7b.4 起）**：`src/middle/lower/scope.rs` 的 `finalize_code_body` 是唯一的取表 + 预算点——按 `frame_slots = named_base + max_live` 取表，越界带函数体 span 报 E3014，`MAX_REGISTERS = 255` 全仓一处定义。六个函数体形态（函数 / 方法 / lambda / 匿名绑定 / curry 中间层 / curry 最内层）都经它收尾，不存在第二套「函数体该有多少槽」的口径。

**三处语句级回收已删除（7a.1 随 7b.4 落地，2026-11-22）**：回收原在 `generate_function_ir` / `generate_block_ir`（带 `result_reg.is_none()` 守卫）/ `generate_lambda_body_ir` 三处手抄；分配器接管槽位复用后，回收退化为恒等操作，故连守卫、`temp_floor` / `saved_temp_floor` 与 `loops.rs` 的入/出循环簿记一并删除。模块 init / 顶层语句仍走 `value_mode=false` 的旧单调槽路径（不跑分配器），其槽号/表长随函数体命名槽数平移（实测 3 份快照；行为等价由 403/403 覆盖）。

**后果（今日形态）**：guard 独占 `&mut`，恢复只有 `Drop` 一处实现，漏一次 restore 没有可写的落点；「一个槽位多次定义」的临时槽依赖已随回收删除而消失——值槽由线性扫描分配器按活跃区间复用，`verify_ssa` 的值唯一定义判据自此有构造侧基础。

### 缺陷类 2：`generate_call_expr_ir` 的 `arg_regs` 语义重排

**已核实事实（审计时点口径；现状位置已按 7c 批 c 拆分同步）。** `generate_call_expr_ir` 现位于 `src/middle/lower/expr/call.rs`（从 `src/middle/core/ir_gen.rs` 拆出，后者已不存在），单函数；函数签名接受 `func: &Expr` / `args: &[Expr]` / `named_args: &[(String, Expr)]` / `span: &Span` / `call_plan_id: PlanId` / `result_reg: Operand` / `instructions` / `constants`（`call_plan_id` 是 RFC-039 D20 的决议消费键），内部多个分支共享同一个 `Vec<Operand>` 并做**语义重写**（下表行号为审计时点版本，拆分后按符号定位）：

| 行 | 语义 |
| --- | --- |
| `7395` | 命名空间调用：按 `slots` 展平后重新 `collect` —— 命名实参重排 |
| `7724` | 结构体构造：按 `final_args` 逐槽 `unwrap` 后重新 `collect` —— 字段重排 |
| `7835-7848` | 函数调用：命名实参重排；`7838-7846` 对缺席槽位**补一个值为 0 的新寄存器**（`next_temp_reg` + `Instruction::Load`） |
| `8000` | `let final_args: Vec<Operand> = arg_regs.clone();` —— 克隆后再发指令 |

四处重排的源码原貌：

```rust
// 7395
arg_regs = slots.into_iter().flatten().collect();
// 7724
arg_regs = final_args.into_iter().map(|s| s.unwrap()).collect();
// 7835-7848
arg_regs = slots
    .into_iter()
    .map(|s| {
        s.unwrap_or_else(|| {
            let r = self.next_temp_reg();
            instructions.push(Instruction::Load {
                dst: Operand::Local(r),
                src: Operand::Const(ConstValue::Int(0)),
                span: self.cur_span,
            });
            Operand::Local(r)
        })
    })
    .collect();
// 8000
let final_args: Vec<Operand> = arg_regs.clone();
```

`7835-7848` 的注释自述：「未覆盖的槽位：保持缺席，由类型检查阶段报 E1010。运行期为安全起见补 0（正常路径不会到这里）。」

**命名实参的现状（4.9.9 收窄后）**：命名实参进入重排前先按**声明期形参名表**绑定——共享判据 `arg_binding::bind_args_to_params`；IR 侧名字表经 `lookup_param_info` 取，来源是本单元 `fn_param_names`、跨单元方法候选组（`method_param_info`，按 `method_dispatch_name` 的限定名查询）与模块导出面。无重载决议的跨单元方法臂不承载命名实参（旧行为静默丢弃，已知缺口登记在 09 的 4.9.9 → 4.9.10）。上面表格里的「补 0」仍是位置实参与兜底臂的运行期安全网，正常路径不可达。

**这个设计有两重风险**：

1. **错位不报错只错值。** 6 个分支各自决定 `arg_regs` 的最终顺序，任何一处顺序假设错误都不会 panic。
2. **规范化快照对此免疫。** 07 已记录该局限：快照工具按"首次出现顺序"重命名临时值后，「第 3 个实参本该用第 5 个寄存器」在快照里完全相同。**这一类缺陷在 C4 阶段连快照这一层判据都不存在。**

**补充核实：结构体构造路径的重排无重复槽守卫。** `7724` 的 `final_args` 按"位置实参先入位、命名实参按字段名覆写"填充，**覆写前没有 `slots[idx].is_some()` 之类的重复槽检查**（对比命名空间路径 `7381` 有）——命名实参静默顶掉位置实参时不 panic、不诊断；且实参**求值顺序**（源码序）与最终 `arg_regs` 顺序（字段声明序）在此分叉。**7d.2 的断言化只覆盖「缺位」三处，没有覆盖「重复槽」**——结构体构造的命名实参覆写位置实参仍静默（该分支只可达于「类型检查已报错、IR 仍生成」的状态；类型检查侧 `bind_record_ctor_args` 的共享判据规则③已以 E1111 拒绝）。该缺口登记在 [09](09-execution-wbs.md) 的「7d 遗留」段，不随 7d 结案。

### 缺陷类 3：span 键控的跨层契约静默失效（**已消除**，2026-10-13 / RFC-039 D20、WBS 4.5）

**已核实事实（审计时点）。** 全仓有**两个** span 键控的跨层契约：

| 契约 | 声明 | 产出 | 传递 | 消费 |
| --- | --- | --- | --- | --- |
| `release_plan` | ~~`ir_gen.rs:191` `HashMap<Span, Vec<String>>`~~ → 现 `HashMap<PlanId, Vec<String>>`（`ownership.rs:39`） | `ownership.rs:31`（`ReleasePlan::drops` 字段）、`build_release_plan`（分派 `walk_stmt` 的语句身份） | `typecheck/types.rs:38` ← `checker.rs` 传递 ← `ir_gen.rs:360`（克隆读点） | `ir_gen.rs:3103`（`ReleasePlan::consume`，唯一入口；结算完成标记 `:1095`） |
| `overload_resolutions` | ~~`ir_gen.rs:222` `HashMap<Span, String>`~~ → 现 `OverloadResolutions`（表 + 消费台账同体，`types.rs:62`） | `inference/expressions.rs:4550`（按调用点 `PlanId` 写；（`inference/statements.rs` 仅透传合并） | `typecheck/types.rs:62` ← `checker.rs` 组装 ← `ir_gen.rs` 字段持有 | `ir_gen.rs:7697`（有绑定）、`7772`（无绑定）（`OverloadResolutions::get`；结算完成标记 `:1097`） |

审计时点的形态（`ir_gen.rs:1942`，**现已不存在**）：

```rust
// NLL Release: 在语句边界插入 Drop 指令
if let Some(vars) = self.release_plan.get(&stmt.span) {
```

`if let Some` —— **查不到就是查不到，没有 else 分支、没有断言、没有计数**。两侧 span 计算方式任何一处不一致 → **Drop 指令静默消失，零错误**。精化类型（refinement type）的 Drop 序列是本项目所有权语义的核心载体（`ReleasePlan` 就是它的落地载体），而它的落地曾是静默的。

`7420` / `7493` 同款形态（`if let Some(mangled) = self.overload_resolutions.get(span)`），后果是重载决议回退到默认绑定。

**处置（4.5 落地）**：两条键均改为 `PlanId` 结构身份，消费**命中即记账**（读与记账同一次调用），差集非空在唯一结算点报 **E 级 `W1090`**——「查不到」不再是静默。落地形态与判据见 [02](02-stage-contract.md) §2「跨层契约键的落地形态」；本行号（`1942` / `7420` / `7493`）保留为审计时点证据，不作为现状指针。

> **`method_def_ordinals` 不是 span 键控（**7c.3 已消除**）。** 它原为 `HashMap<String, usize>`，按 `base_name` 的定义遍历序分配 `#N` 后缀。它的风险是**另一种**：定义序依赖——若生成顺序与 typecheck 注册序不一致，同一函数名会解析到不同目标。落地形态见「span 键控的额外机制」的机制三：定义名由 typecheck 按声明身份一次性产出，lowering 只读消费。

### 缺陷类 4：spawn/lambda 隐式握手（已消除，7c.1）

**已消除。** spawn 与 spawn-for 曾要求调用方先写 `pending_env_vars` / `pending_env_names`，再由合成 Lambda 消费；闭包体另靠 `closure_captures` 判定变量是否读取 upvalue。三份字段把正确性押在调用顺序与手工清理上：嵌套合成闭包会把外层同名局部槽误作捕获值，闭包体生成提前返回也会把捕获状态泄漏给后续无关 lowering。

7c.1 将合成 AST 收敛到 `middle/lower/synth.rs`，以显式 `SynthEnv` 取代三份共享字段，并把命名捕获注册为词法 upvalue。嵌套帧退出时按符号表深度恢复，错误路径不再残留捕获状态。落地结构见「`synth.rs` 边界」。

### SSA 不会解决的（诚实列出）

| 问题 | 位置 | 为什么 SSA 不解决 |
| --- | --- | --- |
| `compile_pattern` 复杂度 | `ir_gen.rs:5390-5687`，**298 行**，自递归 4 次（`5473` / `5504` / `5619` / `5640`），外部调用点 `5270` | 模式匹配（union 载荷 / 元组 / 结构体 / 字面量 / 嵌套）的分派复杂度是**算法固有**的。SSA 只把守卫产生的 `JmpIfNot` 变成 `Phi`，不减少守卫数量 |
| `eval_const_expr` 复杂度 | `ir_gen.rs:2298-2488`，**191 行**（`2297` 有 `#[allow(clippy::only_used_in_recursion)]`，确认自递归） | 常量折叠的表达式覆盖度与 SSA 无关 |
| span 键控失效（**已消除**） | 审计时点：`release_plan`（`1942`）、`overload_resolutions`（`7420` / `7493`）——4.5 后为 `PlanId` 键 + 结算必达 | **SSA 完全没有触及这一层**（结论不变）。已由[02](02-stage-contract.md) 的义务账本独立机制解决，见「span 键控问题的处置」机制二 |
| `Instruction` 变体数 | 75 个（`ir.rs` 的 `Instruction` 枚举；含 7b.1a 引入的 `Phi`） | SSA 增加 `Phi`，**净变化 +1**（已落地）。变体对应字节码 opcode 或降级为 NOP，不会因 SSA 减少；`Phi` 按方案 A 是 IR-only 伪指令，不新增 opcode |
| `method_def_ordinals` 定义序依赖（**已消除**） | 审计时点：`ir_gen.rs:224` / `369` / `1692-1702`；7c.3 落地见「span 键控的额外机制」机制三 | 与 span 键控同类但不同因；定义名改由 typecheck 按声明身份产出、lowering 只读 |

## 目标设计

### SSA 形态定义

**设计判断。** 目标形态如下。

#### `Operand` 变体如何改

`ir.rs` 的 `Operand` 枚举共 5 个变体。**全仓实测**（命中数为 `git grep -c` 按文件求和，`src/` 全量含测试；构造点数为值位置构造）：

| 变体 | 全仓实测 | 处置 |
| --- | --- | --- |
| `Const(ConstValue)` | 35 个文件 / 148 处命中 | **保留**，不变 |
| `Value(ValueId)` | 7 个文件 / 26 处命中；7b.1a 引入时**生产构造点 0**，7b.2 起 `next_temp_reg` 为唯一生产入口（`src/middle/lower/scope.rs`） | **保留**（7b.1a 引入） |
| `Local(usize)` | 29 个文件 / 417 处命中 | **保留但拆分语义**（见下） |
| `Arg(usize)` | 8 个文件 / 11 处命中 | **保留**，作为函数入口的隐式定义（参数即块 0 的定义） |
| `Global(usize)` | 16 个文件 / 26 处命中 | **保留**，不变 |
| `Temp(usize)` | **0 个构造点**（处理臂只在 `codegen/operand.rs` 的 `OperandResolver::to_reg` 与 `is_register`，随变体一并删除） | **已删除**（死变体，7b.1a） |
| `Label(usize)` | **0 个构造点** | **已删除**（死变体，7b.1a） |
| `Register(u8)` | **0 个构造点**（原变体声明处注释称 "Added for codegen"，但 codegen 走的是 `codegen/operand.rs` 的 `OperandResolver`，不构造该变体） | **已删除**（死变体，7b.1a） |

`Local(usize)` 拆分为两个变体，因为当前它**同时承担两种互斥语义**——「具名变量的存储位置」（可多次写）与「编译器临时寄存器」（应只写一次）：

```rust
pub enum Operand {
    Const(ConstValue),
    /// SSA 值：函数内稠密编号，唯一定义
    Value(ValueId),
    /// 具名局部变量的存储槽：可寻址、允许多次定义（非 SSA 部分）
    Local(usize),
    Arg(usize),
    Global(usize),
}
```

`ValueId` 为 `u32` 新类型（`#[derive(Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]`），函数内稠密编号，**单调递增、永不回滚**。拆分与 `ValueId` 已由 7b.1a 落地（`src/middle/ir/ir.rs` 的 `Operand` 枚举）；生产端（`next_temp_reg` 改产 `Operand::Value`）已由 7b.2 落地（见下「值标识方式」的生产形态）。

#### `Phi` 作为新 `Instruction` 变体

```rust
/// 汇合点：每个前驱基本块提供该值的一个定义
/// incoming 按前驱 block label 升序排列（构造时保证，便于规范化）
Phi {
    dst: Operand,                                  // 必为 Operand::Value
    incoming: Vec<(usize, Operand)>,               // (前驱 label, 来自该前驱的值)
    span: Span,
},
```

三条构造约束（见 [07](07-equivalence-oracle.md) 第一层）：

1. `incoming.len() == 该块前驱数`。
2. `incoming` 的 label 集合 == `blocks` 中所有 `successors` 含本块 label 的那些块的 label 集合。
3. 所有 `incoming` 值的 `MonoType` 相同（**依赖 03 的类型表示已收敛**）；类型显式未知的输入被跳过，剩余已知输入之间类型必须一致（权威规则与实现落点见下）。

`verify_ssa` 的落地状态（7b.1b 已补齐前三条）：约束 1 与 2 需要值表与块级 CFG，已于 **7b.1b** 落地为「块级前驱数」与「前驱 label 集合」两条判据——前驱集从 `BasicBlock.successors` 反推（`src/middle/ir/verify.rs` 的 `block_predecessors`），计数不等只报计数、集合不等才报集合（同一缺陷不双报）；约束 3 的逐输入类型一致同期落地，取值来自值表 `values[v].ty`；该判据比较的是剩余已知输入之间的 `MonoType` 精确相等（权威规则与两层实现落点见下），而 `check_type_consistency` 用的 `types_compatible` 判的是单条指令 dst/src 的相容性——两者判的不是一件事。03 的类型表示收敛仍是「前置条件（硬性）·前置二」，届时 `ValueInfo::ty` 仍是 `MonoType`。三条判据的违规类别均为 `InvariantKind::PhiConsistency`。

**类型不可得的三种形态（显式登记，不静默放行）**：值表为空 ⇒ 判定依据不存在（模块 init / 顶层语句的恒常形态，`value_mode=false` 路径）；值表非空而 `ValueId` 越界 ⇒ 报违规；非 `Value` 操作数（`Const` / `Local` / `Arg` / `Global`）⇒ 无值表类型源，不判定。

**`Phi` 输入类型的权威规则：显式未知被跳过、剩余已知输入比较、已知冲突报错。** 显式未知类型由 `src/middle/ir/ir.rs` 的 `is_explicit_unknown_type` 判定（`MonoType::TypeRef("?")`）；被跳过的输入不参与判定，剩余已知输入之间按 `MonoType` 精确相等比较，出现冲突即报错。规则由两层共同保证：

- **调用点过滤**：生产端 `src/middle/ir/ssa.rs` 的 `resolve_phi_type` 与校验端 `src/middle/ir/verify.rs` 的 `check_phi_incoming_types` 各自跳过非 `Value` 操作数与显式未知类型，只把剩余已知输入连同前驱 label 交给下一步；校验端另报 `ValueId` 越界（无值信息可判定）。
- **共享判据**：`src/middle/ir/ir.rs` 的 `first_known_phi_type_conflict` 对剩余已知输入按 `MonoType` 精确相等比较，返回第一对冲突（双方前驱 label 与类型）；生产端据此报构造失败，校验端据此报 `PhiConsistency` 违规，两端诊断都带前驱定位。

两层缺一不可：helper 只处理调用点已过滤的输入，单改 helper 不改变判定；调用点若各自实现比较，生产端与校验端会出现两套口径，安全网可能比生产者更松。

**实测前提（已于 7b.3 兑现）**：7b.3 之前全仓 `BasicBlock.successors` 的生产构造全部是 `Vec::new()`（块级前驱恒空，前驱数与前驱集合两条判据当时由合成夹具承担）。**7b.3 起块级 `successors` 由 `src/middle/ir/ir.rs` 的 `partition_blocks` 在每条生产构造点真实填充**（`lower` 6 处 + codegen 合成构造函数体 1 处全部走该唯一入口；`lower` 产物的循环 / 分支块有多块、双出边与回边），故前驱数与前驱集合两条判据在真实 IR 上有数据——真 lowering 产物上的直驱测试钉住该登记-消费闭环。`Phi` 的生产构造点已非 0：生产端按支配边界在汇合块首插入 `Phi`（`src/middle/ir/ssa.rs` 的 `construct_ssa`，由 `src/middle/lower/scope.rs` 的 `finalize_code_body` 在块切分之后、值槽分配之前调用），`Phi` 直接受本节三条约束约束。

7b.1a 只引入变体；生产构造点由生产端 SSA 构造提供（`src/middle/ir/ssa.rs` 的 `construct_ssa`，提交 `b503138b`）。`translator.rs` 的消费面已于 **7b.3 落地**：方案 A 在块入口按前驱展开为 `Move` 串（组落在汇合块入口、组间既有 `JMP` 跳过、入边跳转按前驱重定向到组起点），`translate_instruction` 的 `Phi` 臂是不可达 E8001 防御臂（`executor` 永远看不到 `Phi`）。

**处置 `3632-3638` 的守卫问题**：现状 `generate_block_ir` 的回收有 `if result_reg.is_none()` 守卫（`3626-3631` 注释：表达式操作数位的块，外层可能持有跨块存活的兄弟实参临时）。SSA 化后该守卫**不再需要**——因为临时值不再回滚，跨块存活的兄弟实参持有的是自己的 `ValueId`，不会被回滚波及。**这一条是 SSA 化能真正简化代码的地方，而不只是改名。**

#### 值标识方式

**设计判断**：不做内存化（mem2reg），不做虚拟寄存器编号，**只做显式重命名**。理由：

- YaoXiang 的 `&` / 引用 / 所有权语义使"哪些槽位可内存化"是一个**类型系统问题**，不是 CFG 问题。已核实 `ir.rs` 的 `LocalSlot::ty: MonoType` 携带完整类型信息，但判定"该 `MonoType` 是否可被内存化"需要 03 收敛后的类型表示与精化类型规则的配合。**在 03 之前做 mem2reg 就是在猜。**
- 显式重命名只需改 `next_temp_reg()` 一处（`src/middle/lower/scope.rs` 的 `next_temp_reg`）的返回值语义 + 三处回滚的删除，**不触碰任何 lowering 算法的控制流**。

值表形态（**7b.1b 已落地**）：`FunctionBody::Code` 增加 `values: Vec<ValueInfo>`，其中

```rust
pub struct ValueInfo {
    pub ty: MonoType,
    /// 调试名（来自被消除的具名槽位），None 表示纯临时值
    pub debug_name: Option<String>,
    pub defining_block: usize,   // 定义所在基本块的 label
}
```

访问器与既有访问器同形（`src/middle/ir/ir.rs` 的 `impl FunctionIR`）：`values()` 只读、TypeDecl 上返回空表（镜像 `locals()`）；`values_mut()` 可变、TypeDecl 上 `panic!`（镜像 `blocks_mut()`）。

**生产形态（7b.2 已落地）**：`next_temp_reg()` 返回 `Operand::Value(ValueId)` 并在当前函数体的值表登记一条 `ValueInfo`（`src/middle/lower/scope.rs` 的 `next_temp_reg`）。逐项落地形态：

- **计数器隔离**：`ValueId` 由独立计数器 `next_value: u32` 发放，每函数体从 0 起算、单调递增、永不回滚；`NestedBodyGuard` 保存/还原它与值表（每个函数体一套）；三处语句级回收只回滚 `next_temp`（槽），不触碰 `next_value`；柯里层循环逐层重置（每层一个 `FunctionIR`）。模块 init / 顶层语句没有值表——`value_mode=false` 时 `next_temp_reg` 退化为旧的 `Local` 槽分配，init 序列零变化。
- **ty 来源**（只取 lowering 已有信息，不新造类型判定器）：字面量经 `ConstValue::mono_type()`（与 verify 的常量类型映射收敛为单一来源）；变量/调用经 `generate_expr_ir` 入口查类型检查结果与绑定函数返回类型；比较/逻辑/字符串族/前向传播在函数体收尾按指令语义补齐。不可得落**显式未知 `MonoType::TypeRef("?")`**（不静默 `Int(64)` 占位，`LocalSlot.ty` 一律不读）。232 份快照实测：9425 条值中真实类型 7080、显式未知 2345（24.9%），未知集中在调用/字段/索引/容器构造形态。
- **defining_block**：取真实定义块 label——生产端 SSA 构造在支配树重命名时写入定义所在块（`Phi` 的 dst 取 `Phi` 所在块，`src/middle/ir/ssa.rs`），并由 `verify_ssa` 的 `defining_block` 一致性判据核对（`src/middle/ir/verify.rs`）。
- **debug_name**：全 `None`（具名变量仍是 `Local`，不迁值表）。
- **索引**：`value_slots: Vec<usize>`（index = ValueId）与 `values` 同索引，记录值 → 帧槽映射；7b.4 起由 `src/middle/lower/regalloc.rs` 的线性扫描分配器按活跃区间重算（`frame_slots = named_base + max_live`），codegen 的 `OperandResolver` 只消费不分配。

`values` 与 `locals` 并存：`locals` 承载可寻址具名变量（可能多次定义），`values` 承载单定义 SSA 值。**`locals` 的存在不违反 SSA**——它就是 SSA 之外的"存储"部分（LLVM 的 alloca 模型）。

**与 `LocalSlot::origin` 的归口**：两者是**两个维度**，不得混用——`LocalSlot::origin`（origin 侧 2.1.4 落的**槽位身份**字段，记录该槽的生成帧 `FrameId`）回答"这个槽属于哪一帧"，`ValueInfo.defining_block` 回答"这个 SSA 值定义在哪个基本块"。值身份归 `ValueInfo`，槽身份归 `LocalSlot::origin`；7b.1b 只加值表，**不改 `LocalSlot::origin`**（实测零改动）。

#### 改动量估算

| 项 | 估算 | 依据 |
| --- | --- | --- |
| `next_temp_reg` 改造 | ~15 行 | `src/middle/lower/scope.rs` 单函数 |
| 删除三处语句级回收 | −15 行 | `1954-1959` / `3632-3638` / `4737-4742` |
| 6 处 save/restore 收敛为 RAII | 净 ±0 行 | 见「逐项处置表」 |
| `ir.rs` 结构变更 | +120 ~ 180 行 | `ValueId` / `Phi` / `ValueInfo` / 值表；**7b.1a 落前两项、7b.1b 落后两项**（实测：`src/middle/ir/ir.rs` 7b.1a +37/−3、7b.1b +36/−0 ⇒ 累计 +73/−3；`normalize.rs` +22/−5；`verify.rs` 7b.1a +63/−14、7b.1b +162/−13 ⇒ 累计 +225/−27） |
| `translator.rs` 加 `Phi` 臂 | +25 ~ 40 行（待 7b.3） | 现有 50 个 `translate_*` 之一 |
| `executor/` | **零改动** | 方案 A：`Phi` 是 IR-only 伪指令，在 `translator.rs` 展开为 Move 串，不进字节码（决策三） |
| 临时值改产 `Operand::Value` 的调用点 | 机械替换（待 7b.2） | **已实测**（`git grep -c` 按文件求和，`src/` 全量含测试）：`Operand::Local(` 共 415 处 / 28 文件，其中 `src/middle/lower/` 332 处 / 14 文件；临时值的改产点是单点 `next_temp_reg`。**7b.2 实测（基线 revision 复测与落地净量）**：`next_temp_reg()` 调用点 140 处 / 14 文件、`result_reg: usize` 参数链 35 个函数 + 3 个 `Option<usize>` 结果位、`src/middle/lower/` 内 `Operand::Local(` 342 处；代码笔对 `src/` 合计 +23319/−12495，其中 232 份 IR 快照再生占 +21866/−11950，源码与测试净 +1453/−545（机械替换与 normalize 渲染、mono 投影、六条直驱测试；另含 5 份错误码生成物随笔入库） |

### 逐项处置表

| 缺陷类 | SSA 是否消除 | 处置方式 | 判据 |
| --- | --- | --- | --- |
| **1. 多次定义与手工 save/restore** | **是（7b.4 已解决）** | 7 个嵌套函数体入口收成 `src/middle/lower/scope.rs` 的 `NestedBodyGuard<'a>`（`Drop` 恢复 `cur_locals` / `loop_stack` / `cur_span` 与计数），"忘记恢复"变成编译错误；三处语句级回收已随 7b.4 删除（分配器按活跃区间复用槽位），临时值不再占 `next_temp` | 07 第一层「内层隔离」不变量 + `verify_loose`/`verify_ssa` |
| **1b. 口径不一致** | **是（已落地）** | 统一为 `src/middle/lower/scope.rs` 的 `finalize_code_body`：按 `frame_slots` 取表，E3014 预算检查与取表同点、带函数体 span，六个函数体形态全覆盖；`MAX_REGISTERS` 全仓一处定义 | 语料差分 + 快照零漂移 |
| **1c. 三处语句级回收判据** | **是（7b.4 已落地）** | 三处回收 + `generate_block_ir` 的 `result_reg.is_none()` 守卫 + `temp_floor` 簿记已删；槽位复用归 `src/middle/lower/regalloc.rs` 的线性扫描分配器（`frame_slots = named_base + max_live`） | C4：行为等价（403/403）+ 不变量 |
| **2. `arg_regs` 语义重排** | **部分** | SSA 让"用错寄存器"变成"用错值 ID"且可被支配性检查抓住，但**重排逻辑本身仍在**。真正的消除靠函数拆分——6 个分支各自 `push`，`arg_regs` 所有权留在函数顶部 | 第一层支配性不变量（快照对此免疫） |
| **3. span 键控失效** | **否** | SSA 完全不触及。见「span 键控的额外机制」 | 07 的 `test_release_plan_spans_consumed` |
| **4. 隐式顺序依赖** | **否** | 见「`synth.rs` 边界」 | 由代码结构与 review 保证；原门禁脚本经用户 2026-11-24 裁决丁取消 |
| `compile_pattern` 298 行 | 否 | 见「SSA 不会解决的」 | — |
| `eval_const_expr` 191 行 | 否 | 见「SSA 不会解决的」 | — |
| `Instruction` 75 变体 | 否（+1，已落地） | `Phi` 已由 7b.1a 引入；方案 A 下它是 IR-only 伪指令，不新增 opcode | — |

### 寄存器分配器：自研还是用现成 crate

**已核实事实（决定性）**：

1. `Operand::Register(u8)` **全仓 0 个构造点**——该变体已不在 `ir.rs` 的 `Operand` 枚举中（7b.1a 删除）。
2. 后端不是寄存器机——`src/middle/passes/codegen/operand.rs` 的 `OperandResolver` 把 `Operand::Local` 与 `Operand::Arg` 解析为 `u8`，上限 255（超出即 E3014）；`Operand::Value` 由 7b.4 的分配器输出 `value_slots` 解析为帧槽（`>255` 报 E3014、无映射报 E3017 且带指令 span）。
3. `translator.rs`（`src/middle/passes/codegen/translator.rs`，1577 行，50 个 `translate_*`，函数体分布在 `101-1558`）的输出是 `BytecodeInstruction::new(opcode, operands)`，opcode 来自 `src/backends/common/opcode.rs`（83 个常量）。
4. `src/backends/interpreter/executor/ops/` 是解释器的 opcode 分派族。

**结论**：所谓"寄存器"是**操作数栈槽位索引，不是物理寄存器**。目标机**没有有限的寄存器文件、没有寄存器压力、没有溢出/分裂需求**。

**评估三种方案**：

| 方案 | 评估 |
| --- | --- |
| `regalloc` / `regalloc2`（rustc 血统） | **不采用。** 两者都以 rustc 的 `Function` trait + MIR 的 `Place`/`Operand` 抽象为输入。为 YaoXiang IR 写适配层需实现完整 trait（CFG、liveness、spill slot、scratch），**500+ 行适配代码**换零收益——因为没有真实寄存器文件可着色。且 rustc 自身在此处也只做线性扫描（`enable-llvm` 关闭时） |
| `graph-alloc` 系列 | **不采用。** 同上，且 API 更不稳定 |
| **自研线性扫描（Chaitin-Briggs 简化）** | **采用（7b.4 已落地）。** YaoXiang 实际需要的是：按活跃区间把每个 `ValueId` 映射到一个不冲突的 `u8` 栈槽（`OperandResolver` 已有 `u8` 契约与 E3014 上限）。实现 `src/middle/lower/regalloc.rs`：块级 `successors` 后向数据流、闭区间、Phi 前驱出口、pinned 固定槽；`frame_slots = named_base + max_live`，越界返回 `Budget` 由 `finalize_code_body` 报 E3014（带声明 span） |

**落地实测（7b.4）**：两条原越界语料（354 / 323 单调槽）分配后帧槽 **15 / 24**（值 344 / 304），其余语料 403/403 行为等价；E3014 自此只表示「分配后帧槽 >255」。块级布局与活跃性事实已抽到 `src/middle/lower/liveness.rs`（值槽分配与值释放事实共用），回边形态以 `wrapped` 集合外露。`Phi` 生产批仍须先复测 `defining_block`（与回边形态同列前置）。**溢出处理**：`u8`/255 仍由预算闸当错误处理——本文不解决「大函数寄存器不够」（那是 `compile_pattern` 递归深度的下游后果）。

`Cargo.toml:37-39` 的 dev-dependencies 仅 `criterion` / `proptest`；`[dependencies]` 中无 regalloc / petgraph / graphlib——引入任一 crate 都是新增依赖面。

### 局部释放事实（#614）

**事实口径**：`Instruction::Drop { src: Operand::Local(slot) }` 表示「该局部槽的持有者此后不再读它」，是**一次释放事实**，不是「槽上那个对象此刻被销毁」。解释器的 `DROP` 是 no-op（`src/backends/interpreter/executor/ops/control.rs` 的 Nop 组），故对 VM 语料零影响；AOT 消费它时按自己的所有权模型处理（释放该槽当前对象 + 写零），前提正是「同一槽在 Drop 之后不再被读」。

**释放点判据**（`src/frontend/core/sema/layers/ownership.rs` 的 `build_release_plan`）：每个局部绑定在整份 IR 里**只有一条**释放事实——

- 普通绑定：它声明所在作用域的**出口**——`walk_stmts` 退出作用域时把 `VarOp::Drop` 归到该作用域最后一条语句的 `PlanId` 上（RFC-009 §RAII「作用域结束自动释放」）；
- `for` 迭代变量：**当次迭代的末尾**（SPEC syntax §3.9.1「每次迭代结束后，当次迭代创建的绑定会被销毁」）——`walk_for` 把 Declare 与 Drop 都放在回边之内；循环体为空时退回 `For` 语句自身的边界；
- 形参不进计划（由调用方释放）；已 move 的绑定不进计划（所有权已转移）。

**借用令牌的消费者不是释放边界**：自动借用（`&T` 实参）会为实参变量建一个瞬态读令牌、并在该调用节点登记一个消费者。修前 `build_release_plan` 把「令牌最后一个消费者所在语句」也当成释放边界，于是每传一次借用就释放一次。令牌活性只服务借用冲突判定（E2018/E2014），不参与所有权释放。

**不在产出面的绑定形态**：解构赋值（`a, b = ...`）与 `spawn for` 的迭代变量当前没有释放事实，按泄漏处理——它们此前也没有（不是 #614 引入的缺口）。

**落地实测（#614）**：语料 233 份快照的 `Drop %N` 1156 → 802（函数体 1147 → 793，模块 init 段 9 条不变）；被发 ≥2 条的槽 199 → 0，单槽最多 15 → 1；整份 IR 每槽恰好一条释放事实。IR 快照 78 个文件再生；`test_release_plan_spans_consumed` 差集仍为空（D41/W1090）。判据见 `src/middle/ir/tests/local_release.rs`。

### 值释放事实（#591）

**事实口径**：`Instruction::Drop { src: Operand::Value(v) }` 表示「此后 IR 不再读取该值」，不是「对象此刻被销毁」。AOT 按自己的所有权模型消费它（RC 记为少一个持有者；标量路径仍是 NOP）；解释器的 `DROP` 是 no-op（`src/backends/interpreter/executor/ops/control.rs`），故该事实对 VM 语料零影响。

**释放点判据**（`src/middle/lower/release.rs` 的 `plan_value_releases`，在槽位分配**之前**发行）：

- 值在本块内的最后一次使用之后；
- 且该值**不活出本块**（`v ∉ live_out[b]`）——`Phi` 的 `incoming` 记在前驱的 `live_out`，故不会被当成汇合块内的使用；
- `Ret` 的值随返回逸出、终结指令之后无法插入，anchor 是终结指令时不发；
- 回边/use-before-def（`Liveness::wrapped`）整值不发——线性「最后使用」不是全路径最后使用，提前释放属 D 类静默错值。

**明确不发的保守边界**：无使用者的值（dead def）；只作某 `Phi` incoming 的值（前驱出口使用、后继块没有 use 点，安全落点需要边分裂）；`wrapped`。

**插入次序**：`Liveness::analyze` → `plan_value_releases` → `apply_value_releases`（插入 `Drop`、按旧→新展平下标重编 `Jmp`/`JmpIf`/`JmpIfNot` 的绝对目标、走 `partition_blocks` 重建块）→ `allocate_value_slots`。插入先于分配的理由：`Drop` 是普通 use（`use_operands` 含 `src`），活跃区间与后端看到同一份事实。插入后必须重编跳转目标，因为 target 是函数内展平**绝对下标**（`partition_blocks` 的坐标契约）。

**落地实测（#591 阶段二）**：232 份快照的 `Drop vN` 1802 → 2737（其中多块函数 899 条 / 67 个函数）；`locals_total` 零变化（帧槽不增）；语料差分 412/412 空。

### `generate_call_expr_ir` 的拆分（7d.1 已落地）

拆分前是单函数 920 行（审计时点记 746 行；迁入 `middle/lower/expr/call.rs` 后 920 行），承担六类调用形态。落地形态：

```
generate_call_expr_ir（call.rs:479-568，函数体 78 行，只做分派）
├── 命中即返回，按序：变体构造 → 命名空间调用 → 跨文件全局槽位间接调用
│                    → 方法调用重排 → 内置容器构造 → 普通/重载调用
├── CallArgs（call.rs:31-271）——实参收集 / 命名重排 / 槽位绑定的唯一载体
│    collect_regs / bind_named_slots / collect_regs_in_slot_order / arg_expr
│    槽位判定仍唯一归 sema::inference::arg_binding::bind_args_to_params
├── emit_variant_ctor              call.rs:575-621    （RFC-010 变体构造）
├── emit_namespace_call            call.rs:631-684    （命名空间调用）
├── emit_global_slot_indirect_call call.rs:695-717    （跨文件全局槽位 → CallDyn）
├── emit_method_call_reordered     call.rs:728-853    （RFC-004 绑定重排）
├── emit_builtin_container_ctor    container.rs:175-220（RFC-011 §Vec 容器构造）
└── emit_plain_call                call.rs:864-1457   （无绑定方法 + 函数形态）
```

**对旧草图两处前提的更正**：① 原设计假设「SSA 已把 `arg_regs` 收敛为每实参一个 `ValueId`，6 个分支只 push 不重排」——该前提在当前树不成立；C1 要求保序，落地保留三条重排路径（`set_regs` / `collect_regs_in_slot_order` / `bind_named_slots`），并全部收进 `CallArgs`，不散在分支里。② 原命名 `emit_bound_call` / `emit_struct_ctor` / `emit_curried_call` / `emit_method_call` 与落地六名不符，以本表为准。

**收敛的内联副本**（拆分同时消掉，不是原样搬家）：位置实参求值 5→1、命名实参入槽 2→1、按槽位序重建 2→1、位置/命名下标换算 4→1。

**7d.2 的「补 0」断言化**：原 `unwrap_or_else` 补 `Load 0` 的三处同形分支改为返回既有 `E3005`（`ErrorCodeDefinition::ir_internal_error`），载体是 `CallArgs::require_complete_slots`（不是草图的 `fill_missing`）；**唯一保留**空构造 `Pair(Int)()` 的字段零值——那是 SPEC §4.3 的合法零初始化，语料 `generic_constructor.yx` 断言 `z.first == 0`。

**判据**：纯搬移部分 C1 快照 zero-diff + 语料 412 条逐字节相同；断言化部分 C4（新增 4 条直驱用例，旧实现红、新实现绿）。

### 局部 lambda 绑定的函数值化（#599 已落地）

`f = (x: Int) => x + 1` 是**函数值绑定**：名字的静态类型是 `Fn{形参, 返回位}`，调用点按函数值间接调用。落地形态（`src/middle/lower/stmt.rs` 的 Assign 臂与 `src/middle/lower/expr/closure.rs`）：

- lambda 体照旧提升成具名函数，递归与静态调用形态不变；
- 提升函数的返回位取**函数体的尾值类型**（RFC-010a 规则①：函数体的值 = 尾表达式）。未注解 lambda 此前一律记 `Void`，与体尾 `Int` 的 `Ret` 矛盾；尾值取不到一致且确定的类型时保持 `Void`，不猜；
- 绑定点发 `MakeClosure` 写进该绑定的局部槽，并把 `Fn{形参, 返回位}` 登记进 `local_fn_value_types`（`src/middle/lower/mod.rs`）；
- `expr_value_type` 的 `Var` 臂在 sema 局部类型未收敛时取这份事实，`CallDyn` 的被调值因此是具体函数值类型——AOT 逐项核对形参与返回位，值表不写未收敛类型；
- 调用点由按名 `Call` 落到 `CallDyn`（`is_static_fn_name` 见局部绑定即判值）。

**边界**：带 `Fn` 注解的局部 lambda 绑定保持静态 `Call`（返回位由注解给出）。部分实现头（`f: (a: Int, b: String, c: Bool) -> Int = (a, c) => a`）的调用实参位与提升函数的形参位不同，静态 `Call` 忽略多余位，改成函数值会改变调用契约，不在本条判据内。

**判据**：`src/middle/ir/tests/local_lambda_value.rs` 直驱核对提升函数的返回位、`MakeClosure` 的落点与 `CallDyn` 两端类型（直接调用 / 作实参 / 嵌套调用 / lambda 体内再绑定）；语料快照 `tests/yaoxiang/01-syntax/functions/lambdas.yx` 同提交再生，VM 两个执行模式的同一份源码在 `src/middle/lower/expr/tests/closure.rs` 断言成功。

### 返回闭包的闭包体类型补齐（#600 已落地）

`make: () -> ((Int) -> Int) = () => (x) => x + 1` 的返回闭包此前有两个类型缺口：闭包体
（`closure_0`）最后一个表达式的值类型是显式未知（`TypeRef("?")`），以及 curry 包装层
（`make: () -> (Int) -> Int = { (x) => x + 1 }`）里 `MakeClosure` 的 dst 同样未知。AOT 在
「闭包体值类型显式未知」与「不支持类型」两处带位置拒绝，`make()(2)` 因此无法生成可用 IR。
根因是 sema 的 `local_var_types` 按**名字**键控，且推断形参常停在类型变量上；lowering
自己知道形参的声明类型（注解 / 返回位内层 Fn / sema 的 lambda 结果类型），却没有把它用于
体里的 `Var` 读取。

落地形态（`src/middle/lower/scope.rs`、`expr/closure.rs`、`stmt.rs`、`curry.rs`）：

- **帧内形参槽类型**（`frame_slot_types`，槽号 → `MonoType`）：六个函数体形态的形参在
  `register_local` 之后登记声明类型；只有**真实来源**（作者标注 / 声明同类位 / sema 的
  lambda 结果类型）才登记，`Int(64)` 占位只服务帧布局，不写值表。帧边界随
  `NestedBodyGuard` 整体保存/恢复。
- **upvalue 捕获值类型**（`frame_upvalue_types`，upvalue 序号 → `MonoType`）：闭包创建点
  的环境操作数（值表类型 / 外层帧形参槽类型 / 常量 / 全局槽声明类型）在 `MakeClosure`
  之前定型，体里的 `LoadUpvalue` 由此有类型事实；未定型的捕获保持显式未知。
- **`expr_value_type` 的 `Var` 臂**：sema 已收敛即权威；否则按**绑定位置**（槽号 /
  upvalue 序号）回查本帧的类型账——同名遮蔽不会串型；再退到 #599 的局部函数值表与
  sema 的未收敛类型。取不到就落显式未知，不猜。
- **curry 包装层返回值**：`MakeClosure` 的 dst 类型 = 下一层的签名。形参表由
  `curry_layer_param_types`（与下一层 FunctionIR 的 `params` 同一份推导）给出，返回位由
  `MonoType::from(layer.return_type)` 给出，因此值表类型与下一层真实签名逐项一致，
  `CallDyn` 的被调值可核对。

**边界**：捕获外部值的闭包在 AOT 侧仍属阶段 2 的拒绝面（环境指针），本条只补 IR 类型
事实；闭包体内**调用的结果类型**仍归 sema 的调用点事实（#593 面）；既无注解也无声明
来源的形参（如未注解局部 lambda 的自由形参）仍落显式未知，不把占位当类型。

**判据**：`src/middle/ir/tests/returned_closure_body.rs` 直驱核对闭包体尾 `Ret` 的值类型、
`MakeClosure` dst 的函数值类型与 `CallDyn` 两端类型（括号返回 / curry 链 / 两层返回 /
捕获函数形参）；`src/middle/lower/expr/tests/closure.rs` 断言四种形态在 Embedded 与
Standard 两个执行模式下行为一致；快照漂移（`paren_return_fn`、`curry_value_fix`、
`closure*`、`generics/*` 与 `imports` 等 15 个）同提交再生并人工逐条核对：只把显式未知
补成已有来源的类型，没有改写任何指令。

### `synth.rs` 边界：把隐式回调变成显式的合成 AST 边界

**落地形态**：`src/middle/lower/synth.rs` 是 L3/L4 生产代码唯一允许构造 `ast::Expr` / `ast::Stmt` / `ast::Type` 的模块。模式匹配、只读查询与测试夹具不属于合成。当前生产合成点是 spawn 的 Lambda/Stmt 与 spawn-for 的 Lambda，全部经该模块。

AST 节点不携带 lowering 环境，因此 `SynthEnv` 不作为 AST 字段，也不由 AST 助手假装消费。它包含运行时 env 操作数与命名捕获名，由调用方随合成节点显式交给 `generate_expr_ir_with_env`：

```rust
pub(super) struct SynthEnv {
    pub(super) env_vars: Vec<Operand>,
    pub(super) env_names: Vec<String>,
}

pub(super) fn synth_closure(
    params: Vec<ast::Param>,
    body: ast::Block,
    span: Span,
) -> ast::Expr
```

环境流如下：

- spawn 与 spawn-for 构造 `SynthEnv`，随合成 Lambda 显式传入 lowering；不再预写 `pending_env_vars` / `pending_env_names`。env 总槽数由 `env_vars.len()` 得出，命名 upvalue 从匿名前缀长度起偏移；spawn-for 的匿名迭代值、外层捕获与形参因此各居其位。
- 普通 lambda 从既有自由变量收集器补全环境。列表推导、嵌套 Lambda 与嵌套 spawn 在同一收集器内遍历，生成器变量和嵌套形参按词法作用域排除。
- 闭包体把 `SynthEnv` 注册为既有符号表中的 `BindingLocation::Upvalue`。变量读取与命名空间遮蔽查询共用这条词法绑定，不再读取 `closure_captures`。
- 嵌套闭包经 `capture_operand` 先读取外层 upvalue，再把值交给内层环境；不会把外层同名局部槽误当捕获值。
- `NestedBodyGuard` 记录进入时的符号表深度，退出（含 `?` 提前返回）截断到该深度，捕获绑定不会残留到后续无关 lowering。
- sema 的表达式体函数检查用 `body_stmts + expression_body + span` 参数化既有输入，直接调用 `check_expr` 并复用尾校验，不再合成 Block/Stmt/Expr；没有 sema→middle/lower 反向依赖或额外架构例外。
- SpawnFromList 在 Embedded 与 Standard 共用 `env + [匿名 item]` 的 args 布局，并以同一份 env 注入 upvalues。匿名迭代值固定为 env[0]，命名捕获从匿名前缀后读取，形参从全部 env 之后起算。
- 双运行时行为测试显式调用 main()，在 spawn-for 任务内分别断言无捕获 item 值与 item+外层捕获；无捕获形态同时覆盖 74febd1f 引入的回归恢复。IR 断言与真实执行分别记录，403 条既有语料零漂移不冒充该形态的行为覆盖。

**判据**：D22 的 AST 合成边界由代码结构保证——L3/L4 生产代码只在 `src/middle/lower/synth.rs` 中构造 `ast::Expr` / `ast::Stmt` / `ast::Type`，模式匹配、只读查询与测试夹具不属于合成；`synth.rs` 之外的合成点由 review 拒绝。原 `scripts/ci/check-synth-boundary.py` 与 CI 的 `synth-boundary` job 已按用户 2026-11-24 裁决丁删除，不再维护自动扫描门禁：启发式 token 扫描无法覆盖任意合法的 use / 别名 / 重导出形态（历次补口后仍被 `pub type` 重导出绕过），维护成本超过收益。

D1/D2：`SynthEnv` 与 `BindingLocation` 都是本批新增的内部类型，不是既有类型复用。前者把生产端 env 操作数、命名项与槽位推导集中为一个显式参数；后者把原 `SymbolEntry.local_idx` 提升为可判别的 Local/Upvalue 位置。替代方案是继续传三份共享字段（无法阻止嵌套覆盖与错误残留），或只传 `Vec<Operand>`（无法表达匿名前缀与命名捕获的对应关系）；两者均因正确性理由否决。新概念不与既有 AST/消费台账同义，也不需要 import 别名或转换表。

### span 键控问题的处置（SSA 解决不了的部分）

**设计判断。** 三个独立机制，按成本排序：

**机制一：消费覆盖率断言（必做，成本最低；2026-10-13 已由更强形态取代）。**
07 已定义 `test_release_plan_spans_consumed`（现按 `PlanId` 结算）。本文的补充原是把它做成**运行期计数**而非仅测试；落地形态比该设想更强——**消费台账（`ConsumptionLedger<K>`）+ 唯一结算点（E 级 `W1090`）**，不新增诊断码，也不靠 ir_gen 内部计数器自证：

```rust
// ir_gen.rs:341 附近
// 记下 typecheck 交了几条计划
self.release_plan_total = type_result.release_plan.drops.len();
// 每次 :1942 命中时 self.release_plan_hit += 1;
// generate_module_ir 尾部（assign_defs 之后）：
//   if self.release_plan_hit < self.release_plan_total {
//       return Err(/* 新诊断码：E3xxx NLL 释放计划未被 IR 消费 */);
//   }
```

**为什么这能工作**：`drop()` 指令对非 `ref` 局部是运行时可观察的（析构副作用），但**"该 drop 的没 drop"在 YaoXiang 当前值语义 + Arc/Rc 模型下未必立刻崩溃**——这正是它静默的原因。计数把"静默"变成"可检测"。

**机制二：Span 键改为 `DefId` 或显式计划 ID（**2026-10-13 已落地**：RFC-039 D20 / WBS 4.5 按本机制实现为 `PlanId(u32)` 结构身份键 + 消费必达结算，落地形态见 [02](02-stage-contract.md) §2「跨层契约键的落地形态」）。**
根本修法是**不要用 Span 当键**。`Span` 是源码位置，会因宏展开、`include`、多文件合并而漂移。`FunctionIR` 已有 `def: Option<DefId>` 字段（`ir.rs:677`），说明 DefId 在 IR 层可用。**设计判断**：为 `ReleasePlan` 与 `overload_resolutions` 引入 `PlanId(u32)`，由 ownership / overload 决议在产出时分配，IR 消费时按 `PlanId` 匹配。**这属于 02 的义务账本（`Obligations`）范畴，应与 [02](02-stage-contract.md) 一并实施，不放在本文。**

**机制三：`method_def_ordinals` 的定义序依赖（独立小项，**2026-11-25 已落地**）。**
该字段原为 `HashMap<String, usize>`，key 为无模块限定的 `"{type_name}.{method_name}"`，按定义遍历序分配 `#N` 混编名——若 typecheck 的注册序与 lowering 的定义序不一致，同名方法会解析到不同目标。**落地形态**：typecheck 在登记重载候选的同一处**一次性产出** `method_def_ir_names: HashMap<PlanId, String>`（裸名或 `#N` 混编名），随 `TypeCheckResult` 交给 IR 生成。键取**方法声明语句的 `PlanId`**（AST 结构身份，D20 同款）——`DefId` 在 lowering 尾部的 `assign_defs` 才分配，typecheck 侧不存在。lowering 按声明身份只读取名，**未命中即 E3005 响亮失败**（不回退裸名——回退会把「定义名与调用名不同源」伪装成可运行程序）。可变计数器及其写入点已删除，定义名不再有第二个推导入口。

### 硬编码丢弃的跟踪

`impl From<BytecodeFile> for BytecodeModule`（今 `src/middle/bytecode/mod.rs`）原有三处硬编码丢弃；7e 复核后为**两处真丢失 + 一处误报**：

| 位置（旧行号） | 字段 | 原值 | 复核结论 |
| --- | --- | --- | --- |
| `bytecode.rs:2312` | `upvalue_count` | `0` // Not stored in BytecodeFile | **真丢失**：闭包上值槽数经 `.42` 往返归零；已随 v5 落盘（7e.1） |
| `bytecode.rs:2315` | `exception_handlers` | `Vec::new()` // Not implemented yet | **误报**：字段无生产者、无消费者，语言层无 throw/try/catch（RFC-030 把 `Throw` 记为字节码层预留，RFC-036 否决进程内 catch 边界）⇒ 没有「丢失的数据」，是死字段；不落盘，**已删除（6753bbe，P10 S6.1）** |
| `bytecode.rs:2341` | `globals` | `Vec::new()` // Not stored in BytecodeFile yet | **真丢失**：全局表（名字 + 类型）经往返归零；已随 v5 落盘（7e.3），载体与函数签名同为 `MonoType`（7e.4） |

**判据（决议 D52）：没有生产者的空表不是丢失的数据，是死路径**——与 D32 同一判据。有生产者而容器不落盘的才是数据丢失，因此 `2312` / `2341` 收进 P7 批 e（7e）；`2315` 不落盘，作为死字段**已随 P10 S6.1 删除（6753bbe）**（`THROW` 单列待裁决）。升版一次覆盖两处真丢失（`VERSION` 4→5，D17）；`.42` 是构建产物，跨版本兼容不是目标。

**7e 同批的第三处格式失真**：`.42` 类型号表不可逆且撞号——`Int(64)` 与 `Float(32)` 同为 `9`、`Float(64)` 读回 `TypeRef("_")`。号表改为可逆无碰撞（7e.4），写侧对未知位宽与编译期 FFI 类型响亮拒绝。

## 详细设计

### IR 结构变更的连锁影响

#### `src/middle/ir/ir.rs`

| 改动 | 位置 | 性质 |
| --- | --- | --- |
| 新增 `ValueId(u32)` 类型 | 文件头（`ValueId` 定义） | 新增（**7b.1a 已落地**） |
| `Operand` 删 `Temp` / `Label` / `Register`，增 `Value(ValueId)` | `Operand` 枚举定义 | **变体增删**（**7b.1a 已落地**） |
| `Instruction` 新增 `Phi` 变体 | `Instruction` 枚举末尾（`Phi` 变体） | **变体 +1**（**7b.1a 已落地**；枚举现为 75 个变体） |
| `FunctionBody::Code` 增 `values: Vec<ValueInfo>` | `FunctionBody::Code` | 字段 +1（**7b.1b 已落地**） |
| 新增 `ValueInfo` 结构 | `ValueInfo` | 新增（**7b.1b 已落地**） |
| `all_instructions` / `blocks` / `blocks_mut` / `locals` | 同名访问器 | 需加 `values()` / `values_mut()` 访问器（**7b.1b 已落地**，与既有访问器同形） |

文件头的 `pub use ...ast::Type` **本文不动**——它是 [03](03-type-unification.md) 的范围。但 `ValueInfo::ty` 必须用**收敛后**的单一类型。

#### `src/middle/core/bytecode.rs`（2422 行）

| 改动 | 位置 | 性质 |
| --- | --- | --- |
| `BytecodeInstr` 新增 `Phi` 或"运行期展开为 Move"策略 | `127-554`（现 **66** 个变体） | 变体 +1 或 +0（见下） |
| `opcode()` 加 `Phi` 臂 | `558` | 必须（`BytecodeInstr` 穷尽 match） |
| `size()` 加 `Phi` 臂 | `649` | 必须 |
| `From<BytecodeFile>` 解码 match 加 `Phi` 臂 | `943-2350` | 必须 |
| `upvalue_count: 0` 修正 | `2312` | 本文顺带修（内存格式；落盘需升 `VERSION`，见下） |

**`Phi` 的字节码形态需要设计决策**。两个选项（**设计判断，推荐 A**，理由见「关键决策与理由」）：

- **A（推荐）：`Phi` 是 IR-only 伪指令**，在 `translator.rs` 展开为该块开头的一串 `Move { dst: vreg, src: incoming[i] }`，按前驱 block 索引选择。**不新增 opcode**，`.42` 格式零变更。代价：字节码体积增加（每个前驱一份）。
- B：新增 `PHI` opcode + 前驱索引编码，解释器在跳转时维护寄存器版本。**需要改 `executor/` 状态模型 + `.42` 格式 + 版本号**。收益仅是体积。

选 A 的决定性理由：`.42` 格式变更会触发版本号问题与全量兼容性讨论，**而 A 的体积代价在解释执行场景下无关紧要**（执行的是 Move，不是 Phi）。

#### `src/middle/passes/codegen/translator.rs`（1577 行，50 个 `translate_*`，分布于 `101-1558`）

| 改动 | 位置 | 性质 |
| --- | --- | --- |
| `Operand::Value(v)` 分派 | `OperandResolver`（`codegen/operand.rs`） | 加臂 |
| `Instruction::Phi` 翻译臂 | dispatch match 内，`Free`(533) 之前 | 新增分支，展开为 Move 串（方案 A） |
| 现有 9 条 NOP 降级**位置不变** | `533` Free / `631` Dup / `632` Swap / `655-657` UnsafeBlockStart+UnsafeBlockEnd / `658-660` PtrFromRef+PtrDeref+PtrStore+PtrLoad | **已核实为 9 条**：`655-657` 覆盖 2 个变体，`658-660` 覆盖 4 个变体 |

**SSA 化不会减少 NOP 数。** 这 9 条降级反映的是「IR 有、字节码没有」的表达能力缺口，SSA 化不触碰。

#### `src/backends/interpreter/executor/`

若采用方案 A，`executor/` **无需任何改动**——`Phi` 在 `translator.rs` 阶段就消失了解释器能见。**这是选 A 的第二个决定性理由。**

`executor/ops/control.rs:90` 的 `BytecodeInstr::Switch` 有活跃实现，但 `ir.rs` 中**不存在** `Switch` / `BrTable` / `JumpTable` 任何变体（实测 `ir.rs` 中这三个名字零命中）——**这是一个反向缺口**：字节码层有 IR 层产不出的指令。它不影响本文，但记录在此，因为它说明「IR → 字节码」不是满射。

`executor/debug.rs:194` 的分派 match 同样无需改动（方案 A 下无新 opcode）。

### 编译器改动清单

**逐文件、逐函数。** 所有行号为改动**起点**（实测核实）：

| 序 | 文件 | 位置 | 改动 |
| --- | --- | --- | --- |
| 1 | `src/middle/ir/ir.rs` | `Operand` 枚举定义 | `Operand` 变体增删（**7b.1a 已落地**：删 `Temp` / `Label` / `Register`，增 `Value(ValueId)`） |
| 2 | `src/middle/ir/ir.rs` | `Instruction` 枚举末尾（`Phi` 变体） | 新增 `Instruction::Phi`（**7b.1a 已落地**） |
| 3 | `src/middle/ir/ir.rs` | `FunctionBody::Code` | 增 `values`（**7b.1b 已落地**） |
| 4 | `src/middle/ir/ir.rs` | `ValueInfo` | 新增 `ValueInfo`（**7b.1b 已落地**） |
| 5 | `src/middle/ir/ir.rs` | `values()` / `values_mut()` 访问器 | 加访问器（**7b.1b 已落地**） |
| 6 | `src/middle/ir/ir.rs` | `pub use ast::Type` | **`pub use ast::Type` 不动**（[03](03-type-unification.md) 范围，仅记录） |
| 7 | `src/middle/core/ir_gen.rs` | `884-891` `next_temp_reg` | 返回 `Operand::Value`，单调递增不回滚（**7b.2 已落地**：`src/middle/lower/scope.rs` 的 `next_temp_reg` 产 `Operand::Value(ValueId)`；新增独立 `next_value` 计数器，每函数体从 0 起算，三处语句级回收只回滚 `next_temp` 不触碰它） |
| 8 | `src/middle/core/ir_gen.rs` | `1954-1959` | **删除**语句级回收 |
| 9 | `src/middle/core/ir_gen.rs` | `3632-3638` | **删除**语句级回收（含 `result_reg.is_none()` 守卫） |
| 10 | `src/middle/core/ir_gen.rs` | `4737-4742` | **删除**语句级回收 |
| 11 | `src/middle/core/ir_gen.rs` | `1745-1759` / `1819-1822` | 换 RAII guard（`generate_method_ir`，入口 `1677`） |
| 12 | `src/middle/core/ir_gen.rs` | `1858-1866` / `2026-2029` | 换 RAII guard（`generate_function_ir`，入口 `1830`） |
| 13 | `src/middle/core/ir_gen.rs` | `2116` / `2180` | 换 RAII guard（`generate_curry_innermost_func`，入口 `2105`） |
| 14 | `src/middle/core/ir_gen.rs` | `2224-2229` / `2284-2288` | 换 RAII guard（`generate_curry_function_ir`，入口 `2209`） |
| 15 | `src/middle/core/ir_gen.rs` | `2768-2777` / `2820-2851` | 换 RAII guard（`generate_anon_binding_ir`，入口 `2759`） |
| 16 | `src/middle/core/ir_gen.rs` | `4686-4695` / `4767-4774` | 换 RAII guard（`generate_lambda_body_ir`，入口 `4678`） |
| 17 | `src/middle/core/ir_gen.rs` | `1987-2000` | E3014 检查提取为 `check_register_budget()`，供 `1798`/`2001` 口径统一后共用 |
| 18 | `src/middle/core/ir_gen.rs` | `1798` | `take_cur_locals(param_types.len())` → `take_cur_locals(self.temp_high_water)`，消除口径不一致 |
| 19 | `src/middle/core/ir_gen.rs` | `248-249` | 注释契约删除（由类型系统强制），替换为指向 `verify` 的说明 |
| 20 | `src/middle/lower/loops.rs` | `generate_spawn_for_ir` | 改调 `synth::synth_closure`（**7c.1 已落地**） |
| 21 | `src/middle/lower/expr/spawn.rs` | `generate_spawn_expr_ir` | 改调 `synth::synth_closure`，删除共享 pending 字段的写清（**7c.1 已落地**） |
| 22 | `src/middle/lower/expr/closure.rs` | `generate_lambda_expr_ir` | 改从入参读 `SynthEnv`，不再 `mem::take` 共享字段（**7c.1 已落地**） |
| 23 | `src/middle/lower/{mod,scope}.rs` | 符号表与 `NestedBodyGuard` | 删除 `closure_captures` 字段，改 `BindingLocation::Upvalue` 词法绑定与按深度恢复（**7c.1 已落地**） |
| 24 | `src/middle/lower/expr/{access,closure}.rs` + `query.rs` | 变量与命名空间查询 | `closure_captures.contains_key` 改查词法 upvalue，捕获物化统一走 `capture_operand`（**7c.1 已落地**） |
| 25 | `src/middle/core/ir_gen.rs`（审计时点路径） | `341` + `1942` | ~~加 span 键控的消费计数~~ → 由 4.5 的 `PlanId` 消费台账覆盖（读与记账同一次、结算 W1090）；7c.2 核验零触发，无代码改动 |
| 26 | `src/middle/lower/{mod,stmt}.rs`、语义侧 `sema/{checker,types}.rs` | `generate_method_ir` 的定义名 + `TypeCheckResult` 权威映射 | `method_def_ordinals` 只读化（**7c.3 已落地**：typecheck 按声明 `PlanId` 产出混编名，lowering 只读） |
| 27 | `src/middle/lower/expr/call.rs` + `container.rs` | 审计时点 `ir_gen.rs:7269-8014` | 拆为 `CallArgs` + 6 个 `emit_*`（**7d.1 已落地**：`eb13cac`；主函数 `call.rs:479-568` 只做分派） |
| 28 | `src/middle/lower/expr/call.rs` | 审计时点 `ir_gen.rs:7838-7846` | "补 0" 兜底改返回既有 `E3005`（**7d.2 已落地**：`e246d6d`；合法空构造零值保留） |
| 29 | `src/middle/lower/synth.rs` | **新建** | 合成 AST 边界 |
| 30 | `src/middle/ir/verify.rs` | **新建**（[07](07-equivalence-oracle.md) 第一层） | `verify_loose` / `verify_ssa` |
| 31 | `src/middle/passes/codegen/translator.rs` | dispatch match | `Instruction::Phi` 的翻译（**7b.3 已落地**：方案 A 展开在**块入口**——`plan_phi_edges` / `emit_phi_prologue` 按前驱发 `Move` 组、组间既有 `JMP` 跳过、入边跳转按 `(前驱, 汇合块首指令)` 重定向到组起点；`translate_instruction` 的 `Phi` 臂收敛为不可达 E8001 防御臂——单条返回位放不下按前驱分布的多条 Move，到达即响亮失败） |
| 32 | `src/middle/passes/codegen/operand.rs` | `36-45` / `72-77` | `Operand::Value` 解析臂；删 `Temp` 臂（`39-45`）（**7b.2 已落地**：`to_reg(Value(v))` 查 `FunctionBody::Code.value_slots[v]` → `u8`（`>255` 报 E3014；无映射报 E3017 且带指令 span）；删 `Temp` 臂由 7b.1a 先行落地） |
| 33 | `src/middle/core/bytecode.rs` | `127-554` | **方案 A 下不变**（`Phi` 不进字节码） |
| 34 | `src/middle/core/bytecode.rs` | `558` / `649` / `943-2350` | **方案 A 下不变** |
| 35 | `src/middle/core/bytecode.rs` | `2312` | `upvalue_count: 0` 修正 |
| 36 | `src/backends/interpreter/executor/**` | — | **方案 A 下零改动** |
| 37 | `src/middle/lower/regalloc.rs` | **新建** | 线性扫描分配器（**7b.4 已落地**；`allocate_value_slots(blocks, values, named_base, pinned, limit)` 只做区间与槽位，活跃性事实取自 `liveness.rs`；返回 `value_slots` 与 `frame_slots = named_base + max_live`；越界返回 `Budget` 由 `finalize_code_body` 报 E3014） |
| 38 | `scripts/ci/check-synth-boundary.py` | **取消** | 边界哨兵脚本经用户 2026-11-24 裁决丁取消，不新建 |
| 39 | `src/middle/lower/liveness.rs` | **新建** | 块级布局与后向活跃性事实（`live_in`/`live_out`、定义/使用点、块内最后使用、`wrapped`）的唯一实现；值槽分配与值释放事实共用 |
| 40 | `src/middle/lower/release.rs` | **新建** | 值释放事实（#591）：CFG 活跃性判据、插入与跳转目标重编；阶段一为直线子集，阶段二扩到 CFG |

### 向后兼容性：`.42` 格式的版本号

**已核实事实**：`.42` 落盘格式**已经有版本号机制**——`src/middle/passes/codegen/bytecode.rs:14-16` 定义 `MAGIC = 0x59584243`（"YXBC"）与 `VERSION: u32 = 4`，写入头部（`:342-343`），读取时校验（`:454-467`，不符即报 "unsupported bytecode version"）。

**设计判断（方案 A 的直接推论）**：

- `Phi` 在 `translator.rs` 阶段展开为 `Move` 串，**不产生新 opcode**。
- `opcode.rs` 的 83 个常量**零变化**，`opcode_name()`（`120`）不变，解码 match（`bytecode.rs:943-2350`）不变。
- `.42` 格式的字段布局**零变化**，`VERSION` 维持 4。旧 `.42` 文件仍可被新二进制读取，新 `.42` 文件仍可被旧二进制读取。**SSA 化本身不需要升版。**

**唯一需要升版的场景是 `2312 upvalue_count` 的修正**（决议 D17：修，且随升版一并处理）：给 `BytecodeFunction` 增加 `upvalue_count` 字段并让编码器写入，属于**格式新增字段**，把 `VERSION` 从 4 升到 5。读取侧已有的版本校验按既有行为拒绝旧文件——`.42` 是构建产物（`main.rs:671`），跨版本读取兼容不是目标，升版无需额外迁移机制。已分配未使用的 opcode 值（D32/D34 的 `Switch` / `TailCall`）随升版一并回收。

## 实施要点

### 分批策略

分四批。**批内每项独立 commit、独立判据、独立 revert**。下表的"改动项"指向上文「编译器改动清单」的序号。

| 批 | 内容 | 改动项 | 判据 | 回滚点 |
| --- | --- | --- | --- | --- |
| **批 a** | 切断多次定义：删 3 处语句级回收 → 6 处 save/restore 换 RAII guard → 口径统一 | 8-10（先）→ 11-16 → 17-18 | 删除回收：**C4**（行为等价 + 第一层支配性不变量）。RAII 与口径统一属纯搬移：**C1** 快照 zero-diff | 逐项单 commit，`git revert` 即回滚 |
| **批 b** | SSA 形态切换：`ir.rs` 结构变更 + 临时值改产 `Operand::Value`（机械替换）→ `translator.rs` 的 `Phi` 臂（方案 A）→ 线性扫描分配器。批内按 WBS 三级任务串行：7b.1a（`Operand` 变体收敛 + `Instruction::Phi` 引入，**已落地**）→ 7b.1b（`FunctionIR` / `BasicBlock` / 类型标注字段，**已落地**）→ 7b.2（`next_temp_reg` 改产 `Operand::Value`，**已落地**）→ 7b.3（`translator.rs` 的 `Phi` 臂 + `BasicBlock.successors` 填充，**已落地**）→ 7b.4（线性扫描分配器 + 删三处语句级回收，与 7a.1 同批，**已落地**） | 1-5、7 → 31-32 → 37 | **C4**：行为等价 + `verify_ssa` 全绿 + `.42` 往返测试 | `ir.rs` 变更**独占一个 commit**（类型变更波及全仓编译，不可增量回滚） |
| **批 c** | 隐式契约显式化：`synth.rs` 边界 → 既有消费台账核验（无代码改动）→ `method_def_ordinals` 只读化（哨兵脚本经用户 2026-11-24 裁决丁取消） | 20-24、29 → 25 → 26 | **C4**：行为等价；消费计数在新诊断上零触发（否则说明真存在失配） | 独立 commit |
| **批 d** | `generate_call_expr_ir` 拆分 + "补 0" 兜底断言化（**已落地**：7d.1 `eb13cac`、7d.2 `e246d6d`） | 27-28 | 纯搬移部分：**C1** 快照 zero-diff。断言化部分：**C4** 语料差分 + 第一层校验器 | 独立 commit |

**批内顺序不可交换的三处依赖：**

1. 批 a 的"删回收"排在批 b 的 `ir.rs` 变更之后（删三处语句级回收随 7b.4 与线性扫描分配器同批落地，7a.1 一并执行）——先让 `next_temp` 单调递增，`ValueId` 才有"唯一定义"的语义基础（该语义在 7b.2 的 `next_temp_reg` 改产 `Value` 与 7b.3 的 `Phi` 臂落地后才成立）。
2. 批 b 的 `Phi` 臂必须先于批 d 的拆分——否则拆分会把旧的 `arg_regs` 顺序假设原样搬进新文件。
3. 批 d 必须最后——它依赖前两批已经把 `arg_regs` 语义收敛到"每个实参一个独立 `ValueId`"。

**相对 RFC-039 的位置**：以上四批全部落在 RFC-039 的 **P7** 之内，判据分级（`verify_loose` / `verify_ssa`）由 P2 建立。批与批之间是**串行**的，但批 a 内部的 8-10 / 11-16 / 17-18 之间只有顺序约束，无耦合。

### 前置条件（硬性）

**前置一：判据基线。** [07](07-equivalence-oracle.md) 第一层校验器的 `verify_loose` 模式**必须在现有（非 SSA）IR 上先跑绿**，才允许进入批 a。

理由：SSA 化的判据是 C4（行为等价 + 不变量）。如果不变量校验器本身在改造前就无法在现有 IR 上跑绿，那么批 a ~ 批 d 的每一次验收都缺少可执行判据，只能靠语料差分——而语料差分对缺陷类 1/2/3 **恰好不敏感**（07「替代方案 A」已论证）。**这是一个真实的排序约束。**

**前置二：类型表示收敛。** [03](03-type-unification.md) 必须完成 `ir.rs:3` 的 `pub use ast::Type` 收敛与 `bytecode.rs:2353` 的 `From<MonoType> for IrType` 桥接拆除。**否则 `ValueInfo::ty` 会引入第三套类型兼容判断。**

### 回滚策略

- 每项改动一个独立 commit，`git revert` 粒度 = 改动项粒度。
- 批 b 的 `ir.rs` 结构变更是**唯一不可增量回滚**的部分（类型变更会波及全仓编译）。因此它必须**独占一个 commit**，且在其之前批 a 必须已跑绿并有可 revert 的基线。
- **不使用 feature flag。** 理由：`Operand` 变体增删无法用运行时开关隔离；feature flag 会让 CI 长期不测另一条路径——这正是 RFC-039 记录的"测试接线靠人记，腐化静默发生"的重演。

### 预期管理：行数净增 900-1600 行

**必须先说清楚，否则会在实施中途被"行数没降"质疑。**

| 项 | 行数变化 |
| --- | --- |
| 起点 | `ir_gen.rs` **8448** |
| 删 3 处语句级回收 | **−15** |
| 6 处 save/restore 换 RAII | 净 ±0（RAII guard 定义约 +20，使用点从 22 行降到约 12 行） |
| `next_temp_reg` 改造 | +5 |
| `generate_call_expr_ir` 拆分 | **+40 ~ 80**（6 个 `emit_*` 的签名与参数传递开销；这是纯搬移拆分的典型代价，**拆分使行数上升**） |
| span 键控消费计数 | +15 |
| `method_def_ordinals` 只读化 | +20 |
| `synth.rs` 新文件 | +80 ~ 120 |
| `verify.rs` 新文件 | +400 ~ 600（07 第一层，虽在本文范围但独立计） |
| `regalloc.rs` 新文件 | **+500 ~ 1000**（实测 271 行，7b.4） |
| **合计** | **`ir_gen.rs` 约 8448 → 8600 ~ 8800；含新文件则净增 900 ~ 1600 行** |

**早期"8448 → 5000~6000"的预期方向是错的**，实测推演的结果相反。需要说明为什么：

1. **本文的核心收益不是减行数，是消灭"错了不报错"的一整类缺陷。** 6 处手工 save/restore（22 行）在 SSA + RAII 后变成约 12 行 + 一个 guard 类型——**代码行数几乎不变，但"忘记恢复"从一种可能变成一种编译错误**。
2. **纯搬移拆分必然使行数上升。** `generate_call_expr_ir` 746 行拆成 7 个函数，每个都要重复签名（该函数已有 `#[allow(clippy::too_many_arguments)]`，`7268`）、`&mut self` 绑定、错误传播。**"拆文件降行数"是误解——它降的是认知负荷，不是物理行数。**
3. **新增的 verifier 与分配器是净增行数。** 这两样（约 900-1600 行）恰恰是**收益的载体**。

**净收益的诚实陈述**：

> 行数上，本文大概率是**净增**的。收益在**可验证性**——把"错了不报错"的缺陷变成"跑不过就报错"的不变量。如果以行数作为验收标准，本文会失败；正确的验收标准是「分批策略」里的判据。

**本阶段会使 `ir_gen.rs` 的代码量净增，且是有意的。** 2026-10-03 决策已取消一切行数 / 体积门禁（见 [08](08-maintenance-mechanism.md) 禁令二），因此**不需要行数豁免清单**——增量的正当性由职责分离论证：SSA 化把"寄存器分配 + 定义纪律"从 lowering 中剥离成独立模块，代码量增加换来的是消除了 6 处手工 save/restore 与 `arg_regs` 语义重排这两类"错位不报错只错值"的手工纪律。

## 关键决策与理由

### 三条核心决策

**决策一：临时值策略——删除三处语句级回滚，让唯一定义成为构造的数学后果。**
现状的回滚（`1954-1959` / `3632-3638` / `4737-4742`）是为了复用临时槽位。删掉它们，`next_temp` 单调递增，每个临时槽位天然只有一个定义点。**判据一致但守卫不同**（`3632` 有 `result_reg.is_none()` 守卫、另两处没有）这类手抄差异随之消失。代价是槽位占用上升——`temp_high_water` 已有 255 上限检查（`1992-2000`）兜底。

**决策二：不做 mem2reg，只做显式重命名。**
理由已在「值标识方式」给出：YaoXiang 的 `&` / 引用 / 所有权语义让"哪些槽位可内存化"成为类型系统问题，需要 [03](03-type-unification.md) 收敛后的类型表示才能判定。**在 03 之前做 mem2reg 就是在猜。** 显式重命名只需改 `next_temp_reg` 一处的返回值语义 + 删三处回滚，不触碰任何 lowering 算法的控制流。

**决策三：`Phi` 采用方案 A（IR-only 伪指令，展开为 Move 串）。**
`executor/` 与 `.42` 格式**零改动**，回归面被限制在 L3。决定性理由：`.42` 格式变更会触发版本号问题与全量兼容性讨论，而 A 的体积代价在解释执行下无关紧要（执行的是 Move，不是 Phi）。代价是 `dump_bytecode` 中 `Phi` 不可见（进入 C1/C2 阶段时需注意 07 第三层要比对它）。

### 被否决的替代方案

**A. 一次性全拆（同时做 SSA + 拆分 + `synth` 边界 + 分配器）。否决。** 违反 07 的核心原则：判据必须按类别分级。四个批混在一个 PR 里，纯搬移改动与 C4 改动混在一起，快照 drift 无法归因——快照一变就不知道是拆分搬错了还是 SSA 改错了。**回滚粒度从"改动项"退化为"全部"。**

**B. 先拆文件再优化顺序。否决。** 拆分不消除任何根因：6 处手工 save/restore 仍分散在 10 个文件里，`arg_regs` 语义重排仍需人工推理。更糟的是**先拆分会失去"改之前先建判据"的机会**——拆分产生大量行级 diff，混进后续 SSA 改动的 diff 里，让 review 失效。这与 06-cleanup-inventory.md 记录的 8 棵孤儿测试树（1005 行 / 78 个测试从未运行）同源：**顺序错了，后面每一步都在错误的基础上加速。**

**C. 引入中间 SSA 层而不改现有 lowering。否决，但记录为"曾经考虑过的第三条路"。** 形态是保留 `ir_gen.rs` 不变，新增一个 pass 把它产出的非 SSA IR 转成 SSA IR。**优点**是 lowering 完全不动、回滚容易。**否决理由**：(1) 不消除缺陷类 1 的根因——三处语句级回收仍在 `ir_gen.rs` 里，6 处 save/restore 仍分离 59-161 行；转换 pass 能把多次定义合并成 `Phi`，但**无法修复"内层函数的名字串到外层"**——那是 `cur_locals` 的 save/restore 错误，发生在 IR 形态之前，转换 pass 看不到。(2) 把 SSA 变成第二套表示——仓库已有 3 套平行类型表示的前车之鉴，而本项目的核心教训是"**边界只存在于人的自觉里**"。(3) `verify_loose` 会成为永久负担。

**D. 保持现状，只加 verifier。否决为唯一方案，但它是本文的组成部分。** RFC-039 替代方案 B 已给出同一判断：门禁能防退化，不能修现状。**但必须说清 D 能做到什么**：D 能**抓住**缺陷类 1/2/3 的**实例**（前提是 verifier 覆盖支配性、类型一致、内层隔离），但抓不住缺陷类 4（`closure_captures` 泄漏）——那需要一个跨函数的活性断言，超出 `verify(&ModuleIR)` 的函数边界。**因此 D 与本文不是替代关系，是前置关系。**

## 已知局限与风险

### 风险

- **代码量净增 900–1600 行**（新增 `verify.rs` / `regalloc.rs`）。**这不是风险点**——2026-10-03 决策已取消行数 / 体积门禁，规模问题由职责分离解决（见 [08](08-maintenance-mechanism.md) 禁令二）。增量的正当性在于：它换掉了 6 处手工 save/restore 与 `arg_regs` 语义重排这两类"错位不报错只错值"的手工纪律。
- **`verify.rs` 的"唯一定义"检查在非 SSA 形态下无意义**（`Operand::Local` 允许多次定义）——07 已记录该局限，`verify_loose` 是它在本批之前的降级模式。
- **删除语句级回收改变了临时槽位分配模式**（7b.4 已执行，7a.1 同批）：删回收后槽位由线性扫描分配器按活跃区间复用，**分配结果会变**——这正是 C4 必须真正跑全语料的原因；实测 403/403 差分空。
- **`u8` / 255 的槽位上限**：删回收后的两条越界语料（`string_ops.yx` 354 单调槽、`list_comp.yx` 323 单调槽）由分配器压回帧槽 **15 / 24**；预算闸只在分配后真装不下时报 E3014（带函数体声明 span），不再以「累计临时数」误拒。
- **优点须一并记录**：把"不能测的错误"变成"能测的不变量"；不改后端（`executor/` 与 `.42` 零改动）；不动 `Instruction` 的语义（76 → 77 变体全部保留，50 个 `translate_*` 全部保留）；可增量（每项独立可 revert）。

> **本节原列的开放问题已全部裁决。** 逐条决定见 [RFC-039 决议登记](../../rfc/accepted/039-compiler-architecture.md)（D1–D50）。**本文不留任何待定项。**
>
## 参见

### 文档

- [RFC-039 编译器架构重构](../../rfc/accepted/039-compiler-architecture.md) — 上位总纲；四层模型、判据分级、P1-P10 执行顺序
- [07-equivalence-oracle.md](07-equivalence-oracle.md) — **硬前置**；C4 类别的判据定义、`verify_loose` / `verify_ssa`、三层判据、快照对 `arg_regs` 免疫的局限
- [03-type-unification.md](03-type-unification.md) — **硬前置**；3 套平行类型表示的收敛
- [02-stage-contract.md](02-stage-contract.md) — `Obligations` 账本；`ReleasePlan` 的 `PlanId` 改造归属
- [06-cleanup-inventory.md](06-cleanup-inventory.md) — 8 棵孤儿测试树；「先建目录后接线失败」的反面教材

### 代码位置

**IR 定义**

- `src/middle/core/ir.rs:3` — `pub use ...ast::Type`（[03](03-type-unification.md) 范围）
- `src/middle/core/ir.rs:12-20` — `Operand` 7 变体
- `src/middle/core/ir.rs:47-533` — `Instruction` 76 变体（54 带 `dst: Operand`、3 带 `dst: Option<Operand>`）
- `src/middle/core/ir.rs:624-628` — `BasicBlock`（含 `successors`）
- `src/middle/core/ir.rs:636-642` — `FunctionBody::Code`（含 `entry` / `locals`）
- `src/middle/core/ir.rs:653-659` — `LocalSlot`（含 `scope_depth` / `ty`）
- `src/middle/core/ir.rs:677` — `FunctionIR::def: Option<DefId>`（`PlanId` 方案的可行性依据）
- `src/middle/core/ir.rs:689-719` — `all_instructions` 等访问器

**缺陷类 1（多次定义与 save/restore）**

- `src/middle/lower/scope.rs` 的 `NestedBodyGuard` — 7 个嵌套函数体入口的保存/恢复（`Deref`/`DerefMut` + `Drop`）
- `src/middle/lower/scope.rs` 的 `finalize_code_body` — 唯一取表 + E3014 预算点（`MAX_REGISTERS = 255`），块切分 / 槽分配 / 取表三合一
- `src/middle/lower/scope.rs` 的 `take_cur_locals` — 只在 `finalize_code_body` 内部调用
- `src/middle/lower/scope.rs` 的 `next_temp_reg` — 维护具名高水位（临时值的槽归 `regalloc.rs`）
- `src/middle/lower/regalloc.rs` — 线性扫描分配器（`value_slots` 与 `frame_slots` 的唯一生产点）
- `src/middle/lower/stmt.rs` 的 `generate_function_ir` / `generate_block_ir` 与 `src/middle/lower/expr/closure.rs` 的 `generate_lambda_body_ir` — 语句级回收已删（7b.4），改由分配器复用槽位
- `src/middle/lower/stmt.rs` 的 `rebase_jump_targets` — 07「jump 目标存在」不变量所指

**缺陷类 2（arg_regs）**

- `src/middle/core/ir_gen.rs:7268` — `#[allow(clippy::too_many_arguments)]`
- `src/middle/core/ir_gen.rs:7269-8014` — `generate_call_expr_ir`（746 行）
- `src/middle/core/ir_gen.rs:7395` / `7724` / `7835-7848` / `8000` — 三处语义重排与克隆
- `src/middle/core/ir_gen.rs:7838-7846` — 「补 0」静默兜底

**缺陷类 3（span 键控）** —— 下列为**审计时点**的取证指针（4.5 键迁移后：`release_plan` / `overload_resolutions` 两键已 `PlanId` 化，现状指针见 [02](02-stage-contract.md) §2「跨层契约键的落地形态」；`method_def_ordinals` 已由 7c.3 按机制三消除）

- `src/middle/core/ir_gen.rs:191` / `222` / `224` — 三个跨层字段的声明
- `src/middle/core/ir_gen.rs:341` / `1942` — `release_plan` 的写入与消费
- `src/middle/core/ir_gen.rs:7420` / `7493` — `overload_resolutions` 的消费
- `src/middle/core/ir_gen.rs:369` / `1691-1700` — `method_def_ordinals` 的初始化与唯一写入点（key 为无模块限定的 `"Type.method"`；**7c.3 已删除该字段**，此处为审计时点证据）
- `src/frontend/core/typecheck/types.rs:31` / `56` — 传递结构上的两个字段
- `src/frontend/core/typecheck/layers/ownership.rs:26-32` / `2574` / `2786` — `ReleasePlan` 定义与产出
- `src/frontend/core/typecheck/checker.rs:1282` / `1440` / `1447-1448` — 跨层传递
- `src/frontend/core/typecheck/inference/expressions.rs:4366` / `statements.rs:2758` / `2857` — `overload_resolutions` 产出

**缺陷类 4（隐式顺序依赖）**

- `src/middle/core/ir_gen.rs:4143` / `4245-4256` — `generate_spawn_for_ir` 的 AST 合成与回调
- `src/middle/core/ir_gen.rs:6641` / `6698-6714` — `generate_spawn_expr_ir` 的同款握手
- `src/middle/core/ir_gen.rs:6543` / `6571-6572` / `6589-6593` / `6600` — `pending_env_*` 与 `closure_captures`
- `src/middle/core/ir_gen.rs:6284` / **`458`** — `closure_captures` 的两个读点
- `src/middle/core/ir_gen.rs:510` / `1266` / `1399` — 另 3 处 `ast::Type` 构造

**下游**

- `src/middle/core/bytecode.rs:127-554` — `BytecodeInstr` 66 变体
- `src/middle/core/bytecode.rs:558` / `649` — `opcode()` / `size()`
- `src/middle/core/bytecode.rs:943-2350` — `impl From<BytecodeFile> for BytecodeModule`（1408 行）
- `src/middle/core/bytecode.rs:2312` / `2315` / `2341` — 三处硬编码丢弃（对照 `2344` / `2347`）；旧审计记录，复核结论见本文 §「硬编码丢弃的跟踪」（两处真丢失 + 一处误报）
- `src/middle/core/bytecode.rs:2353` — `impl From<MonoType> for IrType`（[03](03-type-unification.md) 待拆的桥接）
- `src/middle/passes/codegen/translator.rs:533` / `631` / `632` / `655-657` / `658-660` — 9 条 NOP 降级
- `src/middle/passes/codegen/operand.rs:36-45` / `72-77` — `OperandResolver`，`u8` 上限 255
- `src/backends/common/opcode.rs:120` — `opcode_name()`；文件共 83 个常量
- `src/backends/interpreter/executor/ops/control.rs:90` — `BytecodeInstr::Switch` 的活跃实现（IR 侧无对应变体）
- `src/backends/interpreter/executor/debug.rs:194` — 分派 match

**测试现状**

- `src/middle/core/ir_gen.rs` — 8448 行，0 个 `#[cfg(test)]`，0 个 `mod tests`
- `src/middle/core/tests/mod.rs` — 声明 `bytecode` / `def_assign` / `local_slots`，共 29 个测试；`def_assign` / `local_slots` 正向钉住 DefId 与槽位命名，无 IR 结构不变量校验
- `src/middle/core/tests/bytecode.rs:421` / `423` / `1028` / `1173` — 4 处提到 ir_gen，全为反向断言
- `src/middle/core/tests/bytecode.rs:958-1209` — `test_every_opcode_roundtrips_not_silently_nop`（逐 opcode 往返判据范例，文件内最后一个 test；文件共 1209 行 / 23 个 `#[test]`）

**工程配置**

- `Cargo.toml:37-39` — dev-dependencies 仅 `criterion` / `proptest`；`[dependencies]` 中无 regalloc / petgraph / graphlib
- `docs/src/.vitepress/config.js:226-231` — 侧边栏对 `/rfc/draft` 目录做自动扫描；本文不在该目录下，由 RFC-039 与本目录索引引用
